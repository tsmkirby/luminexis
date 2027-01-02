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

#[derive(Clone)]
pub(super) struct Geometry {
    pub rotate: Option<rotate::Committed>,
    pub flip: Option<i32>,
    prepared: Roi,
    xtrans: bool,
    pub before_warp: Roi,
    pub warp: Option<lx_op_ashift::Warp>,
    pub before_flip: Roi,
    pub after_flip: Roi,
    pub after_crop: Roi,
    pub flip_dimensions: [i32; 2],
    pub crop: Option<(crop::Data, crop::Pipe)>,
}

/// The sensor rectangle that a cropped photo is rendered from at unity. Its
/// demosaic tiles start and end there, so every window has to use them too.
/// None when the picture starts from the whole sensor or is warped.
pub(super) fn cropped_sensor(source: &RawSource, history: &History, prepared: [u32; 2]) -> Result<Option<Roi>, String> {
    let on = |op| history.effective(&Instance::base(op)).is_ok_and(|s| s.enabled);
    if !on("crop") || on("ashift") || on("rotatepixels") { return Ok(None); }
    let geometry = Geometry::commit(source, history, prepared, false)?;
    let full = geometry.after_crop;
    Ok(Some(geometry.plan(full).1))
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
        let before_warp = rotate.map_or(prepared, |data| {
            data.modify_roi_out(prepared, 1.0, Interpolator::FRESH_CONFIG)
        });
        let ashift = state("ashift")?;
        let warp = if ashift.enabled {
            let params = lx_op_ashift::Params::from_bytes(&ashift.params).ok_or("invalid ashift parameters")?;
            lx_op_ashift::commit_params(&params, false).warp(before_warp.width, before_warp.height)
        } else { None };
        let before_flip = warp.map_or(before_warp, |warp| warp.output());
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
        Ok(Self { rotate, flip, prepared, xtrans: source.input.filters == 9, warp, before_warp, before_flip, after_flip, after_crop, flip_dimensions, crop })
    }

    // Global camera filters precede perspective. Keep the exact input of
    // the complete crop, but ask the sampler only for the visible output.
    pub(super) fn plan_window(self, output: Roi, window: bool, history: &History) -> (Self, Roi, bool) {
        if !window || self.warp.is_none() || !super::global_warp_input(history) {
            let (plan, camera) = self.plan(output);
            return (plan, camera, false);
        }
        let full = self.after_crop;
        let (whole, camera) = self.clone().plan(full);
        let before = whole.before_warp;
        let (mut part, mut local) = self.plan(output);
        // Wavelet thresholds describe the complete demosaic. When that
        // demosaic is the normal sensor, expand in sensor pixels, never
        // destination pixels (the warp's magnification is not constant).
        if history.profiled_noise.is_some() && history.lens_profile.is_none()
            && part.rotate.is_none() && camera == part.prepared
            && !history.active_rows().iter().any(|r| r.enabled && r.instance.operation == "hazeremoval")
        {
            let tile = if part.xtrans { 96 } else { 92 };
            let reach = 2 * ((1 << lx_op_denoiseprofile::BANDS) - 1);
            let pad = ((reach + tile - 1) / tile) * tile;
            let right = (local.x + local.width + pad).min(camera.width);
            let bottom = (local.y + local.height + pad).min(camera.height);
            local.x = (local.x - pad).max(0);
            local.y = (local.y - pad).max(0);
            local.width = right - local.x;
            local.height = bottom - local.y;
            part.before_warp = local;
            return (part, local, true);
        }
        part.before_warp = before;
        (part, camera, false)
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
        let input = self.warp.map_or(input, |warp| {
            let mut roi = warp.modify_roi_in(input, lx_op_ashift::DEFAULT_WARP_FILTER);
            // The inverse horizon can cross an empty corner of a wide
            // output. In that case the four inverse corners do not bound
            // the finite footprint. Keep the full source at this scale.
            let (back,[cx,cy])=warp.sampling_transform(input.scale);
            let [a,b,c]=back[2];
            let depth=|x:i32,y:i32| a*(x as f32+cx)+b*(y as f32+cy)+c*input.scale;
            let z=depth(input.x,input.y);
            if [input.x,input.x+input.width-1].iter().any(|&x|
                [input.y,input.y+input.height-1].iter().any(|&y| depth(x,y)*z<=0.)) {
                roi=Roi::new(0,0,(self.before_warp.width as f32*input.scale) as i32,
                    (self.before_warp.height as f32*input.scale) as i32,input.scale);
            }
            // Align the source, not the rotated destination, to the demosaic tiles.
            if input.scale == 1. && self.rotate.is_none() {
                let (step, halo) = if self.xtrans { (96,64) } else { (92,48) };
                let axis = |x: i32, n: i32, limit: i32| {
                    let start = (x-halo).max(0)/step*step;
                    let end = ((x.saturating_add(n).saturating_add(halo) as i64 + step as i64-1)
                        /step as i64*step as i64 + 20).min(limit as i64) as i32;
                    (start,end-start)
                };
                (roi.x,roi.width) = axis(roi.x,roi.width,self.prepared.width);
                (roi.y,roi.height) = axis(roi.y,roi.height,self.prepared.height);
            }
            // An entirely black corner still needs a valid input binding.
            if roi.width <= 0 || roi.height <= 0 {
                roi = Roi::new(0, 0, 1, 1, input.scale);
            }
            roi
        });
        self.before_warp = input;
        let source = self.rotate.map_or(input, |data| {
            data.modify_roi_in(input, self.prepared, 1.0, Interpolator::FRESH_CONFIG)
        });
        (self, source)
    }

    /// The warp sampler accepts independent source and destination scales.
    /// Pick one full camera plane for a short Fit drag, or add two demosaic
    /// tiles around a unity window. Never enlarge a large or rotated sensor.
    pub(super) fn preview_input(&mut self, requested: Roi, prior: Option<Roi>) -> Roi {
        if self.warp.is_none() || self.rotate.is_some() {
            return requested;
        }
        let input = if requested.scale < 1. {
            let scale = 1.04_f32
                .powf((requested.scale.ln() / 1.04_f32.ln()).ceil())
                .clamp(requested.scale, 1.);
            let w = (self.prepared.width as f32 * scale) as i32;
            let h = (self.prepared.height as f32 * scale) as i32;
            if w.min(h) < 1 || i64::from(w) * i64::from(h) > 10_000_000 {
                return requested;
            }
            Roi::new(0, 0, w, h, scale)
        } else if let Some(old) = prior.filter(|old| {
            old.scale == 1.
                && old.x <= requested.x
                && old.y <= requested.y
                && old.x + old.width >= requested.x + requested.width
                && old.y + old.height >= requested.y + requested.height
        }) {
            old
        } else {
            let pad = if self.xtrans { 192 } else { 184 };
            let x = (requested.x - pad).max(0);
            let y = (requested.y - pad).max(0);
            let w = (requested.x + requested.width + pad).min(self.prepared.width) - x;
            let h = (requested.y + requested.height + pad).min(self.prepared.height) - y;
            if i64::from(w) * i64::from(h) > 12_000_000 {
                return requested;
            }
            Roi::new(x, y, w, h, 1.)
        };
        self.before_warp = input;
        input
    }

    pub fn warp_into(&self, frame: &mut CameraRgb, mut pixels: Vec<f32>) -> Result<(), String> {
        if let Some(warp) = self.warp {
            let r = frame.roi;
            let input = Roi::new(
                r.x as i32,
                r.y as i32,
                r.width as i32,
                r.height as i32,
                r.scale,
            );
            let output = self.before_flip;
            pixels.resize(output.samples() * 4, 0.);
            warp.process(
                &frame.pixels,
                input,
                &mut pixels,
                output,
                lx_op_ashift::DEFAULT_WARP_FILTER,
            )?;
            frame.roi = demosaic_roi(output);
            frame.replace_pixels(pixels);
        }
        Ok(())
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
            let output = self.before_warp;
            let mut pixels = vec![0.0; output.width as usize * output.height as usize * 4];
            data.process(&frame.pixels, &mut pixels, input, output, 1.0, Interpolator::FRESH_CONFIG)
                .map_err(|error| format!("rotatepixels: {error:?}"))?;
            frame.roi = demosaic_roi(output);
            frame.replace_pixels(pixels);
            return Ok(true);
        }
        if instance.operation == "ashift" {
            self.warp_into(frame, Vec::new())?;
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

/// Extreme projective bounds can exceed the 32-bit RGBA byte range.
/// Check the requested plane, never the uncropped homography bounding box.
pub(super) fn check_warp_plane(width:u32,height:u32) -> Result<(),String> {
    if u64::from(width)*u64::from(height) > u64::from(u32::MAX)/16 {
        return Err("Perspective output exceeds 4 GiB per float plane. Reduce perspective or crop the photo.".into());
    }
    Ok(())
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

/// Size of the picture that ashift receives. A diagonal sensor's picture is
/// larger than its sensor area because it is turned upright first.
pub fn warp_extent(source: &RawSource) -> [u32; 2] {
    let [l, t, r, b] = source.input.crop;
    let [w, h] = [source.input.width - l - r, source.input.height - t - b];
    let (params, enabled) = source.input.rotatepixels_defaults();
    let data = rotate::commit_params(params, enabled);
    if !data.enabled { return [w, h]; }
    let roi = data.modify_roi_out(Roi::new(0, 0, w as i32, h as i32, 1.), 1., Interpolator::FRESH_CONFIG);
    [roi.width as u32, roi.height as u32]
}

/// Full-resolution warp for picker registration and crop fitting.
pub fn committed_warp(source: &RawSource, history: &History) -> Result<Option<lx_op_ashift::Warp>,String> {
    let [l,t,r,b] = source.input.crop;
    Ok(Geometry::commit(source, history, [source.input.width-l-r,source.input.height-t-b], false)?.warp)
}

pub use lx_op_ashift::Warp;

/// Project a coverage plane stored on the original, camera-oriented picture.
/// Match the photo's Fit scale, crop offset and composed flip.
pub struct MaskWarp {
    original: i32,
    input: Roi,
    output: Roi,
    warp: Warp,
    orientation: i32,
}

impl MaskWarp {
    pub fn new(source:&RawSource, history:&History, [w,h]:[u32;2]) -> Result<Option<Self>,String> {
        Self::window(source, history, [w,h], [0,0,w,h])
    }

    pub fn window(source: &RawSource, history: &History, [w,h]: [u32;2],
                  [x,y,width,height]: [u32;4]) -> Result<Option<Self>,String> {
        let [l,t,r,b]=source.input.crop;
        let dims=[source.input.width-l-r,source.input.height-t-b];
        let geo=Geometry::commit(source,history,dims,false)?;
        let Some(warp)=geo.warp else { return Ok(None) };
        let scale=(w as f32/geo.after_crop.width as f32).max(h as f32/geo.after_crop.height as f32).min(1.);
        let input=Roi::new(0,0,(geo.before_warp.width as f32*scale).max(1.) as i32,
            (geo.before_warp.height as f32*scale).max(1.) as i32,scale);
        let (plan,_)=geo.plan(Roi::new(x as i32,y as i32,width as i32,height as i32,scale));
        Ok(Some(Self {original:flip::image_orientation(source.metadata.orientation), input,
            output:plan.before_flip,warp,orientation:plan.flip.unwrap_or(0)}))
    }

    pub fn original_size(&self) -> [u32;2] {
        let mut size=[self.input.width as u32,self.input.height as u32];
        if self.original & 4 != 0 { size.swap(0,1); }
        size
    }

    pub fn project(&self, mut plane:Vec<f32>) -> Result<Vec<f32>,String> {
        let mut turn=|orientation, w,h| -> Result<(),String> {
            if orientation!=0 {
                let mut out=vec![0.;plane.len()];
                flip::distort_mask(orientation,flip::Rect::new(w,h),&plane,&mut out).map_err(|e|e.to_string())?;
                plane=out;
            }
            Ok(())
        };
        let [w,h]=self.original_size();
        let inverse=match self.original {5=>6,6=>5,n=>n};
        turn(inverse,w as i32,h as i32)?;
        let mut output=vec![0.;self.output.samples()];
        self.warp.distort_mask(&plane,self.input,&mut output,self.output,lx_op_ashift::DEFAULT_WARP_FILTER)?;
        if self.orientation==0 {return Ok(output);}
        plane.resize(output.len(),0.);
        flip::distort_mask(self.orientation,flip::Rect::new(self.output.width,self.output.height),&output,&mut plane)
            .map_err(|e|e.to_string())?;
        Ok(plane)
    }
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
