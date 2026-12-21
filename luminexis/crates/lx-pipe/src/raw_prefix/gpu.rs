use std::borrow::Cow;

use lx_core::ImageF32;
use lx_history::{History, Instance};
use lx_op_demosaic_rcd as demosaic;

use crate::gpu::{GpuPipe, NativeOptions, Stage};

use super::{
    RawPixels, RawSource, color, commit_exposure, commit_rawprepare, commit_temperature,
    edit_params, highlights, late_white_balance, rawprepare, require_unblended, stock, word,
};

/// Offscreen GPU render of the supported Bayer histories. The CPU frames serve
/// as the reference for qualifying this route.
pub fn render_gpu(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<ImageF32, String> {
    let map_error = |error: crate::gpu::GpuError| error.to_string();
    let effective = |op| {
        history
            .effective(&Instance::base(op))
            .map_err(|e| e.to_string())
    };
    let input = &source.input;
    let pixels = match &input.pixels {
        RawPixels::MosaicU16(samples) => {
            Cow::Owned(samples.iter().map(|&v| f32::from(v)).collect())
        }
        RawPixels::MosaicF32(samples) => Cow::Borrowed(samples.as_slice()),
        _ => return Err("native GPU render requires a Bayer mosaic".into()),
    };
    if matches!(input.filters, 0 | 9) || source.metadata.four_bayer {
        return Err("native GPU render requires standard Bayer CFA".into());
    }
    let preparation = effective("rawprepare")?;
    let temperature = effective("temperature")?;
    let highlight = effective("highlights")?;
    let demo = effective("demosaic")?;
    if [
        preparation.enabled,
        temperature.enabled,
        highlight.enabled,
        demo.enabled,
    ]
    .contains(&false)
    {
        return Err("native GPU render requires the Bayer source stages".into());
    }
    let (raw, call) = commit_rawprepare(source, &preparation)?;
    let wb = commit_temperature(&temperature)?;
    let highlights_params = highlights::Params::from_bytes(&highlight.params)
        .ok_or("invalid highlights v4 parameters")?;
    if highlights_params.mode != highlights::mode::OPPOSED {
        return Err("native GPU Bayer history requires opposed highlights reconstruction".into());
    }
    let hl_commit = highlights::CommitCtx {
        rawprepare_supported: true,
        is_4bayer: false,
        linear: false,
        full_pipe: false,
        clipped_mask_display: false,
    };
    let (hl, _) = highlights::commit_params(&highlights_params, &hl_commit);
    let filters =
        rawprepare::shifted_filters(input.filters, raw.crop[0] as usize, raw.crop[1] as usize);
    let mut hl_context = highlights::Ctx::mosaic(filters);
    hl_context.full_pipe = false;
    hl_context.temperature_coeffs = wb.coeffs;
    hl_context.processed_maximum = wb.coeffs;
    hl_context.late_correction = wb.preset == lx_op_temperature::TEMP_PRESET_D65_LATE;
    if hl_context.late_correction {
        (hl_context.d65, hl_context.as_shot) = late_white_balance(source)?;
    }
    let demo =
        demosaic::Params::from_bytes(&demo.params).ok_or("invalid demosaic v6 parameters")?;
    if demo.demosaicing_method != demosaic::method::RCD {
        return Err("native GPU Bayer history requires RCD".into());
    }

    let scale = fit.map_or(1.0, |[w, h]| {
        (f64::from(w) / call.width as f64)
            .min(f64::from(h) / call.height as f64)
            .min(1.0)
    });
    let width = (scale * call.width as f64).floor() as i32;
    let height = (scale * call.height as f64).floor() as i32;
    if width <= 0 || height <= 0 {
        return Err("Fit bounds leave no pixels".into());
    }
    let scale = scale as f32;

    let (colorin, correction) = color::commit_colorin(source, history)?;
    if word(&effective("colorin")?.params, 528) != lx_op_colorin::ProfileKind::LinRec2020 as u32 {
        return Err("native GPU render requires a linear Rec.2020 working profile".into());
    }

    pipe.reset_native_history_controls();
    pipe.upload_native_raw(
        &pixels,
        &raw,
        &call,
        &rawprepare::Ctx::plain(),
        &wb,
        &hl,
        &hl_context,
        demosaic::processed_maximum(&hl_context.processed_maximum),
        NativeOptions::default(),
    )
    .map_err(map_error)?;
    pipe.set_native_demosaicing_method(demo.demosaicing_method)
        .map_err(map_error)?;
    if fit.is_some() {
        pipe.set_native_bayer_export_fit(lx_op_finalscale::Roi::new(0, 0, width, height, scale))
            .map_err(map_error)?;
    }
    let sigmoid = effective("sigmoid")?.enabled;
    if effective("filmicrgb")?.enabled && (sigmoid || effective("agx")?.enabled) {
        return Err("native GPU Filmic requires an exclusive tone mapper".into());
    }
    pipe.set_native_history_sigmoid(sigmoid);
    pipe.set_colorin_rec2020(&colorin, correction)
        .map_err(map_error)?;

    let mut exposure_layers = 0;
    let mut exposure_history = false;
    let mut previous = Stage::RawPrepare;
    let mut has_colorout = false;
    for instance in history.order().entries() {
        let op = instance.operation.as_str();
        let state = history.effective(instance).map_err(|e| e.to_string())?;
        // The export-type Develop pipe returns colorout before display diagnostics.
        if op == "colorout" {
            has_colorout = state.enabled;
            break;
        }
        if !state.enabled {
            continue;
        }
        let stage = Stage::NATIVE_ALL
            .into_iter()
            .find(|stage| stage.name() == op)
            .ok_or_else(|| format!("unsupported native GPU stage {op}"))?;
        if stage < previous {
            return Err(format!("{op} is out of order for the native GPU graph"));
        }
        previous = stage;
        if op == "exposure" {
            exposure_layers += 1;
            exposure_history |= instance.priority != 0 || word(&state.blend, 0) != 0;
            continue;
        }
        if instance.priority != 0 {
            return Err(format!(
                "unsupported native GPU stage {op}[{}]",
                instance.priority
            ));
        }
        require_unblended(&state, instance)?;
        match op {
            "rawprepare" | "temperature" | "highlights" | "demosaic" | "colorin" | "finalscale" => {
            }
            "flip" => {
                let params = lx_op_flip::Params::from_bytes(&state.params)
                    .ok_or("invalid flip parameters")?;
                if lx_op_flip::commit_params(&params, source.metadata.orientation).1 {
                    return Err("native GPU history Fit requires identity flip".into());
                }
            }
            "channelmixerrgb" => {
                let (params, context, profiles) =
                    color::commit_channel_context(source, history, instance)?;
                pipe.set_channelmixerrgb(&params, &context, &profiles)
                    .map_err(map_error)?;
            }
            "toneequal" => {
                let params = lx_op_toneequal::Params::from_bytes(&state.params)
                    .ok_or("invalid toneequal v2 parameters")?;
                pipe.set_toneequal_reference(&params, scale, Some(input.width.max(input.height)))
                    .map_err(map_error)?;
            }
            "colorequal" => pipe.set_colorequal_reference(
                &edit_params::color_equalizer(&state.params)?,
                &lx_op_colorequal::WORK_REC2020,
                scale,
            ),
            "colorbalancergb" => pipe.set_colorbalance(
                &edit_params::color_balance(&state.params)?,
                &lx_op_colorbalancergb::WorkProfile::linear_rec2020(),
            ),
            "basecurve" => pipe
                .set_basecurve_with_scale(&edit_params::basecurve(&state.params)?, scale, 1.0)
                .map_err(map_error)?,
            "rgbcurve" => {
                pipe.set_rgbcurve(&edit_params::rgbcurve(&state.params)?, &Default::default())
            }
            "sigmoid" => pipe.set_sigmoid(&lx_op_sigmoid::commit_params(&stock::sigmoid_params(
                &state.params,
            )?)),
            "agx" => pipe.set_agx(&edit_params::agx(&state.params)?, lx_op_agx::WORK_REC2020),
            "filmicrgb" => {
                let params = edit_params::filmic(&state.params)?;
                let profile = &lx_op_filmicrgb::color::LIN_REC2020;
                let context = lx_op_filmicrgb::pixels::Ctx {
                    roi_width: width as usize,
                    roi_height: height as usize,
                    roi_scale: scale,
                    iscale: 1.0,
                    buf_w: call.width as u32,
                    buf_h: call.height as u32,
                    fast_pipe: false,
                    work: Some(profile),
                    export: Some(profile),
                };
                pipe.set_filmic_with_context(&lx_op_filmicrgb::commit_params(&params), &context)
                    .map_err(map_error)?;
            }
            "shadhi" => {
                let params = lx_op_shadhi::params_from_history(5, &state.params)
                    .ok_or("invalid shadhi v5 parameters")?;
                pipe.set_native_shadhi(Some(&params), scale, 1.0)
                    .map_err(map_error)?;
            }
            _ => return Err(format!("unsupported native GPU stage {op}")),
        }
    }
    if !has_colorout {
        return Err("missing enabled native GPU colorout".into());
    }
    if exposure_layers > 1 || exposure_history {
        pipe.set_native_exposure_history(
            Some(history),
            lx_op_exposure::ImageBias {
                exposure_bias: Some(source.metadata.exposure_bias),
                highlight_preservation: source.metadata.highlight_preservation_ev,
            },
            Some(colorin.camera_to_lab()),
        )
        .map_err(map_error)?;
    } else if exposure_layers == 1 {
        pipe.set_exposure(&commit_exposure(source, &effective("exposure")?)?)
            .map_err(map_error)?;
    } else {
        pipe.set_exposure(&lx_op_exposure::Data::from_committed(
            0.0, 0.0, 50.0, -4.0, false,
        ))
        .map_err(map_error)?;
    }
    pipe.set_native_linear_output();
    pipe.run().map_err(map_error)?;
    pipe.read_native_linear_rec2020().map_err(map_error)
}
