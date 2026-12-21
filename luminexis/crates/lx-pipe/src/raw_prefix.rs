//! CPU source stages for the native pixelpipe, through the camera RGB boundary.
mod bayer;
mod color;
mod edit_params;
mod gpu;
mod lens;
mod stock;
pub use bayer::{CameraRgb, camera_rgb, camera_rgb_stages};
pub use color::{camera_adaptation, colorin_lab};
pub use gpu::{NativeGpuSession, mixer_analysis_settings, prepare_gpu, render_gpu};
pub use stock::{render_export_lab, render_stages, render_stock, stock_output};

use crate::masks::{
    MaskGeometry, MaskStage,
    history::{BlendStage, HistoryMasks},
};
use lx_blend::{Roi as MaskRoi, rgb_mask::RgbMaskSpace};
use lx_history::{BlendParams, History, Instance, ModuleDefaults};
use lx_op_exposure as exposure;
use lx_op_highlights as highlights;
use lx_op_rawprepare as rawprepare;
use lx_op_temperature as temperature;

use crate::raw_input::{RawPixels, RawSource};

#[cfg(windows)]
#[link(name = "ucrt")]
unsafe extern "C" {
    #[link_name = "cbrtf"]
    fn ucrt_cbrtf(x: f32) -> f32;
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
    pub pixels: Vec<f32>,
}

impl RawPrefix {
    /// Run the base inpaint-opposed instance at the mosaic boundary. The
    /// caller supplies the size requested by demosaic in sensor coordinates.
    fn recover_opposed(
        &mut self,
        source: &RawSource,
        history: &History,
        roi: &lx_op_demosaic_rcd::Roi,
        reference_workers: usize,
    ) -> Result<bool, String> {
        if !cfg!(windows) {
            return Err("inpaint-opposed reference requires Windows UCRT cbrtf".into());
        }
        let state = history
            .effective(&Instance::base("highlights"))
            .map_err(|error| error.to_string())?;
        if !state.enabled {
            return Ok(false);
        }
        let params = highlights::Params::from_bytes(&state.params)
            .ok_or("invalid highlights v4 parameter size")?;
        if params.mode != highlights::mode::OPPOSED
            || self.filters == 0
            || source.metadata.four_bayer
            || !source.metadata.raw_prepare
        {
            return Err("single-thread reference recovery requires mosaic inpaint opposed".into());
        }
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
        highlights::opposed::process_opposed_reference(
            &context,
            &input_roi,
            &self.pixels,
            &output_roi,
            &mut output,
            params.clip * highlights::CLIP_MAGICS[highlights::mode::OPPOSED as usize],
            reference_workers,
            |x| {
                // libhighlights.dll imports cbrtf from the UCRT math API.
                #[cfg(windows)]
                unsafe {
                    ucrt_cbrtf(x)
                }
                #[cfg(not(windows))]
                highlights::cbrtf(x)
            },
        )
        .map_err(|error| error.to_string())?;
        self.width = width;
        self.height = height;
        self.pixels = output;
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
        pixels: Vec::new(),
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
        frame.pixels = match &source.input.pixels {
            RawPixels::MosaicF32(samples) | RawPixels::LinearRgba(samples) => samples.clone(),
            RawPixels::MosaicU16(_) => return Err("uint16 input requires rawprepare".into()),
        };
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
    let (data, call) = commit_rawprepare(source, state)?;
    let width = call.width as u32;
    let height = call.height as u32;
    let origin = call.crop_origin;
    let pixels = match &source.input.pixels {
        RawPixels::MosaicU16(samples) => rawprepare::Src::U16(samples),
        RawPixels::MosaicF32(samples) | RawPixels::LinearRgba(samples) => {
            rawprepare::Src::F32(samples)
        }
    };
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
    frame.pixels = output;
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
    let mut output = vec![0.0; frame.pixels.len()];
    temperature::process(
        &data,
        frame.filters,
        cfa.unwrap_or(&[0; 36]),
        frame.width as usize,
        &frame.pixels,
        &mut output,
    );
    for (maximum, coefficient) in frame.processed_maximum.iter_mut().zip(data.coeffs) {
        *maximum *= coefficient;
    }
    frame.temperature = Some(data);
    frame.pixels = output;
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
    let as_shot = image
        .camera_white_balance
        .filter(|wb| wb[..3].iter().all(|value| value.is_normal()))
        .ok_or("missing as-shot white balance multipliers")?;
    let normalize = |[r, g, b, fourth]: [f64; 4]| [r / g, 1.0, b / g, fourth / g];
    Ok((normalize(d65), normalize(as_shot.map(f64::from))))
}

/// Run enabled exposure instances between the Bayer checkpoint and colorin.
/// The offscreen Develop route uses the source's import bias.
pub fn expose(
    source: &RawSource,
    history: &History,
    frame: &mut CameraRgb,
    observe: impl FnMut(&Instance, &exposure::Data, &CameraRgb),
) -> Result<(), String> {
    pre_colorin(source, history, frame, None, None, false, observe, |_, _| {})
}

#[derive(Clone, Copy)]
struct FrameDimensions {
    sensor: (i64, i64),
    prepared: [u32; 2],
}

fn pre_colorin(
    source: &RawSource,
    history: &History,
    frame: &mut CameraRgb,
    dimensions: Option<FrameDimensions>,
    lens: Option<&lens::LensStage>,
    export: bool,
    mut observe_exposure: impl FnMut(&Instance, &exposure::Data, &CameraRgb),
    mut observe: impl FnMut(&str, &CameraRgb),
) -> Result<(), String> {
    let mut output = Vec::new();
    let instances = history
        .order()
        .entries()
        .iter()
        .skip_while(|instance| instance.operation != "demosaic")
        .skip(1)
        .take_while(|instance| instance.operation != "colorin");
    let mut exposure_instances = Vec::new();
    let mut needs_masks = false;
    for instance in instances
        .clone()
        .filter(|instance| instance.operation == "exposure")
    {
        let state = history
            .effective(instance)
            .map_err(|error| error.to_string())?;
        if state.enabled {
            let blend = history
                .blend_params(instance)
                .map_err(|error| error.to_string())?;
            if blend.mask_mode & BlendParams::UNIFORM != 0 {
                if !matches!(blend.space, 3 | 4)
                    || blend
                        .raster_source
                        .as_ref()
                        .is_some_and(|source| source.operation != "exposure")
                {
                    return Err(
                        "CPU exposure mask needs RGB blending and an exposure raster producer"
                            .into(),
                    );
                }
                needs_masks = true;
            }
            exposure_instances.push(instance.clone());
        }
    }
    let roi = MaskRoi {
        x: frame.roi.x as i32,
        y: frame.roi.y as i32,
        width: frame.roi.width as usize,
        height: frame.roi.height as usize,
        scale: frame.roi.scale,
    };
    let mut stages = Vec::new();
    let mut masks = None;
    let mut camera_profile = None;
    if needs_masks {
        let dimensions = dimensions.ok_or("exposure masks require original frame dimensions")?;
        let id = Instance::base("rawprepare");
        let raw = history.effective(&id).map_err(|error| error.to_string())?;
        let [left, top, ..] = rawprepare_params(&raw)?.crop;
        exposure_instances.insert(0, id);
        stages.push(MaskStage {
            instance: 0,
            active: raw.enabled,
            writes_raster: false,
            input: roi,
            output: roi,
            geometry: MaskGeometry::RawPrepare { left, top },
        });
        if let Some(lens) = lens {
            exposure_instances.insert(stages.len(), Instance::base("lens"));
            stages.push(MaskStage {
                instance: stages.len() as u64,
                active: true,
                writes_raster: false,
                input: MaskRoi {
                    x: lens.input.x,
                    y: lens.input.y,
                    width: lens.input.width as usize,
                    height: lens.input.height as usize,
                    scale: lens.input.scale,
                },
                output: roi,
                geometry: MaskGeometry::Lens { data: &lens.data, pipe: lens.pipe },
            });
        }
        let geometry_count = stages.len();
        stages.extend(
            exposure_instances
                .iter()
                .enumerate()
                .skip(geometry_count)
                .map(|(i, _)| MaskStage {
                    instance: i as u64,
                    active: true,
                    writes_raster: true,
                    input: roi,
                    output: roi,
                    geometry: MaskGeometry::None,
                }),
        );
        masks = Some(
            HistoryMasks::new(
                history,
                [dimensions.sensor.0 as u32, dimensions.sensor.1 as u32],
                &stages,
                &exposure_instances,
            )
            .map_err(|error| error.to_string())?,
        );
        let (piece, _) = color::commit_colorin(source, history)?;
        camera_profile = Some(lx_blend::mask_profile::MaskProfile::new(
            piece.camera_to_lab(),
            [None; 3],
        ));
    }
    for instance in instances {
        let state = history
            .effective(instance)
            .map_err(|error| error.to_string())?;
        if !state.enabled {
            continue;
        }
        if instance.operation == "lens" && instance.priority == 0 && lens.is_some() {
            continue;
        }
        if instance.operation == "flip" {
            let params = lx_op_flip::Params::from_bytes(&state.params)
                .ok_or("invalid flip parameter size")?;
            let (_, enabled) = lx_op_flip::commit_params(&params, source.metadata.orientation);
            if !enabled {
                continue;
            }
        }
        if instance.operation == "toneequal" {
            require_unblended(&state, instance)?;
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
            std::mem::swap(&mut output, &mut frame.pixels);
            observe("toneequal", frame);
            continue;
        }
        if instance.operation != "exposure" {
            return Err(format!(
                "unsupported pre-colorin stage {}",
                instance.operation
            ));
        }
        let highlight_preservation = source.metadata.highlight_preservation_ev;
        let data = commit_exposure_with_highlight_bias(
            source,
            &state,
            if export {
                source.export_highlight_bias(highlight_preservation)
            } else {
                highlight_preservation
            },
        )?;
        output.resize(frame.pixels.len(), 0.0);
        exposure::process(&data, &frame.pixels, frame.roi.samples(), 4, &mut output);
        if let Some(masks) = &mut masks {
            masks
                .apply(
                    instance,
                    BlendStage {
                        input: &frame.pixels,
                        output: &mut output,
                        input_scale: 1.0,
                        scene: RgbMaskSpace::Scene(camera_profile.as_ref()),
                        display: RgbMaskSpace::Display(None),
                        details: None,
                    },
                )
                .map_err(|error| error.to_string())?;
        }
        std::mem::swap(&mut output, &mut frame.pixels);
        observe_exposure(instance, &data, frame);
        observe("exposure", frame);
    }
    Ok(())
}

fn commit_exposure(source: &RawSource, state: &ModuleDefaults) -> Result<exposure::Data, String> {
    commit_exposure_with_highlight_bias(source, state, source.metadata.highlight_preservation_ev)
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
