//! CPU source stages for the native pixelpipe, through temperature at unit scale.
mod bayer;
pub use bayer::{CameraRgb, camera_rgb};

use lx_history::{History, Instance, ModuleDefaults};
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
        size: [u32; 2],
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
        let [width, height] = size;
        if width == 0 || height == 0 || width > self.width || height > self.height {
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
            context.d65 = normalize(d65);
            context.as_shot = normalize(as_shot.map(f64::from));
        }
        let input_roi = highlights::Roi::new(0, 0, self.width.into(), self.height.into());
        let output_roi = highlights::Roi::new(0, 0, width.into(), height.into());
        let mut output = vec![0.0; output_roi.samples()];
        highlights::opposed::process_opposed_single_thread_reference(
            &context,
            &input_roi,
            &self.pixels,
            &output_roi,
            &mut output,
            params.clip * highlights::CLIP_MAGICS[highlights::mode::OPPOSED as usize],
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
    let bytes: &[u8; 32] = state
        .params
        .as_slice()
        .try_into()
        .map_err(|_| "invalid rawprepare v2 parameter size")?;
    let params = rawprepare::Params {
        crop: std::array::from_fn(|i| word(bytes, i * 4)),
        black: std::array::from_fn(|i| {
            let offset = 16 + 2 * i;
            u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
        }),
        white: u16::from_le_bytes(bytes[24..26].try_into().unwrap()),
        flat_field: word(bytes, 28) as i32,
    };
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
    let width = extent(frame.width, left, right)?;
    let height = extent(frame.height, top, bottom)?;
    let data = rawprepare::commit_params(
        &params,
        frame.filters,
        source.metadata.hdr,
        [frame.width, frame.height],
        &[],
    );
    let origin = [left as usize, top as usize];
    let call = rawprepare::Call::new(
        width as usize,
        height as usize,
        frame.width as usize,
        origin,
    );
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

fn white_balance(state: &ModuleDefaults, frame: &mut RawPrefix) -> Result<(), String> {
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
    let data = temperature::commit_params(&params, state.enabled, state.hide_enable_button);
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

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
