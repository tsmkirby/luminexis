use super::{Intent, Medium, OutputProfile, Result, Settings, Size, Strength, check_cancelled};
use lx_cms::{Flags, Format, Profile, RgbCurve, Transform};
use lx_core::ImageF32;
use lx_dtbridge::{Engine, ExportSize, ImageId, ProcessOutcome};
use lx_op_colorout::{CurveSpec, ProfileType, builtin_curve, builtin_spec};
use lx_op_finalscale::{Interpolator, Roi, Sampling};
use lx_pipe::gpu::GpuPipe;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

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

/// Run the saved edit at full resolution and let the export pipe negotiate
/// finalscale's ROI before it converts to Lab for colorout.
pub fn render_export(
    engine: &Engine,
    id: ImageId,
    grade: lx_grade::GradeV1,
    settings: &Settings,
) -> Result<(ImageF32, Vec<u8>)> {
    let kind = profile_type(&settings.profile);
    let custom_profile = match &settings.profile {
        OutputProfile::Custom(path) => Some(Profile::from_file(path)?),
        _ => None,
    };
    let icc = match &custom_profile {
        Some(profile) => profile.serialize_rgb()?,
        _ => builtin_profile_bytes(kind)?,
    };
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
    let intent = match settings.intent {
        Intent::Perceptual => lx_op_colorout::Intent::Perceptual,
        Intent::Relative => lx_op_colorout::Intent::RelativeColorimetric,
        Intent::Saturation => lx_op_colorout::Intent::Saturation,
        Intent::Absolute => lx_op_colorout::Intent::AbsoluteColorimetric,
    };
    let piece = if let Some(output) = &custom_profile {
        // Reject incompatible profiles before colorout's usual sRGB fallback.
        Transform::new(
            &Profile::lab(),
            Format::LabA,
            output,
            Format::Rgba,
            cms_intent(settings.intent),
            Flags::NONE,
        )?;
        lx_op_colorout::commit_icc(
            kind,
            output,
            intent,
            lx_op_colorout::ProfileMode::Normal,
            None,
        )?
    } else {
        lx_op_colorout::commit(kind, intent)?
    };
    let saw_output = Arc::new(AtomicBool::new(false));
    let wrote = saw_output.clone();
    engine.swap_process(
        "colorout",
        Box::new(move |args| {
            if args.channels != 4 || args.roi_in != args.roi_out || args.input.is_empty() {
                return ProcessOutcome::FallBackToStock;
            }
            let mut lab = Vec::new();
            let mut input = if grade.is_identity() {
                args.input
            } else {
                lab.resize(args.input.len(), 0.0);
                lx_grade::process_colorout_lab(args.input, &mut lab, &grade);
                &lab
            };
            let mut sharpened = Vec::new();
            if let Some(sharpen) = &sharpen {
                sharpened.resize(input.len(), 0.0);
                lx_op_sharpen::process(
                    sharpen,
                    input,
                    args.roi_in.width as usize,
                    args.roi_in.height as usize,
                    1.0,
                    1.0,
                    &mut sharpened,
                );
                input = &sharpened;
            }
            if lx_op_colorout::process(&piece, input, args.output, 4, input.len() / 4).is_err() {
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
    let mut image = if (w, h, scale) == (source.w, source.h, 1.0) {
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
            w as usize,
            h as usize,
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
        transform.apply_in_place_serial(&mut image.data)?;
    } else {
        let transform = Transform::new(
            &input,
            Format::Rgba,
            &output,
            Format::Rgba,
            intent,
            Flags::NONE,
        )?;
        transform.apply_in_place_serial(&mut image.data)?;
    }
    check_cancelled(cancelled)?;
    Ok((image, icc))
}

fn rgba_len(width: u32, height: u32) -> Option<usize> {
    (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)
        .filter(|&n| n <= isize::MAX as usize / std::mem::size_of::<f32>())
}
