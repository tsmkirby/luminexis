use lx_history::{History, Instance};
use lx_op_lens::{self as lens, LensCorrection, LensParams, Pipe, Roi, VignetteDisplay};

use super::{CameraRgb, RawSource, require_unblended};

pub(super) struct LensStage {
    pub data: LensCorrection,
    pub pipe: Pipe,
    pub input: Roi,
    pub output: Roi,
}

/// [`super::geometry::cropped_sensor`] as the demosaic sees it: a lens profile
/// reads a slightly different rectangle.
pub(super) fn cropped_mosaic(source: &RawSource, history: &History, prepared: [u32; 2]) -> Result<Option<Roi>, String> {
    let Some(sensor) = super::geometry::cropped_sensor(source, history, prepared)? else { return Ok(None) };
    let lens = LensStage::commit(source, history, prepared.map(|n| n as i32), sensor)?;
    Ok(Some(lens.map_or(sensor, |lens| lens.input)))
}

/// The committed lens correction of a photo, for placing mask shapes.
pub struct LensGeometry(LensStage);

impl LensGeometry {
    /// `None` while no lens correction is on. `size` is the picture before it.
    pub fn new(source: &RawSource, history: &History, size: [i32; 2]) -> Result<Option<Self>, String> {
        if history.lens_profile.is_some() && !history.lens_flags[0] && history.lens_flags[..3].contains(&true) {return Ok(None);}
        let whole = Roi::new(0, 0, size[0], size[1], 1.);
        Ok(LensStage::commit(source, history, size, whole)?.map(Self))
    }

    pub fn corrected(&self, point: [f32; 2]) -> [f32; 2] {
        let mut points = [point];
        self.0.data.distort_transform(self.0.pipe, &mut points);
        points[0]
    }

    /// Where a pixel of the corrected picture lies in the uncorrected one.
    pub fn uncorrected(&self, point: [f32; 2]) -> [f32; 2] {
        let mut points = [point];
        self.0.data.distort_backtransform(self.0.pipe, &mut points);
        points[0]
    }
}

impl LensStage {
    pub fn commit(
        source: &RawSource,
        history: &History,
        dimensions: [i32; 2],
        output: Roi,
    ) -> Result<Option<Self>, String> {
        let instance = Instance::base("lens");
        let state = history
            .effective(&instance)
            .map_err(|error| error.to_string())?;
        if !state.enabled {
            return Ok(None);
        }
        require_unblended(&state, &instance)?;
        let data = if let Some(profile) = calibration(source, history)? {
            let mut data = LensCorrection::default();
            data.lcp = Some(profile.prepare(dimensions));
            data
        } else {
            let (database, embedded) = source
                .lens_data
                .as_ref()
                .ok_or("enabled lens needs source calibration data")?;
            let params = LensParams::from_bytes(&state.params).ok_or("invalid lens parameters")?;
            let (_, data) = lx_camdata::lens::prepare(
                database,
                source.lens_image(dimensions),
                Some(&params),
                embedded.as_ref(),
            );
            data
        };
        let pipe = Pipe {
            dimensions,
            interpolation: lens::DEFAULT_WARP_INTERPOLATOR,
            monochrome: source.metadata.monochrome,
            mask_display: 0,
        };
        let mut input = data.modify_roi_in(pipe, output);
        if source.input.filters == 0 && (input.x, input.y) != (0, 0) {
            // Linear RAW (Canon sRAW) has no demosaic to cut a window for: its
            // loader only supplies pictures that start at the corner.
            let [w, h] = dimensions.map(|n| (n as f32 * output.scale).floor().max(1.) as i32);
            input = Roi::new(0, 0, w, h, output.scale);
        }
        Ok(Some(Self {
            data,
            pipe,
            input,
            output,
        }))
    }

    pub fn process(&mut self, camera: &mut CameraRgb) -> Result<(), String> {
        if camera.lens_done {
            return Ok(());
        }
        camera.lens_done = true;
        let roi = self.output;
        let mut shaded = LensCorrection::default();
        let data = if let Some(mut m) = self.data.lcp
            && m.vignette.is_some()
            && let Some(input) = std::sync::Arc::get_mut(&mut camera.pixels)
        {
            m.correct_input(self.input, input)
                .map_err(|err| format!("lens shading: {err:?}"))?;
            m.vignette = None;
            if !m.warps() && self.input == roi {
                return Ok(());
            }
            shaded.lcp = Some(m);
            &mut shaded
        } else {
            &mut self.data
        };
        let mut pixels = vec![0.0; roi.width as usize * roi.height as usize * 4];
        data.process(
            self.pipe,
            VignetteDisplay::default(),
            4,
            &camera.pixels,
            self.input,
            &mut pixels,
            roi,
        )
        .map_err(|error| format!("lens processing: {error:?}"))?;
        camera.roi = demosaic_roi(roi);
        camera.replace_pixels(pixels);
        Ok(())
    }
}

pub(super) fn demosaic_roi(roi: Roi) -> lx_op_demosaic_rcd::Roi {
    lx_op_demosaic_rcd::Roi {
        x: i64::from(roi.x),
        y: i64::from(roi.y),
        width: i64::from(roi.width),
        height: i64::from(roi.height),
        scale: roi.scale,
    }
}

pub(super) fn calibration(
    source: &RawSource,
    history: &History,
) -> Result<Option<lens::lcp::Calibration>, String> {
    let Some((_, profile)) = &history.lens_profile else {
        return Ok(None);
    };
    let [distortion,fringing,vignetting,_]=history.lens_flags;
    if !(distortion||fringing||vignetting) {return Ok(None);}
    let image = source.lens_image([0, 0]);
    let model = profile
        .model_at(
            image.focal.into(),
            image.aperture.into(),
            (image.focus_distance > 0.).then_some(image.focus_distance.into()),
        )
        .ok_or("no rectilinear lens calibration")?;
    let format = source.format_factor();
    let ratio = if format > 0. {
        f64::from(format) / profile.sensor_format_factor
    } else {
        1.
    };
    let plane = |m: lx_profiles::Optical| {
        let fallback = f64::from(image.focal) * profile.sensor_format_factor / 35.;
        lens::lcp::Plane {
            center: [m.image_x_center, m.image_y_center].map(|x| ((x - 0.5) * ratio) as f32),
            focal: [m.focal_length_x, m.focal_length_y]
                .map(|x| (if x > 0. { x } else { fallback } * ratio) as f32),
            radial: m.radial.map(|x| x as f32),
            tangent: m.tangential.map(|x| x as f32),
            scale: m.scale_factor as f32,
        }
    };
    // The green CA block is an alternative base, never a second distortion.
    let base = model
        .distortion
        .or_else(|| model.ca.map(|a| a[1]))
        .map(plane);
    Ok(Some(lens::lcp::Calibration {
        base: base.filter(|_|distortion),
        ca: model.ca.filter(|_| fringing && !image.monochrome).map(|a| a.map(plane)),
        vignette: model.vignette.filter(|_|vignetting).map(plane),
    }))
}
