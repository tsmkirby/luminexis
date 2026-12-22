use lx_core::ImageF32;
use lx_blend::{ColorSpace, Roi as MaskRoi, mask_profile::MaskProfile, rgb_mask::RgbMaskSpace};
use lx_history::{BlendParams, History, Instance, modules};
use lx_op_colorout as colorout;
use lx_op_filmicrgb::color::LIN_REC2020;
use lx_op_finalscale::{self as finalscale, Interpolator, Roi, Sampling};
use lx_op_sigmoid as sigmoid;
use crate::masks::{MaskGeometry, MaskStage, history::{BlendStage, HistoryBlendSpace, HistoryMasks}};

use super::{
    CameraRgb, FrameDimensions, RawSource,
    bayer::{camera_rgb_roi, fit_roi},
    color::lab_to_working,
    color::mix_channels,
    colorin_lab, edit_params,
    geometry::{Geometry, as_crop_roi},
    lens::{LensStage, demosaic_roi},
    pre_color_suffix, process, word,
};

// The shipped bridge scopes Export's highlights reduction to an eight-worker team.
const EXPORT_REFERENCE_WORKERS: usize = 8;

/// Render the supported Bayer route for the offscreen app probe.
pub fn render_stock(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<ImageF32, String> {
    render_stages(source, history, fit, |_, _| {})
}

/// Same pixels as [`render_stock`], reusing RAW, demosaic and stock checkpoints
/// whose upstream module parameters are unchanged.
pub fn render_stock_cached(
    cache: &mut super::StockCache,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<ImageF32, String> {
    render(source, history, fit, None, |_, _| {}, |_| {}, Some(cache))
}

/// Render with an observer for the packed color stages in history order.
pub fn render_stages(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    observe: impl FnMut(&str, &[f32]),
) -> Result<ImageF32, String> {
    render(source, history, fit, None, observe, |_| {}, None)
}

/// Develop replay with an adjustment at the Lab input of Color Output.
pub fn render_with_colorout_input(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    adjust: impl FnOnce(&mut Vec<f32>),
) -> Result<ImageF32, String> {
    render(source, history, fit, None, |_, _| {}, adjust, None)
}

/// Evaluate the high-quality export graph through the Lab input to colorout.
/// The caller supplies the export dimensions and scale from the processed extent.
pub fn render_export_lab(
    source: &RawSource,
    history: &History,
    output_roi: impl Fn(u32, u32) -> Result<Roi, String>,
) -> Result<ImageF32, String> {
    render_export_lab_stages(source, history, output_roi, |_, _| {})
}

/// Observe packed stages for the high-quality export graph.
pub fn render_export_lab_stages(
    source: &RawSource,
    history: &History,
    output_roi: impl Fn(u32, u32) -> Result<Roi, String>,
    observe: impl FnMut(&str, &[f32]),
) -> Result<ImageF32, String> {
    render_export_lab_stages_with_resize_policy(source, history, output_roi, false, observe)
}

/// Float TIFF resizes use the serial Highlights reduction when the requested
/// dimensions change the sampling scale. The physical worker pool is unchanged.
pub fn render_export_lab_stages_with_resize_policy(
    source: &RawSource,
    history: &History,
    output_roi: impl Fn(u32, u32) -> Result<Roi, String>,
    serial_resized_highlights: bool,
    observe: impl FnMut(&str, &[f32]),
) -> Result<ImageF32, String> {
    let export = ExportPlan { output_roi: &output_roi, serial_resized_highlights };
    render(source, history, None, Some(export), observe, |_| {}, None)
}

struct ExportPlan<'a> {
    output_roi: &'a dyn Fn(u32, u32) -> Result<Roi, String>,
    serial_resized_highlights: bool,
}

fn render(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    export: Option<ExportPlan<'_>>,
    mut observe: impl FnMut(&str, &[f32]),
    adjust_colorout: impl FnOnce(&mut Vec<f32>),
    mut cache: Option<&mut super::StockCache>,
) -> Result<ImageF32, String> {
    let fit_key = fit;
    if let Some(cache) = cache.as_deref() {
        if let Some(image) = cache.cached_stock(history, fit_key)? {
            return Ok(image);
        }
    }
    let cached_raw = match cache.as_deref() {
        Some(cache) => cache.cached_raw(history)?,
        None => None,
    };
    let input = if let Some(cached) = cached_raw {
        cached
    } else {
        let input = process(source, history, |name, frame| observe(name, &frame.pixels))?;
        if let Some(cache) = cache.as_mut() {
            cache.store_raw(history, input.clone())?;
        }
        input
    };
    // dt_dev_pixelpipe_create_nodes uses the original pipe input extent for
    // piece->iwidth/iheight, before rawprepare removes the sensor margins.
    let mut dimensions = FrameDimensions {
        sensor: (
            i64::from(source.input.width),
            i64::from(source.input.height),
        ),
        prepared: [input.width, input.height],
        temperature: input.temperature.map_or([0.0; 4], |data| data.coeffs),
        processed_maximum: input.processed_maximum,
    };
    let geometry = Geometry::commit(source, history, dimensions.prepared, export.is_some())?;
    let crop_buffer = as_crop_roi(geometry.after_flip);
    let extent = [geometry.after_crop.width as u32, geometry.after_crop.height as u32];
    let export_destination = export.as_ref()
        .map(|plan| (plan.output_roi)(extent[0], extent[1]))
        .transpose()?;
    let reference_workers = match (&export, &export_destination) {
        (Some(plan), Some(destination)) if !plan.serial_resized_highlights || destination.scale == 1.0 => {
            EXPORT_REFERENCE_WORKERS
        }
        _ => 1,
    };
    let output = if let Some(destination) = export_destination {
        if destination.x != 0
            || destination.y != 0
            || destination.width <= 0
            || destination.height <= 0
            || !destination.scale.is_finite()
            || destination.scale <= 0.0
        {
            return Err("invalid native export ROI".into());
        }
        let context = finalscale::RoiContext {
            buf_in_w: extent[0] as i32,
            buf_in_h: extent[1] as i32,
            process_cl_ready: false,
        };
        let mut requested = finalscale::modify_roi_in(&destination, &context).roi;
        requested.width = requested.width.min(context.buf_in_w);
        requested.height = requested.height.min(context.buf_in_h);
        requested
    } else {
        let fit = fit_roi(extent, fit)?;
        Roi::new(fit.x as i32, fit.y as i32, fit.width as i32, fit.height as i32, fit.scale)
    };
    let (geometry, camera_roi) = geometry.plan(output);
    let mut lens = LensStage::commit(
        source,
        history,
        dimensions.prepared.map(|n| n as i32),
        camera_roi,
    )?;
    let cached_camera = match cache.as_deref() {
        Some(cache) => cache.cached_camera(history, fit_key)?,
        None => None,
    };
    let mut camera = if let Some(cached) = cached_camera {
        cached
    } else {
        let camera = camera_rgb_roi(
            source,
            history,
            input,
            lens.as_ref()
                .map_or(demosaic_roi(camera_roi), |lens| demosaic_roi(lens.input)),
            reference_workers,
            lx_op_finalscale::Interpolator::FRESH_CONFIG,
            |frame| observe("highlights", &frame.pixels),
            |_, _| {},
        )?;
        if let Some(cache) = cache.as_mut() {
            cache.store_camera(history, fit_key, camera.clone())?;
        }
        camera
    };
    dimensions.processed_maximum = camera.processed_maximum;
    observe("demosaic", &camera.pixels);
    let needs_masks = history.active_rows().iter().any(|row| {
        row.enabled && word(&row.blend, 0) & BlendParams::UNIFORM != 0
    });
    // Lens processing mutates its vignette scratch. The transport needs only the
    // committed geometry, which stays available across that processing call.
    let mask_lens = if needs_masks && lens.is_some() {
        LensStage::commit(source, history, dimensions.prepared.map(|n| n as i32), camera_roi)?
    } else {
        None
    };
    let (mask_stages, mask_instances) = if needs_masks {
        mask_stages(history, &camera, mask_lens.as_ref(), &geometry, crop_buffer)?
    } else {
        (Vec::new(), Vec::new())
    };
    let mut masks = if mask_instances.is_empty() {
        None
    } else {
        Some(HistoryMasks::new(
            history,
            [source.input.width, source.input.height],
            &mask_stages,
            &mask_instances,
        ).map_err(|error| error.to_string())?)
    };
    let raster = source.metadata.ldr && !source.metadata.raw_prepare;
    let working_profile = MaskProfile::new(
        std::array::from_fn(|row| std::array::from_fn(|col| LIN_REC2020.matrix_in[row][col])),
        [None; 3],
    );
    let camera_profile = if !raster && mask_instances.iter().any(|id| matches!(
        id.operation.as_str(), "exposure" | "toneequal" | "denoiseprofile" | "hazeremoval"
    )) {
        let (piece, _) = super::color::commit_colorin(source, history)?;
        Some(MaskProfile::new(piece.camera_to_lab(), [None; 3]))
    } else {
        None
    };
    let mut in_lab = true;
    if raster {
        // V50Jpeg puts Color Input before the RGB prelude. Keep the Lab
        // result until an active stage needs working RGB, as the export pipe does.
        let lab = colorin_lab(source, history, &camera)?;
        observe("colorin", &lab);
        let mut needs_rgb = geometry.flip.is_some();
        for instance in history.order().entries().iter()
            .skip_while(|instance| instance.operation != "colorin")
            .skip(1)
            .take_while(|instance| instance.operation != "channelmixerrgb")
            .filter(|instance| instance.operation != "flip")
        {
            needs_rgb |= history.effective(instance).map_err(|error| error.to_string())?.enabled;
        }
        if needs_rgb {
            camera.pixels = lab_to_working(&lab);
            in_lab = false;
        } else {
            camera.pixels = lab;
        }
    }
    let prelude = if raster { ("colorin", "channelmixerrgb") } else { ("demosaic", "colorin") };
    pre_color_suffix(
        source,
        history,
        &mut camera,
        prelude,
        Some(dimensions),
        lens.as_mut(),
        Some(&geometry),
        export.is_some(),
        masks.as_mut(),
        if raster { Some(&working_profile) } else { camera_profile.as_ref() },
        |_, _, _| {},
        |name, frame| {
            observe(name, &frame.pixels);
        },
    )?;
    let roi = camera.roi;
    let mut pixels = if raster {
        camera.pixels
    } else {
        let lab = colorin_lab(source, history, &camera)?;
        observe("colorin", &lab);
        drop(camera);
        lab
    };

    let colorin = history
        .effective(&Instance::base("colorin"))
        .map_err(|e| e.to_string())?;
    if word(&colorin.params, 528) != lx_op_colorin::ProfileKind::LinRec2020 as u32 {
        return Err("native color suffix requires linear Rec.2020".into());
    }

    let mut width = roi.width as usize;
    let mut height = roi.height as usize;
    let mut samples = width * height;
    let mut output = Vec::new();
    let first = if raster { "channelmixerrgb" } else { "colorin" };
    for instance in history
        .order()
        .entries()
        .iter()
        .skip_while(|instance| instance.operation != first)
        .skip(usize::from(!raster))
    {
        let state = history.effective(instance).map_err(|e| e.to_string())?;
        if !state.enabled {
            continue;
        }
        let operation = instance.operation.as_str();
        let needs_lab = match operation {
            "finalscale" if fit.is_some() => continue,
            "finalscale" => false,
            "sharpen" | "shadhi" | "atrous" | "bilat" | "colorout" => true,
            "channelmixerrgb" | "colorbalancergb" | "colorequal" | "sigmoid" | "agx"
            | "rgbcurve" | "basecurve" | "filmicrgb" | "hazeremoval" => false,
            _ => {
                return Err(format!(
                    "unsupported color stage {operation}[{}]",
                    instance.priority
                ));
            }
        };
        if needs_lab != in_lab {
            pixels = if needs_lab {
                let mut lab = vec![0.0; pixels.len()];
                lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, &pixels, &mut lab);
                observe("working-to-lab", &lab);
                lab
            } else {
                let rgb = lab_to_working(&pixels);
                observe("lab-to-working", &rgb);
                rgb
            };
            in_lab = needs_lab;
        }
        if operation == "finalscale" {
            if let Some(destination) = export_destination {
                let input = Roi::new(0, 0, width as i32, height as i32, 1.0);
                if destination != input {
                    width = destination.width as usize;
                    height = destination.height as usize;
                    samples = width
                        .checked_mul(height)
                        .ok_or("native export size overflow")?;
                    let len = samples
                        .checked_mul(4)
                        .ok_or("native export size overflow")?;
                    output.clear();
                    output
                        .try_reserve_exact(len)
                        .map_err(|error| error.to_string())?;
                    output.resize(len, 0.0);
                    finalscale::process(
                        Interpolator::FRESH_CONFIG,
                        Sampling::Export,
                        &mut output,
                        &destination,
                        &pixels,
                        &input,
                    )
                    .map_err(|error| format!("Finalscale: {error:?}"))?;
                    std::mem::swap(&mut pixels, &mut output);
                }
            }
            // Unity finalscale still requests RGB, even when the preceding
            // module (such as shadhi) produced Lab.
            observe(operation, &pixels);
            continue;
        }
        output.resize(pixels.len(), 0.0);
        match operation {
            "channelmixerrgb" => {
                output = mix_channels(source, history, instance, &pixels)?;
            }
            "sharpen" => {
                let bytes: &[u8; 12] = state
                    .params
                    .as_slice()
                    .try_into()
                    .map_err(|_| "invalid sharpen v1 parameters")?;
                let params = lx_op_sharpen::Params {
                    radius: f32::from_bits(word(bytes, 0)),
                    amount: f32::from_bits(word(bytes, 4)),
                    threshold: f32::from_bits(word(bytes, 8)),
                };
                // The shipped kernel leaves the interior fourth lane unwritten.
                output.fill(0.0);
                lx_op_sharpen::process(
                    &lx_op_sharpen::commit(&params),
                    &pixels,
                    width,
                    height,
                    roi.scale,
                    1.0,
                    &mut output,
                );
            }
            "shadhi" => {
                observe("shadhi-input", &pixels);
                let params = lx_op_shadhi::params_from_history(5, &state.params)
                    .ok_or("invalid shadhi v5 parameters")?;
                lx_op_shadhi::process(
                    &lx_op_shadhi::commit(&params),
                    &pixels,
                    width,
                    height,
                    roi.scale,
                    1.0,
                    &mut output,
                );
            }
            "colorbalancergb" => {
                let params = edit_params::color_balance(&state.params)?;
                output = lx_op_colorbalancergb::process(
                    &pixels,
                    width,
                    height,
                    &params,
                    &lx_op_colorbalancergb::WorkProfile::linear_rec2020(),
                );
            }
            "colorequal" => {
                let params = edit_params::color_equalizer(&state.params)?;
                let profile = Some(&lx_op_colorequal::WORK_REC2020);
                let data = lx_op_colorequal::commit_single_thread_reference(&params, profile);
                if !lx_op_colorequal::process(
                    &data,
                    profile,
                    &pixels,
                    &mut output,
                    width as i32,
                    height as i32,
                    roi.scale,
                    false,
                ) {
                    return Err("colorequal could not process the frame".into());
                }
            }
            "sigmoid" => {
                let params = sigmoid_params(&state.params)?;
                sigmoid::process(
                    &sigmoid::commit_params(&params),
                    &pixels,
                    samples,
                    &mut output,
                );
            }
            "agx" => {
                let params = edit_params::agx(&state.params)?;
                lx_op_agx::process(
                    &lx_op_agx::commit_params(&params),
                    lx_op_agx::WORK_REC2020,
                    &pixels,
                    samples,
                    &mut output,
                );
            }
            "rgbcurve" => {
                let params = edit_params::rgbcurve(&state.params)?;
                output =
                    lx_op_rgbcurve::process(&pixels, width, height, &params, &Default::default());
            }
            "atrous" => {
                let params = lx_op_atrous::Params::from_history(2, &state.params)
                    .ok_or("invalid atrous parameters")?;
                lx_op_atrous::process(&pixels, &mut output, &params, lx_op_atrous::Frame {
                    width, height,
                    full_width: dimensions.prepared[0] as usize,
                    full_height: dimensions.prepared[1] as usize,
                    scale: roi.scale,
                    input_scale: 1.0,
                });
            }
            "hazeremoval" => {
                let params = lx_op_hazeremoval::Params::from_history(3, &state.params)
                    .ok_or("invalid hazeremoval parameters")?;
                lx_op_hazeremoval::process(&pixels, &mut output, width, height, params, roi.scale, 1.0);
            }
            "bilat" => {
                let params = edit_params::local_contrast(&state.params)?;
                output.fill(0.0);
                lx_op_bilat::process_single_thread_reference(
                    &pixels, &mut output, width, height, &params, 1.0, roi.scale,
                );
            }
            "basecurve" => {
                let params = edit_params::basecurve(&state.params)?;
                let profile = lx_op_basecurve::rec2020_profile();
                lx_op_basecurve::process(
                    &lx_op_basecurve::commit_params(&params),
                    &pixels,
                    width,
                    height,
                    roi.scale,
                    1.0,
                    Some(&profile),
                    &mut output,
                );
            }
            "filmicrgb" => {
                let params = edit_params::filmic(&state.params)?;
                let context = lx_op_filmicrgb::pixels::Ctx {
                    roi_width: width,
                    roi_height: height,
                    roi_scale: roi.scale,
                    iscale: 1.0,
                    buf_w: dimensions.prepared[0],
                    buf_h: dimensions.prepared[1],
                    fast_pipe: false,
                    work: Some(&LIN_REC2020),
                    export: Some(&LIN_REC2020),
                };
                output.fill(0.0);
                lx_op_filmicrgb::pixels::process(
                    &lx_op_filmicrgb::commit_params(&params),
                    &context,
                    &pixels,
                    samples,
                    &mut output,
                );
            }
            "colorout" => {
                if export.is_some() {
                    if export_destination.is_some_and(|roi| {
                        [width, height] != [roi.width as usize, roi.height as usize]
                    }) {
                        return Err("native export did not reach finalscale before colorout".into());
                    }
                    return ImageF32::new(width as u32, height as u32, 4, pixels)
                        .map_err(|error| error.to_string());
                }
                adjust_colorout(&mut pixels);
                linear_rec2020_output(&pixels, &mut output)?;
                observe(operation, &output);
                let image = ImageF32::new(width as u32, height as u32, 4, output)
                    .map_err(|error| error.to_string())?;
                if let Some(cache) = cache.as_mut() {
                    cache.store_stock(history, fit_key, image.clone())?;
                }
                return Ok(image);
            }
            _ => unreachable!(),
        }
        if let Some(masks) = &mut masks {
            let space = masks.blend_space(instance).map_err(|error| error.to_string())?;
            if let Some(space) = space {
                let blend_lab = match space {
                    HistoryBlendSpace::Color(space) => matches!(space, ColorSpace::Lab),
                    HistoryBlendSpace::Raw => return Err("color stage cannot blend RAW".into()),
                };
                if blend_lab != in_lab {
                    pixels = convert_blend_space(blend_lab, &pixels);
                    output = convert_blend_space(blend_lab, &output);
                    in_lab = blend_lab;
                }
                masks.apply(instance, BlendStage {
                    input: &pixels,
                    output: &mut output,
                    input_scale: 1.0,
                    scene: RgbMaskSpace::Scene(Some(&working_profile)),
                    display: RgbMaskSpace::Display(None),
                    details: None,
                }).map_err(|error| error.to_string())?;
            }
        }
        std::mem::swap(&mut pixels, &mut output);
        observe(operation, &pixels);
    }
    Err("missing native colorout".into())
}

fn convert_blend_space(to_lab: bool, pixels: &[f32]) -> Vec<f32> {
    if to_lab {
        let mut lab = vec![0.0; pixels.len()];
        lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, pixels, &mut lab);
        lab
    } else {
        lab_to_working(pixels)
    }
}

fn mask_stages<'a>(
    history: &History,
    camera: &CameraRgb,
    lens: Option<&'a LensStage>,
    geometry_plan: &Geometry,
    crop_buffer: lx_op_crop::Roi,
) -> Result<(Vec<MaskStage<'a>>, Vec<Instance>), String> {
    let instances = history.order().entries();
    let camera_roi = MaskRoi {
        x: camera.roi.x as i32,
        y: camera.roi.y as i32,
        width: camera.roi.width as usize,
        height: camera.roi.height as usize,
        scale: camera.roi.scale,
    };
    let mut stages = Vec::new();
    let mut ids = Vec::new();
    let mut roi = camera_roi;
    for instance in instances {
        let state = history.effective(instance).map_err(|error| error.to_string())?;
        if !state.enabled {
            continue;
        }
        let input = roi;
        let geometry = match instance.operation.as_str() {
            "rawprepare" => {
                let [left, top, ..] = super::rawprepare_params(&state)?.crop;
                MaskGeometry::RawPrepare { left, top }
            }
            "lens" if lens.is_some() => {
                let lens = lens.unwrap();
                roi = as_mask_roi(lens.output);
                MaskGeometry::Lens { data: &lens.data, pipe: lens.pipe }
            }
            "rotatepixels" if geometry_plan.rotate.is_some() => {
                roi = as_mask_roi(geometry_plan.before_flip);
                MaskGeometry::RotatePixels {
                    data: geometry_plan.rotate.unwrap(), buffer_scale: 1.0, input_scale: 1.0,
                }
            }
            "flip" if geometry_plan.flip.is_some() => {
                roi = as_mask_roi(geometry_plan.after_flip);
                MaskGeometry::Flip {
                    orientation: geometry_plan.flip.unwrap(),
                    buffer_dimensions: geometry_plan.flip_dimensions,
                }
            }
            "crop" if instance.priority == 0 && geometry_plan.crop.is_some() => {
                let (data, pipe) = geometry_plan.crop.unwrap();
                roi = as_mask_roi(geometry_plan.after_crop);
                MaskGeometry::Crop { data, pipe, buffer: crop_buffer }
            }
            _ => MaskGeometry::None,
        };
        stages.push(MaskStage {
            instance: stages.len() as u64,
            active: true,
            writes_raster: modules()[instance.operation.as_str()].flags & (1 << 1) != 0,
            input,
            output: roi,
            geometry,
        });
        ids.push(instance.clone());
    }
    Ok((stages, ids))
}

fn as_mask_roi(roi: Roi) -> MaskRoi {
    MaskRoi {
        x: roi.x, y: roi.y, width: roi.width as usize, height: roi.height as usize, scale: roi.scale,
    }
}

/// Run the stock Sigmoid and linear Rec.2020 output suffix for the offscreen
/// Bayer checkpoint. Full has a unity finalscale and Fit scales at demosaic.
pub fn stock_output(
    history: &History,
    adapted: &[f32],
    full: bool,
    mut observe: impl FnMut(&str, &[f32]),
) -> Result<Vec<f32>, String> {
    let mut output = vec![0.0; adapted.len()];
    let samples = adapted.len() / 4;
    let mut mapped = false;
    for instance in history
        .order()
        .entries()
        .iter()
        .skip_while(|instance| instance.operation != "channelmixerrgb")
        .skip(1)
    {
        let state = history
            .effective(instance)
            .map_err(|error| error.to_string())?;
        if !state.enabled {
            continue;
        }
        match (instance.operation.as_str(), instance.priority) {
            ("sigmoid", 0) => {
                let params = sigmoid_params(&state.params)?;
                sigmoid::process(
                    &sigmoid::commit_params(&params),
                    adapted,
                    samples,
                    &mut output,
                );
                observe("sigmoid", &output);
                mapped = true;
            }
            ("finalscale", 0) if mapped => {
                if full {
                    // At unity finalscale copies all four working RGB words.
                    observe("finalscale", &output);
                }
            }
            ("colorout", 0) if mapped => {
                let mut lab = vec![0.0; adapted.len()];
                lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, &output, &mut lab);
                observe("working-to-lab", &lab);
                linear_rec2020_output(&lab, &mut output)?;
                observe("colorout", &output);
                return Ok(output);
            }
            (operation, priority) => {
                return Err(format!(
                    "unsupported stock suffix stage {operation}[{priority}]"
                ));
            }
        }
    }
    Err("missing stock sigmoid or colorout".into())
}

fn linear_rec2020_output(lab: &[f32], output: &mut [f32]) -> Result<(), String> {
    let piece = colorout::commit(
        colorout::ProfileType::LinRec2020,
        colorout::Intent::RelativeColorimetric,
    )
    .map_err(|error| error.to_string())?;
    colorout::process(&piece, lab, output, 4, lab.len() / 4)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub(super) fn sigmoid_params(bytes: &[u8]) -> Result<sigmoid::Params, String> {
    let bytes: &[u8; 56] = bytes
        .try_into()
        .map_err(|_| "invalid sigmoid v3 parameter size")?;
    let value = |offset| f32::from_bits(word(bytes, offset));
    Ok(sigmoid::Params {
        middle_grey_contrast: value(0),
        contrast_skewness: value(4),
        display_white_target: value(8),
        display_black_target: value(12),
        color_processing: word(bytes, 16) as i32,
        hue_preservation: value(20),
        red_inset: value(24),
        red_rotation: value(28),
        green_inset: value(32),
        green_rotation: value(36),
        blue_inset: value(40),
        blue_rotation: value(44),
        purity: value(48),
        base_primaries: word(bytes, 52) as i32,
    })
}
