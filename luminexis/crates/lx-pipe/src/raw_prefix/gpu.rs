use std::path::PathBuf;
use std::sync::Arc;

mod export_resize;

use lx_core::ImageF32;
use lx_history::{History, Instance, IopOrder, ModuleDefaults, StoredForm};
use lx_op_demosaic_rcd as demosaic;

use crate::gpu::{GpuPipe, NativeOptions, Stage};
use crate::sharpening::{Output, Sharpening};

use super::{
    RawPixels, RawSource, cache_hash, color, commit_exposure, commit_rawprepare, commit_temperature,
    edit_params, geometry::{self, Geometry}, highlights, late_white_balance, rawprepare,
    require_unblended, stock, through_camera, through_crop, word,
};

/// History eligibility derived from the GPU plan, not a module-name allowlist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuHistoryEligibility {
    pub eligible: bool,
    pub reason: Option<String>,
    pub stages: Vec<&'static str>,
}

/// True when every enabled history stage through colorout has a GPU twin the
/// native graph can dispatch. Unknown or CPU-only stages make the history
/// ineligible so the caller can fall back per stage or to Native CPU.
pub fn gpu_history_eligibility(history: &History) -> GpuHistoryEligibility {
    let mut stages = Vec::new();
    for instance in history.order().entries() {
        let op = instance.operation.as_str();
        let state = match history.render_effective(instance) {
            Ok(state) => state,
            Err(error) => {
                return GpuHistoryEligibility {
                    eligible: false,
                    reason: Some(error.to_string()),
                    stages,
                };
            }
        };
        if op == "colorout" {
            if state.enabled {
                stages.push("colorout");
            }
            break;
        }
        if !state.enabled {
            if op == "channelmixerrgb" && instance.priority == 0 && history.calibration.is_some() {
                return GpuHistoryEligibility {
                    eligible: false,
                    reason: Some("calibration without camera adaptation requires the CPU path".into()),
                    stages,
                };
            }
            continue;
        }
        match gpu_plan_stage(op) {
            Some(_) => stages.push(gpu_plan_name(op)),
            None => {
                return GpuHistoryEligibility {
                    eligible: false,
                    reason: Some(format!("no GPU twin for {op}")),
                    stages,
                };
            }
        }
    }
    GpuHistoryEligibility { eligible: true, reason: None, stages }
}

fn gpu_plan_stage(op: &str) -> Option<Stage> {
    match op {
        // Host-corrected uploads end at the highlight boundary.
        "hotpixels" | "cacorrect" => Some(Stage::Highlights),
        "atrous" => Some(Stage::Sharpen),
        "ashift" => Some(Stage::Flip),
        "cacorrectrgb" | "hazeremoval" => Some(Stage::Lens),
        "denoiseprofile" => Some(Stage::DenoiseProfile),
        "rotatepixels" => Some(Stage::RotatePixels),
        _ => Stage::NATIVE_ALL.into_iter().find(|stage| stage.name() == op),
    }
}

fn gpu_plan_name(op: &str) -> &'static str {
    if op == "hotpixels" { return "hotpixels"; }
    if op == "cacorrect" { return "cacorrect"; }
    if op == "cacorrectrgb" { return "cacorrectrgb"; }
    if op == "ashift" { return "ashift"; }
    if op == "atrous" { return "atrous"; }
    if op == "hazeremoval" { return "hazeremoval"; }
    gpu_plan_stage(op).map(Stage::name).unwrap_or("unknown")
}

/// Cut after the last global filter if the remaining graph is pointwise apart from
/// capture sharpening. Unknown stages and history masks keep the whole frame.
///
/// Dehaze is cut before Structure, whose guide needs the whole photo. The first
/// render of such an edit stays whole and leaves the guide for the next ones.
fn presence_tail_window(pipe: &GpuPipe, source: &RawSource, history: &History, full: [u32; 4],
    inner: [u32; 4]) -> Option<[u32; 4]> {
    if !history.active_forms().is_empty() { return None; }
    let mut haze = false;
    let mut clarity = false;
    let mut texture = false;
    let mut warped = false;
    let mut mixer = false;
    for id in history.order().entries() {
        let state = history.render_effective(id).ok()?;
        if !state.enabled { continue; }
        match id.operation.as_str() {
            "hazeremoval" => haze = true,
            "atrous" => texture = true,
            "bilat" => {
                if edit_params::local_contrast(&state.params).ok()?.mode == lx_op_bilat::Mode::Bilateral
                    || u64::from(full[2]) * u64::from(full[3]) <= 16_777_216 {
                    return None;
                }
                clarity = true;
            }
            "crop" | "flip" | "agx" if id.priority == 0 => {}
            "filmicrgb" if edit_params::filmic(&state.params).ok()?.enable_highlight_reconstruction == 0 => {}
            "basecurve" if edit_params::basecurve(&state.params).ok()?.exposure_fusion == 0 => {}
            "colorequal" => mixer = true,
            "ashift" => warped = true,
            "rawprepare" | "temperature" | "highlights" | "hotpixels" | "cacorrect" | "demosaic" | "denoiseprofile"
            | "lens" | "cacorrectrgb" | "exposure" | "colorin" | "channelmixerrgb" | "colorbalancergb"
            | "sigmoid" | "rgbcurve" | "finalscale" => {}
            "colorout" => break,
            _ => return None,
        }
    }
    // A warp comes after haze but before Clarity. Only the latter cut
    // is in final coordinates without needing another resampling plan.
    if !clarity && (!haze || warped) { return None; }
    let mut margin = 48;
    // Mixer and Texture feed Clarity. Only a cut at Dehaze puts their
    // neighbourhoods downstream of the cut.
    if mixer && !clarity {
        margin += super::mixer_halo(history)?;
    }
    if texture && !clarity {
        // Texture follows the camera cut. Preserve all eight bands even
        // when publishing a narrow Loupe at the edge.
        if full[2].min(full[3]) < 1024 { return None; }
        margin += 510;
    }
    if history.structure != 0. && !clarity {
        if !pipe.structure_ready(stock::structure_key(source, history, None).ok()?) { return None; }
        margin += 2 * lx_gc_structure::radii(full[2].max(full[3]) as usize, 0).0 as u32;
    }
    let [x, y, w, h] = inner;
    let [_, _, fw, fh] = full;
    let right = x.checked_add(w)?;
    let bottom = y.checked_add(h)?;
    if right > fw || bottom > fh { return None; }
    // Preserve the phase of the 32-pixel Richardson-Lucy early-stop blocks.
    // The Bayer detail path allows 48 pixels including sharpening support.
    let minimum = if texture && !clarity { 1024 } else { 0 };
    let left = x.saturating_sub(margin).min(fw - minimum) / 32 * 32;
    let top = y.saturating_sub(margin).min(fh - minimum) / 32 * 32;
    Some([left, top, (right + margin).max(left + minimum).min(fw) - left,
        (bottom + margin).max(top + minimum).min(fh) - top])
}

/// Capture sharpening and live Grade applied after the history graph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeGpuDisplay {
    pub sharpening: Option<(Sharpening, Output)>,
    pub grade: lx_grade::GradeV1,
    pub scale: f32,
}

impl NativeGpuDisplay {
    /// Resolve after geometry negotiation. Explicit positive scales are
    /// retained for probes and for windows cut from a 1:1 detail render.
    pub const PHOTO_SCALE: f32 = 0.0;

    pub fn photo_scale((w, h): (u32, u32), (full_w, full_h): (u32, u32)) -> f32 {
        (w.max(h) as f32 / full_w.max(full_h).max(1) as f32).min(1.0)
    }
}

impl Default for NativeGpuDisplay {
    fn default() -> Self {
        Self { sharpening: None, grade: Default::default(), scale: 1.0 }
    }
}

fn apply_native_display(pipe: &mut GpuPipe, display: NativeGpuDisplay) -> Result<(), String> {
    let (controls, output) = display.sharpening
        .map(|(controls, output)| (Some(controls), output))
        .unwrap_or((None, Output::Image));
    pipe.set_sharpening(controls, display.scale, output).map_err(|error| error.to_string())?;
    pipe.set_grade(display.grade);
    Ok(())
}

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
    source_id: u64,
    device: Option<Arc<wgpu::Device>>,
    fit: Option<(FitKey, Arc<ImageF32>)>,
    // Loupe owns its displayed frame. Do not pin an extra full-size export
    // or force a deep copy when the encoder takes sole ownership.
    full: Option<(FitKey, std::sync::Weak<ImageF32>)>,
    mosaic: Option<wgpu::Buffer>,
    mosaic_uploads: u64,
    camera_renders: u64,
    gpu_resizes: u64,
}

#[derive(PartialEq)]
struct FitKey {
    retouch: lx_gc_retouch::Retouch,
    geometry_drag: bool,
    near_mixer: Option<[u32; 4]>,
    effects: lx_gc_effects::Values,
    structure: f32,
    structure_gain: [f32; 2],
    calibration: Option<[i16; 15]>,
    lens_profile: Option<([u8; 32],[bool;4])>,
    look: Option<([u8;32],u32)>,
    camera_profile: Option<([u8; 32], bool)>,
    bounds: [u32; 2],
    order: IopOrder,
    modules: Vec<ModuleDefaults>,
    forms: Vec<StoredForm>,
    gpu_masks: bool,
    display: NativeGpuDisplay,
}

impl FitKey {
    /// The key of a full-size render, which has no Fit bounds.
    fn full(history: &History, gpu_masks: bool, display: NativeGpuDisplay) -> Result<Self, String> {
        let order = history.order();
        let modules = order
            .entries()
            .iter()
            .map(|instance| history.render_effective(instance).map_err(|error| error.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            bounds: [0, 0],
            retouch: history.retouch.clone(),
            lens_profile: history.lens_profile.as_ref().map(|p| (p.0,history.lens_flags)),
            look: history.look.as_ref().map(|l|(l.0,l.2.to_bits())),
            geometry_drag: history.geometry_drag,
            near_mixer: history.near_mixer,
            effects:history.effects,
            structure: history.structure,
            structure_gain: [history.structure_gain, history.structure_input],
            calibration: history.calibration,
            camera_profile: history.camera_profile.as_ref().map(|p| (p.0, history.camera_profile_curve)),
            order: order.clone(),
            modules,
            forms: history.active_forms().to_vec(),
            gpu_masks,
            display,
        })
    }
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

    pub fn render_shared_display(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        display: NativeGpuDisplay,
    ) -> Result<Arc<ImageF32>, String> {
        self.cache.render(self.pipe, self.source, history, fit, None, false, display)
    }

    /// Leave the Fit result on the GPU. Callers that only present the resident
    /// display skip the linear Rec.2020 readback.
    pub fn render_resident_display(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        display: NativeGpuDisplay,
    ) -> Result<(u32, u32), String> {
        self.cache.render_resident(self.pipe, self.source, history, fit, false, display, None)
    }

    pub fn camera_renders(&self) -> u64 {
        self.cache.camera_renders()
    }
}

impl NativeGpuSourceCache {
    fn bind_source(&mut self, pipe: &GpuPipe, source: &RawSource) {
        // An export may open a device of its own after the shared one is lost.
        // The sensor buffer of another device reads as nothing there. wgpu's own
        // comparison is by number, which repeats between instances.
        let device = &pipe.core().device;
        if self.source_id != source.cache_id || !self.device.as_ref().is_some_and(|d| Arc::ptr_eq(d, device)) {
            *self = Self {
                source_id: source.cache_id,
                device: Some(device.clone()),
                ..Default::default()
            };
        }
    }

    // A full-width band begins on both the RCD and capture tile grids.
    // Neighbouring bands overlap by two halos. Only publish their interiors.
    // An export passes `one_shot`. Develop keeps its buffers for the next render.
    fn render_bands(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History,
        display: NativeGpuDisplay, [w, h, halo]: [u32; 3], gpu_masks: bool, lab: bool, one_shot: bool,
    ) -> Result<ImageF32, String> {
        let stride = w as usize * 4;
        let len = stride * h as usize;
        if history.effective(&Instance::base("ashift")).is_ok_and(|s|s.enabled) {
            geometry::check_warp_plane(w,h)?;
        }
        // The host image starts at readback, after the first band's GPU work.
        let mut data = Vec::new();
        self.each_band(pipe, source, history, display, [w, h, halo], gpu_masks, one_shot, |pipe, y, first, rows| {
            if data.is_empty() {
                data = vec![0.0; len];
            }
            let start = (y + first) as usize * stride;
            let interior = &mut data[start..start + rows as usize * stride];
            let read = if one_shot {
                pipe.read_export_band([first, rows], interior, lab)
            } else {
                pipe.read_native_band([0, first, w, rows], interior, lab)
            };
            read?;
            pipe.memory_trace("band", len * 4);
            Ok(())
        })?;
        ImageF32::new(w, h, 4, data).map_err(|e| e.to_string())
    }

    /// Render the bands in order. `publish(pipe, y, first, rows)` reads the
    /// interior rows of the finished band that starts at row `y`. `halo` rows
    /// are added for stages that read across pixels.
    fn each_band(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History,
        display: NativeGpuDisplay, [w, h, halo]: [u32; 3], gpu_masks: bool, one_shot: bool,
        mut publish: impl FnMut(&mut GpuPipe, u32, u32, u32) -> Result<(), crate::gpu::GpuError>,
    ) -> Result<(), String> {
        let bands: Vec<_> = if halo>0 && source.input.filters==9 {
            band_rows(h,XTRANS_BAND_GRID,halo+XTRANS_BAND_HALO,2048).collect()
        } else if halo > 0 {
            // Two or three grid steps of interior, because the halo costs more here.
            let halo = halo + BAYER_BAND_HALO;
            band_rows(h, BAYER_BAND_GRID, halo, 2 * halo + 3 * BAYER_BAND_GRID - 1).collect()
        } else if source.input.filters == 9 {
            xtrans_sensor_bands(h).collect()
        } else if one_shot {
            export_sensor_bands(h).collect()
        } else {
            sensor_bands(h).collect()
        };
        for (y, height, first, rows) in bands {
            crate::cancel::check()?;
            self.prepare_window(pipe, source, history, [0, y, w, height], display, gpu_masks)?;
            pipe.run_sensor_band(one_shot).map_err(|e| e.to_string())?;
            self.camera_renders = pipe.native_camera_renders();
            if pipe.native_frame_size().map_err(|e| e.to_string())? != (w, height) {
                return Err("unexpected native band extent".into());
            }
            publish(pipe, y, first, rows).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// A 1:1 sensor window, including the caller's processing halo.
    pub fn render_window(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History,
        rect: [u32; 4], display: NativeGpuDisplay,
    ) -> Result<ImageF32, String> {
        self.run_window(pipe, source, history, rect, display)?;
        pipe.read_native_linear_rec2020().map_err(|e| e.to_string())
    }

    /// Publish the pan margin, excluding processing overlap, in one copy.
    pub fn render_detail(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History,
        window: [u32; 4], inner: [u32; 4], display: NativeGpuDisplay,
    ) -> Result<ImageF32, String> {
        self.render_detail_into(pipe, source, history, window, inner, display, Vec::new())
    }

    /// Only the published rectangle crosses to the host for overlay masks.
    pub fn render_detail_into(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History,
        window: [u32; 4], inner: [u32; 4], display: NativeGpuDisplay, mut data: Vec<f32>,
    ) -> Result<ImageF32, String> {
        let [left, top, width, height] = if history.active_rows().iter().any(|row|
            row.enabled && matches!(row.instance.operation.as_str(), "bilat" | "hazeremoval"))
        {
            self.run_detail(pipe, source, history, window, inner, display)?
        } else {
            self.run_window(pipe, source, history, window, display)?;
            window
        };
        let [x, y, w, h] = inner;
        if pipe.native_frame_size().map_err(|e| e.to_string())? != (width, height)
            || x < left || y < top || w > width || h > height || x - left > width - w || y - top > height - h
        {
            return Err("unexpected native detail extent".into());
        }
        data.resize(w as usize * h as usize * 4, 0.0);
        pipe.read_native_rows([x - left, y - top, w, h], &mut data).map_err(|e| e.to_string())?;
        ImageF32::new(w, h, 4, data).map_err(|e| e.to_string())
    }

    pub fn resident_detail(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        window: [u32; 4],
        inner: [u32; 4],
        display: NativeGpuDisplay,
    ) -> Result<
        (
            wgpu::Texture,
            impl FnOnce() -> Result<ImageF32, crate::gpu::GpuError> + Send + Sync + use<>,
        ),
        String,
    > {
        self.resident_detail_overlay(pipe, source, history, window, inner, display, &[])
    }

    pub fn resident_detail_overlay(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        window: [u32; 4],
        inner: [u32; 4],
        display: NativeGpuDisplay,
        layers: &[(&crate::gpu::OverlayPlane, f32)],
    ) -> Result<
        (
            wgpu::Texture,
            impl FnOnce() -> Result<ImageF32, crate::gpu::GpuError> + Send + Sync + use<>,
        ),
        String,
    > {
        let [l, t, r, b] = source.input.crop;
        let work = self.run_detail(pipe, source, history, window, inner, display)?;
        let [left, top, width, height] = work;
        let [x, y, w, h] = inner;
        if x < left || y < top || pipe.native_frame_size().map_err(|e| e.to_string())? != (width, height) {
            return Err("unexpected detail bounds".into());
        }
        let grain=if history.effects.grain_amount>0. {
            let full=super::detail_extent(source,history,[source.input.width-l-r,source.input.height-t-b])?;
            Some(lx_gc_effects::grain::Plan::new(history.effects,source.grain_seed(),full,[x,y]))
        }else{None};
        pipe.detail_snapshot([x - left, y - top, w, h],grain, layers)
            .map_err(|e| e.to_string())
    }

    /// For a zoomed drag with Defringe: the complete picture on the device, its
    /// mean chroma deviation, and only the part around the view on the host.
    pub fn render_fringe_input(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History, full: [u32; 2],
        part: [u32; 4], display: NativeGpuDisplay, options: &crate::defringe::DefringeOptions,
    ) -> Result<(ImageF32, f32), String> {
        // No presence window: the mean reads every pixel.
        let size = self.render_resident(pipe, source, history, None, false, display, None)?;
        if size != (full[0], full[1]) { return Err("unexpected Defringe extent".into()); }
        crate::cancel::check()?;
        let mean = pipe.mean_chroma_deviation(&options.kernel()).map_err(|e| e.to_string())?;
        crate::cancel::check()?;
        Ok((pipe.read_linear_part(part).map_err(|e| e.to_string())?, mean))
    }

    // A masked readback and a displayed texture must select the same
    // reconstruction area, including any support needed by the mask.
    fn run_detail(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History,
        window: [u32; 4], inner: [u32; 4], display: NativeGpuDisplay,
    ) -> Result<[u32; 4], String> {
        let [l, t, r, b] = source.input.crop;
        let full = [source.input.width - l - r, source.input.height - t - b];
        let work = if window[0..2] == [0, 0] && window[2..4] == super::detail_extent(source, history, full)? {
            let part =
                presence_tail_window(pipe, source, history, window, inner).filter(|_| display.grade.is_identity());
            self.render_resident(pipe, source, history, None, false, display, part)?;
            part.unwrap_or(window)
        } else {
            if history.profiled_noise.is_some() && !super::global_warp_input(history)
                && super::zoom_halo(source, history).is_some()
                && history.lens_profile.is_none()
            {
                // Drop just the wavelet reach. Keep downstream support and
                // align the start to the capture sharpening block grid.
                let [x, y, w, h] = window;
                let dx = if x == 0 { 0 } else { 224 };
                let dy = if y == 0 { 0 } else { 224 };
                let cw = w.saturating_sub(
                    dx + if x + w == source.input.width - l - r {
                        0
                    } else {
                        224
                    },
                );
                let ch = h.saturating_sub(
                    dy + if y + h == source.input.height - t - b {
                        0
                    } else {
                        224
                    },
                );
                let part = [x + dx, y + dy, cw, ch];
                let cut = inner[0] >= part[0]
                    && inner[1] >= part[1]
                    && inner[0] + inner[2] <= part[0] + cw
                    && inner[1] + inner[3] <= part[1] + ch;
                // They need their own support behind the denoiser.
                let fringes = !history.retouch.is_empty() || super::cacorrect::residual(history)?.is_some();
                pipe.with_resident_display(None, |pipe| -> Result<(), String> {
                    self.prepare_window(pipe, source, history, window, display, false)?;
                    if cut && !fringes {
                        pipe.crop_after_noise([dx, dy, cw, ch]);
                    }
                    pipe.run().map_err(|e| e.to_string())?;
                    self.camera_renders = pipe.native_camera_renders();
                    Ok(())
                })?;
                if cut && !fringes { part } else { window }
            } else {
                self.run_window(pipe, source, history, window, display)?;
                window
            }
        };
        Ok(work)
    }

    fn run_window(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History,
        rect: [u32; 4], display: NativeGpuDisplay,
    ) -> Result<(), String> {
        if super::global_warp_input(history) {
            pipe.with_resident_display(None, |pipe| {
                self.prepare_window(pipe, source, history, rect, display, false)?;
                pipe.run().map_err(|e| e.to_string())
            })?;
            self.camera_renders = pipe.native_camera_renders();
            return Ok(());
        }
        self.prepare_window(pipe, source, history, rect, display, false)?;
        if history.profiled_noise.is_some() && super::zoom_halo(source, history).is_none() {
            // The 224-pixel post-wavelet trim above assumes sensor axes.
            // Keep the complete mapped window but retain its denoised plane
            // across Exposure changes just as the unturned route does.
            pipe.with_resident_display(None, |pipe| pipe.run()).map_err(|e| e.to_string())?;
        } else {
            pipe.run().map_err(|e| e.to_string())?;
        }
        self.camera_renders = pipe.native_camera_renders();
        Ok(())
    }

    fn prepare_window(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History,
        rect: [u32; 4], mut display: NativeGpuDisplay, gpu_masks: bool,
    ) -> Result<(), String> {
        self.bind_source(pipe, source);
        if history.structure!=0. && !pipe.structure_ready(stock::structure_key(source,history,None)?) {
            self.render_resident(pipe,source,history,None,gpu_masks,display,None)?;
        }
        let uploaded = self.mosaic.is_none();
        prepare_gpu_with_mosaic(pipe, source, history, None, Some(&mut self.mosaic),
            gpu_masks, Some(rect))?;
        if uploaded && self.mosaic.is_some() { self.mosaic_uploads += 1; }
        if display.scale == NativeGpuDisplay::PHOTO_SCALE { display.scale = 1.0; }
        apply_native_display(pipe, display)
    }

    pub fn render_shared(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        fit: Option<[u32; 2]>,
        trace: Option<PathBuf>,
    ) -> Result<Arc<ImageF32>, String> {
        self.render(pipe, source, history, fit, trace, false, NativeGpuDisplay::default())
    }

    pub fn render_shared_display(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        fit: Option<[u32; 2]>,
        display: NativeGpuDisplay,
    ) -> Result<Arc<ImageF32>, String> {
        self.render(pipe, source, history, fit, None, false, display)
    }

    /// Linear Rec.2020 for one export, with capture sharpening and live Grade.
    /// Full size has the same pixels as the Develop render of this history, but
    /// sensor bands give up their buffers early. A picture that Develop still
    /// holds is shared.
    ///
    /// With `output_roi`, finalscale runs on the GPU after sharpening and only its
    /// output is read back. The flag says whether it did. If not, because the plan
    /// does not fit or Develop holds the picture, the result is full size and the
    /// caller has to resize it.
    pub fn render_export_linear(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        gpu_masks: bool,
        display: NativeGpuDisplay,
        output_roi: Option<&dyn Fn(u32, u32) -> Result<lx_op_finalscale::Roi, String>>,
    ) -> Result<(Arc<ImageF32>, bool), String> {
        self.bind_source(pipe, source);
        let key = FitKey::full(history, gpu_masks, display)?;
        if let Some(image) = self.held_full(&key) {
            return Ok((image, false));
        }
        pipe.set_native_stage_trace(None);
        if let Some([w, h, halo]) = linear_bands(pipe, source, history, &key) {
            if let Some(output_roi) = output_roi.filter(|_| halo == 0) {
                let output = output_roi(w, h)?;
                if let Some(image) = self.resize_in_bands(
                    pipe, source, history, [w, h], &output, gpu_masks, display, true,
                )? {
                    return Ok((Arc::new(image), true));
                }
            }
            let image = self.render_bands(pipe, source, history, display, [w, h, halo], gpu_masks, false, true)?;
            return Ok((Arc::new(image), false));
        }
        self.run_whole_linear(pipe, source, history, gpu_masks, display)?;
        if let Some(output_roi) = output_roi {
            let (w, h) = pipe.native_frame_size().map_err(|e| e.to_string())?;
            let output = output_roi(w, h)?;
            if let Some(image) = self.resize_whole(pipe, &output, true)? {
                return Ok((Arc::new(image), true));
            }
        }
        Ok((Arc::new(read_gpu_linear(pipe)?), false))
    }

    /// The full-size picture of [`Self::render_export_linear`], handed over a few
    /// rows at a time instead of as one host picture. `publish([w, h], row, pixels)`
    /// sees every row once, from the top. `held` bytes of the caller are traced.
    ///
    /// `None` means that nothing was rendered, because the picture does not go
    /// through sensor bands or because Develop already holds it.
    pub fn render_export_rows(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        gpu_masks: bool,
        display: NativeGpuDisplay,
        held: impl Fn([u32; 2]) -> usize,
        mut publish: impl FnMut([u32; 2], usize, &[f32]),
    ) -> Result<Option<[u32; 2]>, String> {
        self.bind_source(pipe, source);
        let key = FitKey::full(history, gpu_masks, display)?;
        let Some([w, h, halo]) = linear_bands(pipe, source, history, &key) else { return Ok(None) };
        if self.held_full(&key).is_some() { return Ok(None); }
        pipe.set_native_stage_trace(None);
        self.each_band(pipe, source, history, display, [w, h, halo], gpu_masks, true, |pipe, y, first, rows| {
            let top = (y + first) as usize;
            pipe.read_export_rows([first, rows], false, held([w, h]), |row, pixels| publish([w, h], top + row, pixels))
        })?;
        Ok(Some([w, h]))
    }

    /// Exports of this source whose finalscale ran on the GPU before readback.
    pub fn gpu_resizes(&self) -> u64 {
        self.gpu_resizes
    }

    /// Count a resize that the caller ran on the pipe itself.
    pub fn count_gpu_resize(&mut self) {
        self.gpu_resizes += 1;
    }

    fn held_full(&self, key: &FitKey) -> Option<Arc<ImageF32>> {
        self.full.as_ref().filter(|(held, _)| held == key).and_then(|(_, image)| image.upgrade())
    }

    /// Leave the finished full-size linear frame on the GPU.
    fn run_whole_linear(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History,
        gpu_masks: bool, display: NativeGpuDisplay,
    ) -> Result<(), String> {
        let uploaded = self.mosaic.is_none();
        run_gpu_with_mosaic(pipe, source, history, None, Some(&mut self.mosaic), gpu_masks, display)?;
        if uploaded && self.mosaic.is_some() {
            self.mosaic_uploads += 1;
        }
        self.camera_renders = pipe.native_camera_renders();
        Ok(())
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
        self.render(pipe, source, history, fit, None, true, NativeGpuDisplay::default())
    }

    /// Drawn-mask Fit with capture sharpening and live Grade on the same graph.
    pub fn render_shared_drawn_display(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        fit: Option<[u32; 2]>,
        display: NativeGpuDisplay,
    ) -> Result<Arc<ImageF32>, String> {
        self.render(pipe, source, history, fit, None, true, display)
    }

    pub fn render_resident_display(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        fit: Option<[u32; 2]>,
        gpu_masks: bool,
        display: NativeGpuDisplay,
    ) -> Result<(u32, u32), String> {
        self.render_resident(pipe, source, history, fit, gpu_masks, display, None)
    }

    fn render_resident(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        fit: Option<[u32; 2]>,
        gpu_masks: bool,
        display: NativeGpuDisplay,
        haze_window: Option<[u32; 4]>,
    ) -> Result<(u32, u32), String> {
        self.bind_source(pipe, source);
        // The pipe has a single mutable display slot. A matching CPU cache
        // key says nothing about its contents after detail, export or abort.
        // Let the graph's dirty plan decide which stages are still resident.
        let uploaded = self.mosaic.is_none();
        pipe.with_resident_display(haze_window, |pipe| run_gpu_with_mosaic(
            pipe, source, history, fit, Some(&mut self.mosaic), gpu_masks, display,
        ))?;
        if uploaded && self.mosaic.is_some() {
            self.mosaic_uploads += 1;
        }
        self.camera_renders = pipe.native_camera_renders();
        let size = pipe.native_frame_size().map_err(|error| error.to_string())?;
        pipe.memory_trace("resident", 0);
        Ok(size)
    }

    fn render(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        fit: Option<[u32; 2]>,
        trace: Option<PathBuf>,
        gpu_masks: bool,
        display: NativeGpuDisplay,
    ) -> Result<Arc<ImageF32>, String> {
        self.bind_source(pipe, source);
        let Some(bounds) = fit.filter(|_| trace.is_none()) else {
            if trace.is_none() {
                let key = FitKey::full(history, gpu_masks, display)?;
                if let Some(image) = self.held_full(&key) {
                    return Ok(image);
                }
                pipe.set_native_stage_trace(None);
                let image = if let Some([w, h, halo]) = linear_bands(pipe, source, history, &key) {
                    self.render_bands(pipe, source, history, display, [w, h, halo], gpu_masks, false, false)?
                } else {
                    self.run_whole_linear(pipe, source, history, gpu_masks, display)?;
                    read_gpu_linear(pipe)?
                };
                let image = Arc::new(image);
                self.full = Some((key, Arc::downgrade(&image)));
                return Ok(image);
            }
            pipe.set_native_stage_trace(trace);
            let uploaded = self.mosaic.is_none();
            let result = render_gpu_with_mosaic(
                pipe, source, history, fit, Some(&mut self.mosaic), gpu_masks, display, true,
            );
            pipe.set_native_stage_trace(None);
            if uploaded && self.mosaic.is_some() {
                self.mosaic_uploads += 1;
            }
            self.camera_renders = pipe.native_camera_renders();
            return result.map(Arc::new);
        };
        let order = history.order();
        let modules = order
            .entries()
            .iter()
            .map(|instance| history.render_effective(instance).map_err(|error| error.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let key = FitKey {
            retouch: history.retouch.clone(),
            lens_profile: history.lens_profile.as_ref().map(|p| (p.0,history.lens_flags)),
            look: history.look.as_ref().map(|l|(l.0,l.2.to_bits())),
            geometry_drag: history.geometry_drag,
            near_mixer: history.near_mixer,
            effects:history.effects,
            structure: history.structure,
            structure_gain: [history.structure_gain, history.structure_input],
            calibration: history.calibration,
            camera_profile: history.camera_profile.as_ref().map(|p| (p.0, history.camera_profile_curve)),
            bounds,
            order: order.clone(),
            modules,
            forms: history.active_forms().to_vec(),
            gpu_masks,
            display,
        };
        if let Some((cached_key, image)) = &self.fit {
            if *cached_key == key {
                // The caller can present the device texture as well as the
                // cached pixels. Restore the matching graph before returning.
                run_gpu_with_mosaic(
                    pipe, source, history, fit, Some(&mut self.mosaic), gpu_masks, display,
                )?;
                return Ok(image.clone());
            }
        }
        let uploaded = self.mosaic.is_none();
        let image = Arc::new(render_gpu_with_mosaic(
            pipe, source, history, fit, Some(&mut self.mosaic), gpu_masks, display, true,
        )?);
        if uploaded && self.mosaic.is_some() {
            self.mosaic_uploads += 1;
        }
        self.camera_renders = pipe.native_camera_renders();
        self.fit = Some((key, image.clone()));
        Ok(image)
    }

    pub fn mosaic_uploads(&self) -> u64 {
        self.mosaic_uploads
    }

    pub fn camera_renders(&self) -> u64 {
        self.camera_renders
    }

    /// Lab export on this source, reusing the resident mosaic upload.
    pub fn render_lab(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
    ) -> Result<ImageF32, String> {
        self.bind_source(pipe, source);
        if !pipe.tracing_native_stages() && exports_in_bands(source, history) {
            let [l, t, r, b] = source.input.crop;
            let [w,h] = super::detail_extent(source,history,[source.input.width-l-r, source.input.height-t-b])?;
            return self.render_bands(pipe, source, history, NativeGpuDisplay::default(), [w, h, 0], false, true, true);
        }
        self.run_whole_lab(pipe, source, history)?;
        read_gpu_lab(pipe)
    }

    /// Leave the finished full-size export frame on the GPU.
    fn run_whole_lab(&mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History) -> Result<(), String> {
        self.bind_source(pipe, source);
        let uploaded = self.mosaic.is_none();
        run_gpu_lab_with_mosaic(pipe, source, history, Some(&mut self.mosaic))?;
        if uploaded && self.mosaic.is_some() {
            self.mosaic_uploads += 1;
        }
        Ok(())
    }
}

/// The size of a full linear render that goes through sensor bands and the halo
/// they need for the Mixer and Texture, or `None` if the whole picture is
/// rendered at once. Those two go in bands only if the picture does not fit a buffer.
fn linear_bands(pipe: &GpuPipe, source: &RawSource, history: &History, key: &FitKey) -> Option<[u32; 3]> {
    if history.structure != 0. { return None; }
    let [l, t, r, b] = source.input.crop;
    let (w, h) = (source.input.width - l - r, source.input.height - t - b);
    let [w,h] = if history.effective(&Instance::base("ashift")).is_ok_and(|s| s.enabled) {
        super::detail_extent(source,history,[w,h]).ok()?
    } else { [w,h] };
    let unmasked = history.active_forms().is_empty()
        && key.modules.iter().all(|row| {
            !row.enabled || row.blend.is_empty() || row.blend.get(..4) == Some(&[0; 4])
        });
    if history.profiled_noise.is_some() && unmasked && key.display.scale == NativeGpuDisplay::PHOTO_SCALE
        && let Some(halo)=super::zoom_halo(source,history) {
        return Some([w,h,halo]);
    }
    let banded = u64::from(w) * u64::from(h) > 16_000_000
        && key.display.scale == NativeGpuDisplay::PHOTO_SCALE
        && ((super::supports_detail_window(source, history) && (key.gpu_masks || unmasked))
            || (super::supports_xtrans_sensor_bands(source, history) && unmasked));
    if banded && std::env::var_os("LX_PIPE_MEMORY").is_some() {
        eprintln!("native full render {w}x{h}: sensor bands");
    }
    if banded { return Some([w, h, 0]); }
    let limit = u64::from(pipe.core().device.limits().max_storage_buffer_binding_size).min(pipe.demosaic_plane_limit());
    let exposures_fit = key.gpu_masks || history.active_forms().is_empty()
        && history.order().entries().iter().filter(|id| id.operation == "exposure")
            .all(|id| history.effective(id).is_ok_and(|state| !state.enabled || word(&state.blend, 0) == 0));
    if source.input.filters == 9 || u64::from(w) * u64::from(h) * 16 <= limit || w < 1024 || !exposures_fit
        || key.display.scale != NativeGpuDisplay::PHOTO_SCALE
    {
        return None;
    }
    super::zoom_halo(source, history).filter(|&halo| halo > 0).map(|halo| [w, h, halo])
}

/// A Lab export ends at a host image, so a large per-pixel edit is rendered in
/// sensor bands to bound the graph and staging allocations, as for linear
/// export. No per-band scale plans or changes to the global highlight reduction.
fn exports_in_bands(source: &RawSource, history: &History) -> bool {
    let [l, t, r, b] = source.input.crop;
    let w = source.input.width.saturating_sub(l).saturating_sub(r);
    let h = source.input.height.saturating_sub(t).saturating_sub(b);
    let [w,h] = if history.effective(&Instance::base("ashift")).is_ok_and(|s| s.enabled) {
        super::detail_extent(source,history,[w,h]).unwrap_or([w,h])
    } else { [w,h] };
    u64::from(w) * u64::from(h) > 16_000_000
        && history.active_forms().is_empty() && super::supports_detail_window(source, history)
        && history.order().entries().iter().all(|id| history.render_effective(id).is_ok_and(|state| {
            !state.enabled || state.blend.is_empty() || state.blend.get(..4) == Some(&[0; 4])
        }))
}

/// Parameters of the Sigmoid analysis replay after the pre-mixer checkpoint.
pub fn mixer_analysis_settings(
    history: &History,
) -> Result<(crate::gpu::AnalysisMixerParams, lx_op_sigmoid::Data), String> {
    let effective = |name| {
        history
            .render_effective(&Instance::base(name))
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

/// Offscreen GPU Develop render. Device or history failures propagate to the caller.
pub fn render_gpu(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<ImageF32, String> {
    render_gpu_with_mosaic(pipe, source, history, fit, None, false, NativeGpuDisplay::default(), true)
}

/// GPU Develop plus optional capture sharpening and live Grade.
pub fn render_gpu_display(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    display: NativeGpuDisplay,
) -> Result<ImageF32, String> {
    render_gpu_with_mosaic(pipe, source, history, fit, None, false, display, true)
}

/// GPU export graph through the Lab colorout boundary, matching Native Export.
pub fn render_gpu_lab(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
) -> Result<ImageF32, String> {
    NativeGpuSourceCache::default().render_lab(pipe, source, history)
}

/// Finalscale for a full-size Lab export, as the CPU export graph runs it:
/// on the finished working RGB picture, after tone mapping. Resampling the
/// sensor picture instead, as Develop does for Fit, gives other pixels.
pub fn resize_export_lab(
    lab: ImageF32,
    output_roi: impl Fn(u32, u32) -> Result<lx_op_finalscale::Roi, String>,
) -> Result<ImageF32, String> {
    use lx_op_finalscale::{Interpolator, Roi, Sampling};
    let output = output_roi(lab.w, lab.h)?;
    if output == Roi::new(0, 0, lab.w as i32, lab.h as i32, 1.0) {
        return Ok(lab);
    }
    let input = stock::export_input(&output, [lab.w, lab.h]);
    let mut lab = lab;
    let (from, to) = (lab.w as usize * 4, input.width as usize * 4);
    if from != to {
        for row in 1..input.height as usize {
            lab.data.copy_within(row * from..row * from + to, row * to);
        }
    }
    lab.data.truncate(to * input.height as usize);
    let mut rgb = vec![0.0; lab.data.len()];
    super::color::lab_to_working_into(&lab.data, &mut rgb);
    let channels = lab.channels;
    drop(lab);
    let mut scaled = vec![0.0; output.width as usize * output.height as usize * 4];
    lx_op_finalscale::process(
        Interpolator::FRESH_CONFIG, Sampling::Export, &mut scaled, &output, &rgb, &input,
    )
    .map_err(|error| format!("Finalscale: {error:?}"))?;
    rgb.resize(scaled.len(), 0.0);
    super::color::working_to_lab_into(&scaled, &mut rgb);
    Ok(ImageF32 { w: output.width as u32, h: output.height as u32, channels, data: rgb })
}

/// Same Lab export graph, reusing a resident mosaic upload when one exists.
pub fn render_gpu_lab_with_mosaic(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    mosaic: Option<&mut Option<wgpu::Buffer>>,
) -> Result<ImageF32, String> {
    run_gpu_lab_with_mosaic(pipe, source, history, mosaic)?;
    read_gpu_lab(pipe)
}

fn run_gpu_lab_with_mosaic(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    mosaic: Option<&mut Option<wgpu::Buffer>>,
) -> Result<(), String> {
    let prepare = std::time::Instant::now();
    prepare_gpu_with_mosaic(pipe, source, history, None, mosaic, false, None)?;
    apply_native_display(pipe, NativeGpuDisplay::default())?;
    let commit = prepare.elapsed();
    let report = pipe.run_whole().map_err(|error| error.to_string())?;
    if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
        eprintln!("native Lab graph commit/upload {commit:?}, run {:?}, stages {:?}", report.wall, report.stage_gpu);
    }
    Ok(())
}

/// Consume the finished frame of an export-only pipe, converting it in place.
fn read_once(pipe: &mut GpuPipe, lab: bool) -> Result<ImageF32, String> {
    let (w, h) = pipe.native_frame_size().map_err(|e| e.to_string())?;
    let mut data = vec![0.0; w as usize * h as usize * 4];
    pipe.read_export_band([0, h], &mut data, lab).map_err(|e| e.to_string())?;
    ImageF32::new(w, h, 4, data).map_err(|e| e.to_string())
}

fn read_gpu_lab(pipe: &mut GpuPipe) -> Result<ImageF32, String> {
    if pipe.exports_once() { return read_once(pipe, true); }
    let readback = std::time::Instant::now();
    let result = pipe.read_native_lab().map_err(|error| error.to_string());
    if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
        eprintln!("native Lab readback {:?}", readback.elapsed());
    }
    result
}

fn render_gpu_with_mosaic(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    mosaic: Option<&mut Option<wgpu::Buffer>>,
    gpu_masks: bool,
    display: NativeGpuDisplay,
    readback: bool,
) -> Result<ImageF32, String> {
    run_gpu_with_mosaic(pipe, source, history, fit, mosaic, gpu_masks, display)?;
    if !readback {
        return Err("resident GPU render does not return CPU pixels".into());
    }
    read_gpu_linear(pipe)
}

fn read_gpu_linear(pipe: &mut GpuPipe) -> Result<ImageF32, String> {
    if pipe.exports_once() { return read_once(pipe, false); }
    let readback = std::time::Instant::now();
    let result = pipe.read_native_linear_rec2020().map_err(|error| error.to_string());
    if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
        eprintln!("native colorout/readback {:?}", readback.elapsed());
    }
    result
}

fn run_gpu_with_mosaic(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    mosaic: Option<&mut Option<wgpu::Buffer>>,
    gpu_masks: bool,
    display: NativeGpuDisplay,
) -> Result<(), String> {
    let prepare = std::time::Instant::now();
    let size = prepare_gpu_with_mosaic(pipe, source, history, fit, mosaic, gpu_masks, None)?;
    let mut display = display;
    if display.scale == NativeGpuDisplay::PHOTO_SCALE {
        let rotate = history.effective(&Instance::base("rotatepixels")).map_err(|e| e.to_string())?.enabled;
        let full = if rotate || history.effective(&Instance::base("ashift")).is_ok_and(|s| s.enabled) {
            let (_, call) = commit_rawprepare(
                source,
                &history.effective(&Instance::base("rawprepare")).map_err(|e| e.to_string())?,
            )?;
            let geometry = Geometry::commit(source, history, [call.width as u32, call.height as u32], false)?;
            (geometry.after_crop.width as u32, geometry.after_crop.height as u32)
        } else {
            let [l, t, r, b] = source.input.crop;
            (source.input.width - l - r, source.input.height - t - b)
        };
        display.scale = NativeGpuDisplay::photo_scale(size, full);
    }
    apply_native_display(pipe, display)?;
    let commit = prepare.elapsed();
    let report = pipe.run_whole().map_err(|error| error.to_string())?;
    if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
        eprintln!("native graph commit/upload {commit:?}, run {:?}, stages {:?}", report.wall, report.stage_gpu);
    }
    Ok(())
}

/// Commit the native Bayer graph for an explicit history and Fit request.
/// The same prepared graph can render a frame or capture the pre-mixer input.
pub fn prepare_gpu(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<(), String> {
    prepare_gpu_with_mosaic(pipe, source, history, fit, None, false, None).map(|_| ())
}

fn prepare_gpu_with_mosaic(
    pipe: &mut GpuPipe,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    mut mosaic: Option<&mut Option<wgpu::Buffer>>,
    gpu_masks: bool,
    window: Option<[u32; 4]>,
) -> Result<(u32, u32), String> {
    let map_error = |error: crate::gpu::GpuError| error.to_string();
    let effective = |op| {
        history
            .render_effective(&Instance::base(op))
            .map_err(|e| e.to_string())
    };
    let input = &source.input;
    let pixels = match &input.pixels {
        RawPixels::MosaicU16(samples) => rawprepare::Src::U16(samples),
        RawPixels::MosaicF32(samples) => rawprepare::Src::F32(samples),
        _ => return Err("native GPU render requires a Bayer or X-Trans mosaic".into()),
    };
    if input.filters == 0 || source.metadata.four_bayer {
        return Err("native GPU render requires a standard Bayer or X-Trans CFA".into());
    }
    let eligibility = gpu_history_eligibility(history);
    if !eligibility.eligible {
        return Err(eligibility.reason.unwrap_or_else(|| "history is not GPU-plan eligible".into()));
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
    if input.filters == 9 {
        let cfa = input.xtrans.ok_or("missing X-Trans CFA for GPU highlights")?;
        let flat = lx_op_rawprepare::shifted_xtrans(
            cfa.as_flattened().try_into().map_err(|_| "invalid X-Trans CFA")?,
            raw.crop[0] as usize,
            raw.crop[1] as usize,
        );
        hl_context.xtrans = std::array::from_fn(|y| std::array::from_fn(|x| flat[y * 6 + x]));
    }
    let demo =
        demosaic::Params::from_bytes(&demo.params).ok_or("invalid demosaic v6 parameters")?;

    let (colorin, correction) = color::commit_colorin(source, history)?;
    if word(&effective("colorin")?.params, 528) != lx_op_colorin::ProfileKind::LinRec2020 as u32 {
        return Err("native GPU render requires a linear Rec.2020 working profile".into());
    }

    let mut geometry = Geometry::commit(source, history, [call.width as u32, call.height as u32], false)?;
    let glow_full=[geometry.after_flip.width as u32,geometry.after_flip.height as u32];
    let effect_long=geometry.after_flip.width.max(geometry.after_flip.height);
    let effect_extent=[geometry.after_crop.width as u32,geometry.after_crop.height as u32];
    let planned_crop = geometry.crop.is_some()
        && (geometry.after_crop.width != geometry.after_flip.width
            || geometry.after_crop.height != geometry.after_flip.height);
    // Plan the same sensor window at unity as at Fit. Cropping after
    // RCD changes its border neighbourhood and the highlights reduction.
    let fitting = fit.is_some();
    let cropped = geometry.crop.is_some();
    let orientation = geometry.flip.unwrap_or(0);
    let rotate_on = geometry.rotate.is_some();
    let warped = geometry.warp.is_some();
    if planned_crop && input.filters != 9 && demo.demosaicing_method != demosaic::method::RCD {
        return Err("planned GPU crop requires RCD demosaic".into());
    }
    // Fitted after the turn, and read from the far edge where the turn reverses
    // an axis. That edge is the rounded size, which can be one pixel larger.
    let turned = fitting && orientation != 0;
    let output = if let Some([x, y, w, h]) = window {
        demosaic::Roi::new(x.into(), y.into(), w.into(), h.into())
    } else if planned_crop || rotate_on || warped || turned {
        super::bayer::fit_roi(
            [geometry.after_crop.width as u32, geometry.after_crop.height as u32],
            fit,
        )?
    } else {
        super::bayer::fit_roi([call.width as u32, call.height as u32], fit)?
    };
    if warped {
        geometry::check_warp_plane(output.width as u32,output.height as u32)?;
    }
    // Clarity runs as an instance of its own.
    let mut clarity=false;
    for id in history.order().entries().iter().filter(|id| id.operation == "bilat") {
        clarity |= history.render_effective(id).map_err(|e| e.to_string())?.enabled;
    }
    let cut=pipe.haze_cut(clarity);
    let mut glow_window_key=None;
    if history.effects.selected_glow().amount>0. && (window.is_some() || cut.is_some() || planned_crop || (fit.is_none() && effect_long>2048)) {
        let long=(effect_long as f32*output.scale).round() as usize;
        let key=super::hash::mix_u64(stock::glow_key(history,fit,glow_full[0] as usize,glow_full[1] as usize,long)?,source.cache_id);
        if !pipe.has_glow(key) {
            let mut whole=history.clone();
            if planned_crop {whole.set_enabled("crop",false).map_err(|e|e.to_string())?;}
            let bounds=Some([2048,2048]);
            pipe.with_glow_camera(|pipe|run_gpu_with_mosaic(pipe,source,&whole,bounds,mosaic.as_deref_mut(),gpu_masks,NativeGpuDisplay::default()))?;
        }
        glow_window_key=Some(key);
    }
    let mut local_noise = false;
    let planned_camera = if planned_crop || window.is_some() || rotate_on || warped || turned {
        let output_roi = lx_op_finalscale::Roi::new(
            output.x as i32, output.y as i32, output.width as i32, output.height as i32, output.scale,
        );
        let (planned, camera, local) = geometry.plan_window(output_roi, window.is_some(), history);
        local_noise = local;
        geometry = planned;
        Some(if history.geometry_drag {
            geometry.preview_input(camera,pipe.prior_camera_roi())
        } else { camera })
    } else {
        None
    };
    let fringes = super::cacorrect::residual(history)?;
    let mut camera_request = planned_camera;
    let mut fringe_window = None;
    if let (Some(params), Some(inner), true) = (&fringes, planned_camera, window.is_some()) {
        if rotate_on {
            return Err("colour fringes on a rotated sensor need the whole picture".into());
        }
        let extent = [call.width as u32, call.height as u32];
        // The complete crop starts and ends at its own border, not the sensor's.
        let whole = geometry::cropped_sensor(source, history, extent)?
            .unwrap_or(lx_op_finalscale::Roi::new(0, 0, call.width as i32, call.height as i32, 1.));
        let [x, y, w, h] = super::cacorrect::padded(params,
            [inner.x - whole.x, inner.y - whole.y, inner.width, inner.height],
            [whole.width, whole.height], input.filters == 9)?;
        let [x, y] = [whole.x + x, whole.y + y];
        camera_request = Some(lx_op_finalscale::Roi::new(x, y, w, h, inner.scale));
        fringe_window = Some(crate::gpu::FringeWindow {
            whole: extent,
            origin: [x as u32, y as u32],
            inner: [(inner.x - x) as u32, (inner.y - y) as u32, inner.width as u32, inner.height as u32],
        });
    }
    // A cropped picture at unity keeps the reduction grid of the whole one,
    // as the CPU does, so 100 % windows and exports agree.
    if let (Some(_), Some(camera), None) = (&fringes, planned_camera, window)
        && camera.scale == 1. && !rotate_on && camera.x >= 0 && camera.y >= 0
        && camera.x + camera.width <= call.width as i32 && camera.y + camera.height <= call.height as i32
    {
        fringe_window = Some(crate::gpu::FringeWindow {
            whole: [call.width as u32, call.height as u32],
            origin: [camera.x as u32, camera.y as u32],
            inner: [0, 0, camera.width as u32, camera.height as u32],
        });
    }
    let (roi_x, roi_y, width, height, scale) = if rotate_on || warped {
        (0, 0, output.width as i32, output.height as i32, output.scale)
    } else if let Some(camera) = planned_camera {
        // Windowed bands keep the sensor origin so drawn masks stay registered.
        let origin = window.is_some();
        (
            if origin { camera.x.max(0) } else { 0 },
            if origin { camera.y.max(0) } else { 0 },
            camera.width,
            camera.height,
            camera.scale,
        )
    } else {
        (0, 0, output.width as i32, output.height as i32, output.scale)
    };

    if eligibility.stages.iter().any(|op| matches!(*op, "bilat" | "atrous" | "hazeremoval")) {
        if !pipe.presence_fits(width as u32, height as u32, eligibility.stages.contains(&"hazeremoval")) {
            return Err("Presence picture exceeds device limits".into());
        }
    }

    let crop = if planned_crop {
        None
    } else {
        geometry.crop.map(|(data, pipe_kind)| {
            let roi = lx_op_crop::modify_roi_out(
                &data,
                &geometry::as_crop_roi(geometry.after_flip),
                pipe_kind,
            );
            lx_op_crop::Roi::new(roi.x, roi.y, roi.width, roi.height)
        })
    };
    let options = NativeOptions {
        orientation: geometry.flip.unwrap_or(0),
        crop,
        finalscale: None,
        gamma: Default::default(),
    };

    // Exact Lab export passes no Fit box. Its dimensions and isotropic
    // scale must still distinguish both checkpoints from a full Develop.
    // One device pipe can alternate between multiple decoded documents.
    let roi_key = |hash| {
        let key = super::hash::mix_u64(hash, source.cache_id);
        match window {
            Some(rect) => rect.into_iter().fold(super::hash::mix_u64(key, 0x524f49),
                |hash, value| super::hash::mix_u64(hash, value.into())),
            None => key,
        }
    };
    // Camera replay also compares the exact input ROI, including scale.
    let camera_key = if warped && history.geometry_drag {
        // Window belongs to the downstream prefix. Camera replay checks
        // the actual planned sensor rectangle separately.
        super::hash::mix_u64(cache_hash(history,None,|op| through_camera(op) && op!="ashift")?,source.cache_id)
    } else { roi_key(cache_hash(history, fit, |op| (through_camera(op) && op != "ashift") || (!warped && op == "crop"))?) };
    // Exposure blends consume the camera profile. Grouped drawn masks
    // and CPU-composed exposure history use different graph inputs.
    let prefix_key = super::hash::mix_u64(
        roi_key(cache_hash(history, fit, |op| through_crop(op) || op == "colorin")?),
        u64::from(gpu_masks),
    );
    let ca = effective("cacorrect")?;
    let corrected = ca.enabled && super::cacorrect::phase(source, filters).is_some()
        && history.ai_camera.is_none();
    let sensor_key = if corrected { None } else if mosaic.is_some() && highlights_params.mode == highlights::mode::OPPOSED
        && ((input.filters != 9 && demo.demosaicing_method == demosaic::method::RCD)
            || input.filters == 9)
    {
        Some(super::hash::mix_u64(cache_hash(history, None, |op|
            matches!(op, "rawprepare" | "temperature" | "highlights"))?, source.cache_id))
    } else { None };
    let demosaic_key = if history.profiled_noise.is_some() {
        roi_key(cache_hash(history, fit, |op| (through_camera(op) && op != "denoiseprofile") || op == "crop")?)
    } else { camera_key };
    let reuse = mosaic.as_ref().and_then(|buffer| buffer.as_ref()).is_some()
        && pipe.native_source_ready()
        && (pipe.native_camera_key() == camera_key || pipe.native_demosaic_key() == Some(demosaic_key));
    if corrected {
        if ca.params.as_slice() != [0,0,0,0,2,0,0,0] {
            return Err("unsupported non-default Bayer CA parameters".into());
        }
        require_unblended(&ca, &Instance::base("cacorrect"))?;
        // Use the CPU sensor ordering, including whole-plane highlight recovery.
        // A viewport change invalidates the camera, never the sensor samples.
        let workers = if pipe.exports_once() { stock::EXPORT_REFERENCE_WORKERS } else { 1 };
        let key = super::hash::mix_u64(super::cacorrect::sensor_key(history, workers)?, source.cache_id);
        if pipe.corrected_key() == Some(key) {
            if pipe.native_camera_key() == camera_key {
                pipe.reset_native_optional_controls();
            } else {
                pipe.reset_corrected_view();
            }
            pipe.set_native_options(options).map_err(map_error)?;
        } else {
            let mut prefix = super::process(source, history, |_, _| {})?;
            let phase = super::cacorrect::phase(source, prefix.filters).ok_or("invalid Bayer CA phase")?;
            let full = demosaic::Roi::new(0, 0, prefix.width.into(), prefix.height.into());
            super::cacorrect::apply(source, history, &mut prefix, phase, &full, workers,
                &mut highlights::opposed::OpposedCache::cold(), |_| {})?;
            let plane = prefix.pixels;
            pipe.reset_native_history_controls();
            pipe.upload_native_bayer(&plane, call.width as u32, call.height as u32, filters,
                demosaic::processed_maximum(&hl_context.processed_maximum), options).map_err(map_error)?;
            pipe.mark_corrected(key, [input.width, input.height], [raw.crop[0], raw.crop[1]],
                demosaic::processed_minimum(&hl_context.processed_maximum));
        }
        let whole = lx_op_finalscale::Roi::new(0, 0, call.width as i32, call.height as i32, 1.);
        pipe.set_corrected_window(match window {
            Some(_) => Some(super::lens::cropped_mosaic(source, history, [call.width as u32, call.height as u32])?
                .unwrap_or(whole)),
            None => None,
        });
    } else if reuse {
        pipe.reset_native_optional_controls();
        pipe.set_native_options(options).map_err(map_error)?;
    } else {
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
            options,
            mosaic,
        )
        .map_err(map_error)?;
    }
    pipe.hot_pixels = super::hot_settings(history)?;
    pipe.attach_ai_camera(history.ai_camera.clone());
    pipe.set_sensor_key(sensor_key);
    pipe.set_native_cache_keys(camera_key, prefix_key);
    pipe.set_native_demosaic_key(demosaic_key);
    // Keep the kernel and its reusable scratch when only controls change.
    if !history.order().entries().iter().any(|id| id.operation == "denoiseprofile"
        && history.render_effective(id).is_ok_and(|state| state.enabled)) {
        let _ = pipe.set_native_denoiseprofile(None);
    }
    let _ = pipe.set_native_rotatepixels(None);
    let _ = pipe.set_native_shadhi(None, 1.0, 1.0);
    let _ = pipe.set_native_local_contrast(None, 1.0, 1.0);
    if !effective("lens")?.enabled {
        let _ = pipe.set_native_lens_module(None, false);
    }
    if !corrected {
        pipe.set_native_highlights_reference_order();
    }
    pipe.set_native_demosaicing_method(demo.demosaicing_method)
        .map_err(map_error)?;
    pipe.prepare_repairs(source,history,[call.width as u32,call.height as u32],
        planned_camera.unwrap_or(lx_op_finalscale::Roi::new(0,0,width,height,scale)))?;
    pipe.set_native_fringes(match &fringes {
        Some(params) => {
            if word(params, 16) != 0 {
                return Err("refined colour fringes have no GPU twin".into());
            }
            Some(crate::gpu::Fringes {
                guide: word(params, 0).min(2),
                mode: word(params, 12),
                radius: f32::from_bits(word(params, 4)),
                strength: f32::from_bits(word(params, 8)),
                window: fringe_window,
            })
        }
        None => None,
    });
    if let Some(camera) = camera_request {
        pipe.set_native_bayer_export_fit(camera).map_err(map_error)?;
    } else if fitting || effective("lens")?.enabled {
        pipe.set_native_bayer_export_fit(lx_op_finalscale::Roi::new(0, 0, width, height, scale))
            .map_err(map_error)?;
    }
    pipe.set_native_ashift(geometry.warp.map(|w| (w,geometry.before_warp,geometry.before_flip))).map_err(map_error)?;
    if rotate_on {
        let camera = planned_camera.ok_or("rotatepixels requires a planned camera ROI")?;
        pipe.set_native_rotate_plan(Some((camera, geometry.before_warp))).map_err(map_error)?;
    } else {
        pipe.set_native_rotate_plan(None).map_err(map_error)?;
    }
    let sigmoid = effective("sigmoid")?.enabled;
    if effective("filmicrgb")?.enabled && (sigmoid || effective("agx")?.enabled) {
        return Err("native GPU Filmic requires an exclusive tone mapper".into());
    }
    let filmic = effective("filmicrgb")?;
    pipe.retire_filmic(filmic.enabled, filmic.enabled &&
        edit_params::filmic(&filmic.params)?.enable_highlight_reconstruction != 0);
    pipe.set_native_history_sigmoid(sigmoid);
    let effect_size=if window.is_some(){effect_extent}else if orientation&4!=0 && planned_camera.is_none(){[height as u32,width as u32]}else{[output.width as u32,output.height as u32]};
    let origin=window.map(|[x,y,_,_]|[x,y]).or(cut).unwrap_or_default();
    let glow=history.effects.selected_glow();
    if let Some(key)=glow_window_key {
        let [dx,dy]=cut.unwrap_or_default();
        pipe.glow_window(key,glow.amount/100.,(effect_long as f32*output.scale).round().max(1.),[geometry.after_flip.x.max(0) as u32+dx,geometry.after_flip.y.max(0) as u32+dy])?;
    } else if glow.amount>0. {
        let [w,h]=effect_size.map(|x|x as usize);
        let long=(effect_long as f32*scale).round() as usize;
        let key=super::hash::mix_u64(stock::glow_key(history,fit,w,h,long)?,source.cache_id);
        pipe.set_glow(Some((key,lx_gc_effects::glow::Plan::commit(history.effects,w,h,long),glow.amount/100.)));
    } else {pipe.set_glow(None);}
    pipe.set_vignette(lx_gc_effects::vignette::Plan::new(history.effects,effect_size,origin));
    pipe.set_creative(history);
    pipe.set_profile_curve(super::camera_look::tone::prepare(history).as_deref());
    let key=if history.structure!=0. {stock::structure_key(source,history,fit)?} else {0};
    if history.structure!=0. && window.is_some() && !pipe.structure_ready(key) {
        return Err("Structure window needs whole-photo guidance".into());
    }
    pipe.set_structure(history.structure, [history.structure_gain, history.structure_input], key, effect_size,
        origin, (effect_long as f32 * output.scale).round() as usize);
    pipe.set_colorin_rec2020(&colorin, correction)
        .map_err(map_error)?;

    let mut exposure_layers = 0;
    let mut exposure_history = false;
    let mut previous = Stage::RawPrepare;
    let mut has_colorout = false;
    let mut clarity = false;
    let mut clarity_key = None;
    let mut texture = false;
    let mut haze = false;
    for instance in history.order().entries() {
        let op = instance.operation.as_str();
        let state = history.render_effective(instance).map_err(|e| e.to_string())?;
        // The export-type Develop pipe returns colorout before display diagnostics.
        if op == "colorout" {
            has_colorout = state.enabled;
            break;
        }
        if !state.enabled {
            continue;
        }
        let stage = gpu_plan_stage(op)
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
        // Develop writes global Presence as an extra, uniform instance.
        // Only the exact full-strength default blend is a replacement.
        if ((op == "bilat" && !clarity) || (op == "atrous" && !texture)
            || (op == "hazeremoval" && !haze)) && instance.priority != 0 {
            let defaults = history.defaults(instance).map_err(|e| e.to_string())?;
            let mut blend = lx_history::BlendParams::from_bytes(&defaults.blend).map_err(|e| e.to_string())?;
            blend.mask_mode = lx_history::BlendParams::UNIFORM;
            blend.opacity = 100.0;
            if op == "atrous" { blend.mode = 0x1a; }
            if state.blend == blend.to_bytes().map_err(|e| e.to_string())? {
                if op == "hazeremoval" {
                    let params = lx_op_hazeremoval::Params::from_history(3, &state.params)
                        .ok_or("invalid Dehaze parameters")?;
                    if params.compatibility_mode || (window.is_some() && !warped)
                        || (planned_crop && !pipe.is_resident_preview())
                    {
                        return Err("Dehaze requires the full camera picture".into());
                    }
                    pipe.set_native_haze(params);
                    haze = true;
                    continue;
                }
                if op == "atrous" {
                    if effective("sharpen")?.enabled {
                        return Err("Texture before history sharpening requires ordered replay".into());
                    }
                    let params = lx_op_atrous::Params::from_history(2, &state.params)
                        .ok_or("invalid Texture parameters")?;
                    pipe.set_texture_bands(lx_op_atrous::bands(&params, lx_op_atrous::Frame {
                        width: output.width as usize, height: output.height as usize,
                        full_width: call.width as usize, full_height: call.height as usize,
                        scale, input_scale: 1.0,
                    }));
                    texture = true;
                    continue;
                }
                let params = edit_params::local_contrast(&state.params)?;
                pipe.set_native_local_contrast(Some(&params), scale, 1.0).map_err(map_error)?;
                if width.min(height) >= 4 && !pipe.exports_once() {
                    clarity_key = Some(super::hash::mix_u64(
                        roi_key(cache_hash(history, fit, |op| op != "bilat")?), u64::from(gpu_masks),
                    ));
                }
                clarity = true;
                continue;
            }
        }
        if instance.priority != 0 {
            return Err(format!(
                "unsupported native GPU stage {op}[{}]",
                instance.priority
            ));
        }
        require_unblended(&state, instance)?;
        match op {
            "rawprepare" | "temperature" | "highlights" | "hotpixels" | "cacorrect" | "cacorrectrgb" | "demosaic" | "colorin" | "finalscale"
            | "flip" | "crop" | "ashift" => {}
            "denoiseprofile" => {
                pipe.set_native_denoiseprofile(Some(commit_denoise(
                    source,
                    &state,
                    &call,
                    wb.coeffs,
                    hl_context.processed_maximum,
                    scale,
                )?))
                .map_err(map_error)?;
                if history.profiled_noise.is_some()
                    && (local_noise || (window.is_some() && !warped)
                        || (fit.is_none() && !planned_crop && !rotate_on && history.lens_profile.is_none()))
                {
                    pipe.set_noise_statistics(super::noise_statistics(source, history)?);
                }
            }
            "rotatepixels" => {
                let params = lx_op_rotatepixels::Params::from_bytes(
                    state.params.as_slice().try_into().map_err(|_| "invalid rotatepixels parameters")?,
                );
                pipe.set_native_rotatepixels(Some((
                    lx_op_rotatepixels::commit_params(params, true),
                    lx_op_finalscale::Interpolator::FRESH_CONFIG,
                )))
                .map_err(map_error)?;
            }
            "sharpen" => {
                let bytes: &[u8; 12] = state.params.as_slice().try_into()
                    .map_err(|_| "invalid sharpen v1 parameters")?;
                let params = lx_op_sharpen::Params {
                    radius: f32::from_bits(word(bytes, 0)),
                    amount: f32::from_bits(word(bytes, 4)),
                    threshold: f32::from_bits(word(bytes, 8)),
                };
                pipe.set_sharpen(&params, scale, 1.0);
            }
            "bilat" => {
                clarity = true;
                pipe.set_native_local_contrast(Some(&edit_params::local_contrast(&state.params)?), scale, 1.0)
                    .map_err(map_error)?;
            }
            "lens" => {
                if let Some(profile) = super::lens::calibration(source, history)? {
                    pipe.set_native_lcp(profile, source.metadata.monochrome).map_err(map_error)?;
                    continue;
                }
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
            "channelmixerrgb" => {
                let (params, context, profiles) =
                    color::commit_channel_context(source, history, instance)?;
                let look = super::camera_look::prepare(source, history, instance);
                pipe.set_channelmixerrgb_look(&params, &context, &profiles, look.as_ref())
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
            "colorbalancergb" => {
                let (params, controls) = edit_params::color_balance(&state.params)?;
                pipe.set_colorbalance_with(&params, &lx_op_colorbalancergb::WorkProfile::linear_rec2020(), controls);
            }
            "basecurve" => pipe
                .set_native_basecurve(&edit_params::basecurve(&state.params)?, scale, 1.0, history.look.is_some())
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
                // A single native full or Fit frame, never a band or a masked replay.
                if params.enable_highlight_reconstruction != 0 && window.is_none()
                    && !gpu_masks && history.active_forms().is_empty() && history.profiled_noise.is_none()
                {
                    use super::hash::{cache_hash, mix_u64};
                    let key = cache_hash(history, fit, |op| op != "filmicrgb")?;
                    pipe.filmic_input_key(mix_u64(key, source.cache_id));
                }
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
            x: roi_x, y: roi_y, width: width as usize, height: height as usize, scale,
        };
        if gpu_masks {
            if effective("lens")?.enabled || !pipe.try_set_grouped_exposures(
                history, bias, [input.width, input.height], raw.crop, roi, None,
            ).map_err(map_error)? {
                return Err("unsupported drawn exposure history for the native GPU graph".into());
            }
        // The picture stays on the device when the masks only pass rawprepare.
        } else if effective("lens")?.enabled || rotate_on || warped || orientation != 0 || cropped
            || !pipe.try_set_grouped_exposures(
                history, bias, [input.width, input.height], raw.crop, roi, Some(colorin.camera_to_lab()),
            ).map_err(map_error)?
        {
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
    if fit.is_some() && !effective("lens")?.enabled {
        pipe.retain_grouped_camera([preparation, temperature, highlight, effective("demosaic")?]);
    }
    pipe.set_native_linear_output(fitting);
    pipe.set_near_mixer(history.near_mixer);
    pipe.prepare_presence_checkpoints(clarity_key, haze);
    Ok((output.width as u32, output.height as u32))
}

fn commit_denoise(
    source: &RawSource,
    state: &ModuleDefaults,
    call: &lx_op_rawprepare::Call,
    temperature: [f32; 4],
    processed_maximum: [f32; 4],
    scale: f32,
) -> Result<(lx_op_denoiseprofile::Committed, lx_op_denoiseprofile::Geometry), String> {
    use lx_op_denoiseprofile as denoise;
    static PROFILES: std::sync::LazyLock<denoise::ProfileDatabase> =
        std::sync::LazyLock::new(denoise::ProfileDatabase::shipped);
    let params = denoise::Params::from_history(denoise::HISTORY_VERSION, &state.params, None)
        .map_err(|error| format!("invalid profiled denoise parameters: {error:?}"))?;
    let image = &source.metadata;
    let camera = denoise::Camera {
        maker: &image.camera_make,
        model: &image.camera_model,
        iso: image.iso,
        highlight_preservation_ev: image.highlight_preservation_ev,
    };
    Ok((
        denoise::commit(&params, Some(&PROFILES), camera),
        denoise::Geometry {
            width: call.width as usize,
            height: call.height as usize,
            full_width: source.input.width as usize,
            full_height: source.input.height as usize,
            roi_scale: scale,
            input_scale: 1.0,
            pipe: denoise::PipeKind::Export,
            temperature: temperature[..3].try_into().unwrap(),
            processed_maximum,
        },
    ))
}

// lcm(92, 32) = 736. Keep at least one complete RCD tile and
// one capture block on both sides of a seam.
fn sensor_bands(h: u32) -> impl Iterator<Item = (u32, u32, u32, u32)> {
    band_rows(h, BAYER_BAND_GRID, BAYER_BAND_HALO, 1856)
}

/// Bands of a Bayer export. Every plane of the graph has the height of a band,
/// so this uses the smallest limit that still gives every picture height a band:
/// one grid step above the least height. On 5520 rows that is seven bands of
/// 1104 rows instead of four of 1840, for 5% more rendered rows.
fn export_sensor_bands(h: u32) -> impl Iterator<Item = (u32, u32, u32, u32)> {
    band_rows(h, BAYER_BAND_GRID, BAYER_BAND_HALO, 2 * BAYER_BAND_HALO + 2 * BAYER_BAND_GRID - 1)
}

const BAYER_BAND_GRID: u32 = 736;
const BAYER_BAND_HALO: u32 = 160;
const XTRANS_BAND_GRID: u32 = 96;
const XTRANS_BAND_HALO: u32 = 54;

// Dual Markesteijn reaches 17 mosaic pixels; the dual mask then reads
// Scharr ±1 and a radius-4 Gaussian, so 22. Capture sharpening decides
// early-stop on 32-row tiles, so the published interior sits one capture
// block past that reach. Origins stay on the 6×6 CFA and the 32-row block.
fn xtrans_sensor_bands(h: u32) -> impl Iterator<Item = (u32, u32, u32, u32)> {
    band_rows(h, XTRANS_BAND_GRID, XTRANS_BAND_HALO, 1644)
}

/// Bands of one common height, each starting on a multiple of `grid`, as
/// `(y, height, first interior row, interior rows)`. A shorter last band would
/// free every plane of the graph and allocate it again at the new size. The
/// last band therefore starts early enough to fill the height, and the height
/// is the one up to `max` that renders the fewest rows in total.
fn band_rows(h: u32, grid: u32, halo: u32, max: u32) -> impl Iterator<Item = (u32, u32, u32, u32)> {
    let least = 2 * halo + grid;
    let plan = |last: u32| {
        let height = h - last;
        let step = (height - 2 * halo) / grid * grid;
        (height, step, last.div_ceil(step) + 1)
    };
    let (height, step, count) = (1..=h / grid)
        .map(|k| k * grid)
        .filter(|&last| h > max && (least..=max).contains(&(h - last)))
        .map(plan)
        .min_by_key(|&(height, _, count)| (height * count, height))
        .unwrap_or((h, h, 1));
    (0..count).map(move |i| {
        let start = |i: u32| (i * step).min(h - height);
        let end = |i: u32| if i + 1 == count { h } else { start(i) + height - halo };
        let first = if i == 0 { 0 } else { end(i - 1) };
        (start(i), height, first - start(i), end(i) - first)
    })
}

#[test]
fn sensor_bands_partition_every_row_with_phase_and_halo() {
    for h in [1, 1472, 1473, 1632, 1633, 1791, 1792, 1856, 1857, 4032, 5520, 10000] {
        for bands in [sensor_bands(h).collect::<Vec<_>>(), export_sensor_bands(h).collect()] {
            let mut next = 0;
            for (y, height, first, rows) in bands {
                assert_eq!((y % 92, y % 32), (0, 0));
                assert_eq!(y + first, next);
                assert!(y == 0 || first >= 144);
                assert!(y + height == h || height >= first + rows + 144);
                next += rows;
            }
            assert_eq!(next, h);
        }
    }
}

#[test]
fn export_bands_stay_low_at_every_height() {
    for h in 1792..=9000 {
        let bands: Vec<_> = export_sensor_bands(h).collect();
        assert!(bands.len() > 1 && bands.iter().all(|band| band.1 <= 1791), "{h}: {bands:?}");
    }
    let shape = |h| export_sensor_bands(h).map(|band| band.1).collect::<Vec<_>>();
    assert_eq!(shape(4032), [1088; 5]);
    assert_eq!(shape(5520), [1104; 7]);
}

/// Band height is a memory choice only. The rows that two windows of different
/// height and origin both publish have the same bits, at default sharpening.
#[test]
fn sharpened_rows_do_not_depend_on_the_band_height() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/corpus/d750.nef");
    let source = crate::raw_input::open(&path, lx_par::threads()).expect("open D750 fixture");
    let history = source.history(Default::default()).expect("D750 history");
    let display = NativeGpuDisplay {
        sharpening: Some((Sharpening::default(), Output::Image)),
        scale: NativeGpuDisplay::PHOTO_SCALE,
        ..Default::default()
    };
    let core = crate::gpu::Core::headless().expect("headless GPU device");
    let rows = |y: u32, height: u32| {
        let mut pipe = GpuPipe::with_core(core.clone()).unwrap();
        NativeGpuSourceCache::default()
            .prepare_window(&mut pipe, &source, &history, [0, y, 2048, height], display, false).unwrap();
        pipe.run_sensor_band(true).unwrap();
        let mut pixels = vec![0.0; 2048 * 768 * 4];
        pipe.read_export_band([896 - y, 768], &mut pixels, false).unwrap();
        pixels
    };
    let (tall, low) = (rows(0, 1824), rows(736, 1088));
    assert!(tall.iter().zip(&low).all(|(a, b)| a.to_bits() == b.to_bits()));
}

#[test]
fn bayer_lab_band_reclaims_scratch_and_matches_the_copy_path_bit_for_bit() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/corpus/d750.nef");
    let source = crate::raw_input::open(&path, lx_par::threads()).expect("open D750 fixture");
    let history = source.history(Default::default()).expect("D750 history");
    assert!(super::supports_detail_window(&source, &history));
    let core = crate::gpu::Core::headless().expect("headless GPU device");
    let render = |bayer_lab_band| {
        let mut pipe = GpuPipe::with_core(core.clone()).unwrap();
        let mut cache = NativeGpuSourceCache::default();
        let mut first_band_bytes = 0;
        let mut pixels = Vec::new();
        // Exercise both the packed ping handoff and the padded copy, on one
        // pipe with a live recovered sensor and overlapping sensor windows.
        for (width, y) in [(512, 0), (510, 736), (512, 1472)] {
            let height = 1056;
            cache.prepare_window(&mut pipe, &source, &history, [0, y, width, height],
                NativeGpuDisplay::default(), false).unwrap();
            pipe.run_sensor_band(bayer_lab_band).unwrap();
            assert_eq!(pipe.native_frame_size().unwrap(), (width, height));
            if y == 0 {
                first_band_bytes = pipe.memory().pool_bytes;
            }
            let start = pixels.len();
            pixels.resize(start + width as usize * 736 * 4, 0.0);
            pipe.read_native_band([0, 160, width, 736], &mut pixels[start..], true).unwrap();
        }
        (pixels, first_band_bytes)
    };
    let (baseline, baseline_bytes) = render(false);
    let (actual, actual_bytes) = render(true);
    // P8-65: both routes hold less than the export route alone did before.
    let plane = 512 * 1056 * 16;
    assert!(actual_bytes <= baseline_bytes, "{actual_bytes} > {baseline_bytes}");
    assert!(baseline_bytes + plane <= 151_351_296, "{baseline_bytes}");
    assert_eq!(actual.len(), baseline.len());
    assert!(actual.iter().zip(&baseline).all(|(a, b)| a.to_bits() == b.to_bits()));
}

/// The export of a photo at default sharpening. Its bands sharpen in place and
/// drop the sensor scratch, and still have to give the Develop pixels.
#[test]
fn one_shot_sharpened_bands_hold_less_and_keep_every_bit() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work");
    let core = crate::gpu::Core::headless().expect("headless GPU device");
    let display = NativeGpuDisplay {
        sharpening: Some((Sharpening::default(), Output::Image)),
        scale: NativeGpuDisplay::PHOTO_SCALE,
        ..Default::default()
    };
    // The last number is what the first export band held before P8-65.
    for (name, before) in [("corpus/d750.nef", 676_356_096),
        ("fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF", 901_146_624)]
    {
        let source = crate::raw_input::open(&corpus.join(name), lx_par::threads()).expect("open RAW");
        let history = source.history(Default::default()).expect("history");
        let [l, _, r, _] = source.input.crop;
        let w = source.input.width - l - r;
        let height = 960;
        let render = |one_shot: bool| {
            let mut pipe = GpuPipe::with_core(core.clone()).unwrap();
            let mut cache = NativeGpuSourceCache::default();
            let mut held = Vec::new();
            let mut pixels = Vec::new();
            // A packed width, and one that needs row padding. Row 2208 is on the
            // Bayer grid of 736 and on the X-Trans grid of 96.
            for (width, y) in [(w / 16 * 16, 0), (w / 16 * 16 - 6, 2208)] {
                cache.prepare_window(&mut pipe, &source, &history, [0, y, width, height], display, false).unwrap();
                pipe.run_sensor_band(one_shot).unwrap();
                held.push(pipe.memory().pool_bytes);
                let start = pixels.len();
                pixels.resize(start + width as usize * 640 * 4, 0.0);
                if one_shot {
                    pipe.read_export_band([160, 640], &mut pixels[start..], false).unwrap();
                } else {
                    pipe.read_native_band([0, 160, width, 640], &mut pixels[start..], false).unwrap();
                }
            }
            (pixels, held)
        };
        let (develop, develop_held) = render(false);
        let (export, export_held) = render(true);
        // Develop bands hand their planes on as exports do.
        let plane = u64::from(w / 16 * 16) * u64::from(height) * 16;
        assert!(export_held.iter().zip(&develop_held).all(|(export, develop)| export <= develop),
            "{name}: {export_held:?} against {develop_held:?}");
        assert!(develop_held[0] + plane <= before, "{name}: {develop_held:?}");
        assert_eq!(export.len(), develop.len());
        assert!(export.iter().zip(&develop).all(|(a, b)| a.to_bits() == b.to_bits()), "{name}");

        let mut pipe = GpuPipe::with_core(core.clone()).unwrap();
        let full = NativeGpuSourceCache::default()
            .render_shared_display(&mut pipe, &source, &history, None, display).unwrap();
        let (export, _) = NativeGpuSourceCache::default()
            .render_export_linear(&mut pipe, &source, &history, false, display, None).unwrap();
        assert_eq!((export.w, export.h), (full.w, full.h));
        assert!(export.data.iter().zip(&full.data).all(|(a, b)| a.to_bits() == b.to_bits()), "{name} full size");
    }
}

/// End a render at every point where a newer edit can end it. The pool may not
/// lose count of a single plane, whichever plane the render held.
#[test]
fn superseded_renders_return_every_plane() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/corpus/d750.nef");
    let source = crate::raw_input::open(&path, lx_par::threads()).expect("open D750 fixture");
    let core = crate::gpu::Core::headless().expect("headless GPU device");
    let plain = source.history(Default::default()).expect("D750 history");
    let mut noise = plain.clone();
    noise.profiled_noise = Some(Default::default());
    let mut mixer = plain.clone();
    mixer.add_module("colorequal").unwrap();
    mixer.set_enabled("colorequal", true).unwrap();
    mixer.set_param("colorequal", "sat_blue", 1.4).unwrap();
    for (name, history, rows) in [
        ("plain", &plain, None), ("noise", &noise, None),
        ("bands", &plain, Some(1111)), ("mixer", &mixer, None),
    ] {
        let mut pipe = GpuPipe::with_core(core.clone()).unwrap();
        if let Some(rows) = rows { pipe.limit_demosaic_plane(6032 * rows * 16); }
        let mut cache = NativeGpuSourceCache::default();
        let mut render = |pipe: &mut GpuPipe, fit, check| {
            crate::cancel::cancel_at_check(check);
            let result = cache.render_resident_display(pipe, &source, history, Some(fit), false, NativeGpuDisplay::default());
            crate::cancel::cancel_at_check(None);
            result
        };
        let held = |pipe: &GpuPipe| pipe.memory().steady_bytes;
        for fit in [[600, 400], [900, 600], [600, 400], [900, 600]] { render(&mut pipe, fit, None).unwrap(); }
        let expected = held(&pipe);
        let mut points = 0;
        while let Err(error) = render(&mut pipe, [600, 400], Some(points)) {
            assert!(error.contains("superseded"), "{error}");
            render(&mut pipe, [900, 600], None).unwrap();
            assert_eq!(held(&pipe), expected, "{name}: ended at check {points}");
            points += 1;
            assert!(points < 100);
        }
        eprintln!("{name}: {points} points");
        assert!(points >= 5, "{name}: only {points} points");
    }
    superseded_near_mixer_returns_every_plane();
    fringe_input_measures_the_whole_picture();
    for filter in ["noise", "hazeremoval"] {
        let mut edit = plain.clone();
        edit.add_module("ashift").unwrap();
        edit.set_param("ashift", "rotation", 2.).unwrap();
        edit.set_enabled("ashift", true).unwrap();
        if filter == "noise" {
            edit.profiled_noise = Some(Default::default());
        } else {
            let defaults = edit.defaults(&Instance::base(filter)).unwrap();
            let mut blend = lx_history::BlendParams::from_bytes(&defaults.blend).unwrap();
            blend.mask_mode = lx_history::BlendParams::UNIFORM;
            blend.opacity = 100.;
            let params = [0.32f32.to_le_bytes(), 0.5f32.to_le_bytes(),
                0i32.to_le_bytes(), 1i32.to_le_bytes()].concat();
            edit.add_masked_instance(filter, String::new(), Some(&params), &blend, &[]).unwrap();
        }
        let mut pipe = GpuPipe::with_core(core.clone()).unwrap();
        let mut cache = NativeGpuSourceCache::default();
        let render = |pipe: &mut GpuPipe, cache: &mut NativeGpuSourceCache, x, check| {
            crate::cancel::cancel_at_check(check);
            let result = cache.render_detail(pipe, &source, &edit, [x, 640, 960, 704],
                [x+64, 704, 800, 560], NativeGpuDisplay::default());
            crate::cancel::cancel_at_check(None);
            result
        };
        // Two identical requests promote Dehaze and return the 1072-byte
        // ambient model. Compare the same promoted state after every cancel.
        for x in [640, 960, 640, 960, 960] { render(&mut pipe, &mut cache, x, None).unwrap(); }
        let expected = pipe.memory().steady_bytes;
        let mut points = 0;
        while let Err(error) = render(&mut pipe, &mut cache, 640, Some(points)) {
            assert!(error.contains("superseded"), "{error}");
            render(&mut pipe, &mut cache, 960, None).unwrap();
            render(&mut pipe, &mut cache, 960, None).unwrap();
            assert_eq!(pipe.memory().steady_bytes, expected, "warp {filter} at {points}");
            points += 1;
            assert!(points < 100);
        }
        eprintln!("warp {filter}: {points} points");
        assert!(points > 0);
    }
}

/// The split Mixer of a zoomed drag returns its planes wherever it ends, and
/// the picture after it does not depend on it.
/// Runs after the other cancellations: two at once overload a shared card.
#[cfg(test)]
fn superseded_near_mixer_returns_every_plane() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/corpus/d750.nef");
    let source = crate::raw_input::open(&path, lx_par::threads()).expect("open D750 fixture");
    let core = crate::gpu::Core::headless().expect("headless GPU device");
    let mut exact = source.history(Default::default()).expect("D750 history");
    for (op, field, value) in [("colorequal", "sat_blue", 1.4), ("bilat", "detail", 0.5)] {
        let _ = exact.add_module(op);
        exact.set_enabled(op, true).unwrap();
        exact.set_param(op, field, value).unwrap();
    }
    let [l, t, r, b] = source.input.crop;
    let full = [(source.input.width - l - r) as u32, (source.input.height - t - b) as u32];
    let inner = [2200, 1400, 900, 640];
    let mut near = exact.clone();
    near.near_mixer = crate::near_mixer::plan(inner, full);
    assert!(near.near_mixer.is_some());
    let mut pipe = GpuPipe::with_core(core).unwrap();
    let mut cache = NativeGpuSourceCache::default();
    let mut render = |pipe: &mut GpuPipe, history: &History, check| {
        crate::cancel::cancel_at_check(check);
        let result = cache.resident_detail(pipe, &source, history, [0, 0, full[0], full[1]], inner, NativeGpuDisplay::default());
        crate::cancel::cancel_at_check(None);
        result.map(|(_, read)| read())
    };
    let bits = |image: ImageF32| image.data.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    let before = bits(render(&mut pipe, &exact, None).unwrap().unwrap());
    for history in [&near, &exact, &near, &exact] { render(&mut pipe, history, None).unwrap().unwrap(); }
    let drag = bits(render(&mut pipe, &near, None).unwrap().unwrap());
    assert_ne!(before, drag, "the split never ran");
    assert!(before == bits(render(&mut pipe, &exact, None).unwrap().unwrap()));
    let expected = pipe.memory().steady_bytes;
    let mut points = 0;
    while let Err(error) = render(&mut pipe, &near, Some(points)) {
        assert!(error.contains("superseded"), "{error}");
        assert!(before == bits(render(&mut pipe, &exact, None).unwrap().unwrap()), "after check {points}");
        assert_eq!(pipe.memory().steady_bytes, expected, "ended at check {points}");
        points += 1;
        assert!(points < 100);
    }
    eprintln!("near mixer: {points} points");
    assert!(points >= 3, "only {points} points");
}

/// The mean deviation of the device is the one Defringe computes from the same
/// pixels, for every blur, and a cancelled step returns its planes.
/// Runs after the other cancellations, like the near Mixer.
#[cfg(test)]
fn fringe_input_measures_the_whole_picture() {
    use crate::defringe::{detect, DefringeOptions};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/corpus/d750.nef");
    let source = crate::raw_input::open(&path, lx_par::threads()).expect("open D750 fixture");
    let core = crate::gpu::Core::headless().expect("headless GPU device");
    let plain = source.history(Default::default()).expect("D750 history");
    let mut cropped = plain.clone();
    cropped.add_module("crop").unwrap();
    cropped.set_enabled("crop", true).unwrap();
    for (field, value) in [("cx", 0.413), ("cy", 0.521)] { cropped.set_param("crop", field, value).unwrap(); }
    let sharpening = crate::sharpening::Sharpening { amount: 40., radius: 1., detail: 25., masking: 0. };
    let sharp = NativeGpuDisplay {
        sharpening: Some((sharpening, crate::sharpening::Output::Image)), ..Default::default()
    };
    let [l, t, r, b] = source.input.crop;
    let extent = [source.input.width - l - r, source.input.height - t - b];
    let mut pipe = GpuPipe::with_core(core).unwrap();
    let mut cache = NativeGpuSourceCache::default();
    for (history, display) in [(&plain, sharp), (&cropped, sharp), (&cropped, NativeGpuDisplay::default())] {
        let full = super::detail_extent(&source, history, extent).unwrap();
        for radius in [0.5, 1.7, 2., 3.4, 5.] {
            let options = DefringeOptions { radius, ..Default::default() };
            let (image, mean) = cache.render_fringe_input(&mut pipe, &source, history, full,
                [0, 0, full[0], full[1]], display, &options).unwrap();
            let exact = detect::<4>(&image.data, full[0] as usize, full[1] as usize, &options).unwrap().mean();
            eprintln!("chroma mean {full:?} radius {radius}: {mean:e} {exact:e}");
            assert!((mean / exact - 1.).abs() < 2e-5, "{full:?} radius {radius}: {mean:e} and {exact:e}");
        }
    }
    let options = DefringeOptions::default();
    let full = super::detail_extent(&source, &cropped, extent).unwrap();
    let part = [300, 200, 900, 640];
    let mut render = |pipe: &mut GpuPipe, check| {
        crate::cancel::cancel_at_check(check);
        let result = cache.render_fringe_input(pipe, &source, &cropped, full, part, sharp, &options);
        crate::cancel::cancel_at_check(None);
        result
    };
    let bits = |image: &ImageF32| image.data.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    let (before, mean) = render(&mut pipe, None).unwrap();
    for _ in 0..3 { render(&mut pipe, None).unwrap(); }
    let expected = pipe.memory().steady_bytes;
    let mut points = 0;
    while let Err(error) = render(&mut pipe, Some(points)) {
        assert!(error.contains("superseded"), "{error}");
        let (after, again) = render(&mut pipe, None).unwrap();
        assert!(mean == again && bits(&before) == bits(&after), "after check {points}");
        assert_eq!(pipe.memory().steady_bytes, expected, "ended at check {points}");
        points += 1;
        assert!(points < 100);
    }
    eprintln!("fringe input: {points} points");
    assert!(points >= 4, "only {points} points");
}

/// A photo whose camera RGB does not fit one buffer is demosaiced in bands for
/// every smaller view, with the pixels of the whole plane.
#[test]
fn views_demosaiced_in_bands_keep_every_bit() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/corpus/d750.nef");
    let source = crate::raw_input::open(&path, lx_par::threads()).expect("open D750 fixture");
    let core = crate::gpu::Core::headless().expect("headless GPU device");
    let plain = source.history(Default::default()).expect("D750 history");
    let mut cropped = plain.clone();
    cropped.add_module("crop").unwrap();
    cropped.set_enabled("crop", true).unwrap();
    for (field, value) in [("cx", 0.13), ("cy", 0.21)] {
        cropped.set_param("crop", field, value).unwrap();
    }
    for history in [&plain, &cropped] {
        for fit in [[400, 300], [1920, 1080], [3840, 2160], [5120, 2880]] {
            let render = |rows: Option<u64>| {
                let mut pipe = GpuPipe::with_core(core.clone()).unwrap();
                if let Some(rows) = rows { pipe.limit_demosaic_plane(6032 * rows * 16); }
                render_gpu(&mut pipe, &source, history, Some(fit)).unwrap()
            };
            let whole = render(None);
            for rows in [700, 1111, 2500] {
                let bands = render(Some(rows));
                assert_eq!((bands.w, bands.h), (whole.w, whole.h));
                assert!(bands.data.iter().zip(&whole.data).all(|(a, b)| a.to_bits() == b.to_bits()), "{fit:?} {rows}");
            }
        }
    }
}

/// The Mixer and Texture of a photo that does not fit one buffer go through
/// bands with their own halo.
#[test]
fn oversized_photos_render_mixer_and_texture_in_bands() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/corpus/d750.nef");
    let source = crate::raw_input::open(&path, lx_par::threads()).expect("open D750 fixture");
    let core = crate::gpu::Core::headless().expect("headless GPU device");
    let plain = source.history(Default::default()).expect("D750 history");
    let mut mixer = plain.clone();
    mixer.add_module("colorequal").unwrap();
    mixer.set_enabled("colorequal", true).unwrap();
    mixer.set_param("colorequal", "sat_blue", 1.4).unwrap();
    let display = NativeGpuDisplay {
        sharpening: Some((Sharpening::default(), Output::Image)),
        scale: NativeGpuDisplay::PHOTO_SCALE,
        ..Default::default()
    };
    let mut texture = plain.clone();
    let id = Instance::base("atrous");
    let mut blend = texture.blend_params(&id).unwrap();
    blend.mask_mode = 1;
    blend.mode = 0x1a;
    blend.opacity = 100.0;
    let mut params = lx_op_atrous::Params::default();
    params.y[0] = [0.5, 0.6, 0.7, 0.6, 0.5, 0.5];
    let bytes: Vec<u8> = params.octaves.to_le_bytes().into_iter()
        .chain(params.x.as_flattened().iter().chain(params.y.as_flattened()).chain([&params.mix])
            .flat_map(|value| value.to_le_bytes()))
        .collect();
    texture.add_masked_instance("atrous", String::new(), Some(&bytes), &blend, &[]).unwrap();
    for (name, history, halo) in [("mixer", mixer, 64), ("texture", texture, 510)] {
        let render = |limit: Option<u64>| {
            let mut pipe = GpuPipe::with_core(core.clone()).unwrap();
            if let Some(limit) = limit { pipe.limit_demosaic_plane(limit); }
            let key = FitKey::full(&history, false, display).unwrap();
            assert_eq!(linear_bands(&pipe, &source, &history, &key).map(|[.., halo]| halo), limit.map(|_| halo), "{name}");
            NativeGpuSourceCache::default()
                .render_export_linear(&mut pipe, &source, &history, false, display, None).unwrap().0
        };
        let (whole, bands) = (render(None), render(Some(1 << 28)));
        assert_eq!((bands.w, bands.h), (whole.w, whole.h));
        let error = bands.data.iter().zip(&whole.data).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        println!("{name} in bands: {error:e}");
        assert!(error <= 1e-5, "{name}: {error:e}");
    }
}

/// A reused mosaic must not carry masks into the next history, whichever of the
/// two mask routes drew them.
#[test]
fn masks_do_not_outlive_their_history_on_a_reused_mosaic() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/corpus/d750.nef");
    let source = crate::raw_input::open(&path, lx_par::threads()).expect("open D750 fixture");
    let core = crate::gpu::Core::headless().expect("headless GPU device");
    let plain = source.history(Default::default()).expect("D750 history");
    let masked = |channel: u32| {
        let mut history = plain.clone();
        let mut blend = history.blend_params(&Instance::base("exposure")).unwrap();
        blend.mask_mode = 1 | 4;
        blend.space = 4;
        blend.mode = 0x18;
        blend.opacity = 100.0;
        blend.channel_flags = 1 << channel;
        blend.ranges[channel as usize] = [0.05, 0.1, 0.4, 0.6];
        let id = history.add_masked_instance("exposure", "range".into(), None, &blend, &[]).unwrap();
        history.set_instance_param(&id, "exposure", 1.0).unwrap();
        history
    };
    // An input range stays on the device, an output range is blended by the CPU.
    let histories = [masked(0), plain.clone(), masked(4), plain.clone(), masked(0), masked(4), masked(0)];
    let mut reused = GpuPipe::with_core(core.clone()).unwrap();
    let mut cache = NativeGpuSourceCache::default();
    let fresh: Vec<_> = histories[..3].iter().map(|history| {
        let mut pipe = GpuPipe::with_core(core.clone()).unwrap();
        NativeGpuSourceCache::default().render_lab(&mut pipe, &source, history).unwrap()
    }).collect();
    assert!(fresh[0].data != fresh[1].data && fresh[2].data != fresh[1].data);
    for (step, (history, expected)) in histories.iter().zip([0, 1, 2, 1, 0, 2, 0]).enumerate() {
        let image = cache.render_lab(&mut reused, &source, history).unwrap();
        assert!(image.data.iter().zip(&fresh[expected].data).all(|(a, b)| a.to_bits() == b.to_bits()), "step {step}");
    }
}

/// Cropped and portrait photos are exported whole. The export pipe keeps no
/// checkpoint of them, and still has to give the Develop pixels.
#[test]
fn an_export_only_pipe_holds_less_for_whole_pictures_and_keeps_every_bit() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/corpus/d750.nef");
    let source = crate::raw_input::open(&path, lx_par::threads()).expect("open D750 fixture");
    let core = crate::gpu::Core::headless().expect("headless GPU device");
    let sharpened = NativeGpuDisplay {
        sharpening: Some((Sharpening::default(), Output::Image)),
        scale: NativeGpuDisplay::PHOTO_SCALE,
        ..Default::default()
    };
    for (module, field, value) in [
        ("crop", "cx", 0.10),
        ("flip", "orientation", f64::from(lx_op_flip::orientation::ROTATE_CW_90_DEG)),
        ("colorequal", "sat_blue", 1.4),
    ] {
        let mut history = source.history(Default::default()).expect("D750 history");
        history.add_module(module).unwrap();
        history.set_enabled(module, true).unwrap();
        history.set_param(module, field, value).unwrap();
        let render = |export_only: bool| {
            let mut pipe = GpuPipe::with_core(core.clone()).unwrap();
            if export_only { pipe.set_export_only(); }
            let mut cache = NativeGpuSourceCache::default();
            let (linear, _) = cache
                .render_export_linear(&mut pipe, &source, &history, false, sharpened, None).unwrap();
            let peak = pipe.memory().peak_pool_bytes;
            // A second render on the same pipe, on the route without sharpening.
            (linear, cache.render_lab(&mut pipe, &source, &history).unwrap(), peak)
        };
        let (linear, lab, peak) = render(false);
        let (once_linear, once_lab, once_peak) = render(true);
        assert!(once_peak + 3 * linear.data.len() as u64 * 4 <= peak, "{module}: {once_peak} against {peak}");
        for (a, b) in [(&*linear, &*once_linear), (&lab, &once_lab)] {
            assert_eq!((a.w, a.h), (b.w, b.h), "{module}");
            assert!(a.data.iter().zip(&b.data).all(|(a, b)| a.to_bits() == b.to_bits()), "{module}");
        }
    }
}

#[test]
fn xtrans_sensor_bands_partition_every_row_with_cfa_phase_and_halo() {
    for h in [1, 1536, 1537, 1632, 5152, 10000] {
        let mut next = 0;
        for (y, height, first, rows) in xtrans_sensor_bands(h) {
            assert_eq!((y % 6, y % 32), (0, 0));
            assert_eq!(y + first, next);
            assert!(y == 0 || first >= 54);
            assert!(y + height == h || height >= first + rows + 54);
            next += rows;
        }
        assert_eq!(next, h);
    }
}

#[cfg(test)]
#[path = "profile_curve_routes.rs"]
mod profile_curve_routes;
