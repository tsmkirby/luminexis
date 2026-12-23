use lx_history::{History, Instance};
use lx_op_lens::{self as lens, LensCorrection, LensParams, Pipe, Roi, VignetteDisplay};

use super::{CameraRgb, RawSource, require_unblended};

pub(super) struct LensStage {
    pub data: LensCorrection,
    pub pipe: Pipe,
    pub input: Roi,
    pub output: Roi,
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
        let pipe = Pipe {
            dimensions,
            interpolation: lens::DEFAULT_WARP_INTERPOLATOR,
            monochrome: source.metadata.monochrome,
            mask_display: 0,
        };
        let input = data.modify_roi_in(pipe, output);
        Ok(Some(Self {
            data,
            pipe,
            input,
            output,
        }))
    }

    pub fn process(&mut self, camera: &mut CameraRgb) -> Result<(), String> {
        let roi = self.output;
        let mut pixels = vec![0.0; roi.width as usize * roi.height as usize * 4];
        self.data
            .process(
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
