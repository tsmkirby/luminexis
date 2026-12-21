use lx_core::ImageF32;
use lx_history::History;
use lx_op_colorout as colorout;
use lx_op_filmicrgb::color::LIN_REC2020;
use lx_op_sigmoid as sigmoid;

use super::{RawSource, camera_adaptation, camera_rgb, colorin_lab, expose, process, word};

/// Render the supported stock Bayer route for the offscreen app probe.
pub fn render_stock(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<ImageF32, String> {
    let input = process(source, history, |_, _| {})?;
    let mut camera = camera_rgb(
        source,
        history,
        input,
        fit,
        lx_op_finalscale::Interpolator::FRESH_CONFIG,
        |_| {},
    )?;
    expose(source, history, &mut camera, |_, _, _| {})?;
    let lab = colorin_lab(source, history, &camera)?;
    let roi = camera.roi;
    drop(camera);
    let adapted = camera_adaptation(source, history, &lab, |_| {})?;
    drop(lab);
    let output = stock_output(history, &adapted, fit.is_none(), |_, _| {})?;
    ImageF32::new(roi.width as u32, roi.height as u32, 4, output).map_err(|error| error.to_string())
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
                let bytes: &[u8; 56] = state
                    .params
                    .as_slice()
                    .try_into()
                    .map_err(|_| "invalid sigmoid v3 parameter size")?;
                let value = |offset| f32::from_bits(word(bytes, offset));
                let params = sigmoid::Params {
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
                };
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
                let piece = colorout::commit(
                    colorout::ProfileType::LinRec2020,
                    colorout::Intent::RelativeColorimetric,
                )
                .map_err(|error| error.to_string())?;
                colorout::process(&piece, &lab, &mut output, 4, samples)
                    .map_err(|error| error.to_string())?;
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
