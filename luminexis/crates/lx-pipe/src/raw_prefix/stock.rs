use lx_core::ImageF32;
use lx_history::{History, Instance};
use lx_op_colorout as colorout;
use lx_op_filmicrgb::color::LIN_REC2020;
use lx_op_finalscale::{self as finalscale, Interpolator, Roi, Sampling};
use lx_op_sigmoid as sigmoid;

use super::{
    FrameDimensions, RawSource,
    bayer::{camera_rgb_roi, fit_roi},
    color::lab_to_working,
    color::mix_channels,
    colorin_lab, edit_params,
    lens::{LensStage, demosaic_roi},
    pre_colorin, process, require_unblended, word,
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

/// Render with an observer for the packed color stages in history order.
pub fn render_stages(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    observe: impl FnMut(&str, &[f32]),
) -> Result<ImageF32, String> {
    render(source, history, fit, None, observe)
}

/// Evaluate the high-quality export graph through the Lab input to colorout.
/// The caller supplies the export dimensions and scale from the processed extent.
pub fn render_export_lab(
    source: &RawSource,
    history: &History,
    output_roi: impl Fn(u32, u32) -> Result<Roi, String>,
) -> Result<ImageF32, String> {
    render(source, history, None, Some(&output_roi), |_, _| {})
}

fn render(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    export_roi: Option<&dyn Fn(u32, u32) -> Result<Roi, String>>,
    mut observe: impl FnMut(&str, &[f32]),
) -> Result<ImageF32, String> {
    let input = process(source, history, |name, frame| observe(name, &frame.pixels))?;
    // dt_dev_pixelpipe_create_nodes uses the original pipe input extent for
    // piece->iwidth/iheight, before rawprepare removes the sensor margins.
    let dimensions = FrameDimensions {
        sensor: (
            i64::from(source.input.width),
            i64::from(source.input.height),
        ),
        prepared: [input.width, input.height],
    };
    let [prepared_width, prepared_height] = dimensions.prepared;
    let export_destination = export_roi
        .map(|size| size(prepared_width, prepared_height))
        .transpose()?;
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
            buf_in_w: prepared_width as i32,
            buf_in_h: prepared_height as i32,
            process_cl_ready: false,
        };
        let mut requested = finalscale::modify_roi_in(&destination, &context).roi;
        requested.width = requested.width.min(context.buf_in_w);
        requested.height = requested.height.min(context.buf_in_h);
        demosaic_roi(requested)
    } else {
        fit_roi(dimensions.prepared, fit)?
    };
    let mut lens = LensStage::commit(
        source,
        history,
        dimensions.prepared.map(|n| n as i32),
        Roi::new(
            output.x as i32,
            output.y as i32,
            output.width as i32,
            output.height as i32,
            output.scale,
        ),
    )?;
    let mut camera = camera_rgb_roi(
        source,
        history,
        input,
        lens.as_ref()
            .map_or(output, |lens| demosaic_roi(lens.input)),
        if export_roi.is_some() { EXPORT_REFERENCE_WORKERS } else { 1 },
        lx_op_finalscale::Interpolator::FRESH_CONFIG,
        |frame| observe("highlights", &frame.pixels),
        |_, _| {},
    )?;
    observe("demosaic", &camera.pixels);
    if let Some(lens) = &mut lens {
        lens.process(&mut camera)?;
        observe("lens", &camera.pixels);
    }
    pre_colorin(
        source,
        history,
        &mut camera,
        Some(dimensions),
        lens.as_ref(),
        export_roi.is_some(),
        |_, _, _| {},
        |name, frame| {
            observe(name, &frame.pixels);
        },
    )?;
    let mut pixels = colorin_lab(source, history, &camera)?;
    observe("colorin", &pixels);
    let roi = camera.roi;
    drop(camera);

    let colorin = history
        .effective(&Instance::base("colorin"))
        .map_err(|e| e.to_string())?;
    if word(&colorin.params, 528) != lx_op_colorin::ProfileKind::LinRec2020 as u32 {
        return Err("native color suffix requires linear Rec.2020".into());
    }

    let mut width = roi.width as usize;
    let mut height = roi.height as usize;
    let mut samples = width * height;
    let mut in_lab = true;
    let mut output = Vec::new();
    for instance in history
        .order()
        .entries()
        .iter()
        .skip_while(|instance| instance.operation != "colorin")
        .skip(1)
    {
        let state = history.effective(instance).map_err(|e| e.to_string())?;
        if !state.enabled {
            continue;
        }
        let operation = instance.operation.as_str();
        require_unblended(&state, instance)?;
        let needs_lab = match operation {
            "finalscale" if fit.is_some() => continue,
            "finalscale" => false,
            "sharpen" | "shadhi" | "colorout" => true,
            "channelmixerrgb" | "colorbalancergb" | "colorequal" | "sigmoid" | "agx"
            | "rgbcurve" | "basecurve" | "filmicrgb" => false,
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
                if export_roi.is_some() {
                    if export_destination.is_some_and(|roi| {
                        [width, height] != [roi.width as usize, roi.height as usize]
                    }) {
                        return Err("native export did not reach finalscale before colorout".into());
                    }
                    return ImageF32::new(width as u32, height as u32, 4, pixels)
                        .map_err(|error| error.to_string());
                }
                linear_rec2020_output(&pixels, &mut output)?;
                observe(operation, &output);
                return ImageF32::new(width as u32, height as u32, 4, output)
                    .map_err(|error| error.to_string());
            }
            _ => unreachable!(),
        }
        std::mem::swap(&mut pixels, &mut output);
        observe(operation, &pixels);
    }
    Err("missing native colorout".into())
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
