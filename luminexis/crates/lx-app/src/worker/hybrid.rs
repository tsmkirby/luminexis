//! Fit preview routing. The bridge remains authoritative for the split and geometry.

use super::{FitBounds, Frame, FrameInfo, RenderPath, encode_frame, render_at_fit};
use crate::display::EncodeLut;
use crate::revision::RenderReq;
use lx_core::ImageF32;
use lx_dtbridge::{Engine, ImageId, ProcessOutcome, RenderSize};
use lx_op_exposure::Data as Exposure;
use lx_op_sigmoid::{Data as Sigmoid, Params as SigmoidParams};
use lx_pipe::gpu::{ErrorStats, GpuPipe, compare_display};
use lx_semantic::{ControlId, RenderingCharacter, SemanticState, WbPreset};
use slint::SharedPixelBuffer;
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// The inspector samples linear values. On the GPU path, evaluate the CPU twins
/// for the sampled pixel. Masks materialize the linear image on the worker.
pub struct PhotoFrame {
    pub w: u32,
    pub h: u32,
    linear: OnceLock<Arc<ImageF32>>,
    source: Option<(Arc<ImageF32>, Exposure, Sigmoid)>,
}

impl PhotoFrame {
    fn bridge(image: ImageF32) -> Self {
        Self {
            w: image.w,
            h: image.h,
            linear: OnceLock::from(Arc::new(image)),
            source: None,
        }
    }

    fn gpu(source: Arc<ImageF32>, exposure: Exposure, sigmoid: Sigmoid) -> Self {
        Self {
            w: source.w,
            h: source.h,
            linear: OnceLock::new(),
            source: Some((source, exposure, sigmoid)),
        }
    }

    pub(crate) fn rgb(&self, at: (u32, u32)) -> [f32; 3] {
        if let Some(image) = self.linear.get() {
            let p = crate::photo::pixel(image, at);
            return [p[0], p[1], p[2]];
        }
        let (source, exposure, sigmoid) = self.source.as_ref().expect("GPU photo source");
        let offset = (at.1 as usize * self.w as usize + at.0 as usize) * 4;
        let mut exposed = [0.0; 4];
        let mut mapped = [0.0; 4];
        lx_op_exposure::process(
            exposure,
            &source.data[offset..offset + 4],
            1,
            4,
            &mut exposed,
        );
        lx_op_sigmoid::process(sigmoid, &exposed, 1, &mut mapped);
        [mapped[0], mapped[1], mapped[2]]
    }

    pub(crate) fn linear(&self) -> Arc<ImageF32> {
        self.linear
            .get_or_init(|| {
                let (source, exposure, sigmoid) = self.source.as_ref().expect("GPU photo source");
                let mut exposed = vec![0.0; source.data.len()];
                let mut mapped = vec![0.0; source.data.len()];
                let pixels = source.data.len() / 4;
                lx_op_exposure::process(exposure, &source.data, pixels, 4, &mut exposed);
                lx_op_sigmoid::process(sigmoid, &exposed, pixels, &mut mapped);
                Arc::new(ImageF32 {
                    w: source.w,
                    h: source.h,
                    channels: 4,
                    data: mapped,
                })
            })
            .clone()
    }
}

#[derive(Clone, Copy, PartialEq)]
struct PrefixKey {
    fit: FitBounds,
    temp: f64,
    tint: f64,
    preset: WbPreset,
    auto_xy: Option<(f64, f64)>,
    flip: Option<i32>,
}

struct Prefix {
    key: PrefixKey,
    source: Result<Arc<ImageF32>, String>,
    uploaded: bool,
    checked: bool,
}

pub(super) struct Hybrid {
    enabled: bool,
    pipe: Option<GpuPipe>,
    prefix: Option<Prefix>,
    incompatible_split: bool,
    taps: u64,
    uploads: u64,
    gpu_resident_bytes: u64,
    gpu_peak_bytes: u64,
}

impl Hybrid {
    pub(super) fn new() -> Self {
        Self {
            enabled: std::env::var("LX_GPU").as_deref() != Ok("off"),
            pipe: None,
            prefix: None,
            incompatible_split: false,
            taps: 0,
            uploads: 0,
            gpu_resident_bytes: 0,
            gpu_peak_bytes: 0,
        }
    }

    pub(super) fn reset_image(&mut self) {
        self.prefix = None;
        self.incompatible_split = false;
        self.taps = 0;
        self.uploads = 0;
    }

    pub(super) fn render(
        &mut self,
        engine: &Engine,
        id: ImageId,
        state: &SemanticState,
        q: RenderReq,
        lut: &EncodeLut,
        fit: FitBounds,
    ) -> Result<Frame, String> {
        let start = Instant::now();
        let mut bridge = None;
        if self.enabled && state.live_grade().is_identity() {
            let history = engine.history(id).map_err(|err| err.to_string())?;
            let enabled = enabled_modules(&history);
            let flip = engine
                .get_param(id, "flip", "orientation")
                .ok()
                .map(|v| v as i32);
            let key = PrefixKey {
                fit,
                temp: state.get(ControlId::Temp),
                tint: state.get(ControlId::Tint),
                preset: state.wb_preset,
                auto_xy: state.auto_xy,
                flip,
            };
            let eligible = !self.incompatible_split && gpu_eligible(state, &enabled);
            if self.prefix.as_ref().is_none_or(|prefix| prefix.key != key) {
                self.taps += 1;
                let source = tap(engine, id, key, enabled.contains(&"exposure"))?.map(Arc::new);
                if let Err(err) = &source {
                    eprintln!(
                        "rev={} prefix_tap={} path=bridge reason={err}",
                        q.rev, self.taps
                    );
                }
                self.prefix = Some(Prefix {
                    key,
                    source,
                    uploaded: false,
                    checked: false,
                });
            }
            if eligible && self.prefix.as_ref().is_some_and(|p| p.source.is_ok()) {
                let prefix = self.prefix.as_mut().expect("prefix prepared");
                if !prefix.uploaded && !prefix.checked {
                    let source = prefix.source.as_ref().expect("tap succeeded");
                    prefix.source =
                        qualify_working(engine, id, key, source, &enabled)?.map(Arc::new);
                    if let Err(err) = &prefix.source {
                        eprintln!("rev={} path=bridge reason={err}", q.rev);
                        // WB edits can change pixel values, but cannot change
                        // the order of the modules in this loaded image.
                        self.incompatible_split = true;
                    }
                }
            }
            if eligible && self.prefix.as_ref().is_some_and(|p| p.source.is_ok()) {
                match self.gpu_frame(engine, id, state, q, lut, &enabled, &mut bridge) {
                    Ok(mut frame) => {
                        frame.render_ms = start.elapsed().as_secs_f64() * 1e3;
                        return Ok(frame);
                    }
                    Err(err) => {
                        eprintln!("rev={} path=bridge reason={err}", q.rev);
                        if let Some(prefix) = self.prefix.as_mut() {
                            prefix.source = Err(err);
                        }
                    }
                }
            }
        }
        let image = match bridge {
            Some(image) => image,
            None => render_graded(engine, id, state, fit)?,
        };
        let encoded = encode_frame(&image, lut);
        Ok(Frame {
            rev: q.rev,
            full: q.full,
            px: (image.w, image.h),
            pixels: encoded.pixels,
            render_ms: start.elapsed().as_secs_f64() * 1e3,
            hash: encoded.hash,
            photo: Arc::new(PhotoFrame::bridge(image)),
            info: self.info(RenderPath::Bridge, 0),
        })
    }

    fn info(&self, path: RenderPath, readback_bytes: u64) -> FrameInfo {
        FrameInfo {
            path,
            prefix_taps: self.taps,
            prefix_uploads: self.uploads,
            readback_bytes,
            gpu_resident_bytes: self.gpu_resident_bytes,
            gpu_peak_bytes: self.gpu_peak_bytes,
        }
    }

    fn gpu_frame(
        &mut self,
        engine: &Engine,
        id: ImageId,
        state: &SemanticState,
        q: RenderReq,
        lut: &EncodeLut,
        enabled: &[&str],
        bridge: &mut Option<ImageF32>,
    ) -> Result<Frame, String> {
        let exposure = exposure_data(engine, id, enabled.contains(&"exposure"))?;
        let sigmoid = sigmoid_data(state);
        let prefix = self.prefix.as_mut().expect("prefix prepared");
        let source = prefix.source.as_ref().map_err(Clone::clone)?.clone();
        if self.pipe.is_none() {
            self.pipe = Some(GpuPipe::new().map_err(|e| e.to_string())?);
        }
        let pipe = self.pipe.as_mut().expect("GPU initialized");
        if !prefix.uploaded {
            pipe.upload_image(&source).map_err(|e| e.to_string())?;
            let memory = pipe.memory();
            self.gpu_resident_bytes = memory.pool_bytes + memory.auxiliary_bytes;
            self.gpu_peak_bytes = memory.peak_pool_bytes + memory.auxiliary_bytes;
            prefix.uploaded = true;
            self.uploads += 1;
        }
        let bytes = render_suffix(pipe, &exposure, &sigmoid)?;
        if !prefix.checked {
            let reference = bridge.insert(render_at_fit(engine, id, prefix.key.fit)?);
            if (reference.w, reference.h) != (source.w, source.h) {
                return Err("GPU and bridge Fit geometry differ".into());
            }
            let encoded = encode_frame(reference, lut);
            let errors = compare_display(encoded.pixels.as_bytes(), &bytes);
            errors.log("app split qualification");
            if bytes.len() != encoded.pixels.as_bytes().len() || !passes_display_gate(&errors) {
                return Err("GPU and bridge display exceed the approved gate".into());
            }
            prefix.checked = true;
        }
        let mut pixels = SharedPixelBuffer::new(source.w, source.h);
        pixels.make_mut_bytes().copy_from_slice(&bytes);
        let hash = bytes.iter().fold(0xcbf29ce484222325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        });
        Ok(Frame {
            rev: q.rev,
            full: q.full,
            px: (source.w, source.h),
            pixels,
            render_ms: 0.0,
            hash,
            photo: Arc::new(PhotoFrame::gpu(source, exposure, sigmoid)),
            info: self.info(RenderPath::Gpu, bytes.len() as u64),
        })
    }
}

/// Insert Live grading at the first active stage after color balance. The
/// bridge continues with the original module and owns the remainder of the pipe.
pub(super) fn render_graded(
    engine: &Engine,
    id: ImageId,
    state: &SemanticState,
    fit: FitBounds,
) -> Result<ImageF32, String> {
    render_graded_step(engine, id, state, fit, lx_grade::CalibrationStep::V1)
}

pub(super) fn render_graded_step(
    engine: &Engine,
    id: ImageId,
    state: &SemanticState,
    fit: FitBounds,
    step: lx_grade::CalibrationStep,
) -> Result<ImageF32, String> {
    let grade = state.live_grade();
    if grade.is_identity() {
        return render_at_fit(engine, id, fit);
    }
    let history = engine.history(id).map_err(|error| error.to_string())?;
    let enabled = enabled_modules(&history);
    let anchor = ["rgbcurve", "rgblevels", state.character().module()]
        .into_iter()
        .find(|module| enabled.contains(module))
        .ok_or("no enabled bridge stage after Live grading")?;
    let applied = Arc::new(AtomicBool::new(false));
    let called = applied.clone();
    engine.swap_process(anchor, Box::new(move |args| {
        if args.channels != 4 || args.roi_in != args.roi_out || args.input.is_empty() {
            return ProcessOutcome::FallBackToStock;
        }
        lx_grade::process_calibration(args.input, args.output, &grade, step);
        called.store(true, Ordering::Relaxed);
        ProcessOutcome::ContinueWithOutput
    })).map_err(|error| error.to_string())?;
    let result = render_at_fit(engine, id, fit);
    engine.unswap_process(anchor).map_err(|error| error.to_string())?;
    let image = result?;
    if !applied.load(Ordering::Relaxed) {
        return Err(format!("Live grading stage did not process the input to {anchor}"));
    }
    Ok(image)
}

fn enabled_modules(history: &str) -> Vec<&str> {
    let mut seen = Vec::new();
    history
        .lines()
        .rev()
        .filter_map(|line| {
            let mut fields = line.split('\t').skip(1);
            let flag = fields.next()?;
            let module = fields.next()?;
            if seen.contains(&module) {
                return None;
            }
            seen.push(module);
            (flag == "1").then_some(module)
        })
        .collect()
}

fn gpu_eligible(state: &SemanticState, enabled: &[&str]) -> bool {
    state.character() == RenderingCharacter::Sigmoid
        && enabled.contains(&"sigmoid")
        && state
            .required_modules()
            .iter()
            .chain(enabled)
            .all(|module| {
                matches!(
                    *module,
                    "rawprepare"
                        | "temperature"
                        | "highlights"
                        | "demosaic"
                        | "colorin"
                        | "channelmixerrgb"
                        | "exposure"
                        | "flip"
                        | "sigmoid"
                        | "colorout"
                        | "gamma"
                        | "finalscale"
                )
            })
}

/// An error in the inner result rejects the GPU path. Failure to restore a
/// modified module is an outer error because the bridge would render that edit.
fn tap(
    engine: &Engine,
    id: ImageId,
    key: PrefixKey,
    exposure_enabled: bool,
) -> Result<Result<ImageF32, String>, String> {
    let size = RenderSize::Fit(key.fit.0, key.fit.1);
    if exposure_enabled {
        engine
            .set_enabled(id, "exposure", false)
            .map_err(|e| e.to_string())?;
    }
    let source = engine.render_until(id, "pre:exposure", size);
    if exposure_enabled {
        engine
            .set_enabled(id, "exposure", true)
            .map_err(|e| e.to_string())?;
    }
    Ok(source.map_err(|e| e.to_string()))
}

/// Check that the requested tap is actually in the mapper's working space.
/// Darktable's export filter stops in *pipe* order, independent of history
/// order. The mapper boundary also supplies the final Fit orientation.
fn qualify_working(
    engine: &Engine,
    id: ImageId,
    key: PrefixKey,
    source: &ImageF32,
    enabled: &[&str],
) -> Result<Result<ImageF32, String>, String> {
    let modules: Vec<_> = ["exposure", "sigmoid"]
        .into_iter()
        .filter(|m| enabled.contains(m))
        .collect();
    let set = |op, enable| {
        engine
            .set_enabled(id, op, enable)
            .map_err(|e| e.to_string())
    };
    for (i, module) in modules.iter().enumerate() {
        if let Err(err) = set(module, false) {
            for earlier in &modules[..i] {
                set(earlier, true)?;
            }
            return Ok(Err(err));
        }
    }
    let result = engine.render_until(id, "pre:sigmoid", RenderSize::Fit(key.fit.0, key.fit.1));
    let mut restore = Ok(());
    for module in modules {
        if let Err(err) = set(module, true) {
            restore = Err(err);
        }
    }
    restore?;
    let result = result.map_err(|e| e.to_string()).and_then(|reference| {
        let work_profile = engine.get_param(id, "colorin", "type_work").ok();
        if work_profile == Some(4.0)
            && enabled.contains(&"channelmixerrgb")
            && (0..8).any(|orientation| matches_orientation(source, &reference, orientation))
        {
            Ok(reference)
        } else {
            Err("pre:exposure differs from the oriented pre:sigmoid working image".into())
        }
    });
    Ok(result)
}

/// darktable flips input axes before transposing. Test all D4 permutations
/// against its actual Fit frame, including when the parameter selects EXIF.
fn matches_orientation(source: &ImageF32, reference: &ImageF32, flip: u32) -> bool {
    let (w, h) = (source.w as usize, source.h as usize);
    let (out_w, out_h) = if flip & 4 == 0 { (w, h) } else { (h, w) };
    if source.channels != 4
        || reference.channels != 4
        || (out_w, out_h) != (reference.w as usize, reference.h as usize)
    {
        return false;
    }
    reference.data.chunks_exact(4).enumerate().all(|(i, dst)| {
        let (x, y) = (i % out_w, i / out_w);
        let (x, y) = if flip & 4 == 0 { (x, y) } else { (y, x) };
        let x = if flip & 2 == 0 { x } else { w - 1 - x };
        let y = if flip & 1 == 0 { y } else { h - 1 - y };
        let src = &source.data[(y * w + x) * 4..][..4];
        src.iter().zip(dst).all(|(a, b)| a.to_bits() == b.to_bits())
    })
}

fn exposure_data(engine: &Engine, id: ImageId, enabled: bool) -> Result<Exposure, String> {
    if !enabled {
        return Ok(Exposure::from_committed(0.0, 0.0, 50.0, -4.0, false));
    }
    let get = |field: &str| {
        engine
            .get_param(id, "exposure", field)
            .map_err(|e| e.to_string())
    };
    if get("mode")? != 0.0
        || get("compensate_exposure_bias")? != 0.0
        || get("compensate_hilite_pres")? != 0.0
    {
        return Err("exposure needs committed darktable parameters".into());
    }
    Ok(Exposure::from_committed(
        get("black")? as f32,
        get("exposure")? as f32,
        50.0,
        -4.0,
        false,
    ))
}

fn sigmoid_data(state: &SemanticState) -> Sigmoid {
    let p = RenderingCharacter::Sigmoid.params();
    let n = |index: usize| state.rendering_value(&p[index]) as f32;
    lx_op_sigmoid::commit_params(&SigmoidParams {
        middle_grey_contrast: n(0),
        contrast_skewness: n(1),
        color_processing: n(2) as i32,
        hue_preservation: n(3),
        base_primaries: n(4) as i32,
        red_inset: n(5),
        red_rotation: n(6),
        green_inset: n(7),
        green_rotation: n(8),
        blue_inset: n(9),
        blue_rotation: n(10),
        purity: n(11),
        display_black_target: n(12),
        display_white_target: n(13),
    })
}

fn render_suffix(
    pipe: &mut GpuPipe,
    exposure: &Exposure,
    sigmoid: &Sigmoid,
) -> Result<Vec<u8>, String> {
    pipe.set_exposure(exposure).map_err(|e| e.to_string())?;
    pipe.set_sigmoid(sigmoid);
    pipe.run().map_err(|e| e.to_string())?;
    pipe.read_display().map_err(|e| e.to_string())
}

fn passes_display_gate(diff: &ErrorStats) -> bool {
    diff.max_abs <= 1.0 && diff.p999 == 0.0 && diff.de_max_x100 <= 0.5 && diff.de_p999_x100 <= 0.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flip_orientation_uses_darktable_input_axis_bits() {
        let image = |w, h, values: &[f32]| {
            ImageF32::new(w, h, 4, values.iter().flat_map(|&v| [v; 4]).collect()).unwrap()
        };
        let src = image(3, 2, &[1., 2., 3., 4., 5., 6.]);
        let expected = [
            [1., 2., 3., 4., 5., 6.],
            [4., 5., 6., 1., 2., 3.],
            [3., 2., 1., 6., 5., 4.],
            [6., 5., 4., 3., 2., 1.],
            [1., 4., 2., 5., 3., 6.],
            [4., 1., 5., 2., 6., 3.],
            [3., 6., 2., 5., 1., 4.],
            [6., 3., 5., 2., 4., 1.],
        ];
        for (bits, pixels) in expected.iter().enumerate() {
            let (w, h) = if bits < 4 { (3, 2) } else { (2, 3) };
            let reference = image(w, h, pixels);
            assert!(
                matches_orientation(&src, &reference, bits as u32),
                "bits={bits}"
            );
            assert!(
                !matches_orientation(&src, &reference, (bits ^ 1) as u32),
                "bits={bits}"
            );
        }
    }

    #[test]
    fn semantic_routing_checks_the_character_and_all_enabled_modules() {
        let baseline = SemanticState::default();
        let mut state = baseline.clone();
        let native = ["exposure", "sigmoid", "flip", "channelmixerrgb"];
        assert!(gpu_eligible(&state, &native));
        state.set(ControlId::Exposure, 1.0);
        state.set(ControlId::Temp, 10.0);
        assert!(gpu_eligible(&state, &native));
        for control in [
            ControlId::Contrast,
            ControlId::Saturation,
            ControlId::Vibrance,
            ControlId::Highlights,
            ControlId::Shadows,
            ControlId::Whites,
            ControlId::Blacks,
        ] {
            state.set(control, 10.0);
            assert!(!gpu_eligible(&state, &native), "{control:?}");
            state.set(control, 0.0);
            assert!(gpu_eligible(&state, &native), "{control:?} reset");
        }
        assert!(!gpu_eligible(&state, &["sigmoid", "colorequal"]));
        assert!(!gpu_eligible(&state, &["sigmoid", "sharpen"]));
        for character in [
            RenderingCharacter::AgX,
            RenderingCharacter::Filmic,
            RenderingCharacter::BaseCurve,
        ] {
            state.set_character(character);
            assert!(!gpu_eligible(&state, &native), "{character:?}");
        }
        let enabled = enabled_modules("0\t1\tsigmoid\n1\t1\tsharpen\n2\t0\tsharpen\n");
        assert_eq!(enabled, ["sigmoid"]);
    }
}
