//! CPU source stages for the native pixelpipe, through the camera RGB boundary.
mod bayer;
mod cacorrect;
pub fn supports_bayer_ca(source: &RawSource) -> bool {
    cacorrect::phase(source, source.input.filters).is_some()
}

/// The AI network and its unfiltered comparison must start from the very
/// same full-resolution, highlight-recovered and corrected Bayer samples.
pub fn corrected_ai_mosaic(source: &RawSource, history: &History, mut raw: RawPrefix)
    -> Result<Arc<Vec<f32>>, String>
{
    let phase = cacorrect::phase(source, raw.filters).ok_or("AI correction needs RGB Bayer")?;
    let full = lx_op_demosaic_rcd::Roi::new(0, 0, raw.width.into(), raw.height.into());
    cacorrect::apply(source, history, &mut raw, phase, &full, 1,
        &mut lx_op_highlights::opposed::OpposedCache::cold(), |_| {})?;
    Ok(raw.pixels)
}
pub(crate) use bayer::fit_sensor_roi;

/// Complete 112-pixel RCD tiles on their 92-pixel lattice, including the border.
pub(crate) fn rcd_cover(start: i64, len: i64, bound: u32) -> (i64, i64) {
    let first = (start - 10).max(0) / 92 * 92;
    let end = ((start + len + 91) / 92 * 92 + 20).min(i64::from(bound));
    (first, end - first)
}
pub(crate) use bayer::{ai_camera, ai_planes};
mod cache;
mod hash;
pub(crate) mod camera_look;
mod color;
mod edit_params;
mod geometry;
pub use geometry::{compose_orientation, committed_warp, warp_extent, MaskWarp, Warp};
mod gpu;
mod lens;
pub use lens::LensGeometry;
mod stock;
pub(crate) mod retouch;
pub use retouch::{repair_input, repair_region, choose_repair_source, next_repair_source};
pub use bayer::{CameraRgb, camera_rgb, camera_rgb_stages};
pub use cache::StockCache;
pub use hash::{cache_hash, through_camera, through_crop};
pub use color::{camera_adaptation, colorin_lab};
pub use gpu::{
    GpuHistoryEligibility, NativeGpuDisplay, NativeGpuSession, NativeGpuSourceCache,
    gpu_history_eligibility, mixer_analysis_settings, prepare_gpu, render_gpu, render_gpu_display,
    render_gpu_lab, render_gpu_lab_with_mosaic, resize_export_lab,
};
pub use stock::{
    PresencePreview, render_export_lab, render_export_lab_with_resize_policy, render_export_lab_stages, render_export_lab_stages_with_resize_policy,
    render_fringe_strips, render_develop, render_stages, render_stock, render_stock_cached, render_stock_cached_shared,
    render_with_colorout_input, render_window_adjusted,
    stock_output,
};

use crate::masks::history::{BlendStage, HistoryMasks};
use lx_blend::rgb_mask::RgbMaskSpace;
use lx_history::{History, Instance, ModuleDefaults};
use lx_op_exposure as exposure;
use lx_op_highlights as highlights;
use lx_op_rawprepare as rawprepare;
use lx_op_temperature as temperature;

use crate::raw_input::{RawPixels, RawSource};
use std::sync::Arc;

#[cfg(windows)]
#[link(name = "ucrt")]
unsafe extern "C" {
    #[link_name = "cbrtf"]
    fn ucrt_cbrtf(x: f32) -> f32;
}

fn highlight_cube_root(x: f32) -> f32 {
    // The shipped Windows libhighlights imports cbrtf from the UCRT.
    #[cfg(windows)]
    unsafe {
        ucrt_cbrtf(x)
    }
    #[cfg(not(windows))]
    highlights::cbrtf(x)
}

#[derive(Clone)]
pub struct RawPrefix {
    pub width: u32,
    pub height: u32,
    pub channels: usize,
    pub filters: u32,
    pub xtrans: Option<[[u8; 6]; 6]>,
    pub temperature: Option<temperature::Data>,
    pub processed_maximum: [f32; 4],
    /// Shared so a RAW-prefix cache hit does not copy the mosaic.
    pub pixels: Arc<Vec<f32>>,
}

impl RawPrefix {
    /// Run the base Highlights instance at the mosaic boundary. The
    /// caller supplies the size requested by demosaic in sensor coordinates.
    fn recover_mosaic_highlights(
        &mut self,
        source: &RawSource,
        history: &History,
        roi: &lx_op_demosaic_rcd::Roi,
        reference_workers: usize,
        opposed: &mut highlights::opposed::OpposedCache,
    ) -> Result<bool, String> {
        let state = history
            .effective(&Instance::base("highlights"))
            .map_err(|error| error.to_string())?;
        if !state.enabled {
            return Ok(false);
        }
        let params = highlights::Params::from_bytes(&state.params)
            .ok_or("invalid highlights v4 parameter size")?;
        let [width, height] = [roi.width as u32, roi.height as u32];
        if width == 0 || height == 0 || roi.x < 0 || roi.y < 0
            || roi.x + roi.width > i64::from(self.width)
            || roi.y + roi.height > i64::from(self.height)
        {
            return Err("invalid inpaint-opposed output size".into());
        }
        let mut context = highlights::Ctx::mosaic(self.filters);
        context.full_pipe = false; // Fit and full-resolution diagnostics use export-type pipes.
        context.processed_maximum = self.processed_maximum;
        if self.filters == 9 {
            context.xtrans = self.xtrans.ok_or("missing X-Trans CFA for highlights")?;
        }
        context.temperature_enabled = self.temperature.is_some();
        if let Some(temperature) = self.temperature {
            context.temperature_coeffs = temperature.coeffs;
            context.late_correction = temperature.preset == lx_op_temperature::TEMP_PRESET_D65_LATE;
        }
        if context.late_correction {
            (context.d65, context.as_shot) = late_white_balance(source)?;
        }
        let input_roi = highlights::Roi::new(0, 0, self.width.into(), self.height.into());
        let output_roi = highlights::Roi::new(roi.x, roi.y, width.into(), height.into());
        let mut output = vec![0.0; output_roi.samples()];
        if source.metadata.four_bayer {
            let (data, _) = highlights::commit_params(&params, &highlights::CommitCtx {
                rawprepare_supported: source.metadata.raw_prepare,
                is_4bayer: true,
                linear: false,
                full_pipe: false,
                clipped_mask_display: false,
            });
            let outcome = highlights::process(
                &data, &context, &mut highlights::opposed::OpposedCache::cold(),
                &input_roi, &self.pixels, &output_roi, &mut output,
            ).map_err(|error| error.to_string())?;
            if let highlights::ProcessedMaximum::BroadcastMaximum(maximum) = outcome.processed_maximum {
                self.processed_maximum[..3].fill(maximum);
            }
        } else {
            if params.mode != highlights::mode::OPPOSED
                || self.filters == 0 || !source.metadata.raw_prepare
            {
                return Err("reference recovery requires mosaic inpaint opposed".into());
            }
            highlights::opposed::process_opposed_reference_cached(
                &context, opposed, &input_roi, &self.pixels, &output_roi, &mut output,
                params.clip * highlights::CLIP_MAGICS[highlights::mode::OPPOSED as usize],
                reference_workers, highlight_cube_root,
            ).map_err(|error| error.to_string())?;
        }
        self.width = width;
        self.height = height;
        self.pixels = Arc::new(output);
        Ok(true)
    }
}

/// Run the enabled source stages in history order. The observer sees packed
/// outputs with origin (0, 0), before any downstream ROI reduction.
pub fn process(
    source: &RawSource,
    history: &History,
    mut observe: impl FnMut(&str, &RawPrefix),
) -> Result<RawPrefix, String> {
    let input = &source.input;
    let channels = if matches!(input.pixels, RawPixels::LinearRgba(_)) {
        4
    } else {
        1
    };
    let mut frame = RawPrefix {
        width: input.width,
        height: input.height,
        channels,
        filters: input.filters,
        xtrans: input.xtrans,
        temperature: None,
        processed_maximum: [1.0; 4],
        pixels: Arc::new(Vec::new()),
    };
    // Stop before highlights. Any other enabled operation in this prefix must
    // be handled explicitly to preserve the input to the temperature stage.
    for instance in history.order().entries() {
        if instance.operation == "highlights" {
            break;
        }
        let state = history
            .effective(instance)
            .map_err(|error| error.to_string())?;
        if !state.enabled {
            continue;
        }
        match (instance.operation.as_str(), instance.priority) {
            ("rawprepare", 0) => prepare(source, &state, &mut frame)?,
            ("temperature", 0) => {
                materialize(source, &mut frame)?;
                white_balance(&state, &mut frame)?;
            }
            (operation, priority) => {
                return Err(format!(
                    "unsupported RAW prefix stage {operation}[{priority}]"
                ));
            }
        }
        observe(&instance.operation, &frame);
    }
    materialize(source, &mut frame)?;
    Ok(frame)
}

fn materialize(source: &RawSource, frame: &mut RawPrefix) -> Result<(), String> {
    if frame.pixels.is_empty() {
        frame.pixels = Arc::new(match &source.input.pixels {
            RawPixels::MosaicF32(samples) | RawPixels::LinearRgba(samples) => samples.clone(),
            RawPixels::MosaicU16(_) => return Err("uint16 input requires rawprepare".into()),
            RawPixels::FoveonRgbU16(_) => return Err("Sigma X3F: stock RAW buffer unavailable".into()),
            RawPixels::Unavailable(error) => return Err(error.to_string()),
        });
        if frame.pixels.len() != frame.width as usize * frame.height as usize * frame.channels {
            return Err("incomplete packed RAW input".into());
        }
    }
    Ok(())
}

fn prepare(
    source: &RawSource,
    state: &ModuleDefaults,
    frame: &mut RawPrefix,
) -> Result<(), String> {
    let pixels = match &source.input.pixels {
        RawPixels::MosaicU16(samples) => rawprepare::Src::U16(samples),
        RawPixels::MosaicF32(samples) | RawPixels::LinearRgba(samples) => {
            rawprepare::Src::F32(samples)
        }
        RawPixels::FoveonRgbU16(_) => return Err("Sigma X3F: stock RAW buffer unavailable".into()),
        RawPixels::Unavailable(error) => return Err(error.to_string()),
    };
    let (data, call) = commit_rawprepare(source, state)?;
    let width = call.width as u32;
    let height = call.height as u32;
    let origin = call.crop_origin;
    let mut output = vec![0.0; width as usize * height as usize * frame.channels];
    let rows = rawprepare::process(
        &data,
        frame.filters,
        frame.channels,
        pixels,
        &call,
        &rawprepare::Ctx::plain(),
        &mut output,
    );
    if rows != height as usize {
        return Err("rawprepare received an incomplete RAW buffer".into());
    }
    frame.width = width;
    frame.height = height;
    frame.filters = rawprepare::shifted_filters(frame.filters, origin[0], origin[1]);
    if let Some(cfa) = &mut frame.xtrans {
        let shifted = rawprepare::shifted_xtrans(
            cfa.as_flattened().try_into().unwrap(),
            origin[0],
            origin[1],
        );
        cfa.as_flattened_mut().copy_from_slice(&shifted);
    }
    frame.pixels = Arc::new(output);
    Ok(())
}

fn commit_rawprepare(
    source: &RawSource,
    state: &ModuleDefaults,
) -> Result<(rawprepare::Data, rawprepare::Call), String> {
    let input = &source.input;
    let params = rawprepare_params(state)?;
    if params.flat_field == rawprepare::FLAT_FIELD_EMBEDDED {
        return Err("rawprepare needs embedded GainMap samples".into());
    }
    let [left, top, right, bottom] = params.crop;
    let extent = |size: u32, first, last| {
        size.checked_sub(first)
            .and_then(|n| n.checked_sub(last))
            .filter(|&n| n != 0)
            .ok_or("rawprepare crop leaves no pixels")
    };
    let width = extent(input.width, left, right)?;
    let height = extent(input.height, top, bottom)?;
    let data = rawprepare::commit_params(
        &params,
        input.filters,
        source.metadata.hdr,
        [input.width, input.height],
        &[],
    );
    let origin = [left as usize, top as usize];
    let call = rawprepare::Call::new(
        width as usize,
        height as usize,
        input.width as usize,
        origin,
    );
    Ok((data, call))
}

fn rawprepare_params(state: &ModuleDefaults) -> Result<rawprepare::Params, String> {
    let bytes: &[u8; 32] = state
        .params
        .as_slice()
        .try_into()
        .map_err(|_| "invalid rawprepare v2 parameter size")?;
    Ok(rawprepare::Params {
        crop: std::array::from_fn(|i| word(bytes, i * 4)),
        black: std::array::from_fn(|i| {
            let offset = 16 + 2 * i;
            u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
        }),
        white: u16::from_le_bytes(bytes[24..26].try_into().unwrap()),
        flat_field: word(bytes, 28) as i32,
    })
}

fn white_balance(state: &ModuleDefaults, frame: &mut RawPrefix) -> Result<(), String> {
    let data = commit_temperature(state)?;
    let cfa = frame
        .xtrans
        .as_ref()
        .map(|pattern| pattern.as_flattened().try_into().unwrap());
    if frame.filters == 9 && cfa.is_none() {
        return Err("missing X-Trans CFA for temperature".into());
    }
    if frame.filters != 0 && frame.filters != 9 {
        temperature::process_bayer_in_place(
            &data, frame.filters, frame.width as usize, Arc::make_mut(&mut frame.pixels).as_mut_slice(),
        );
    } else {
        let mut output = vec![0.0; frame.pixels.len()];
        temperature::process(
            &data, frame.filters, cfa.unwrap_or(&[0; 36]), frame.width as usize,
            &frame.pixels, &mut output,
        );
        frame.pixels = Arc::new(output);
    }
    for (maximum, coefficient) in frame.processed_maximum.iter_mut().zip(data.coeffs) {
        *maximum *= coefficient;
    }
    frame.temperature = Some(data);
    Ok(())
}

fn commit_temperature(state: &ModuleDefaults) -> Result<temperature::Data, String> {
    let bytes: &[u8; 20] = state
        .params
        .as_slice()
        .try_into()
        .map_err(|_| "invalid temperature v4 parameter size")?;
    let params = temperature::Params {
        red: f32::from_bits(word(bytes, 0)),
        green: f32::from_bits(word(bytes, 4)),
        blue: f32::from_bits(word(bytes, 8)),
        various: f32::from_bits(word(bytes, 12)),
        preset: word(bytes, 16) as i32,
    };
    Ok(temperature::commit_params(
        &params,
        state.enabled,
        state.hide_enable_button,
    ))
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn late_white_balance(source: &RawSource) -> Result<([f64; 4], [f64; 4]), String> {
    let image = &source.metadata;
    let d65 = image
        .daylight_multipliers
        .or_else(|| {
            lx_camdata::daylight_multipliers(
                image.standard_camera_matrix,
                image.embedded_camera_matrix,
            )
        })
        .ok_or("missing camera daylight multipliers")?;
    // temperature.c:_find_coeffs uses the same matrix-derived daylight
    // coefficients for the as-shot fallback when the loader's WB is absent.
    let count = if image.four_bayer { 4 } else { 3 };
    let as_shot = image
        .camera_white_balance
        .filter(|wb| wb[..count].iter().all(|value| value.is_normal()))
        .map(|wb| wb.map(f64::from))
        .unwrap_or(d65);
    let normalize = |[r, g, b, fourth]: [f64; 4]| [r / g, 1.0, b / g, fourth / g];
    Ok((normalize(d65), normalize(as_shot)))
}

/// Run enabled exposure instances between the Bayer checkpoint and colorin.
/// The offscreen Develop route uses the source's import bias.
pub fn expose(
    source: &RawSource,
    history: &History,
    frame: &mut CameraRgb,
    observe: impl FnMut(&Instance, &exposure::Data, &CameraRgb),
) -> Result<(), String> {
    for instance in history.order().entries().iter().filter(|id| id.operation == "exposure") {
        let state = history.effective(instance).map_err(|error| error.to_string())?;
        if state.enabled {
            require_unblended(&state, instance)?;
        }
    }
    pre_color_suffix(source, history, frame, ("demosaic", "colorin"), None, None, None, false, None, None, None, None, stock::HazeLight::Shipped, &mut Vec::new(), observe, |_, _| {})
}

#[derive(Clone, Copy)]
pub(super) struct FrameDimensions {
    sensor: (i64, i64),
    prepared: [u32; 2],
    temperature: [f32; 4],
    processed_maximum: [f32; 4],
}

// Only for kernels that replace every lane, including alpha.
fn overwrite_buffer(spare: &mut Vec<Vec<f32>>, len: usize) -> Vec<f32> {
    match spare.iter().position(|buf| buf.len() == len) {
        Some(i) => spare.swap_remove(i),
        None => vec![0.0; len],
    }
}

fn pre_color_suffix(
    source: &RawSource,
    history: &History,
    frame: &mut CameraRgb,
    (start, end): (&str, &str),
    dimensions: Option<FrameDimensions>,
    mut lens: Option<&mut lens::LensStage>,
    geometry: Option<&geometry::Geometry>,
    export: bool,
    mut masks: Option<&mut HistoryMasks>,
    camera_profile: Option<&lx_blend::mask_profile::MaskProfile>,
    mut presence: Option<&mut stock::PresenceReplay<'_>>,
    mut fringes: Option<&mut cacorrect::Fringes>,
    light: stock::HazeLight,
    spare: &mut Vec<Vec<f32>>,
    mut observe_exposure: impl FnMut(&Instance, &exposure::Data, &CameraRgb),
    mut observe: impl FnMut(&str, &CameraRgb),
) -> Result<(), String> {
    let mut output = Vec::new();
    let instances = history
        .order()
        .entries()
        .iter()
        .skip_while(|instance| instance.operation != start)
        .skip(1)
        .take_while(|instance| instance.operation != end);
    for instance in instances {
        let state = history
            .effective(instance)
            .map_err(|error| error.to_string())?;
        if !state.enabled {
            continue;
        }
        if instance.operation == "lens" && instance.priority == 0
            && let Some(lens) = lens.as_deref_mut()
        {
            lens.process(frame)?;
            observe("lens", frame);
            continue;
        }
        if let Some(geometry) = geometry
            && geometry.process(instance, frame)?
        {
            observe(&instance.operation, frame);
            continue;
        }
        if instance.operation == "flip" && geometry::flip_orientation(source, &state)?.is_none() {
            continue;
        }
        if instance.operation == "cacorrectrgb" {
            require_unblended(&state, instance)?;
            let mut local = cacorrect::Fringes::default();
            let work = fringes.as_deref_mut().unwrap_or(&mut local);
            let mut out = overwrite_buffer(spare, frame.pixels.len());
            work.process(frame, &state.params, dimensions.map(|d| d.prepared), None, &mut out, export)?;
            frame.replace_pixels(out);
            observe("cacorrectrgb", frame);
            continue;
        }
        if instance.operation == "toneequal" {
            let dimensions = dimensions.ok_or("toneequal requires unscaled dimensions")?;
            let params = lx_op_toneequal::Params::from_bytes(&state.params)
                .ok_or("invalid toneequal v2 parameter size")?;
            let mut data = lx_op_toneequal::commit_params(&params);
            let r = frame.roi;
            let roi = lx_op_toneequal::Roi::new(r.x, r.y, r.width, r.height, r.scale);
            lx_op_toneequal::modify_roi_in(&mut data, dimensions.sensor, &roi);
            output.resize(frame.pixels.len(), 0.0);
            lx_op_toneequal::process_single_thread_reference(
                &data,
                &frame.pixels,
                &mut output,
                &roi,
            )
            .map_err(|error| error.to_string())?;
            blend_camera_stage(&mut masks, instance, &frame.pixels, &mut output, camera_profile)?;
            frame.replace_pixels(std::mem::take(&mut output));
            observe("toneequal", frame);
            continue;
        }
        if instance.operation == "hazeremoval" {
            let params = lx_op_hazeremoval::Params::from_history(3, &state.params)
                .ok_or("invalid hazeremoval parameters")?;
            if let Some(gpu) = stock::presence_haze(
                presence.as_deref_mut(), instance,
                &frame.pixels, [frame.roi.width as u32, frame.roi.height as u32], params, frame.roi.scale,
            ) {
                output = gpu;
            } else {
                output.resize(frame.pixels.len(), 0.0);
                let process = match light {
                    stock::HazeLight::Shipped => lx_op_hazeremoval::process,
                    stock::HazeLight::Exact => lx_op_hazeremoval::process_exact,
                };
                process(
                    &frame.pixels, &mut output, frame.roi.width as usize, frame.roi.height as usize,
                    params, frame.roi.scale, 1.0,
                );
            }
            blend_camera_stage(&mut masks, instance, &frame.pixels, &mut output, camera_profile)?;
            frame.replace_pixels(std::mem::take(&mut output));
            observe("hazeremoval", frame);
            continue;
        }
        if instance.operation == "denoiseprofile" {
            let dimensions = dimensions.ok_or("profiled denoise requires unscaled dimensions")?;
            output.resize(frame.pixels.len(), 0.0);
            let (d, g) = denoise_setup(source, &state, dimensions, frame)?;
            let pixels = frame.pixels.as_chunks::<4>().0;
            let out = output.as_chunks_mut::<4>().0;
            if (export || presence.is_some()) && instance.priority == 0 && history.profiled_noise.is_some() {
                let whole = frame.roi.scale == 1.
                    && frame.roi.x == 0
                    && frame.roi.y == 0
                    && [g.width as u32, g.height as u32] == dimensions.prepared;
                let key = noise_key(source, history)?;
                let known = if whole {
                    source
                        .noise_stats
                        .lock()
                        .ok()
                        .and_then(|s| *s)
                        .filter(|(k, _)| *k == key)
                        .map(|(_, s)| s)
                } else {
                    None
                };
                let stats =
                    lx_op_denoiseprofile::WaveletWork::default().run(&d, g, pixels, Some(out), known, false);
                if whole && known.is_none() {
                    *source
                        .noise_stats
                        .lock()
                        .map_err(|_| "noise statistics unavailable")? = Some((key, stats));
                }
            } else {
                lx_op_denoiseprofile::process(&d, g, pixels, out);
            }
            let original = std::sync::Arc::clone(&frame.pixels);
            frame.replace_pixels(std::mem::take(&mut output));
            observe("denoiseprofile-unblended", frame);
            output = frame.pixels.as_ref().clone();
            frame.pixels = original;
            blend_camera_stage(&mut masks, instance, &frame.pixels, &mut output, camera_profile)?;
            frame.replace_pixels(std::mem::take(&mut output));
            observe("denoiseprofile", frame);
            continue;
        }
        if instance.operation != "exposure" {
            return Err(format!(
                "unsupported pre-colorin stage {}",
                instance.operation
            ));
        }
        let data = commit_pipe_exposure(source, &state, export)?;
        let exposure_started = std::time::Instant::now();
        output = overwrite_buffer(spare, frame.pixels.len());
        if let Some(gpu) = stock::presence_exposure(
            presence.as_deref_mut(),
            instance,
            &frame.pixels,
            [frame.roi.width as u32, frame.roi.height as u32],
            &data,
        ) {
            output = gpu;
        } else {
            exposure::process(&data, &frame.pixels, frame.roi.samples(), 4, &mut output);
        }
        blend_camera_stage(&mut masks, instance, &frame.pixels, &mut output, camera_profile)?;
        frame.replace_pixels(std::mem::take(&mut output));
        if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
            eprintln!(
                "lx-pipe stage exposure {}x{} {:.2} ms",
                frame.roi.width,
                frame.roi.height,
                exposure_started.elapsed().as_secs_f64() * 1e3
            );
        }
        observe_exposure(instance, &data, frame);
        observe("exposure", frame);
    }
    Ok(())
}

fn denoise_setup(
    source: &RawSource,
    state: &ModuleDefaults,
    dimensions: FrameDimensions,
    frame: &CameraRgb,
) -> Result<(lx_op_denoiseprofile::Committed, lx_op_denoiseprofile::Geometry), String> {
    use lx_op_denoiseprofile as denoise;
    static PROFILES: std::sync::LazyLock<denoise::ProfileDatabase> =
        std::sync::LazyLock::new(denoise::ProfileDatabase::shipped);
    let params = denoise::Params::from_history(denoise::HISTORY_VERSION, &state.params, None)
        .map_err(|error| format!("invalid profiled denoise parameters: {error:?}"))?;
    let image = &source.metadata;
    let camera = denoise::Camera {
        maker: &image.camera_make,
        model: &image.camera_model,
        iso: image.iso,
        highlight_preservation_ev: image.highlight_preservation_ev,
    };
    let geometry = denoise::Geometry {
        width: frame.roi.width as usize,
        height: frame.roi.height as usize,
        full_width: dimensions.sensor.0 as usize,
        full_height: dimensions.sensor.1 as usize,
        roi_scale: frame.roi.scale,
        input_scale: 1.0,
        pipe: denoise::PipeKind::Export,
        temperature: dimensions.temperature[..3].try_into().unwrap(),
        processed_maximum: dimensions.processed_maximum,
    };
    Ok((denoise::commit(&params, Some(&PROFILES), camera), geometry))
}

// Only the stages producing camera RGB and the selected noise profile
// affect this statistic. Presence can add downstream instances to the
// module order and masks without changing any of these inputs.
fn noise_key(source: &RawSource, history: &History) -> Result<u64, String> {
    let mut key = hash::mix_u64(hash::start_hash(), source.cache_id);
    for id in history.order().entries().iter().filter(|id| {
        matches!(
            id.operation.as_str(),
            "rawprepare" | "temperature" | "highlights" | "cacorrect" | "hotpixels" | "demosaic"
        )
    }) {
        let state = history.render_effective(id).map_err(|e| e.to_string())?;
        key = hash::mix_u64(key, hash::piece_hash(history, id, &state));
    }
    let id = Instance::base("denoiseprofile");
    let mut profile = history.effective(&id).map_err(|e| e.to_string())?;
    let mut params = lx_op_denoiseprofile::Params::from_history(
        lx_op_denoiseprofile::HISTORY_VERSION,
        &profile.params,
        None,
    )
    .map_err(|e| format!("{e:?}"))?;
    params.y[4..].fill([0.; lx_op_denoiseprofile::BANDS]);
    profile.params = params.to_history().to_vec();
    Ok(hash::mix_u64(key, hash::piece_hash(history, &id, &profile)))
}

// One unity-scale entry per decoded source. The two curve amounts enter
// only after this reduction. Camera coefficients and ISO belong to source.
fn noise_statistics(
    source: &RawSource,
    history: &History,
) -> Result<lx_op_denoiseprofile::Statistics, String> {
    // The whole Develop render may start on a crop-specific demosaic
    // grid. Key the wavelet reduction on that actual input, independently
    // of how the output is turned or which part the user is viewing.
    let [l, t, r, b] = source.input.crop;
    let prepared = [source.input.width - l - r, source.input.height - t - b];
    let crop = lens::cropped_mosaic(source, history, prepared)?;
    let mut key = noise_key(source, history)?;
    if let Some(rect) = crop {
        for n in [rect.x, rect.y, rect.width, rect.height] {
            key = hash::mix_u64(key, n as u64);
        }
    }
    let mut slot = source
        .noise_stats
        .lock()
        .map_err(|_| "noise statistics unavailable")?;
    if let Some((k, s)) = *slot
        && k == key
    {
        return Ok(s);
    }
    let start = std::time::Instant::now();
    let raw = process(source, history, |_, _| {})?;
    let mut dims = FrameDimensions {
        sensor: (source.input.width.into(), source.input.height.into()),
        prepared: [raw.width, raw.height],
        temperature: raw.temperature.map_or([0.; 4], |t| t.coeffs),
        processed_maximum: raw.processed_maximum,
    };
    let roi = crop.map_or_else(
        || lx_op_demosaic_rcd::Roi::new(0, 0, raw.width.into(), raw.height.into()),
        |r| lx_op_demosaic_rcd::Roi::new(r.x.into(), r.y.into(), r.width.into(), r.height.into()),
    );
    let full = bayer::camera_rgb_roi(
        source,
        history,
        raw,
        roi,
        false,
        1,
        &mut lx_op_highlights::opposed::OpposedCache::cold(),
        lx_op_finalscale::Interpolator::FRESH_CONFIG,
        |_| {},
        |_, _| {},
    )?;
    dims.processed_maximum = full.processed_maximum;
    let state = history
        .effective(&Instance::base("denoiseprofile"))
        .map_err(|e| e.to_string())?;
    let (d, g) = denoise_setup(source, &state, dims, &full)?;
    let stats = lx_op_denoiseprofile::WaveletWork::default().run(
        &d,
        g,
        full.pixels.as_chunks::<4>().0,
        None,
        None,
        false,
    );
    *slot = Some((key, stats));
    if std::env::var_os("LX_NOISE_PROFILE").is_some() {
        eprintln!(
            "noise first whole-image pass {}x{} {:?}",
            g.width,
            g.height,
            start.elapsed()
        );
    }
    Ok(stats)
}

fn blend_camera_stage(
    masks: &mut Option<&mut HistoryMasks>,
    instance: &Instance,
    input: &[f32],
    output: &mut [f32],
    profile: Option<&lx_blend::mask_profile::MaskProfile>,
) -> Result<(), String> {
    if let Some(masks) = masks {
        match masks.blend_space(instance).map_err(|error| error.to_string())? {
            None => return Ok(()),
            Some(crate::masks::history::HistoryBlendSpace::Color(
                lx_blend::ColorSpace::SceneRgb | lx_blend::ColorSpace::DisplayRgb,
            )) => {}
            _ => return Err("camera RGB stage requires RGB blending".into()),
        }
        masks.apply(instance, BlendStage {
            input,
            output,
            input_scale: 1.0,
            scene: RgbMaskSpace::Scene(profile),
            display: RgbMaskSpace::Display(None),
            details: None,
        }).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn commit_exposure(source: &RawSource, state: &ModuleDefaults) -> Result<exposure::Data, String> {
    commit_pipe_exposure(source, state, false)
}

/// Export may carry its own highlight bias.
fn commit_pipe_exposure(source: &RawSource, state: &ModuleDefaults, export: bool) -> Result<exposure::Data, String> {
    let native = source.metadata.highlight_preservation_ev;
    let bias = if export { source.export_highlight_bias(native) } else { native };
    commit_exposure_with_highlight_bias(source, state, bias)
}

fn commit_exposure_with_highlight_bias(
    source: &RawSource,
    state: &ModuleDefaults,
    highlight_preservation: f32,
) -> Result<exposure::Data, String> {
    let bytes: &[u8; 28] = state
        .params
        .as_slice()
        .try_into()
        .map_err(|_| "invalid exposure v7 parameter size")?;
    let value = |offset| f32::from_bits(word(bytes, offset));
    let params = exposure::Params {
        mode: word(bytes, 0) as i32,
        black: value(4),
        exposure: value(8),
        deflicker_percentile: value(12),
        deflicker_target_level: value(16),
        compensate_exposure_bias: word(bytes, 20) != 0,
        compensate_hilite_pres: word(bytes, 24) != 0,
    };
    let metadata = &source.metadata;
    let bias = exposure::ImageBias {
        exposure_bias: Some(metadata.exposure_bias),
        highlight_preservation,
    };
    let u16_mosaic = matches!(source.input.pixels, RawPixels::MosaicU16(_));
    let channels = metadata
        .raw_buffer
        .as_ref()
        .map_or(0, |buffer| buffer.channels);
    let data = exposure::commit_params(&params, bias, metadata.raw, channels as u32, u16_mosaic);
    if data.deflicker {
        return Err("exposure deflicker requires the RAW histogram".into());
    }
    Ok(data)
}

fn require_unblended(state: &ModuleDefaults, instance: &Instance) -> Result<(), String> {
    if !state.blend.is_empty() && word(&state.blend, 0) != 0 {
        return Err(format!(
            "unsupported blend for {}[{}]",
            instance.operation, instance.priority
        ));
    }
    Ok(())
}

/// Full processed extent for a display-sized preview, before Fit rounding.
pub fn detail_extent(source: &RawSource, history: &History, prepared: [u32; 2]) -> Result<[u32; 2], String> {
    let roi = geometry::Geometry::commit(source, history, prepared, false)?.after_crop;
    Ok([roi.width as u32, roi.height as u32])
}

/// Only point operations may follow a windowed RCD replay. The app supplies
/// the halo for its separate capture sharpener and aligns its block grid.
pub fn supports_detail_window(source: &RawSource, history: &History) -> bool {
    supports_window(source, history, false, false)
}

/// At unity the eight-level fusion pyramid has seven reductions and
/// expansions with five taps each, plus the initial Laplacian weight.
/// Keep its sampling phase in the caller. Export has a separate band plan.
pub fn detail_halo(source: &RawSource, history: &History) -> Option<(u32, bool)> {
    if global_warp_input(history) {
        let mut tail = history.clone();
        tail.profiled_noise = None;
        if tail.active_rows().iter().any(|row| row.enabled && row.instance.operation == "hazeremoval") {
            tail.set_enabled("hazeremoval", false).ok()?;
        }
        return window_halo(source, &tail, true).map(|halo| (halo, false));
    }
    let fusion = history.render_effective(&Instance::base("basecurve")).ok()
        .filter(|s| s.enabled).and_then(|s| edit_params::basecurve(&s.params).ok())
        .is_some_and(|p| p.exposure_fusion > 0);
    if fusion {
        let mut plain = history.clone();
        plain.set_enabled("basecurve", false).ok()?;
        return window_halo(source, &plain, true).map(|halo| (halo + 4 * 127 + 4, true));
    }
    window_halo(source, history, true).map(|halo| (halo, false))
}

fn global_warp_input(history: &History) -> bool {
    (history.profiled_noise.is_some()
        || history.active_rows().iter().any(|row| row.enabled && row.instance.operation == "hazeremoval"))
        && history.effective(&Instance::base("ashift")).is_ok_and(|s| s.enabled)
}

/// Interactive windows supply additional Mixer overlap. Export bands and
/// whole-photo rendering keep their original, point-only eligibility.
pub fn zoom_halo(source: &RawSource, history: &History) -> Option<u32> {
    window_halo(source, history, false)
}

fn window_halo(source: &RawSource, history: &History, interactive: bool) -> Option<u32> {
    if history.profiled_noise.is_some() && history.lens_profile.is_none() {
        let mut plain = history.clone();
        plain.profiled_noise = None;
        return window_halo(source, &plain, interactive).map(|n| n + 2 * ((1 << lx_op_denoiseprofile::BANDS) - 1));
    }
    if !supports_window(source, history, true, interactive) { return None; }
    let mut halo = if history.structure != 0. {
        2 * lx_gc_structure::radii(source.input.width as usize,source.input.height as usize).0 as u32
    } else { 0 };
    // Each of at most eight à trous levels reaches two samples at
    // spacing 2^i. Reconstruction is pointwise. The caller checks that
    // the shorter side can still fit all eight levels (at least 1024).
    for id in history.order().entries().iter().filter(|id| id.operation == "atrous") {
        if history.effective(id).ok()?.enabled { halo += 2 * ((1 << 8) - 1); }
    }
    Some(halo + mixer_halo(history)?)
}

fn mixer_halo(history: &History) -> Option<u32> {
    let mut halo = 0;
    for id in history.order().entries().iter().filter(|id| id.operation == "colorequal") {
        let state = history.effective(id).ok()?;
        if !state.enabled { continue; }
        let p = edit_params::color_equalizer(&state.params).ok()?;
        // At unity the two guided passes each blur twice, at sigma
        // 0.75 and 0.5. Saturation and Scharr use sigma 1. The recursive
        // Gaussian has infinite support. Allow 16 pixels per guided blur,
        // covering the parallel saturation and gradient branches too.
        // Larger settings can change the downsampling phase of a crop.
        if !(0.0..=1.5).contains(&p.chroma_size) || !(0.0..=1.0).contains(&p.param_size) {
            return None;
        }
        halo += 64;
    }
    Some(halo)
}

fn supports_window(source: &RawSource, history: &History, mixer: bool, interactive: bool) -> bool {
    use lx_op_demosaic_rcd as rcd;
    if history.structure != 0. && !interactive { return false; }
    if source.input.filters == 9 {
        // Only modes with matching CPU and GPU window implementations.
        return supports_xtrans_window(source, history, mixer, interactive)
            && history.effective(&Instance::base("demosaic")).ok()
                .filter(|state| state.enabled)
                .and_then(|state| rcd::Params::from_bytes(&state.params))
                .is_some_and(|d| matches!(d.demosaicing_method,
                    rcd::method::MARKESTEIJN | rcd::method::MARKESTEIJN_3 | rcd::method::VNG));
    }
    if source.input.filters == 0 || source.metadata.four_bayer { return false; }
    // Opposed reduces over the full sensor before packing the requested
    // rectangle. Other highlight modes do not all honour a nonzero origin.
    let Ok(hl) = history.effective(&Instance::base("highlights")) else { return false };
    if !hl.enabled || !highlights::Params::from_bytes(&hl.params)
        .is_some_and(|params| params.mode == highlights::mode::OPPOSED) { return false; }
    for id in history.order().entries() {
        let Ok(state) = history.render_effective(id) else { return false };
        if !state.enabled { continue; }
        match id.operation.as_str() {
            "colorout" => return true,
            "lens" if history.lens_profile.is_some() && id.priority == 0 => {}
            "colorequal" | "atrous" if mixer => {}
            "agx" | "flip" | "crop" if interactive && id.priority == 0 => {}
            "filmicrgb" if interactive && edit_params::filmic(&state.params)
                .is_ok_and(|p| p.enable_highlight_reconstruction == 0) => {}
            "basecurve" if interactive && edit_params::basecurve(&state.params)
                .is_ok_and(|p| p.exposure_fusion == 0) => {}
            "cacorrect" | "hotpixels" if id.priority == 0 => {}
            // The camera request brings its own support.
            "cacorrectrgb" if id.priority == 0 && state.params.len() == 20
                && cacorrect::halo(f32::from_bits(word(&state.params, 4)), word(&state.params, 16) != 0).is_some() => {}
            "rawprepare" | "temperature" | "highlights" | "exposure" | "colorin"
            | "channelmixerrgb" | "colorbalancergb" | "sigmoid" | "rgbcurve"
            | "finalscale" => {}
            "ashift" | "crop" | "flip" if history.effective(&Instance::base("ashift")).is_ok_and(|s| s.enabled) => {}
            "flip" if matches!(geometry::flip_orientation(source, &state), Ok(None | Some(0))) => {}
            "demosaic" => {
                let Some(d) = rcd::Params::from_bytes(&state.params) else { return false };
                if d.demosaicing_method != rcd::method::RCD || d.cs_enabled
                    || d.color_smoothing != rcd::smooth::OFF { return false; }
            }
            _ => return false,
        }
    }
    false
}

/// Full-size X-Trans GPU renders can reuse the Bayer sensor-band stitch when
/// opposed highlights, an identity flip, and a GPU X-Trans demosaic are in
/// force. Rotated Fuji sensors stay on the unbanded path.
pub fn supports_xtrans_sensor_bands(source: &RawSource, history: &History) -> bool {
    supports_xtrans_window(source, history, false, false)
}

fn supports_xtrans_window(source: &RawSource, history: &History, mixer: bool, interactive: bool) -> bool {
    use lx_op_demosaic_rcd as rcd;
    if source.input.filters != 9 || source.metadata.four_bayer { return false; }
    let Ok(hl) = history.effective(&Instance::base("highlights")) else { return false };
    if !hl.enabled || !highlights::Params::from_bytes(&hl.params)
        .is_some_and(|params| params.mode == highlights::mode::OPPOSED) { return false; }
    for id in history.order().entries() {
        let Ok(state) = history.render_effective(id) else { return false };
        if !state.enabled { continue; }
        match id.operation.as_str() {
            "colorout" => return true,
            "lens" if history.lens_profile.is_some() && id.priority == 0 => {}
            "colorequal" | "atrous" if mixer => {}
            "agx" | "flip" | "crop" if interactive && id.priority == 0 => {}
            "filmicrgb" if interactive && edit_params::filmic(&state.params)
                .is_ok_and(|p| p.enable_highlight_reconstruction == 0) => {}
            "basecurve" if interactive && edit_params::basecurve(&state.params)
                .is_ok_and(|p| p.exposure_fusion == 0) => {}
            "cacorrect" | "hotpixels" if id.priority == 0 => {}
            // The camera request brings its own support.
            "cacorrectrgb" if id.priority == 0 && state.params.len() == 20
                && cacorrect::halo(f32::from_bits(word(&state.params, 4)), word(&state.params, 16) != 0).is_some() => {}
            "rawprepare" | "temperature" | "highlights" | "exposure" | "colorin"
            | "channelmixerrgb" | "colorbalancergb" | "sigmoid" | "rgbcurve"
            | "finalscale" => {}
            "ashift" | "crop" | "flip" if history.effective(&Instance::base("ashift")).is_ok_and(|s| s.enabled) => {}
            "flip" if matches!(geometry::flip_orientation(source, &state), Ok(None | Some(0))) => {}
            "demosaic" => {
                let Some(d) = rcd::Params::from_bytes(&state.params) else { return false };
                if crate::gpu::XTransMode::from_method(d.demosaicing_method).is_none()
                    || d.cs_enabled || d.color_smoothing != rcd::smooth::OFF
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
    false
}


fn hot_settings(history: &History) -> Result<Option<(f32,bool)>,String> {
    if !history.active_rows().iter().any(|r| r.enabled && r.instance.operation=="hotpixels") {
        return Ok(None);
    }
    let id=Instance::base("hotpixels");
    let stage=history.effective(&id).map_err(|e|e.to_string())?;
    if !stage.enabled {return Ok(None)}
    require_unblended(&stage,&id)?;
    let p=&stage.params;
    if p.len()!=16 || word(p,0)!=0.25f32.to_bits() || word(p,8)!=0 {
        return Err("Unsupported hot pixel strength or diagnostic marking".into());
    }
    Ok(Some((f32::from_bits(word(p,4)),word(p,12)!=0)))
}

pub fn repair_hot_pixels(history:&History, pixels:&mut Arc<Vec<f32>>, width:u32,
    cfa:Option<lx_op_hotpixels::Cfa>, origin:[usize;2]) -> Result<(),String> {
    if let Some((threshold,permissive))=hot_settings(history)? {
        lx_op_hotpixels::repair(Arc::make_mut(pixels).as_mut_slice(),width as usize,cfa.as_ref(),origin,threshold,permissive);
    }
    Ok(())
}
