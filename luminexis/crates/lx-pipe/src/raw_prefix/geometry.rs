use lx_history::{History, Instance, ModuleDefaults};
use lx_op_finalscale::{Interpolator, Roi};
use lx_op_flip as flip;
use lx_op_rotatepixels as rotate;

use super::{CameraRgb, RawSource, lens::demosaic_roi};

pub(super) fn flip_orientation(source: &RawSource, state: &ModuleDefaults) -> Result<Option<i32>, String> {
    let params = flip::Params::from_bytes(&state.params).ok_or("invalid flip parameters")?;
    let (data, enabled) = flip::commit_params(&params, source.metadata.orientation);
    Ok((state.enabled && enabled).then_some(data.orientation))
}

pub(super) struct Geometry {
    pub rotate: Option<rotate::Committed>,
    pub flip: Option<i32>,
    prepared: Roi,
    pub before_flip: Roi,
    pub after_flip: Roi,
    pub flip_dimensions: [i32; 2],
}

impl Geometry {
    pub fn commit(source: &RawSource, history: &History, [width, height]: [u32; 2]) -> Result<Self, String> {
        let state = |operation| history.effective(&Instance::base(operation)).map_err(|error| error.to_string());
        let prepared = Roi::new(0, 0, width as i32, height as i32, 1.0);
        let rotation = state("rotatepixels")?;
        let rotate = if rotation.enabled {
            let params = rotate::Params::from_bytes(rotation.params.try_into().map_err(|_| "invalid rotatepixels parameters")?);
            if state("lens")?.enabled {
                return Err("combined rotatepixels and lens geometry is unsupported".into());
            }
            if history.order().position(&Instance::base("rotatepixels"))
                > history.order().position(&Instance::base("flip"))
            {
                return Err("rotatepixels must precede flip in native CPU geometry".into());
            }
            Some(rotate::commit_params(params, true))
        } else {
            None
        };
        let flip = flip_orientation(source, &state("flip")?)?;
        let before_flip = rotate.map_or(prepared, |data| {
            data.modify_roi_out(prepared, 1.0, Interpolator::FRESH_CONFIG)
        });
        let after_flip = flip.map_or(before_flip, |orientation| {
            flip_roi(flip::modify_roi_out(orientation, &as_flip_roi(before_flip)))
        });
        if after_flip.width <= 0 || after_flip.height <= 0 {
            return Err("native geometry leaves no pixels".into());
        }
        let flip_dimensions = [before_flip.width, before_flip.height];
        Ok(Self { rotate, flip, prepared, before_flip, after_flip, flip_dimensions })
    }

    pub fn plan(mut self, output: Roi) -> (Self, Roi) {
        let input = self.flip.map_or(output, |orientation| {
            flip_roi(flip::modify_roi_in(
                orientation, self.after_flip.width, self.after_flip.height, &as_flip_roi(output),
            ))
        });
        self.before_flip = input;
        self.after_flip = output;
        let source = self.rotate.map_or(input, |data| {
            data.modify_roi_in(input, self.prepared, 1.0, Interpolator::FRESH_CONFIG)
        });
        (self, source)
    }

    pub fn process(&self, instance: &Instance, frame: &mut CameraRgb) -> Result<bool, String> {
        let input = Roi::new(
            frame.roi.x as i32, frame.roi.y as i32, frame.roi.width as i32,
            frame.roi.height as i32, frame.roi.scale,
        );
        if instance.operation == "rotatepixels" && let Some(data) = self.rotate {
            let output = self.before_flip;
            let mut pixels = vec![0.0; output.width as usize * output.height as usize * 4];
            data.process(&frame.pixels, &mut pixels, input, output, 1.0, Interpolator::FRESH_CONFIG)
                .map_err(|error| format!("rotatepixels: {error:?}"))?;
            frame.roi = demosaic_roi(output);
            frame.pixels = pixels;
            return Ok(true);
        }
        if instance.operation == "flip" && let Some(orientation) = self.flip {
            let mut pixels = vec![0.0; frame.pixels.len()];
            flip::process(
                orientation, flip::Rect::new(input.width, input.height), 4, &frame.pixels, &mut pixels,
            ).map_err(|error| format!("flip: {error:?}"))?;
            frame.roi = demosaic_roi(self.after_flip);
            frame.pixels = pixels;
            return Ok(true);
        }
        Ok(false)
    }
}

fn as_flip_roi(roi: Roi) -> flip::Roi {
    flip::Roi::with_scale(roi.x, roi.y, roi.width, roi.height, roi.scale)
}

fn flip_roi(roi: flip::Roi) -> Roi {
    Roi::new(roi.x, roi.y, roi.width, roi.height, roi.scale)
}
