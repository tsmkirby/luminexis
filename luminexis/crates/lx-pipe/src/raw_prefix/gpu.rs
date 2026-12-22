use std::path::PathBuf;
use std::sync::Arc;

use lx_core::ImageF32;
use lx_history::{History, Instance, IopOrder, ModuleDefaults, StoredForm};
use lx_op_demosaic_rcd as demosaic;

use crate::gpu::{GpuPipe, NativeOptions, Stage};

use super::{
    RawPixels, RawSource, color, commit_exposure, commit_rawprepare, commit_temperature,
    edit_params, highlights, late_white_balance, rawprepare, require_unblended, stock, word,
};

/// Native rendering state scoped to one decoded source. The most recent Fit
/// stays available to callers without another upload, dispatch or readback.
pub struct NativeGpuSession<'a> {
    pipe: &'a mut GpuPipe,
    source: &'a RawSource,
    cache: NativeGpuSourceCache,
}

/// Retained Fit pixels and mosaic upload for one source on one GPU pipe.
#[derive(Default)]
pub struct NativeGpuSourceCache {
    fit: Option<(FitKey, Arc<ImageF32>)>,
    mosaic: Option<wgpu::Buffer>,
}

#[derive(PartialEq, Eq)]
struct FitKey {
    bounds: [u32; 2],
    order: IopOrder,
    modules: Vec<ModuleDefaults>,
    forms: Vec<StoredForm>,
    gpu_masks: bool,
}

impl<'a> NativeGpuSession<'a> {
    pub fn new(pipe: &'a mut GpuPipe, source: &'a RawSource) -> Self {
        pipe.set_native_stage_trace(None);
        Self { pipe, source, cache: NativeGpuSourceCache::default() }
    }

    /// Full renders and stage traces evaluate the graph directly. A stage trace
    /// always captures the requested execution, even when a Fit is cached.
    pub fn render(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        trace: Option<PathBuf>,
    ) -> Result<ImageF32, String> {
        self.render_shared(history, fit, trace).map(Arc::unwrap_or_clone)
    }

    /// Share an immutable returned Fit frame with the caller and its cache.
    pub fn render_shared(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        trace: Option<PathBuf>,
    ) -> Result<Arc<ImageF32>, String> {
        self.cache.render_shared(self.pipe, self.source, history, fit, trace)
    }
}

impl NativeGpuSourceCache {
    pub fn render_shared(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        fit: Option<[u32; 2]>,
        trace: Option<PathBuf>,
    ) -> Result<Arc<ImageF32>, String> {
        self.render(pipe, source, history, fit, trace, false)
    }

    /// Render drawn exposure instances with resident GPU coverage and blending.
    /// Histories outside this graph return an error so the caller can select its
    /// usual native render path.
    pub fn render_shared_drawn(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        fit: Option<[u32; 2]>,
    ) -> Result<Arc<ImageF32>, String> {
        self.render(pipe, source, history, fit, None, true)
    }

    fn render(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        fit: Option<[u32; 2]>,
        trace: Option<PathBuf>,
        gpu_masks: bool,
    ) -> Result<Arc<ImageF32>, String> {
        let Some(bounds) = fit.filter(|_| trace.is_none()) else {
            pipe.set_native_stage_trace(trace);
            let result = render_gpu_with_mosaic(pipe, source, history, fit, Some(&mut self.mosaic), gpu_masks);
            pipe.set_native_stage_trace(None);
            return result.map(Arc::new);
        };
        let order = history.order();
        let modules = order
            .entries()
            .iter()
            .map(|instance| history.effective(instance).map_err(|error| error.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let key = FitKey {
            bounds,
            order: order.clone(),
            modules,
            forms: history.active_forms().to_vec(),
            gpu_masks,
        };
        if let Some((cached_key, image)) = &self.fit {
            if *cached_key == key {
                return Ok(image.clone());
            }
        }
        let image = Arc::new(render_gpu_with_mosaic(pipe, source, history, fit, Some(&mut self.mosaic), gpu_masks)?);
        self.fit = Some((key, image.clone()));
        Ok(image)
    }
}

/// Parameters of the Sigmoid analysis replay after the pre-mixer checkpoint.
pub fn mixer_analysis_settings(
    history: &History,
) -> Result<(crate::gpu::AnalysisMixerParams, lx_op_sigmoid::Data), String> {
    let effective = |name| {
        history
            .effective(&Instance::base(name))
            .map_err(|e| e.to_string())
    };
    let sigmoid = effective("sigmoid")?;
    if !sigmoid.enabled {
        return Err("Mixer Auto requires Sigmoid".into());
    }
    for name in [
        "agx",
        "filmicrgb",
        "basecurve",
        "rgbcurve",
        "colorbalancergb",
        "shadhi",
    ] {
        if effective(name)?.enabled {
            return Err(format!("Mixer Auto cannot replay active {name}"));
        }
    }
    let mixer = effective("colorequal")?;
    Ok((
        edit_params::color_equalizer(&mixer.params)?,
        lx_op_sigmoid::commit_params(&stock::sigmoid_params(&sigmoid.params)?),
    ))
}

/// Offscreen GPU render of the supported Bayer histories. The CPU frames serve
/// as the reference for qualifying this route.
pub fn render_gpu(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<ImageF32, String> {
    render_gpu_with_mosaic(pipe, source, history, fit, None, false)
}

fn render_gpu_with_mosaic(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    mosaic: Option<&mut Option<wgpu::Buffer>>,
    gpu_masks: bool,
) -> Result<ImageF32, String> {
    let prepare = std::time::Instant::now();
    prepare_gpu_with_mosaic(pipe, source, history, fit, mosaic, gpu_masks)?;
    let commit = prepare.elapsed();
    let report = pipe.run().map_err(|error| error.to_string())?;
    let readback = std::time::Instant::now();
    let result = pipe.read_native_linear_rec2020().map_err(|error| error.to_string());
    if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
        eprintln!("native graph commit/upload {commit:?}, run {:?}, stages {:?}, colorout/readback {:?}", report.wall, report.stage_gpu, readback.elapsed());
    }
    result
}

/// Commit the native Bayer graph for an explicit history and Fit request.
/// The same prepared graph can render a frame or capture the pre-mixer input.
pub fn prepare_gpu(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<(), String> {
    prepare_gpu_with_mosaic(pipe, source, history, fit, None, false)
}

fn prepare_gpu_with_mosaic(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    mosaic: Option<&mut Option<wgpu::Buffer>>,
    gpu_masks: bool,
) -> Result<(), String> {
    let map_error = |error: crate::gpu::GpuError| error.to_string();
    let effective = |op| {
        history
            .effective(&Instance::base(op))
            .map_err(|e| e.to_string())
    };
    let input = &source.input;
    let pixels = match &input.pixels {
        RawPixels::MosaicU16(samples) => rawprepare::Src::U16(samples),
        RawPixels::MosaicF32(samples) => rawprepare::Src::F32(samples),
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

    let output = super::bayer::fit_roi([call.width as u32, call.height as u32], fit)?;
    let (width, height, scale) = (output.width as i32, output.height as i32, output.scale);

    let (colorin, correction) = color::commit_colorin(source, history)?;
    if word(&effective("colorin")?.params, 528) != lx_op_colorin::ProfileKind::LinRec2020 as u32 {
        return Err("native GPU render requires a linear Rec.2020 working profile".into());
    }

    pipe.reset_native_history_controls();
    pipe.upload_native_raw_samples(
        pixels,
        &raw,
        &call,
        &rawprepare::Ctx::plain(),
        &wb,
        &hl,
        &hl_context,
        demosaic::processed_maximum(&hl_context.processed_maximum),
        NativeOptions::default(),
        mosaic,
    )
    .map_err(map_error)?;
    pipe.set_native_highlights_reference_order();
    pipe.set_native_demosaicing_method(demo.demosaicing_method)
        .map_err(map_error)?;
    if fit.is_some() || effective("lens")?.enabled {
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
            "lens" => {
                let (database, embedded) = source
                    .lens_data
                    .as_ref()
                    .ok_or("enabled lens needs source calibration data")?;
                pipe.set_native_lens_metadata(
                    database.clone(),
                    source.lens_image([0, 0]),
                    embedded.clone(),
                )
                .map_err(map_error)?;
                pipe.set_native_lens_module(
                    Some((lx_op_lens::MODULE_VERSION, &state.params)),
                    true,
                )
                .map_err(map_error)?;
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
        let bias = lx_op_exposure::ImageBias {
            exposure_bias: Some(source.metadata.exposure_bias),
            highlight_preservation: source.metadata.highlight_preservation_ev,
        };
        let roi = lx_blend::Roi {
            x: 0, y: 0, width: width as usize, height: height as usize, scale,
        };
        if gpu_masks {
            if effective("lens")?.enabled || !pipe.try_set_grouped_exposures(
                history, bias, [input.width, input.height], raw.crop, roi,
            ).map_err(map_error)? {
                return Err("unsupported drawn exposure history for the native GPU graph".into());
            }
        } else {
            pipe.set_native_exposure_history(Some(history), bias, Some(colorin.camera_to_lab()))
                .map_err(map_error)?;
        }
    } else if exposure_layers == 1 {
        pipe.set_exposure(&commit_exposure(source, &effective("exposure")?)?)
            .map_err(map_error)?;
    } else {
        pipe.set_exposure(&lx_op_exposure::Data::from_committed(
            0.0, 0.0, 50.0, -4.0, false,
        ))
        .map_err(map_error)?;
    }
    if gpu_masks && fit.is_some() && !effective("lens")?.enabled {
        pipe.retain_grouped_camera([preparation, temperature, highlight, effective("demosaic")?]);
    }
    pipe.set_native_linear_output(fit.is_some());
    Ok(())
}
