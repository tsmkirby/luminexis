use super::{Intent, Medium, OutputProfile, Result, Settings, Size, Strength, check_cancelled};
use lx_cms::{Flags, Format, Profile, RgbCurve, Transform};
use lx_core::ImageF32;
#[cfg(test)]
use lx_dtbridge::{Engine, ExportSize, ImageId, ProcessOutcome};
use lx_op_colorout::{CurveSpec, ProfileType, builtin_curve, builtin_spec};
use lx_op_finalscale::{Interpolator, Roi, Sampling};
use lx_pipe::gpu::{Core, GpuPipe};
use std::{
    cell::RefCell,
    sync::atomic::AtomicBool,
};
#[cfg(test)]
use std::sync::{Arc, atomic::Ordering};

fn profile_type(output: &OutputProfile) -> ProfileType {
    match output {
        OutputProfile::Srgb => ProfileType::Srgb,
        OutputProfile::DisplayP3 => ProfileType::DisplayP3,
        OutputProfile::AdobeRgb => ProfileType::AdobeRgb,
        OutputProfile::Rec2020 => ProfileType::LinRec2020,
        OutputProfile::ProPhoto => ProfileType::ProphotoRgb,
        OutputProfile::Custom(_) => ProfileType::File,
    }
}

fn profile(output: &OutputProfile) -> Result<Profile> {
    match output {
        OutputProfile::Srgb => return Ok(Profile::darktable_srgb_output()),
        OutputProfile::Custom(path) => return Ok(Profile::from_file(path)?),
        _ => (),
    }
    let kind = profile_type(output);
    let spec = builtin_spec(kind).ok_or("Missing RGB profile primaries")?;
    let curve = match builtin_curve(kind) {
        Some(CurveSpec::Linear) => RgbCurve::Gamma(1.0),
        Some(CurveSpec::Gamma(gamma)) => RgbCurve::Gamma(gamma),
        Some(CurveSpec::Parametric4(params)) => RgbCurve::Parametric(params),
        _ => return Err("Unsupported built-in RGB curve".into()),
    };
    Ok(Profile::rgb_output(spec.white, spec.primaries, curve)?)
}

fn builtin_profile_bytes(kind: ProfileType) -> Result<Vec<u8>> {
    super::icc::builtin(kind, std::time::SystemTime::now().into())
        .ok_or_else(|| "Unsupported built-in RGB profile".into())
}

/// Render the native high-quality graph and finish at the existing export
/// profile boundary. Uses the saved history and keeps exposure bias local.
pub fn render_native_export(
    source: &lx_pipe::raw_input::RawSource,
    history: &lx_history::History,
    grade: lx_grade::GradeV1,
    settings: &Settings,
) -> Result<(ImageF32, Vec<u8>)> {
    render_native_export_stages_on(source, history, grade, settings, None, None)
}

/// Native Export on an already prepared Develop pipe, reusing its mosaic upload.
pub fn render_native_export_on(
    source: &lx_pipe::raw_input::RawSource,
    history: &lx_history::History,
    grade: lx_grade::GradeV1,
    settings: &Settings,
    pipe: &mut GpuPipe,
    cache: &mut lx_pipe::raw_prefix::NativeGpuSourceCache,
) -> Result<(ImageF32, Vec<u8>)> {
    render_native_export_stages_on(source, history, grade, settings, Some((pipe, cache)), None)
}

/// Observe packed stages from the same render used by Native Export.
pub fn render_native_export_stages(
    source: &lx_pipe::raw_input::RawSource,
    history: &lx_history::History,
    grade: lx_grade::GradeV1,
    settings: &Settings,
    mut observe: impl FnMut(&str, &[f32]),
) -> Result<(ImageF32, Vec<u8>)> {
    render_native_export_stages_on(source, history, grade, settings, None, Some(&mut observe))
}

/// Finalscale's output for a finished picture of this size.
pub(crate) fn output_roi(settings: &Settings, width: u32, height: u32) -> std::result::Result<Roi, String> {
    let (w, h, scale) = settings
        .size
        .dimensions(width, height, settings.dont_enlarge)
        .map_err(|error| error.to_string())?;
    Ok(Roi::new(0, 0, w as i32, h as i32, scale))
}

/// Whether an export may resize on the GPU. `LX_EXPORT_CPU_FINALSCALE` keeps
/// the host finalscale for comparison.
pub(crate) fn gpu_finalscale(size: Size) -> bool {
    size != Size::Original && std::env::var_os("LX_EXPORT_CPU_FINALSCALE").is_none()
}

fn render_native_export_stages_on(
    source: &lx_pipe::raw_input::RawSource,
    history: &lx_history::History,
    grade: lx_grade::GradeV1,
    settings: &Settings,
    gpu: Option<(&mut GpuPipe, &mut lx_pipe::raw_prefix::NativeGpuSourceCache)>,
    mut observe: Option<&mut dyn FnMut(&str, &[f32])>,
) -> Result<(ImageF32, Vec<u8>)> {
    let (kind, custom_profile, icc) = export_profile(settings)?;
    let piece = commit_colorout(kind, custom_profile.as_ref(), settings.intent)?;
    let float_tiff = matches!(settings.format, super::Format::Tiff { depth: super::TiffDepth::Float, .. });
    let output_roi = |width: u32, height: u32| output_roi(settings, width, height);
    let mut lab = match try_gpu_export_lab(source, history, settings.size, output_roi, gpu) {
        Ok(lab) => lab,
        Err(reason) => {
            eprintln!("Native Export: backend=cpu fallback={reason}");
            if let Some(observe) = observe.as_deref_mut() {
                lx_pipe::raw_prefix::render_export_lab_stages_with_resize_policy(
                    source, history, output_roi, float_tiff, observe,
                )?
            } else {
                lx_pipe::raw_prefix::render_export_lab_with_resize_policy(source, history, output_roi, float_tiff)?
            }
        }
    };
    let sharpen = output_sharpen(settings);
    if grade.is_identity() && sharpen.is_none() {
        // Each pixel of Color Output depends on its own input only.
        lx_op_colorout::process_in_place(&piece, &mut lab.data)?;
    } else {
        let mut data = vec![0.0; lab.data.len()];
        process_export_colorout(
            &piece,
            &grade,
            sharpen.as_ref(),
            &lab.data,
            lab.w as usize,
            lab.h as usize,
            &mut data,
        )?;
        lab.data = data;
    }
    if let Some(observe) = observe {
        observe("colorout", &lab.data);
    }
    Ok((lab, icc))
}

struct ExportGpu {
    pipe: Option<GpuPipe>,
    cache: Option<crate::pipeline_cache::Cache>,
}

impl Drop for ExportGpu {
    fn drop(&mut self) {
        if let Some(cache) = &self.cache {
            cache.save();
        }
        // wgpu/Vulkan TLS teardown has crashed process exit after a headless
        // export pipe. Keep the device alive until the OS reclaims it.
        if let Some(pipe) = self.pipe.take() {
            std::mem::forget(pipe);
        }
    }
}

thread_local! {
    static EXPORT_GPU: RefCell<ExportGpu> = const {
        RefCell::new(ExportGpu { pipe: None, cache: None })
    };
}

fn open_export_gpu() -> std::result::Result<(GpuPipe, Option<crate::pipeline_cache::Cache>), String> {
    let mut core = Core::headless_vulkan().map_err(|error| error.to_string())?;
    core.device.on_uncaptured_error(std::sync::Arc::new(|error| {
        eprintln!("Export GPU fault: {error}");
        lx_pipe::gpu::allocation::report(&error);
    }));
    let cache = crate::pipeline_cache::Cache::build_key().and_then(|key| {
        crate::pipeline_cache::Cache::open_for_build(
            &core,
            crate::default_paths().cache.join("native-vulkan-pipelines"),
            key,
        )
    });
    if let Some(cache) = &cache {
        core.pipeline_cache = Some(cache.gpu.clone());
    }
    let mut pipe = GpuPipe::with_core(core).map_err(|error| error.to_string())?;
    pipe.set_memory_budget(3 << 30);
    pipe.set_export_only();
    Ok((pipe, cache))
}

/// Reuse one Vulkan pipe for Native Export on this thread.
pub(crate) fn with_export_pipe<T>(
    f: impl FnOnce(&mut GpuPipe) -> T,
) -> std::result::Result<T, String> {
    if crate::worker::cpu_replay() {
        return Err("CPU replay after GPU failure".into());
    }
    // Direct exports can run without the worker job guard.
    if !lx_pipe::gpu::allocation::active() {
        return match crate::library_viewport::catch_shared_gpu(|| with_export_pipe(f)) {
            Ok(result) => result,
            Err(error) => {
                discard_export_pipe();
                Err(error)
            }
        };
    }
    EXPORT_GPU.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.pipe.is_none() {
            let (pipe, cache) = open_export_gpu()?;
            slot.pipe = Some(pipe);
            slot.cache = cache;
        }
        Ok(f(slot.pipe.as_mut().expect("export GPU pipe")))
    })
}

pub(crate) fn discard_export_pipe() {
    EXPORT_GPU.with(|slot| slot.borrow_mut().pipe = None);
}

/// Free the picture buffers of this thread's export pipe, if it has one.
pub(crate) fn release_export_frame() {
    EXPORT_GPU.with(|slot| {
        if let Some(pipe) = slot.borrow_mut().pipe.as_mut() {
            pipe.release_frame();
        }
    });
}

fn try_gpu_export_lab(
    source: &lx_pipe::raw_input::RawSource,
    history: &lx_history::History,
    size: Size,
    output_roi: impl Fn(u32, u32) -> std::result::Result<Roi, String>,
    gpu: Option<(&mut GpuPipe, &mut lx_pipe::raw_prefix::NativeGpuSourceCache)>,
) -> std::result::Result<ImageF32, String> {
    if std::env::var_os("LX_EXPORT_TRACE_STAGES").is_some() {
        return Err("stage trace uses the CPU export graph".into());
    }
    if std::env::var("LX_GPU").as_deref() == Ok("off") {
        return Err("LX_GPU=off".into());
    }
    let eligibility = lx_pipe::raw_prefix::gpu_history_eligibility(history);
    if !eligibility.eligible {
        return Err(eligibility
            .reason
            .unwrap_or_else(|| "history is not GPU-plan eligible".into()));
    }
    let render = |pipe: &mut GpuPipe, cache: &mut lx_pipe::raw_prefix::NativeGpuSourceCache| -> std::result::Result<ImageF32, String> {
        let started = std::time::Instant::now();
        if gpu_finalscale(size)
            && let Some(lab) = cache.try_render_resized_lab(pipe, source, history, &output_roi)?
        {
            eprintln!("Native Export: backend=gpu finalscale=gpu {}x{} {:?}", lab.w, lab.h, started.elapsed());
            return Ok(lab);
        }
        if gpu_finalscale(size)
            && let Some((lab, on_gpu)) = cache.try_render_whole_resized_lab(pipe, source, history, &output_roi)?
        {
            let scaler = if on_gpu { "gpu" } else { "host" };
            eprintln!("Native Export: backend=gpu finalscale={scaler} whole {}x{} {:?}", lab.w, lab.h, started.elapsed());
            return Ok(lab);
        }
        let lab = cache.render_lab(pipe, source, history)?;
        eprintln!(
            "Native Export: backend=gpu {}x{} {:?}",
            lab.w, lab.h, started.elapsed()
        );
        let lab = lx_pipe::raw_prefix::resize_export_lab(lab, &output_roi)?;
        if size != Size::Original {
            eprintln!("Native Export: backend=gpu finalscale=host {}x{} {:?}", lab.w, lab.h, started.elapsed());
        }
        Ok(lab)
    };
    match gpu {
        Some((pipe, cache)) => render(pipe, cache),
        None => with_export_pipe(|pipe| render(pipe, &mut lx_pipe::raw_prefix::NativeGpuSourceCache::default()))?,
    }
}

fn export_profile(settings: &Settings) -> Result<(ProfileType, Option<Profile>, Vec<u8>)> {
    let kind = profile_type(&settings.profile);
    let custom = match &settings.profile {
        OutputProfile::Custom(path) => Some(Profile::from_file(path)?),
        _ => None,
    };
    let icc = match &custom {
        Some(profile) => profile.serialize_rgb()?,
        _ => builtin_profile_bytes(kind)?,
    };
    Ok((kind, custom, icc))
}

/// Run the saved edit at full resolution and let the export pipe negotiate
/// finalscale's ROI before it converts to Lab for colorout.
#[cfg(test)]
pub fn render_export(
    engine: &Engine,
    id: ImageId,
    grade: lx_grade::GradeV1,
    settings: &Settings,
) -> Result<(ImageF32, Vec<u8>)> {
    let (kind, custom_profile, icc) = export_profile(settings)?;
    let upscale = !settings.dont_enlarge;
    let size = match settings.size {
        Size::Original => ExportSize::Original,
        Size::LongEdge(edge) => ExportSize::Fit(edge, edge),
        Size::Fit(w, h) => ExportSize::Fit(w, h),
        Size::Percent(percent) => ExportSize::Scale(percent / 100.0),
        Size::ShortEdge(_) | Size::Megapixels(_) => {
            let full = engine.render_export(id, ExportSize::Original, false)?;
            let (w, h) = (f64::from(full.w), f64::from(full.h));
            let scale = match settings.size {
                Size::ShortEdge(edge) => f64::from(edge) / w.min(h),
                Size::Megapixels(mp) => (mp * 1_000_000.0 / (w * h)).sqrt(),
                _ => unreachable!(),
            };
            ExportSize::Scale(scale)
        }
    };
    let sharpen = output_sharpen(settings);
    if kind == ProfileType::LinRec2020 && grade.is_identity() && sharpen.is_none() {
        return Ok((engine.render_export(id, size, upscale)?, icc));
    }
    let piece = commit_colorout(kind, custom_profile.as_ref(), settings.intent)?;
    let saw_output = Arc::new(AtomicBool::new(false));
    let wrote = saw_output.clone();
    engine.swap_process(
        "colorout",
        Box::new(move |args| {
            if args.channels != 4 || args.roi_in != args.roi_out || args.input.is_empty() {
                return ProcessOutcome::FallBackToStock;
            }
            if process_export_colorout(
                &piece,
                &grade,
                sharpen.as_ref(),
                args.input,
                args.roi_in.width as usize,
                args.roi_in.height as usize,
                args.output,
            )
            .is_err()
            {
                return ProcessOutcome::FallBackToStock;
            }
            wrote.store(true, Ordering::Relaxed);
            ProcessOutcome::Done
        }),
    )?;
    let result = engine.render_export(id, size, upscale);
    engine.unswap_process("colorout")?;
    let image = result?;
    if !saw_output.load(Ordering::Relaxed) {
        return Err("Export colorout did not process the frame".into());
    }
    Ok((image, icc))
}

fn commit_colorout(
    kind: ProfileType,
    custom: Option<&Profile>,
    intent: Intent,
) -> Result<lx_op_colorout::Piece> {
    let reference_intent = cms_intent(intent);
    let intent = match intent {
        Intent::Perceptual => lx_op_colorout::Intent::Perceptual,
        Intent::Relative => lx_op_colorout::Intent::RelativeColorimetric,
        Intent::Saturation => lx_op_colorout::Intent::Saturation,
        Intent::Absolute => lx_op_colorout::Intent::AbsoluteColorimetric,
    };
    if let Some(output) = custom {
        // Reject incompatible profiles before colorout's usual sRGB fallback.
        Transform::new(
            &Profile::lab(),
            Format::LabA,
            output,
            Format::Rgba,
            reference_intent,
            Flags::NONE,
        )?;
        Ok(lx_op_colorout::commit_icc(
            kind,
            output,
            intent,
            lx_op_colorout::ProfileMode::Normal,
            None,
        )?)
    } else {
        Ok(lx_op_colorout::commit(kind, intent)?)
    }
}

fn process_export_colorout(
    piece: &lx_op_colorout::Piece,
    grade: &lx_grade::GradeV1,
    sharpen: Option<&lx_op_sharpen::Data>,
    input: &[f32],
    width: usize,
    height: usize,
    output: &mut [f32],
) -> Result<()> {
    let mut graded;
    let input = if grade.is_identity() {
        input
    } else {
        graded = vec![0.0; input.len()];
        lx_grade::process_colorout_lab(input, &mut graded, grade);
        &graded
    };
    let mut sharpened;
    let input = if let Some(sharpen) = sharpen {
        sharpened = vec![0.0; input.len()];
        lx_op_sharpen::process(sharpen, input, width, height, 1.0, 1.0, &mut sharpened);
        &sharpened
    } else {
        input
    };
    lx_op_colorout::process(piece, input, output, 4, input.len() / 4)?;
    Ok(())
}

fn output_sharpen(settings: &Settings) -> Option<lx_op_sharpen::Data> {
    let (medium, strength) = settings.sharpening?;
    let (radius, threshold, surface_gain) = match medium {
        Medium::Screen => (0.65, 0.3, 1.0),
        Medium::Matte => (1.25, 0.25, 1.3),
        Medium::Glossy => (0.95, 0.3, 1.15),
    };
    let amount = surface_gain
        * match strength {
            Strength::Low => 0.25,
            Strength::Standard => 0.5,
            Strength::High => 0.8,
        };
    let radius = if medium == Medium::Screen {
        radius
    } else {
        radius * (settings.ppi as f32 / 300.0).clamp(0.5, 2.0)
    };
    Some(lx_op_sharpen::commit(&lx_op_sharpen::Params {
        radius,
        amount,
        threshold,
    }))
}

fn cms_intent(intent: Intent) -> lx_cms::Intent {
    match intent {
        Intent::Perceptual => lx_cms::Intent::Perceptual,
        Intent::Relative => lx_cms::Intent::RelativeColorimetric,
        Intent::Saturation => lx_cms::Intent::Saturation,
        Intent::Absolute => lx_cms::Intent::AbsoluteColorimetric,
    }
}

/// Finish a full-resolution, post-edit linear Rec.2020 frame. This route uses
/// the existing bridge render and does not reproduce the pipeline's Lab colorout input.
pub fn finish_linear_rec2020(
    source: ImageF32,
    settings: &Settings,
    gpu: Option<&mut GpuPipe>,
    cancelled: &AtomicBool,
) -> Result<(ImageF32, Vec<u8>)> {
    check_cancelled(cancelled)?;
    if source.channels != 4 || Some(source.data.len()) != rgba_len(source.w, source.h) {
        return Err("Invalid full-resolution RGBA frame".into());
    }
    let (w, h, scale) = settings
        .size
        .dimensions(source.w, source.h, settings.dont_enlarge)?;
    let image = if (w, h, scale) == (source.w, source.h, 1.0) {
        source
    } else {
        let input = Roi::new(
            0,
            0,
            i32::try_from(source.w)?,
            i32::try_from(source.h)?,
            1.0,
        );
        let output = Roi::new(0, 0, i32::try_from(w)?, i32::try_from(h)?, scale);
        let kernel = Interpolator::Lanczos3;
        let sampling = Sampling::Export;
        let len = rgba_len(w, h).ok_or("Export dimensions overflow")?;
        let gpu = gpu.filter(|gpu| gpu.finalscale_fits(input, output, 4));
        let data = match gpu {
            Some(gpu) => gpu.eval_finalscale(&source.data, input, output, kernel, sampling, 4)?,
            None => {
                let start = std::time::Instant::now();
                let mut data = Vec::new();
                data.try_reserve_exact(len)?;
                data.resize(len, 0.0);
                lx_op_finalscale::process(
                    kernel,
                    sampling,
                    &mut data,
                    &output,
                    &source.data,
                    &input,
                )
                .map_err(|error| format!("Finalscale: {error:?}"))?;
                if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                    eprintln!("lx-export finalscale=cpu {w}x{h} in {:?}", start.elapsed());
                }
                data
            }
        };
        ImageF32 {
            w,
            h,
            channels: 4,
            data,
        }
    };
    finish_resized_linear(image, settings, cancelled)
}

/// The rest of `finish_linear_rec2020`, for a frame already at its output size:
/// output sharpening and the output profile.
pub(crate) fn finish_resized_linear(
    mut image: ImageF32,
    settings: &Settings,
    cancelled: &AtomicBool,
) -> Result<(ImageF32, Vec<u8>)> {
    check_cancelled(cancelled)?;
    let output = profile(&settings.profile)?;
    let icc = if matches!(settings.profile, OutputProfile::Custom(_)) {
        output.serialize_rgb()?
    } else {
        builtin_profile_bytes(profile_type(&settings.profile))?
    };
    if settings.profile == OutputProfile::Rec2020 && settings.sharpening.is_none() {
        return Ok((image, icc));
    }
    let input = profile(&OutputProfile::Rec2020)?;
    let intent = cms_intent(settings.intent);
    if let Some(sharpen) = output_sharpen(settings) {
        let to_lab = Transform::new(
            &input,
            Format::Rgba,
            &Profile::lab(),
            Format::LabA,
            intent,
            Flags::NONE,
        )?;
        let mut lab = vec![0.0; image.data.len()];
        to_lab.apply(&image.data, &mut lab)?;
        check_cancelled(cancelled)?;
        lx_op_sharpen::process(
            &sharpen,
            &lab,
            image.w as usize,
            image.h as usize,
            1.0,
            1.0,
            &mut image.data,
        );
        check_cancelled(cancelled)?;
        let transform = Transform::new(
            &Profile::lab(),
            Format::LabA,
            &output,
            Format::Rgba,
            intent,
            Flags::NONE,
        )?;
        lx_par::par_bands_mut(&mut image.data, 4, 1024, |_, band| {
            transform.apply_in_place_serial(band).expect("whole RGBA pixels");
        });
    } else {
        let transform = Transform::new(
            &input,
            Format::Rgba,
            &output,
            Format::Rgba,
            intent,
            Flags::NONE,
        )?;
        lx_par::par_bands_mut(&mut image.data, 4, 1024, |_, band| {
            transform.apply_in_place_serial(band).expect("whole RGBA pixels");
        });
    }
    check_cancelled(cancelled)?;
    Ok((image, icc))
}

/// The output profile step of `finish_resized_linear` followed by the encoder's
/// 8-bit rounding, for a few rows at a time.
pub(crate) struct Rgb8Rows(Option<Transform>);

impl Rgb8Rows {
    /// `None` if the export needs more than the profile: another size, output
    /// sharpening, or a format that is not written from 8-bit rows.
    pub fn new(settings: &Settings) -> Result<Option<(Self, Vec<u8>)>> {
        if !matches!(settings.format, super::Format::Jpeg { .. }) || settings.size != Size::Original
            || settings.sharpening.is_some()
        {
            return Ok(None);
        }
        let (_, custom, icc) = export_profile(settings)?;
        let transform = if settings.profile == OutputProfile::Rec2020 {
            None
        } else {
            let output = match custom {
                Some(profile) => profile,
                None => profile(&settings.profile)?,
            };
            Some(Transform::new(&profile(&OutputProfile::Rec2020)?, Format::Rgba, &output, Format::Rgba,
                cms_intent(settings.intent), Flags::NONE)?)
        };
        Ok(Some((Self(transform), icc)))
    }

    /// Linear Rec.2020 RGBA to packed output RGB. Each pixel stands alone.
    pub fn convert(&self, pixels: &[f32], out: &mut [u8], grain: Option<lx_semantic::effects::grain::Plan>, width: usize) {
        assert_eq!(pixels.len() / 4, out.len() / 3);
        const BLOCK: usize = 1024;
        lx_par::par_bands_mut(out, 3, BLOCK, |start, band| {
            let mut block = [0.0; 4 * BLOCK];
            let mut offset = start;
            for (rgb, src) in band.chunks_mut(3 * BLOCK).zip(pixels[start * 4..].chunks(4 * BLOCK)) {
                let block = &mut block[..rgb.len() / 3 * 4];
                block.copy_from_slice(&src[..block.len()]);
                if let Some(transform) = &self.0 {
                    transform.apply_in_place_serial(block).expect("whole RGBA pixels");
                }
                if let Some(plan) = grain {
                    for px in block.chunks_exact_mut(4) {
                        let noise = plan.noise(offset % width, offset / width);
                        let out = lx_semantic::effects::grain::Grain::apply(noise, [px[0],px[1],px[2]]);
                        px[..3].copy_from_slice(&out);
                        offset += 1;
                    }
                }
                super::encode::pack_pixels(block, rgb, super::encode::u8_sample);
            }
        });
    }
}

fn rgba_len(width: u32, height: u32) -> Option<usize> {
    (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)
        .filter(|&n| n <= isize::MAX as usize / std::mem::size_of::<f32>())
}
