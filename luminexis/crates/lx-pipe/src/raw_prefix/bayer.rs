use lx_history::{History, Instance};
use lx_op_demosaic_rcd as demosaic;
use lx_op_finalscale::{self as scale, Interpolator, Sampling};

use crate::raw_input::RawSource;

use super::RawPrefix;

#[derive(Clone)]
pub struct CameraRgb {
    pub roi: demosaic::Roi,
    pub pixels: Vec<f32>,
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
        1,
        interpolation,
        observe_highlights,
        observe_unscaled,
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
        output.width = (scale * f64::from(width)).floor() as i64;
        output.height = (scale * f64::from(height)).floor() as i64;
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
    reference_workers: usize,
    interpolation: Interpolator,
    mut observe_highlights: impl FnMut(&RawPrefix),
    observe_unscaled: impl FnOnce(&demosaic::Roi, &[f32]),
) -> Result<CameraRgb, String> {
    if input.channels == 4 && input.filters == 0 {
        if source.metadata.ldr && !source.metadata.raw_prepare {
            if roi_out.scale == 1.0 && roi_out.x == 0 && roi_out.y == 0
                && roi_out.width == i64::from(input.width) && roi_out.height == i64::from(input.height)
            {
                return Ok(CameraRgb { roi: roi_out, pixels: input.pixels });
            }
            let ri = lx_op_finalscale::Roi::new(0, 0, input.width as i32, input.height as i32, 1.0);
            let ro = lx_op_finalscale::Roi::new(
                roi_out.x as i32, roi_out.y as i32, roi_out.width as i32, roi_out.height as i32, roi_out.scale,
            );
            let mut pixels = vec![0.0; roi_out.samples() * 4];
            lx_op_finalscale::process(Interpolator::Lanczos3, lx_op_finalscale::Sampling::Plain,
                &mut pixels, &ro, &input.pixels, &ri).map_err(|error| format!("raster Fit: {error:?}"))?;
            return Ok(CameraRgb { roi: roi_out, pixels });
        }
        return linear_camera_rgb(source, history, input, roi_out, observe_highlights);
    }
    if input.channels != 1 || input.filters == 0 || source.metadata.four_bayer {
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
    let roi_in = demosaic::modify_roi_in(&roi_out);
    let size_in = [roi_in.width as u32, roi_in.height as u32];
    if input.filters == 9 && (roi_in != roi_out || roi_in.x != 0 || roi_in.y != 0) {
        return Err("X-Trans camera RGB requires an unscaled, origin-aligned ROI".into());
    }
    if input.recover_opposed(source, history, &roi_in, reference_workers)? {
        observe_highlights(&input);
    } else if size_in != [input.width, input.height] || roi_in.x != 0 || roi_in.y != 0 {
        return Err("cropped demosaic ROI requires the mosaic highlights stage".into());
    }
    let state = history
        .effective(&Instance::base("demosaic"))
        .map_err(|error| error.to_string())?;
    let params =
        demosaic::Params::from_bytes(&state.params).ok_or("invalid demosaic v6 parameter size")?;
    let (data, enabled) =
        demosaic::commit_params(&params, &demosaic::CommitCtx::bayer(input.filters));
    if !enabled || !state.enabled {
        return Err("camera RGB checkpoint requires an enabled demosaic stage".into());
    }
    if input.filters == 9 {
        if data.demosaicing_method != demosaic::method::MARKESTEIJN
            || data.color_smoothing != demosaic::smooth::OFF
            || data.cs_enabled
            || input.width < 24
            || input.height < 24
        {
            return Err("X-Trans camera RGB requires full-size single-pass Markesteijn without postprocessing".into());
        }
        let cfa = input.xtrans.ok_or("missing X-Trans CFA for demosaic")?;
        let mut pixels = vec![0.0; roi_in.samples() * 4];
        lx_op_demosaic_xtrans::markesteijn_1pass(
            &mut pixels,
            &input.pixels,
            input.width as usize,
            input.height as usize,
            &cfa,
        );
        observe_unscaled(&roi_in, &pixels);
        return Ok(CameraRgb { roi: roi_out, pixels });
    }
    if data.demosaicing_method != demosaic::method::RCD {
        return Err("camera RGB checkpoint requires the Bayer RCD method".into());
    }
    let mut context = demosaic::Ctx::full(input.filters);
    context.full_pipe = false;
    context.processed_maximum = input.processed_maximum;
    context.exif_iso = source.metadata.iso as i32;
    // RCD leaves lane 4 unwritten on the outer three-pixel ring. Initialize it
    // before direct processing and Fit resampling. In this camera-matrix path,
    // exposure and toneequal keep that lane separate and colorin discards it.
    let mut pixels = vec![0.0; roi_in.samples() * 4];
    // _demosaic_full selects full RCD for an export-type pipe even at Fit
    // scales. It resamples the finished camera RGB with the export preference.
    demosaic::process(
        &data,
        &context,
        &demosaic::ImgFacts::default(),
        &roi_in,
        &input.pixels,
        &roi_in,
        &mut pixels,
    )
    .map_err(|error| error.to_string())?;
    observe_unscaled(&roi_in, &pixels);
    if roi_in != roi_out {
        let mut resized = vec![0.0; roi_out.samples() * 4];
        let input_roi = scale::Roi::new(
            roi_in.x as i32,
            roi_in.y as i32,
            input.width as i32,
            input.height as i32,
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
        pixels = resized;
    }
    Ok(CameraRgb {
        roi: roi_out,
        pixels,
    })
}

fn linear_camera_rgb(
    source: &RawSource,
    history: &History,
    mut input: RawPrefix,
    output: demosaic::Roi,
    mut observe: impl FnMut(&RawPrefix),
) -> Result<CameraRgb, String> {
    use lx_op_highlights as highlights;
    if output.scale != 1.0 || output.x != 0 || output.y != 0
        || output.width > i64::from(input.width) || output.height > i64::from(input.height)
    {
        return Err("linear RAW requires an unscaled, origin-aligned camera RGB ROI".into());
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
    if output.width != i64::from(input.width) || output.height != i64::from(input.height) {
        let stride = input.width as usize * 4;
        let width = output.width as usize * 4;
        // Finalscale can request a slightly smaller input when the target's
        // shorter edge rounded down. Opposed uses that exact rectangle.
        input.pixels = input.pixels.chunks_exact(stride).take(output.height as usize)
            .flat_map(|row| row[..width].iter().copied()).collect();
        input.width = output.width as u32;
        input.height = output.height as u32;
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
        let roi = highlights::Roi::new(0, 0, output.width, output.height);
        let mut pixels = vec![0.0; input.pixels.len()];
        highlights::process(
            &data, &ctx, &mut highlights::opposed::OpposedCache::cold(),
            &roi, &input.pixels, &roi, &mut pixels,
        ).map_err(|error| error.to_string())?;
        input.pixels = pixels;
        observe(&input);
    }
    Ok(CameraRgb { roi: output, pixels: input.pixels })
}
