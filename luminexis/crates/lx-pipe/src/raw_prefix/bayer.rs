use std::sync::Arc;

use lx_history::{History, Instance};
use lx_op_demosaic_rcd as demosaic;
use lx_op_highlights::opposed::OpposedCache;
use lx_op_finalscale::{self as scale, Interpolator, Sampling};

use crate::raw_input::RawSource;

use super::RawPrefix;

#[derive(Clone)]
pub struct CameraRgb {
    pub roi: demosaic::Roi,
    /// Shared so a camera-cache hit does not copy the Fit frame before exposure.
    pub pixels: Arc<Vec<f32>>,
    pub(super) processed_maximum: [f32; 4],
    /// The lens stage is already in these pixels. Caches keep it that way.
    pub(super) lens_done: bool,
}

impl CameraRgb {
    pub(super) fn replace_pixels(&mut self, pixels: Vec<f32>) {
        self.pixels = Arc::new(pixels);
    }
}

/// Camera-RGB checkpoint for origin-aligned mosaics in the export-type
/// Develop pipe. `None` requests full and `Some` supplies the Fit bounds before
/// any downstream geometry.
pub fn camera_rgb(
    source: &RawSource,
    history: &History,
    input: RawPrefix,
    fit: Option<[u32; 2]>,
    interpolation: Interpolator,
    observe_highlights: impl FnMut(&RawPrefix),
) -> Result<CameraRgb, String> {
    camera_rgb_stages(
        source,
        history,
        input,
        fit,
        interpolation,
        observe_highlights,
        |_, _| {},
    )
}

/// Also expose the demosaiced output at sensor scale before the Fit resampler.
pub fn camera_rgb_stages(
    source: &RawSource,
    history: &History,
    input: RawPrefix,
    fit: Option<[u32; 2]>,
    interpolation: Interpolator,
    observe_highlights: impl FnMut(&RawPrefix),
    observe_unscaled: impl FnOnce(&demosaic::Roi, &[f32]),
) -> Result<CameraRgb, String> {
    let output = fit_roi([input.width, input.height], fit)?;
    camera_rgb_roi(
        source,
        history,
        input,
        output,
        false,
        1,
        &mut OpposedCache::cold(),
        interpolation,
        observe_highlights,
        |roi, pixels| observe_unscaled(roi, pixels),
    )
}

pub(super) fn fit_roi(
    [width, height]: [u32; 2],
    fit: Option<[u32; 2]>,
) -> Result<demosaic::Roi, String> {
    let mut output = demosaic::Roi::new(0, 0, width.into(), height.into());
    if let Some([limit_width, limit_height]) = fit {
        // dtbridge.c evaluates the ratios and floors in double.
        let scale = (f64::from(limit_width) / f64::from(width))
            .min(f64::from(limit_height) / f64::from(height))
            .min(1.0);
        // An extreme aspect ratio must still leave one pixel on the short side.
        output.width = ((scale * f64::from(width)).floor() as i64).max(1);
        output.height = ((scale * f64::from(height)).floor() as i64).max(1);
        output.scale = scale as f32;
    }
    if output.width == 0 || output.height == 0 {
        return Err("Fit bounds leave no pixels".into());
    }
    Ok(output)
}

pub(super) fn camera_rgb_roi(
    source: &RawSource,
    history: &History,
    mut input: RawPrefix,
    roi_out: demosaic::Roi,
    detail_window: bool,
    reference_workers: usize,
    opposed: &mut OpposedCache,
    interpolation: Interpolator,
    mut observe_highlights: impl FnMut(&RawPrefix),
    observe_unscaled: impl FnOnce(&demosaic::Roi, &Arc<Vec<f32>>),
) -> Result<CameraRgb, String> {
    if input.channels == 4 && input.filters == 0 {
        if source.metadata.ldr && !source.metadata.raw_prepare {
            if roi_out.scale == 1.0 && roi_out.x == 0 && roi_out.y == 0
                && roi_out.width == i64::from(input.width) && roi_out.height == i64::from(input.height)
            {
                return Ok(CameraRgb {
                    roi: roi_out, pixels: input.pixels, processed_maximum: input.processed_maximum, lens_done: false,
                });
            }
            let ri = lx_op_finalscale::Roi::new(0, 0, input.width as i32, input.height as i32, 1.0);
            let ro = lx_op_finalscale::Roi::new(
                roi_out.x as i32, roi_out.y as i32, roi_out.width as i32, roi_out.height as i32, roi_out.scale,
            );
            let mut pixels = vec![0.0; roi_out.samples() * 4];
            lx_op_finalscale::process(Interpolator::Lanczos3, lx_op_finalscale::Sampling::Plain,
                &mut pixels, &ro, &input.pixels, &ri).map_err(|error| format!("raster Fit: {error:?}"))?;
            return Ok(CameraRgb { roi: roi_out, pixels: Arc::new(pixels), processed_maximum: input.processed_maximum, lens_done: false });
        }
        return linear_camera_rgb(source, history, input, roi_out, reference_workers, interpolation, observe_highlights);
    }
    if input.channels != 1 || input.filters == 0 {
        return Err("camera RGB checkpoint requires a Bayer or X-Trans mosaic".into());
    }
    for instance in history
        .order()
        .entries()
        .iter()
        .skip_while(|instance| instance.operation != "highlights")
        .skip(1)
        .take_while(|instance| instance.operation != "demosaic")
    {
        if history
            .effective(instance)
            .map_err(|error| error.to_string())?
            .enabled
        {
            return Err(format!(
                "unsupported pre-demosaic stage {}",
                instance.operation
            ));
        }
    }
    let state = history
        .effective(&Instance::base("demosaic"))
        .map_err(|error| error.to_string())?;
    let params =
        demosaic::Params::from_bytes(&state.params).ok_or("invalid demosaic v6 parameter size")?;
    let requested = demosaic::modify_roi_in(&roi_out);
    let mut roi_in = requested;
    // The CPU Markesteijn tile step differs from the GPU band grid. Preserve
    // the full-frame tile phase and scalar tail on both axes. The CFA is phased
    // to this origin below, so any whole tile step will do. The caller's halo
    // hides the mirrored border that starts here.
    if detail_window && input.filters == 9 && requested.scale == 1.0 && requested == roi_out {
        let step = match params.demosaicing_method {
            demosaic::method::MARKESTEIJN => Some((98, 12)),
            demosaic::method::MARKESTEIJN_3 => Some((88, 17)),
            _ => None,
        };
        if let Some((stride, border)) = step {
            let align = |start: i64, size: i64, bound: u32| {
                let first = start.div_euclid(stride) * stride;
                let last = ((start + size + stride - 1) / stride * stride + border).min(i64::from(bound));
                (first, last - first)
            };
            (roi_in.x, roi_in.width) = align(requested.x, requested.width, input.width);
            (roi_in.y, roi_in.height) = align(requested.y, requested.height, input.height);
        }
    }
    // A CPU Mixer window starts on the sharpening grid. Expand only the
    // cold demosaic to RCD's tile phase, then trim with the X-Trans path.
    if detail_window && input.filters != 9 && requested.scale == 1.0 && requested == roi_out
        && params.demosaicing_method == demosaic::method::RCD
    {
        let dx = requested.x.rem_euclid(92);
        let dy = requested.y.rem_euclid(92);
        roi_in.x -= dx;
        roi_in.y -= dy;
        roi_in.width += dx;
        roi_in.height += dy;
        // A look can publish a bare region without a sharpening halo. Include
        // the complete 112-wide RCD tiles covering the requested interior.
        if history.look.is_some() {
            let cover=|start:i64,len:i64,bound:u32| {
                let first=(start-10).max(0)/92*92;
                let end=((start+len+91)/92*92+20).min(i64::from(bound));
                (first,end-first)
            };
            (roi_in.x,roi_in.width)=cover(requested.x,requested.width,input.width);
            (roi_in.y,roi_in.height)=cover(requested.y,requested.height,input.height);
        }
    }
    let size_in = [roi_in.width as u32, roi_in.height as u32];
    if input.recover_mosaic_highlights(source, history, &roi_in, reference_workers, opposed)? {
        observe_highlights(&input);
    } else if size_in != [input.width, input.height] || roi_in.x != 0 || roi_in.y != 0 {
        return Err("cropped demosaic ROI requires the mosaic highlights stage".into());
    }
    // pixelpipe_hb.c phases each RAW piece's CFA at its negotiated input origin.
    // Highlights uses the full mosaic's phase before supplying this ROI.
    let (left, top) = (roi_in.x as usize, roi_in.y as usize);
    let filters = lx_op_rawprepare::shifted_filters(input.filters, left, top);
    let four_color = source.metadata.four_bayer;
    let mut commit = demosaic::CommitCtx::bayer(filters);
    commit.is_4bayer = four_color;
    let (mut data, enabled) = demosaic::commit_params(&params, &commit);
    if !enabled || !state.enabled {
        return Err("camera RGB checkpoint requires an enabled demosaic stage".into());
    }
    let mut context = demosaic::Ctx::full(filters);
    context.full_pipe = false;
    context.processed_maximum = input.processed_maximum;
    context.exif_iso = source.metadata.iso as i32;
    if four_color && data.demosaicing_method == demosaic::method::VNG4 {
        data.cam_to_rgb = source.metadata.standard_camera_matrix
            .and_then(lx_camdata::four_color_camera_to_rgb)
            .ok_or("missing four-color Bayer camera calibration")?;
        demosaic::cygm_to_rgb(&mut input.processed_maximum, &data.cam_to_rgb);
    }
    // RCD leaves lane 4 unwritten on the outer three-pixel ring. Initialize it
    // before direct processing and Fit resampling. In this camera-matrix path,
    // exposure and toneequal keep that lane separate and colorin discards it.
    let mut pixels = vec![0.0; roi_in.samples() * 4];
    // The export-type Develop pipe demosaics at sensor scale and resamples
    // the resulting camera RGB, including for X-Trans Fit frames.
    if input.filters == 9 {
        use lx_op_demosaic_xtrans::{self as xtrans, DemosaicMode};
        if input.width < 24 || input.height < 24
            || data.color_smoothing != demosaic::smooth::OFF || data.cs_enabled
        {
            return Err("unsupported X-Trans ROI or demosaic postprocessing".into());
        }
        let mode = match data.demosaicing_method {
            demosaic::method::VNG => DemosaicMode::Vng,
            demosaic::method::MARKESTEIJN => DemosaicMode::Markesteijn1Pass,
            demosaic::method::MARKESTEIJN_3 => DemosaicMode::Markesteijn3Pass,
            demosaic::method::PASSTHROUGH_MONOCHROME => DemosaicMode::Monochrome,
            demosaic::method::PASSTHROUGH_COLOR => DemosaicMode::PhotositeColor,
            method => return Err(format!("unsupported X-Trans demosaic method {method}")),
        };
        let mut cfa = input.xtrans.ok_or("missing X-Trans CFA for demosaic")?;
        let phased = lx_op_rawprepare::shifted_xtrans(cfa.as_flattened().try_into().unwrap(), left, top);
        cfa.as_flattened_mut().copy_from_slice(&phased);
        xtrans::demosaic(&mut pixels, &input.pixels, input.width as usize, input.height as usize, &cfa, mode);
    } else {
        demosaic::process(
            &data,
            &context,
            &demosaic::ImgFacts { is_4bayer: four_color, ..Default::default() },
            &roi_in,
            &input.pixels,
            &roi_in,
            &mut pixels,
        )
        .map_err(|error| error.to_string())?;
    }
    if requested != roi_in {
        let width = requested.width as usize * 4;
        let x = (requested.x - roi_in.x) as usize;
        let y = (requested.y - roi_in.y) as usize;
        for row in 0..requested.height as usize {
            let start = 4 * ((row + y) * roi_in.width as usize + x);
            pixels.copy_within(start..start + width, row * width);
        }
        pixels.truncate(requested.samples() * 4);
        roi_in = requested;
    }
    let pixels = Arc::new(pixels);
    observe_unscaled(&roi_in, &pixels);
    resize_camera_rgb(pixels, roi_in, roi_out, interpolation, input.processed_maximum)
}

fn resize_camera_rgb(
    mut pixels: Arc<Vec<f32>>,
    roi_in: demosaic::Roi,
    roi_out: demosaic::Roi,
    interpolation: Interpolator,
    processed_maximum: [f32; 4],
) -> Result<CameraRgb, String> {
    if roi_in != roi_out {
        let mut resized = vec![0.0; roi_out.samples() * 4];
        let input_roi = scale::Roi::new(
            roi_in.x as i32,
            roi_in.y as i32,
            roi_in.width as i32,
            roi_in.height as i32,
            1.0,
        );
        let output_roi = scale::Roi::new(
            roi_out.x as i32,
            roi_out.y as i32,
            roi_out.width as i32,
            roi_out.height as i32,
            roi_out.scale,
        );
        scale::process(
            interpolation,
            Sampling::Export,
            &mut resized,
            &output_roi,
            &pixels,
            &input_roi,
        )
        .map_err(|error| error.to_string())?;
        pixels = Arc::new(resized);
    }
    Ok(CameraRgb {
        roi: roi_out,
        pixels,
        processed_maximum,
        lens_done: false,
    })
}

fn linear_camera_rgb(
    source: &RawSource,
    history: &History,
    mut input: RawPrefix,
    output: demosaic::Roi,
    reference_workers: usize,
    interpolation: Interpolator,
    mut observe: impl FnMut(&RawPrefix),
) -> Result<CameraRgb, String> {
    use lx_op_highlights as highlights;
    let sensor = demosaic::Roi::new(
        0, 0,
        (output.width as f32 / output.scale) as i64,
        (output.height as f32 / output.scale) as i64,
    );
    if output.x != 0 || output.y != 0 || sensor.width <= 0 || sensor.height <= 0
        || sensor.width > i64::from(input.width) || sensor.height > i64::from(input.height)
    {
        return Err("linear RAW requires an origin-aligned camera RGB ROI inside the sensor".into());
    }
    for instance in history.order().entries().iter()
        .skip_while(|id| id.operation != "highlights")
        .skip(1)
        .take_while(|id| id.operation != "demosaic")
    {
        if history.effective(instance).map_err(|error| error.to_string())?.enabled {
            return Err(format!("unsupported linear RAW prefix stage {}", instance.operation));
        }
    }
    if history.effective(&Instance::base("demosaic")).map_err(|error| error.to_string())?.enabled {
        return Err("linear RAW camera RGB requires disabled demosaic".into());
    }
    if sensor.width != i64::from(input.width) || sensor.height != i64::from(input.height) {
        let stride = input.width as usize * 4;
        let width = sensor.width as usize * 4;
        // Fit and Finalscale can request smaller input when the target's
        // shorter edge rounds down. Opposed uses that exact rectangle.
        input.pixels = Arc::new(input.pixels.chunks_exact(stride).take(sensor.height as usize)
            .flat_map(|row| row[..width].iter().copied()).collect());
        input.width = sensor.width as u32;
        input.height = sensor.height as u32;
    }
    let state = history.effective(&Instance::base("highlights")).map_err(|error| error.to_string())?;
    if state.enabled {
        let params = highlights::Params::from_bytes(&state.params)
            .ok_or("invalid highlights v4 parameter size")?;
        let (data, _) = highlights::commit_params(&params, &highlights::CommitCtx {
            rawprepare_supported: source.metadata.raw_prepare,
            is_4bayer: false,
            linear: true,
            full_pipe: false,
            clipped_mask_display: false,
        });
        if output.scale != 1.0 && data.mode() != highlights::mode::OPPOSED {
            return Err("scaled linear RAW requires opposed highlights".into());
        }
        let mut ctx = highlights::Ctx::mosaic(0);
        ctx.full_pipe = false;
        ctx.processed_maximum = input.processed_maximum;
        ctx.temperature_enabled = input.temperature.is_some();
        if let Some(temperature) = input.temperature {
            ctx.temperature_coeffs = temperature.coeffs;
            ctx.late_correction = temperature.preset == lx_op_temperature::TEMP_PRESET_D65_LATE;
            if ctx.late_correction {
                (ctx.d65, ctx.as_shot) = super::late_white_balance(source)?;
            }
        }
        let roi = highlights::Roi::new(0, 0, sensor.width, sensor.height);
        let mut pixels = vec![0.0; input.pixels.len()];
        if data.mode() == highlights::mode::OPPOSED {
            highlights::opposed::process_linear_opposed_reference(
                &ctx, &roi, &input.pixels, &mut pixels,
                data.clip() * highlights::CLIP_MAGICS[highlights::mode::OPPOSED as usize],
                reference_workers, super::highlight_cube_root,
            )
        } else {
            highlights::process(
                &data, &ctx, &mut highlights::opposed::OpposedCache::cold(),
                &roi, &input.pixels, &roi, &mut pixels,
            ).map(|_| ())
        }.map_err(|error| error.to_string())?;
        input.pixels = Arc::new(pixels);
        observe(&input);
    } else if output.scale != 1.0 {
        return Err("scaled linear RAW requires opposed highlights".into());
    }
    resize_camera_rgb(
        input.pixels,
        sensor,
        output,
        interpolation,
        input.processed_maximum,
    )
}
