use lx_history::{History, Instance, ModuleDefaults};
use lx_op_crop as crop;
use lx_op_finalscale::{Interpolator, Roi};
use lx_op_flip as flip;
use lx_op_rotatepixels as rotate;

use super::{CameraRgb, RawSource, lens::demosaic_roi};

/// Apply an on-screen mirror followed by clockwise quarter-turns to the camera orientation.
pub fn compose_orientation(camera_orientation: i32, quarter_turns: u8, mirror: bool) -> i32 {
    use flip::orientation::*;
    let camera = flip::image_orientation(camera_orientation);
    let mirrored = if mirror {
        flip::merge_two_orientations(FLIP_HORIZONTALLY, camera)
    } else {
        camera
    };
    let turn = [NONE, ROTATE_CW_90_DEG, ROTATE_180_DEG, ROTATE_CCW_90_DEG];
    flip::merge_two_orientations(turn[usize::from(quarter_turns % 4)], mirrored)
}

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
    pub after_crop: Roi,
    pub flip_dimensions: [i32; 2],
    pub crop: Option<(crop::Data, crop::Pipe)>,
}

impl Geometry {
    pub fn commit(source: &RawSource, history: &History, [width, height]: [u32; 2], export: bool) -> Result<Self, String> {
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
        let crop_state = state("crop")?;
        let crop = if crop_state.enabled {
            let params = crop::Params::from_bytes(&crop_state.params).ok_or("invalid crop parameters")?;
            let pipe = crop::Pipe::from_bits(if export { 1 } else { 2 });
            let (data, _) = crop::commit_params(&params, &crop::CommitCtx {
                has_focus: false,
                pipe,
                sensor_ratio: crop::sensor_ratio(prepared.width, prepared.height),
            });
            Some((data, pipe))
        } else {
            None
        };
        let after_crop = crop.map_or(after_flip, |(data, pipe)| {
            let out = crop::modify_roi_out(&data, &as_crop_roi(after_flip), pipe);
            // The output coordinate system starts at the crop's top-left.
            Roi::new(0, 0, out.width, out.height, out.scale)
        });
        Ok(Self { rotate, flip, prepared, before_flip, after_flip, after_crop, flip_dimensions, crop })
    }

    pub fn plan(mut self, output: Roi) -> (Self, Roi) {
        let after_flip = self.crop.map_or(output, |(data, _)| {
            let roi = crop::modify_roi_in(&data, self.after_flip.width, self.after_flip.height, &as_crop_roi(output));
            Roi::new(roi.x, roi.y, roi.width, roi.height, roi.scale)
        });
        let input = self.flip.map_or(after_flip, |orientation| {
            flip_roi(flip::modify_roi_in(
                orientation, self.after_flip.width, self.after_flip.height, &as_flip_roi(after_flip),
            ))
        });
        self.before_flip = input;
        self.after_flip = after_flip;
        self.after_crop = output;
        let source = self.rotate.map_or(input, |data| {
            data.modify_roi_in(input, self.prepared, 1.0, Interpolator::FRESH_CONFIG)
        });
        (self, source)
    }

    pub fn process(&self, instance: &Instance, frame: &mut CameraRgb) -> Result<bool, String> {
        if instance.priority != 0 {
            return Ok(false);
        }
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
            frame.replace_pixels(pixels);
            return Ok(true);
        }
        if instance.operation == "flip" && let Some(orientation) = self.flip {
            let mut pixels = vec![0.0; frame.pixels.len()];
            flip::process(
                orientation, flip::Rect::new(input.width, input.height), 4, &frame.pixels, &mut pixels,
            ).map_err(|error| format!("flip: {error:?}"))?;
            frame.roi = demosaic_roi(self.after_flip);
            frame.replace_pixels(pixels);
            return Ok(true);
        }
        if instance.operation == "crop" && self.crop.is_some() {
            let output = self.after_crop;
            let mut pixels = vec![0.0; output.width as usize * output.height as usize * 4];
            crop::process(&frame.pixels, &as_crop_roi(input), &mut pixels, &as_crop_roi(output))
                .map_err(|error| error.to_string())?;
            frame.roi = demosaic_roi(output);
            frame.replace_pixels(pixels);
            return Ok(true);
        }
        Ok(false)
    }
}

pub(super) fn as_crop_roi(roi: Roi) -> crop::Roi {
    crop::Roi::with_scale(roi.x, roi.y, roi.width, roi.height, roi.scale)
}

fn as_flip_roi(roi: Roi) -> flip::Roi {
    flip::Roi::with_scale(roi.x, roi.y, roi.width, roi.height, roi.scale)
}

fn flip_roi(roi: flip::Roi) -> Roi {
    Roi::new(roi.x, roi.y, roi.width, roi.height, roi.scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oriented(input: &[f32], rect: flip::Rect, orientation: i32) -> (Vec<f32>, flip::Rect) {
        let mut output = vec![0.0; input.len()];
        flip::process(orientation, rect, 1, input, &mut output).unwrap();
        (output, rect.swapped(orientation))
    }

    #[test]
    fn geometry_orientation_matches_sequential_pixel_orientation() {
        use flip::orientation::*;
        let pixels: Vec<_> = (0..35).map(|sample| sample as f32).collect();
        let rect = flip::Rect::new(7, 5);
        for camera in 0..8 {
            for mirror in [false, true] {
                for (turns, turn) in [NONE, ROTATE_CW_90_DEG, ROTATE_180_DEG, ROTATE_CCW_90_DEG].into_iter().enumerate() {
                    let (camera_pixels, camera_rect) = oriented(&pixels, rect, camera);
                    let mirror_flag = if mirror { FLIP_HORIZONTALLY } else { NONE };
                    let (mirrored, mirrored_rect) = oriented(&camera_pixels, camera_rect, mirror_flag);
                    let sequential = oriented(&mirrored, mirrored_rect, turn);
                    let composed = compose_orientation(camera, turns as u8, mirror);
                    assert_eq!(sequential, oriented(&pixels, rect, composed), "camera={camera}, mirror={mirror}, turns={turns}");
                }
            }
        }
    }
}
