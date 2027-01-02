mod strips;

use lx_core::ImageF32;
use lx_blend::{ColorSpace, Roi as MaskRoi, mask_profile::MaskProfile, rgb_mask::RgbMaskSpace};
use lx_history::{BlendParams, History, Instance, IopOrder, ModuleDefaults, StoredForm, modules};
use lx_op_colorout as colorout;
use lx_op_filmicrgb::color::LIN_REC2020;
use lx_op_finalscale::{self as finalscale, Interpolator, Roi, Sampling};
use lx_op_sigmoid as sigmoid;
use crate::gpu::GpuPipe;
use crate::masks::{MaskGeometry, MaskStage, history::{BlendStage, HistoryBlendSpace, HistoryMasks}};
use std::sync::Arc;
use std::time::Instant;

use super::{
    CameraRgb, FrameDimensions, RawSource,
    bayer::{camera_rgb_roi, fit_roi},
    color::{lab_to_working, lab_to_working_into},
    color::mix_channels_into,
    colorin_lab, edit_params,
    geometry::{Geometry, as_crop_roi},
    lens::{LensStage, demosaic_roi},
    pre_color_suffix, process, word,
};

// The shipped bridge scopes Export's highlights reduction to an eight-worker team.
pub(super) const EXPORT_REFERENCE_WORKERS: usize = 8;

/// Which percentiles give Dehaze its light.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum HazeLight {
    /// The shipped selection, bit for bit. It can miss the exact rank.
    Shipped,
    /// The exact rank, as on the graphics card.
    Exact,
}

/// The reference render: every stage bit for bit as shipped. Develop and
/// exports use the exact Dehaze light instead, see [`render_develop`].
pub fn render_stock(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<ImageF32, String> {
    render_stages(source, history, fit, |_, _| {})
}

/// An ordered render with the pixels of Develop, without any checkpoint.
pub fn render_develop(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<ImageF32, String> {
    Ok(Arc::unwrap_or_clone(render(source, history, fit, None, |_, _| {}, None::<fn(&mut Vec<f32>)>, None, None, HazeLight::Exact, None)?))
}

/// Same pixels as [`render_develop`], reusing RAW, demosaic and stock checkpoints
/// whose upstream module parameters are unchanged.
pub fn render_stock_cached(
    cache: &mut super::StockCache,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<ImageF32, String> {
    Ok(Arc::unwrap_or_clone(render_stock_cached_shared(cache, source, history, fit)?))
}

/// Same pixels as [`render_stock_cached`], sharing the cached frame instead of
/// cloning it for the caller.
pub fn render_stock_cached_shared(
    cache: &mut super::StockCache,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
) -> Result<Arc<ImageF32>, String> {
    render(source, history, fit, None, |_, _| {}, None::<fn(&mut Vec<f32>)>, Some(cache), None, HazeLight::Exact, None)
}

/// Render with an observer for the packed color stages in history order.
pub fn render_stages(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    observe: impl FnMut(&str, &[f32]),
) -> Result<ImageF32, String> {
    Ok(Arc::unwrap_or_clone(render(source, history, fit, None, observe, None::<fn(&mut Vec<f32>)>, None, None, HazeLight::Shipped, None)?))
}

/// Develop replay with an adjustment at the Lab input of Color Output.
pub fn render_with_colorout_input(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    adjust: impl FnOnce(&mut Vec<f32>),
) -> Result<ImageF32, String> {
    Ok(Arc::unwrap_or_clone(render(source, history, fit, None, |_, _| {}, Some(adjust), None, None, HazeLight::Exact, None)?))
}

/// Grade without capture sharpening acts on the Lab input of colorout.
/// The supplied adjustment is outside the history hash, so only reuse
/// upstream stages, never a final image from another Grade setting.
pub fn render_window_adjusted(
    cache: &mut super::StockCache, source: &RawSource, history: &History,
    adjust: impl FnOnce(&mut Vec<f32>),
) -> Result<Arc<ImageF32>, String> {
    cache.clear_stock();
    let result = render(source, history, None, None, |_, _| {}, Some(adjust), Some(cache), None, HazeLight::Exact, None);
    cache.clear_stock();
    result
}

/// Evaluate the high-quality export graph through the Lab input to colorout.
/// The caller supplies the export dimensions and scale from the processed extent.
pub fn render_export_lab(
    source: &RawSource,
    history: &History,
    output_roi: impl Fn(u32, u32) -> Result<Roi, String>,
) -> Result<ImageF32, String> {
    render_export_lab_with_resize_policy(source, history, output_roi, false)
}

/// [`render_export_lab`] with the Highlights policy of
/// [`render_export_lab_stages_with_resize_policy`].
pub fn render_export_lab_with_resize_policy(
    source: &RawSource,
    history: &History,
    output_roi: impl Fn(u32, u32) -> Result<Roi, String>,
    serial_resized_highlights: bool,
) -> Result<ImageF32, String> {
    let export = ExportPlan { output_roi: &output_roi, serial_resized_highlights, observed: false };
    Ok(Arc::unwrap_or_clone(render(source, history, None, Some(export), |_, _| {}, None::<fn(&mut Vec<f32>)>, None, None, HazeLight::Exact, None)?))
}

/// The part of the photo that Finalscale reads for an export of this size.
/// It can end a few pixels before the photo does.
pub(super) fn export_input(destination: &Roi, extent: [u32; 2]) -> Roi {
    let context = finalscale::RoiContext {
        buf_in_w: extent[0] as i32,
        buf_in_h: extent[1] as i32,
        process_cl_ready: false,
    };
    let mut requested = finalscale::modify_roi_in(destination, &context).roi;
    requested.width = requested.width.min(context.buf_in_w);
    requested.height = requested.height.min(context.buf_in_h);
    requested
}

/// Observe packed stages for the high-quality export graph.
pub fn render_export_lab_stages(
    source: &RawSource,
    history: &History,
    output_roi: impl Fn(u32, u32) -> Result<Roi, String>,
    observe: impl FnMut(&str, &[f32]),
) -> Result<ImageF32, String> {
    render_export_lab_stages_with_resize_policy(source, history, output_roi, false, observe)
}

/// Float TIFF resizes use the serial Highlights reduction when the requested
/// dimensions change the sampling scale. The physical worker pool is unchanged.
pub fn render_export_lab_stages_with_resize_policy(
    source: &RawSource,
    history: &History,
    output_roi: impl Fn(u32, u32) -> Result<Roi, String>,
    serial_resized_highlights: bool,
    observe: impl FnMut(&str, &[f32]),
) -> Result<ImageF32, String> {
    let export = ExportPlan { output_roi: &output_roi, serial_resized_highlights, observed: true };
    Ok(Arc::unwrap_or_clone(render(source, history, None, Some(export), observe, None::<fn(&mut Vec<f32>)>, None, None, HazeLight::Exact, None)?))
}

struct ExportPlan<'a> {
    output_roi: &'a dyn Fn(u32, u32) -> Result<Roi, String>,
    serial_resized_highlights: bool,
    observed: bool,
}

/// Develop checkpoint for a single decoded document. Fit and Loupe keep
/// separate camera inputs because their ROI and sampling are different.
#[derive(Default)]
pub struct PresencePreview {
    fit: Option<CameraCheckpoint>,
    full: Option<CameraCheckpoint>,
}

struct CameraCheckpoint {
    key: CheckpointKey,
    camera: CameraRgb,
    dimensions: FrameDimensions,
    color: Option<ColorCheckpoint>,
}

struct ColorCheckpoint {
    instance: Instance,
    roi: lx_op_demosaic_rcd::Roi,
    pixels: Arc<Vec<f32>>,
}

#[derive(PartialEq)]
struct CheckpointKey {
    retouch: lx_gc_retouch::Retouch,
    effects: lx_gc_effects::Values,
    structure: f32,
    structure_gain: [f32; 2],
    calibration: Option<[i16; 15]>,
    ai: Option<([u8; 32], [u16; 2])>,
    source_id: u64,
    window: Option<[u32; 4]>,
    bounds: Option<[u32; 2]>,
    order: IopOrder,
    modules: Vec<ModuleDefaults>,
    forms: Vec<StoredForm>,
    /// Lens profile, camera profile and its curve. They are no module values.
    profiles: ([Option<[u8; 32]>; 2], bool, [bool;4], Option<([u8;32],u32)>),
}

pub(super) struct PresenceReplay<'a> {
    pipe: &'a mut GpuPipe,
    checkpoint: &'a mut Option<CameraCheckpoint>,
    key: Option<CheckpointKey>,
    readback: u64,
    instances: Vec<Instance>,
    cache_color: bool,
    /// When set, every supported history stage uses its GPU twin, including
    /// the base instance. Local mask adjustments need that for contrast and WB.
    all_twins: bool,
}

impl PresencePreview {
    /// Render the normal native history, substituting the GPU twins at the
    /// original spatial stages and retaining the exact CPU blends.
    pub fn render(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        base: &History,
        history: &History,
        fit: Option<[u32; 2]>,
        adjust_colorout: impl FnOnce(&mut Vec<f32>),
    ) -> Result<(ImageF32, u64), String> {
        self.render_twins(pipe, source, base, history, fit, None, false, adjust_colorout)
    }

    /// A unity Texture preview. The caller supplies the complete wavelet
    /// support and only publishes the interior after capture sharpening.
    pub fn render_texture_window(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, base: &History,
        history: &History, window: [u32; 4], adjust: impl FnOnce(&mut Vec<f32>),
    ) -> Result<(ImageF32, u64), String> {
        self.render_twins(pipe, source, base, history, None, Some(window), false, adjust)
    }

    /// Same history walk as [`Self::render`], with GPU twins on every supported stage.
    pub fn render_gpu_twins(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        base: &History,
        history: &History,
        fit: Option<[u32; 2]>,
        adjust_colorout: impl FnOnce(&mut Vec<f32>),
    ) -> Result<(ImageF32, u64), String> {
        self.render_twins(pipe, source, base, history, fit, None, true, adjust_colorout)
    }

    fn render_twins(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        base: &History,
        history: &History,
        fit: Option<[u32; 2]>,
        window: Option<[u32; 4]>,
        all_twins: bool,
        adjust_colorout: impl FnOnce(&mut Vec<f32>),
    ) -> Result<(ImageF32, u64), String> {
        let order = base.order();
        let key = CheckpointKey {
            retouch: base.retouch.clone(),
            effects: base.effects,
            structure: base.structure,
            structure_gain: [base.structure_gain, base.structure_input],
            calibration: base.calibration,
            ai: base.ai_camera.as_ref().map(|a| (a.pair.key, a.amounts)),
            source_id: source.cache_id,
            window,
            bounds: fit,
            order: order.clone(),
            modules: order.entries().iter()
                .map(|id| base.effective(id).map_err(|err| err.to_string()))
                .collect::<Result<_, _>>()?,
            forms: base.active_forms().to_vec(),
            profiles: (
                [
                    base.lens_profile.as_ref().map(|(digest, _)| *digest),
                    base.camera_profile.as_ref().map(|(digest, _)| *digest),
                ],
                base.camera_profile_curve, base.lens_flags,base.look.as_ref().map(|l|(l.0,l.2.to_bits())),
            ),
        };
        let checkpoint = if fit.is_some() { &mut self.fit } else { &mut self.full };
        // Exposure follows the camera checkpoint but precedes the Lab
        // checkpoint. Keep the former across a drag. Keep geometry, order,
        // masks and every other base module in the comparison.
        if let Some(entry) = checkpoint.as_mut() {
            let old = &entry.key;
            if old != &key && old.source_id == key.source_id && old.bounds == key.bounds
                && old.window == key.window && old.order == key.order && old.forms == key.forms
                && old.retouch == key.retouch && old.ai == key.ai && old.profiles == key.profiles
                && order.entries().iter().zip(old.modules.iter().zip(&key.modules))
                    .all(|(id, (a, b))| id.operation == "exposure" || a == b)
            {
                entry.color = None;
                entry.key.calibration = key.calibration;
                entry.key.modules.clone_from(&key.modules);
            }
        }
        let instances = history.order().entries().iter()
            .filter(|id| order.position(id).is_none())
            .cloned().collect();
        // A retained Lab input bypasses upstream blend work. A base history
        // with masks may need those stages to publish raster masks again.
        let cache_color = !all_twins && !base.active_rows().iter().any(|row| {
            row.enabled && word(&row.blend, 0) & BlendParams::UNIFORM != 0
        });
        let mut replay = PresenceReplay {
            pipe, checkpoint, key: Some(key), readback: 0, instances, cache_color, all_twins,
        };
        replay.pipe.select_presence_resolution(fit.is_none());
        let image = render(source, history, fit, None, |_, _| {}, Some(adjust_colorout), None, Some(&mut replay), HazeLight::Exact, None);
        replay.pipe.select_presence_resolution(false);
        Ok((Arc::unwrap_or_clone(image?), replay.readback))
    }
}

fn crop_camera(camera: &mut CameraRgb, [x, y, w, h]: [u32; 4], spare: &mut Vec<Vec<f32>>) -> Result<(), String> {
    let roi = camera.roi;
    let left = i64::from(x) - roi.x;
    let top = i64::from(y) - roi.y;
    if left < 0 || top < 0 || roi.scale != 1. || w == 0 || h == 0
        || left + i64::from(w) > roi.width || top + i64::from(h) > roi.height
    { return Err("invalid Dehaze window".into()); }
    let stride = w as usize * 4;
    let mut data = super::overwrite_buffer(spare, stride * h as usize);
    lx_par::par_bands_mut(&mut data, stride, 4, |first, rows| {
        for (dy, row) in rows.chunks_exact_mut(stride).enumerate() {
            let at = ((top as usize + first + dy) * roi.width as usize + left as usize) * 4;
            row.copy_from_slice(&camera.pixels[at..at + stride]);
        }
    });
    camera.roi = lx_op_demosaic_rcd::Roi::new(x.into(), y.into(), w.into(), h.into());
    camera.replace_pixels(data);
    Ok(())
}

// Structure is attached to the first RGB mixer boundary. Omit only the
// amplitude from guidance, so profile, geometry and masked inputs invalidate it.
pub(super) fn structure_key(source:&RawSource, history:&History, fit:Option<[u32;2]>) -> Result<u64,String> {
    let mut input=history.clone();
    input.structure=0.;
    let mixer=Instance::base("channelmixerrgb");
    let through=super::hash::through_stage(&input,&mixer);
    let hash=super::cache_hash(&input,fit,|name| through(name) || name=="crop")?;
    Ok(super::hash::mix_u64(hash,source.cache_id))
}

struct LiveFringe {
    part: [u32; 4],
    sharp: crate::sharpening::Sharpening,
    scale: f32,
    sigma: f32,
    mean: Option<f32>,
}

/// Live CPU only. Bypass stock output checkpoints and return just the requested
/// rectangle (including detection support) and the statistic of the whole.
pub fn render_fringe_strips(
    cache: &mut super::StockCache, source: &RawSource, history: &History,
    part: [u32; 4], sharp: crate::sharpening::Sharpening, scale: f32, sigma: f32,
) -> Result<Option<(ImageF32, f32)>, String> {
    let mut live = LiveFringe { part, sharp, scale, sigma, mean: None };
    // Mixer and Shadows/Highlights need neighbourhoods before the point
    // tail. Their stock render remains whole. Consume it in the same bands
    // so the sharpened picture never needs a full output plane.
    if history.active_rows().iter().any(|row| row.enabled &&
        matches!(row.instance.operation.as_str(), "colorequal" | "shadhi")) {
        let stock = render_stock_cached_shared(cache, source, history, None)?;
        let image = strips::fringe::walk(&stock.data, [stock.w, stock.h], &[], &mut live)?;
        return Ok(live.mean.map(|mean| (image, mean)));
    }
    let image = render(source, history, None, None, |_, _| {}, None::<fn(&mut Vec<f32>)>,
        Some(cache), None, HazeLight::Exact, Some(&mut live))?;
    Ok(live.mean.map(|m| (Arc::unwrap_or_clone(image), m)))
}

fn render(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    export: Option<ExportPlan<'_>>,
    mut observe: impl FnMut(&str, &[f32]),
    mut adjust_colorout: Option<impl FnOnce(&mut Vec<f32>)>,
    cache: Option<&mut super::StockCache>,
    mut presence: Option<&mut PresenceReplay<'_>>,
    light: HazeLight,
    live: Option<&mut LiveFringe>,
) -> Result<Arc<ImageF32>, String> {
    let mut local;
    let mut cache = if cache.is_none() && !history.retouch.is_empty() {
        local = super::StockCache::default();
        Some(&mut local)
    } else { cache };
    if let Some(cache) = cache.as_deref_mut() { cache.bind_source(source.cache_id); }
    let capture = cache.as_deref().and_then(|c| c.capture);
    let repairing = !history.retouch.is_empty() || capture.is_some();
    if history.structure == 0. && let Some(c)=cache.as_deref_mut() { c.structure=None; }
    let fit_key = fit;
    let stage_key = super::cache::render_keys(history, fit_key);
    // Global uniform blends cannot depend on a raster from a skipped stage.
    let global = capture.is_none() && cache.is_some() && presence.is_none() && export.is_none()
        && !source.metadata.ldr && history.active_forms().is_empty()
        && history.active_rows().iter().all(|row| {
            let mode = word(&row.blend, 0);
            !row.enabled || mode == 0 || (mode == BlendParams::UNIFORM
                && matches!(row.instance.operation.as_str(), "bilat" | "atrous" | "hazeremoval"))
        });
    // Dehaze sees the corrected camera before orientation. At Fit the
    // planned camera already covers the crop, just as it does in detail.
    let global_warp = cache.as_deref().is_some_and(|c| c.window.is_some())
        && super::global_warp_input(history);
    let mut unturned = None;
    if cache.as_deref().is_some_and(|c| c.after_haze.is_some())
        || (global && (fit.is_some() || global_warp || live.is_some()) && history.active_rows().iter()
            .any(|r| r.enabled && r.instance.operation == "hazeremoval"))
    {
        let mut plain = history.clone();
        for op in ["flip", "crop", "ashift"] {
            if op == "ashift" && !global_warp { continue; }
            if plain.effective(&Instance::base(op)).is_ok_and(|s| s.enabled) {
                plain.set_enabled(op, false).map_err(|e| e.to_string())?;
            }
        }
        unturned = Some(plain);
    }
    let mut haze = None;
    if global && history.active_rows().iter().any(|r| r.enabled && r.instance.operation == "hazeremoval")
        && let Some(exposure) = strips::leading_exposure(source, unturned.as_ref().unwrap_or(history),
            false, true, unturned.is_some() && lens_follows_demosaic(history)?)?
    {
        for id in history.order().entries().iter().skip_while(|id| id.operation != "demosaic")
            .take_while(|id| id.operation != "colorin").filter(|id| id.operation == "hazeremoval")
        {
            let state = history.render_effective(id).map_err(|e| e.to_string())?;
            if !state.enabled || word(&state.blend, 0) != BlendParams::UNIFORM { continue; }
            let params = lx_op_hazeremoval::Params::from_history(3, &state.params)
                .ok_or("invalid hazeremoval parameters")?;
            let key = super::cache_hash(history, fit, |op| super::through_camera(op)
                || matches!(op, "crop" | "hazeremoval") || (!history.retouch.is_empty() && op == "cacorrectrgb"))?;
            haze = Some((id, params, key, exposure));
            break;
        }
    }
    let kept = haze.as_ref().and_then(|(_, _, key, _)| {
        cache.as_deref()?.haze.as_ref().filter(|(k, _)| k == key).map(|(_, frame)| frame.clone())
    });
    if live.is_none() && presence.is_none() {
        if let Some(cache) = cache.as_deref() {
            if let Some(image) = cache.cached_stock_shared(history, fit_key)? {
                return Ok(image);
            }
        }
    }
    let presence_cached = presence.as_ref().and_then(|replay| {
        replay.checkpoint.as_ref().filter(|entry| Some(&entry.key) == replay.key.as_ref())
    });
    let color_target = presence.as_ref().filter(|replay| replay.cache_color)
        .and_then(|replay| replay.instances.first())
        .filter(|id| matches!(id.operation.as_str(), "atrous" | "bilat"))
        .cloned();
    let color = presence_cached.and_then(|entry| entry.color.as_ref())
        .filter(|color| Some(&color.instance) == color_target.as_ref())
        .map(|color| (color.roi, Arc::clone(&color.pixels)));
    let resume = color.is_some();
    let color_cached = resume;
    let needs_masks = history.active_rows().iter().any(|row| {
        row.enabled && word(&row.blend, 0) & BlendParams::UNIFORM != 0
    });
    // Later-stage and camera hits do not need the mosaic. Fetching it here used
    // to clone the full RAW prefix on every Fit drag.
    let later_hit_ready = live.is_none() && presence.is_none() && !needs_masks && cache.as_deref().is_some_and(|cache| {
        cache.cached_dimensions().is_some()
            && (cache.cached_colorin(history, fit_key).ok().flatten().is_some()
                || history.order().entries().iter().any(|instance| {
                    if matches!(instance.operation.as_str(), "rawprepare" | "temperature" | "highlights" | "demosaic" | "colorin") {
                        return false;
                    }
                    history.render_effective(instance).ok().is_some_and(|state| state.enabled)
                        && stage_key(instance)
                            .ok()
                            .and_then(|hash| cache.cached_stage(hash))
                            .is_some()
                }))
    });
    let camera_hit_ready = presence.is_none()
        && cache.as_deref().is_some_and(|cache| {
            cache.cached_dimensions().is_some()
                && cache.cached_camera(history, fit_key).ok().flatten().is_some()
        });
    let (input, mut dimensions) = match presence_cached {
        Some(entry) => (None, entry.dimensions),
        None if kept.is_some() || later_hit_ready || camera_hit_ready => {
            let dimensions = cache
                .as_deref()
                .and_then(|cache| cache.cached_dimensions())
                .expect("cached dimensions");
            (None, dimensions)
        }
        None => {
            let cached_raw = match cache.as_deref() {
                Some(cache) => cache.cached_raw_shared(history)?,
                None => None,
            };
            let input = if let Some(cached) = cached_raw {
                cached
            } else {
                let input = process(source, history, |name, frame| observe(name, &frame.pixels))?;
                let shared = Arc::new(input);
                if let Some(cache) = cache.as_mut() {
                    cache.store_raw_shared(history, Arc::clone(&shared))?;
                }
                shared
            };
            // dt_dev_pixelpipe_create_nodes uses the original pipe input extent for
            // piece->iwidth/iheight, before rawprepare removes the sensor margins.
            let dimensions = FrameDimensions {
                sensor: (
                    i64::from(source.input.width),
                    i64::from(source.input.height),
                ),
                prepared: [input.width, input.height],
                temperature: input.temperature.map_or([0.0; 4], |data| data.coeffs),
                processed_maximum: input.processed_maximum,
            };
            (Some(input), dimensions)
        }
    };
    let geometry = Geometry::commit(source, history, dimensions.prepared, export.is_some())?;
    let crop_buffer = as_crop_roi(geometry.after_flip);
    let extent = [geometry.after_crop.width as u32, geometry.after_crop.height as u32];
    let export_destination = export.as_ref()
        .map(|plan| (plan.output_roi)(extent[0], extent[1]))
        .transpose()?;
    let reference_workers = match (&export, &export_destination) {
        (Some(plan), Some(destination)) if !plan.serial_resized_highlights || destination.scale == 1.0 => {
            EXPORT_REFERENCE_WORKERS
        }
        _ => 1,
    };
    let window = cache.as_deref().and_then(|cache| cache.window)
        .or_else(|| presence.as_ref()?.key.as_ref()?.window);
    let window = window.or_else(|| capture.filter(|r|r.scale==1.).map(|_|[0,0,1,1]));
    let output = if let Some([x, y, w, h]) = window {
        if w == 0 || h == 0 || x.saturating_add(w) > extent[0] || y.saturating_add(h) > extent[1] {
            return Err("detail window outside the photo".into());
        }
        Roi::new(x as i32, y as i32, w as i32, h as i32, 1.0)
    } else if let Some(destination) = export_destination {
        if destination.x != 0
            || destination.y != 0
            || destination.width <= 0
            || destination.height <= 0
            || !destination.scale.is_finite()
            || destination.scale <= 0.0
        {
            return Err("invalid native export ROI".into());
        }
        export_input(&destination, extent)
    } else {
        let fit = fit_roi(extent, fit)?;
        Roi::new(fit.x as i32, fit.y as i32, fit.width as i32, fit.height as i32, fit.scale)
    };
    if geometry.warp.is_some() {
        super::geometry::check_warp_plane(output.width as u32,output.height as u32)?;
    }
    let glow=history.effects.selected_glow().amount>0.;
    let glow_full=[geometry.after_flip.width as u32,geometry.after_flip.height as u32];
    if !glow && let Some(c)=cache.as_deref_mut() { c.glow=None; c.glow_analysis=None; }
    // Dehaze filters the whole photo and hands on only this part of it.
    let cut=cache.as_deref().filter(|_|window.is_none()).and_then(|c|c.after_haze);
    let glow_subframe=glow && (window.is_some() || cut.is_some() || extent!=glow_full || (fit.is_none() && glow_full.into_iter().max().unwrap()>2048));
    let glow_long=(geometry.after_flip.width.max(geometry.after_flip.height) as f32 * output.scale).round() as usize;
    let effect_origin=window.or(cut).map_or([0,0],|[x,y,_,_]| [x,y]);
    let effect_extent=if window.is_some(){extent}else{[output.width as u32,output.height as u32]};
    let vignette=lx_gc_effects::vignette::Plan::new(history.effects,effect_extent,effect_origin);
    let (mut geometry, mut camera_roi, local_noise) = geometry.plan_window(output, global_warp, history);
    if let Some(roi)=capture { camera_roi=roi; }
    let mut outside=None;
    if glow_subframe {
        let key=glow_key(history,fit,glow_full[0] as usize,glow_full[1] as usize,glow_long)?;
        let warm=cache.as_deref().and_then(|c|c.glow.as_ref()).filter(|g|g.0==key).cloned();
        let (_,grid,dims)=if let Some(entry)=warm {entry} else {
            let mut whole=history.clone();
            if extent!=glow_full {whole.set_enabled("crop",false).map_err(|e|e.to_string())?;}
            // A drag changes the scene but generally leaves its camera input
            // intact. Keep the scaled stages apart from the publication window.
            let mut analysis=cache.as_deref_mut().and_then(|c|c.glow_analysis.take()).unwrap_or_default();
            if let Some(c)=cache.as_deref() { analysis.prepare_detail(c,None); }
            render_stock_cached_shared(&mut analysis,source,&whole,Some([2048,2048]))?;
            analysis.finish_detail();
            let (_,grid,dims)=analysis.glow.clone().ok_or("missing whole Glow model")?;
            if let Some(c)=cache.as_deref_mut(){
                c.glow=Some((key,grid.clone(),dims));
                c.glow_analysis=Some(analysis);
            }
            (key,grid,dims)
        };
        let [dx,dy]=cut.map_or([0;2],|[x,y,_,_]|[x as usize,y as usize]);
        outside=Some((grid,dims,[geometry.after_flip.x.max(0) as usize+dx,geometry.after_flip.y.max(0) as usize+dy]));
    }
    if history.geometry_drag && export.is_none() && cache.is_some() {
        camera_roi=geometry.preview_input(camera_roi,cache.as_deref().and_then(|c|c.prior_input()));
    }
    // Request support only at the demosaic. Keep all downstream stages on
    // the original 32-aligned window, including the sharpening checkpoint.
    let noise_crop = window.is_some() && !global_warp
        && history.profiled_noise.is_some()
        && cache.as_ref().is_some_and(|c| c.retain_detail)
        && history.lens_profile.is_none();
    // The fringe correction works on the camera picture. Everything behind
    // it stays on the requested window.
    let fringe = if window.is_some() { super::cacorrect::residual(history)? } else { None };
    let fringe_inner = camera_roi;
    if let Some(params) = &fringe {
        let [w, h] = dimensions.prepared.map(|n| n as i32);
        let whole = super::geometry::cropped_sensor(source, history, dimensions.prepared)?
            .unwrap_or(Roi::new(0, 0, w, h, 1.));
        let [x, y, w, h] = super::cacorrect::padded(params,
            [camera_roi.x - whole.x, camera_roi.y - whole.y, camera_roi.width, camera_roi.height],
            [whole.width, whole.height], source.input.filters == 9)?;
        camera_roi = Roi::new(whole.x + x, whole.y + y, w, h, 1.);
    }
    let noise_inner = camera_roi;
    let camera_roi = if noise_crop {
        let halo = 2 * ((1 << lx_op_denoiseprofile::BANDS) - 1);
        let bounds = super::geometry::cropped_sensor(source, history, dimensions.prepared)?
            .unwrap_or(Roi::new(0, 0, dimensions.prepared[0] as i32, dimensions.prepared[1] as i32, 1.));
        let x = bounds.x + (camera_roi.x - bounds.x - halo).max(0) / 32 * 32;
        let y = bounds.y + (camera_roi.y - bounds.y - halo).max(0) / 32 * 32;
        let right = (camera_roi.x + camera_roi.width + halo).min(bounds.x + bounds.width);
        let bottom = (camera_roi.y + camera_roi.height + halo).min(bounds.y + bounds.height);
        Roi::new(x, y, right - x, bottom - y, 1.)
    } else {
        camera_roi
    };
    // A later-stage edit keeps colour-in and every matching suffix checkpoint.
    // Resume from that picture instead of cloning camera RGB and replaying exposure.
    let later_hit = if live.is_none() && presence.is_none() && !needs_masks {
        cache.as_deref().and_then(|cache| {
            let mut hit = cache.cached_colorin(history, fit_key).ok().flatten();
            for instance in history.order().entries() {
                if matches!(instance.operation.as_str(), "rawprepare" | "temperature" | "highlights" | "demosaic" | "colorin") {
                    continue;
                }
                if history.render_effective(instance).ok().is_some_and(|state| state.enabled) {
                    if let Ok(hash) = stage_key(instance) {
                        if let Some(frame) = cache.cached_stage(hash) {
                            hit = Some(frame);
                        }
                    }
                }
            }
            hit.filter(|_| cache.cached_dimensions().is_some())
        })
    } else {
        None
    };
    let mut lens = if later_hit.is_some() {
        None
    } else {
        LensStage::commit(
            source,
            history,
            dimensions.prepared.map(|n| n as i32),
            camera_roi,
        )?
    };
    let mut camera = if later_hit.is_some() {
        CameraRgb {
            roi: later_hit.as_ref().expect("later checkpoint").roi,
            pixels: std::sync::Arc::new(Vec::new()),
            processed_maximum: dimensions.processed_maximum,
            lens_done: false,
        }
    } else if let Some(frame) = &kept {
        frame.clone()
    } else if let Some(entry) = presence_cached {
        CameraRgb {
            roi: entry.camera.roi,
            pixels: if resume {
                std::sync::Arc::new(Vec::new())
            } else {
                std::sync::Arc::clone(&entry.camera.pixels)
            },
            processed_maximum: entry.camera.processed_maximum,
            lens_done: entry.camera.lens_done,
        }
    } else {
        let prewarp = if geometry.warp.is_some() && cache.is_some() && history.profiled_noise.is_none() {
            Some(super::cache_hash(history,None, |name| super::through_camera(name) && !matches!(name,"ashift"|"flip"))?)
        } else { None };
        let cached_camera = match cache.as_deref() {
            Some(cache) => cache.cached_camera(history, fit_key)?.or_else(|| {
                cache.before_warp(prewarp?, demosaic_roi(camera_roi))
            }),
            None => None,
        };
        if let Some(cached) = cached_camera {
            (*cached).clone()
        } else {
            if let Some(ai) = &history.ai_camera && let Some(cache) = cache.as_deref_mut() {
                cache.recycle_ai_camera(ai);
            }
            let raw = input.expect("uncached camera input");
            let requested = lens.as_ref()
                .map_or(demosaic_roi(camera_roi), |lens| demosaic_roi(lens.input));
            let scaled_read = if capture.is_some() && requested.scale < 1. {
                Some(super::retouch::Sampling::new(requested,dimensions.prepared)?)
            } else { None };
            let requested = scaled_read.as_ref().map_or(requested,|s|s.sensor);
            let key = super::cache_hash(history, None, |op| super::through_camera(op) && op != "ashift")?;
            let complete_input = |roi: lx_op_demosaic_rcd::Roi| global_warp && !local_noise
                && (roi.x != 0 || roi.y != 0 || [roi.width as u32, roi.height as u32] != dimensions.prepared);
            let reusable = cache.as_deref().and_then(|c| {
                // A crop is demosaiced on its own tiles, not cut from the sensor.
                // Noise carries a differing border far into the picture, so the
                // complete input of a turned window needs those tiles as well.
                if (geometry.crop.is_some() && geometry.warp.is_none()) || complete_input(requested) { None }
                else if capture.is_some() || window.is_some() || (fit.is_none() && requested.x == 0 && requested.y == 0
                    && [requested.width as u32, requested.height as u32] == dimensions.prepared)
                {
                    c.sensor_window(key, requested, dimensions.prepared)
                } else { None }
            });
            let instruments = cache.as_deref().is_some_and(|c| c.instrument_fit)
                && fit.is_some() && geometry.crop.is_none() && geometry.warp.is_none()
                && lens.is_none() && history.ai_camera.is_none() && requested.x == 0 && requested.y == 0;
            let unscaled = cache.as_deref().and_then(|c| c.sensor.as_ref())
                .filter(|(k,frame)| *k == key && requested.scale < 1.
                    && (instruments || (geometry.warp.is_some()
                        && frame.roi == super::fit_sensor_roi(requested, dimensions.prepared, true))));
            let mut camera = if let Some((_, frame)) = unscaled {
                super::bayer::resize_camera_rgb(frame.pixels.clone(),frame.roi,requested,
                    Interpolator::FRESH_CONFIG,frame.processed_maximum)?
            } else if let Some(sensor) = reusable {
                sensor
            } else {
                let mut sensor = None;
                let mut opposed = cache.as_deref().map_or_else(
                    lx_op_highlights::opposed::OpposedCache::cold,
                    |cache| cache.opposed(key, reference_workers),
                );
                let camera = camera_rgb_roi(
                    source, history,
                    Arc::try_unwrap(raw).unwrap_or_else(|shared| shared.as_ref().clone()),
                    requested, (window.is_some() && !complete_input(requested)) || capture.is_some(),
                    reference_workers, &mut opposed,
                    lx_op_finalscale::Interpolator::FRESH_CONFIG,
                    |frame| observe("highlights", &frame.pixels),
                    |roi, pixels| {
                        if cache.as_deref().is_some_and(|c| !c.retain_detail) && fit.is_some() && roi.x == 0 && roi.y == 0
                            && (geometry.crop.is_none() || geometry.warp.is_some()) && lens.is_none() && !source.metadata.four_bayer
                            && source.input.filters != 9 && source.input.filters != 0
                        {
                            sensor = Some((*roi, Arc::clone(pixels)));
                        }
                    },
                )?;
                if let Some(cache) = cache.as_deref_mut() {
                    cache.store_opposed(key, reference_workers, opposed);
                    if let Some((roi, pixels)) = sensor {
                        cache.sensor = Some((key, CameraRgb {
                            roi, pixels, processed_maximum: camera.processed_maximum, lens_done: false,
                        }));
                    }
                }
                camera
            };
            if let Some(sampling)=scaled_read { sampling.resize(&mut camera); }
            // Keep the corrected picture, so that a drag does not repeat the lens.
            if cache.is_some() && let Some(lens) = lens.as_mut() && lens_follows_demosaic(history)? {
                lens.process(&mut camera)?;
            }
            if let Some(cache) = cache.as_mut() && (window.is_none() || cache.retain_detail) {
                cache.store_camera(history, fit_key, camera.clone())?;
                cache.prewarp = prewarp;
                cache.store_dimensions(dimensions);
            }
            camera
        }
    };
    dimensions.processed_maximum = camera.processed_maximum;
    if later_hit.is_none() {
        if let Some(cache) = cache.as_mut() {
            cache.store_dimensions(dimensions);
        }
    }
    if presence_cached.is_none() {
        if let Some(replay) = presence.as_mut() {
            *replay.checkpoint = Some(CameraCheckpoint {
                key: replay.key.take().expect("Presence checkpoint key"),
                camera: CameraRgb {
                    roi: camera.roi,
                    pixels: camera.pixels.clone(),
                    processed_maximum: camera.processed_maximum,
                    lens_done: camera.lens_done,
                },
                dimensions,
                color: None,
            });
        }
    }
    if later_hit.is_none() {
        observe("demosaic", &camera.pixels);
    }
    // Keep the original history for every downstream hash and for masks.
    // Only the pre-colour walk sees a consumed base instance. Local instances
    // still have their own parameters and blends.
    let mut consumed = None;
    if let Some(cache) = cache.as_deref_mut() {
        if let Some(values) = history.profiled_noise {
            if later_hit.is_none() && kept.is_none() {
                if let Some((_, frame)) = cache.denoised.as_ref().filter(|(k, _)| *k == values) {
                    camera = frame.clone();
                } else {
                    let state = history
                        .effective(&Instance::base("denoiseprofile"))
                        .map_err(|e| e.to_string())?;
                    let mut output = cache
                        .denoised
                        .take()
                        .and_then(|(_, frame)| Arc::try_unwrap(frame.pixels).ok())
                        .unwrap_or_default();
                    let (d, g) = super::denoise_setup(source, &state, dimensions, &camera)?;
                    let whole = g.roi_scale == 1.
                        && camera.roi.x == 0
                        && camera.roi.y == 0
                        && [g.width as u32, g.height as u32] == dimensions.prepared;
                    let known = if local_noise || (window.is_some() && !global_warp) {
                        Some(super::noise_statistics(source, history)?)
                    } else if whole {
                        let key = super::noise_key(source, history)?;
                        source
                            .noise_stats
                            .lock()
                            .ok()
                            .and_then(|s| *s)
                            .filter(|(k, _)| *k == key)
                            .map(|(_, s)| s)
                    } else {
                        cache.noise_stats
                    };
                    let rect = if noise_crop {
                        let inner = demosaic_roi(noise_inner);
                        let rect = [
                            (inner.x - camera.roi.x) as usize,
                            (inner.y - camera.roi.y) as usize,
                            inner.width as usize,
                            inner.height as usize,
                        ];
                        camera.roi = inner;
                        rect
                    } else {
                        [0, 0, g.width, g.height]
                    };
                    output.resize(rect[2] * rect[3] * 4, 0.);
                    let stats = cache.noise_work.region(
                        &d,
                        g,
                        camera.pixels.as_chunks::<4>().0,
                        Some(output.as_chunks_mut::<4>().0),
                        known,
                        fit.is_some() || cache.retain_detail,
                        rect,
                    );
                    cache.noise_stats = Some(stats);
                    if whole && known.is_none() {
                        *source
                            .noise_stats
                            .lock()
                            .map_err(|_| "noise statistics unavailable")? =
                            Some((super::noise_key(source, history)?, stats));
                    }
                    camera.replace_pixels(output);
                    if fit.is_some() || cache.retain_detail {
                        cache.denoised = Some((values, camera.clone()));
                    }
                }
                observe("denoiseprofile", &camera.pixels);
            }
            let mut remaining = history.clone();
            remaining.profiled_noise = None;
            consumed = Some(remaining);
        } else {
            cache.denoised = None;
            cache.noise_work = Default::default();
        }
    }
    // The Dehaze window is cut from the corrected picture, so the lens comes first.
    if (repairing || haze.is_some()) && later_hit.is_none() && kept.is_none() && color.is_none()
        && let Some(stage)=lens.as_mut() {
        stage.process(&mut camera)?;
    }
    let mut fringed = false;
    if let Some(params) = &fringe && later_hit.is_none() && kept.is_none() && color.is_none()
        && let Some(cache) = cache.as_deref_mut()
    {
        if lens.is_some() && !camera.lens_done {
            return Err("colour fringes in a window need the corrected lens picture".into());
        }
        let mut remaining = consumed.take().unwrap_or_else(|| history.clone());
        remaining.set_enabled("cacorrectrgb", false).map_err(|e| e.to_string())?;
        let inner = demosaic_roi(fringe_inner);
        let rect = [(inner.x - camera.roi.x) as usize, (inner.y - camera.roi.y) as usize,
            inner.width as usize, inner.height as usize];
        camera.pixels = cache.fringes.cached(&camera, params, dimensions.prepared, Some(rect))?;
        camera.roi = inner;
        consumed = Some(remaining);
        observe("cacorrectrgb", &camera.pixels);
        fringed = true;
    }
    // With only Exposure left, resume the fused strip walk from the corrected
    // frame. Leave the ordered walk intact for geometry, masks and observers.
    if !fringed && (global || repairing) && later_hit.is_none() && kept.is_none() && color.is_none()
        && history.active_rows().iter().any(|r| r.enabled && r.instance.operation == "cacorrectrgb")
        && let Some(cache) = cache.as_deref_mut()
    {
        let mut remaining = consumed.as_ref().unwrap_or(history).clone();
        let id = Instance::base("cacorrectrgb");
        let state = remaining.effective(&id).map_err(|e| e.to_string())?;
        if state.enabled && state.params.len() == 20 {
            remaining.set_enabled("cacorrectrgb", false).map_err(|e| e.to_string())?;
            if repairing || strips::single_exposure(source, &remaining, false, camera.lens_done)?.is_some() {
                super::require_unblended(&state, &id)?;
                camera.pixels = cache.fringes.cached(&camera, &state.params, dimensions.prepared, None)?;
                consumed = Some(remaining);
            }
        }
    }
    if capture.is_some() {
        return Ok(Arc::new(ImageF32 {
            w: camera.roi.width as u32, h: camera.roi.height as u32, channels:4,
            data: Arc::unwrap_or_clone(camera.pixels),
        }));
    }
    if later_hit.is_none() && kept.is_none() && color.is_none() && let Some(c)=cache.as_deref_mut() {
        if !history.retouch.is_empty() {
            let mut store=c.repairs.take().unwrap_or_default();
            if store.apply(source,history,dimensions.prepared,&mut camera,c)? {
                c.ambient=None;
            }
            c.repairs=Some(store);
            observe("retouch",&camera.pixels);
        } else if c.repairs.take().is_some() { c.ambient=None; }
    }
    // A planned crop is already an offset in the warp destination. For the
    // ordinary RAW drag keep both sides of the sampler and let the strip
    // walk consume Exposure directly from the transformed plane.
    if global && !needs_masks && later_hit.is_none() && geometry.warp.is_some() && haze.is_none()
        && geometry.rotate.is_none() && (lens.is_none() || camera.lens_done)
        && let Some(cache) = cache.as_deref_mut()
    {
        let mut remaining = consumed.as_ref().unwrap_or(history).clone();
        for op in ["ashift","flip","crop"] {
            if remaining.active_rows().iter().any(|row| row.instance.operation == op) {
                remaining.set_enabled(op,false).map_err(|e| e.to_string())?;
            }
        }
        if strips::single_exposure(source,&remaining,false,camera.lens_done)?.is_some() {
            let key=super::cache_hash(history,fit,|op| super::through_camera(op) || op=="crop" || (!history.retouch.is_empty() && op=="cacorrectrgb"))?;
            if let Some((_,frame))=cache.warped.as_ref().filter(|(k,_)| *k==key) {
                camera=frame.clone();
            } else {
                let spare=cache.warped.take().and_then(|(_,f)|Arc::into_inner(f.pixels))
                    .unwrap_or_else(||std::mem::take(&mut cache.warp_spare));
                let started = Instant::now();
                geometry.warp_into(&mut camera,spare)?;
                if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                    eprintln!("lx-pipe stage ashift {}x{} {:.2} ms",
                        camera.roi.width, camera.roi.height, started.elapsed().as_secs_f64()*1e3);
                }
                geometry.process(&Instance::base("flip"),&mut camera)?;
                camera.roi=demosaic_roi(geometry.after_crop);
                cache.warped=Some((key,camera.clone()));
            }
            consumed=Some(remaining);
        }
    }
    // Ambient light belongs to the entire camera, even during a windowed
    // drag. A promotion must also produce the entire filtered picture.
    // The camera is already the inverse footprint of the complete crop.
    // Work relative to that origin so 512-pixel tiles agree with whole.
    let haze_rect = cut.filter(|_| haze.is_some()).map(|[x, y, w, h]| {
        let r = lx_op_flip::modify_roi_in(geometry.flip.unwrap_or(0), extent[0] as i32, extent[1] as i32,
            &lx_op_flip::Roi::new(x as i32, y as i32, w as i32, h as i32));
        [r.x as u32, r.y as u32, r.width as u32, r.height as u32]
    });
    if haze_rect.is_some() {
        camera.roi.x = 0;
        camera.roi.y = 0;
    }
    let mut haze_light = None;
    if let Some((_, params, key, _)) = &haze
        && let Some(cache) = cache.as_deref_mut()
        && kept.is_none()
    {
        let roi = camera.roi;
        let radius = params.radii(roi.scale, 1.).0;
        let compat = params.compatibility_mode;
        let estimate = match light {
            HazeLight::Shipped => lx_op_hazeremoval::ambient_light,
            HazeLight::Exact => lx_op_hazeremoval::ambient_light_exact,
        };
        let light = match cache.ambient {
            Some((r, c, light)) if (r, c) == (radius, compat) => light,
            _ => estimate(&camera.pixels, roi.width as usize,
                roi.height as usize, radius, compat),
        };
        cache.ambient = Some((radius, compat, light));
        haze_light = Some(light);
        if cache.haze_candidate != Some(*key) && let Some(rect) = haze_rect {
            if rect[0].saturating_add(rect[2]) > roi.width as u32
                || rect[1].saturating_add(rect[3]) > roi.height as u32
            { return Err("Dehaze window outside the photo".into()); }
            let work = lx_op_hazeremoval::tile_window(rect, [roi.width as u32, roi.height as u32]);
            crop_camera(&mut camera, work, &mut Vec::new())?;
        }
    }
    // Lens processing mutates its vignette scratch. The transport needs only the
    // committed geometry, which stays available across that processing call.
    // Behind a Dehaze window the lens is done and the camera is already cut.
    let mask_lens = if needs_masks && lens.is_some() && haze.is_none() {
        LensStage::commit(source, history, dimensions.prepared.map(|n| n as i32), fringe_inner)?
    } else {
        None
    };
    let (mask_stages, mask_instances) = if needs_masks {
        // Mask geometry starts before the lens, also when its pixels are done.
        let start = match &mask_lens {
            Some(lens) if camera.lens_done => demosaic_roi(lens.input),
            _ => camera.roi,
        };
        mask_stages(history, start, mask_lens.as_ref(), &geometry, crop_buffer)?
    } else {
        (Vec::new(), Vec::new())
    };
    let mut masks = if mask_instances.is_empty() {
        None
    } else {
        Some(HistoryMasks::new(
            history,
            [source.input.width, source.input.height],
            &mask_stages,
            &mask_instances,
        ).map_err(|error| error.to_string())?)
    };
    let raster = source.metadata.ldr && !source.metadata.raw_prepare;
    let working_profile = MaskProfile::new(
        std::array::from_fn(|row| std::array::from_fn(|col| LIN_REC2020.matrix_in[row][col])),
        [None; 3],
    );
    let camera_profile = if !raster && mask_instances.iter().any(|id| matches!(
        id.operation.as_str(), "exposure" | "toneequal" | "denoiseprofile" | "hazeremoval"
    )) {
        let (piece, _) = super::color::commit_colorin(source, history)?;
        Some(MaskProfile::new(piece.camera_to_lab(), [None; 3]))
    } else {
        None
    };
    let mut spare = Vec::new();
    let mut current = Vec::new();
    if presence.is_none() {
        if let Some(cache) = cache.as_deref_mut() {
            for instance in history.order().entries() {
                if matches!(instance.operation.as_str(), "rawprepare" | "temperature" | "highlights" | "demosaic" | "colorin") {
                    continue;
                }
                if !history.render_effective(instance).map_err(|error| error.to_string())?.enabled {
                    continue;
                }
                let hash = stage_key(instance)?;
                current.push((instance.clone(), hash));
            }
            let keys: Vec<_> = current.iter().map(|(_, hash)| *hash).collect();
            spare = cache.retain_stages(&keys);
        }
    }
    if let Some((id, params, key, _)) = &haze
        && let Some(cache) = cache.as_deref_mut()
    {
        if kept.is_none() {
            let roi = camera.roi;
            let (w, h) = (roi.width as usize, roi.height as usize);
            let ambient = haze_light.expect("computed on camera miss");
            let mut output = super::overwrite_buffer(&mut spare, camera.pixels.len());
            lx_op_hazeremoval::process_with_ambient(&camera.pixels, &mut output, w, h,
                *params, roi.scale, 1., ambient);
            super::blend_camera_stage(&mut masks.as_mut(), id, &camera.pixels, &mut output, camera_profile.as_ref())?;
            camera.replace_pixels(output);
            if cache.haze_candidate.replace(*key) == Some(*key) || live.is_some() {
                cache.promote_haze(*key, camera.clone());
            }
        }
        if global_warp && later_hit.is_none() {
            if let Some((_, frame)) = cache.warped.as_ref().filter(|(k, _)| k == key) {
                camera = frame.clone();
            } else {
                let pixels = cache.warped.take().and_then(|(_, f)| Arc::into_inner(f.pixels))
                    .unwrap_or_else(|| std::mem::take(&mut cache.warp_spare));
                geometry.warp_into(&mut camera, pixels)?;
                geometry.process(&Instance::base("flip"), &mut camera)?;
                camera.roi = demosaic_roi(geometry.after_crop);
                cache.warped = Some((*key, camera.clone()));
            }
        }
        if let Some(rect) = haze_rect {
            crop_camera(&mut camera, rect, &mut spare)?;
            if let Some(o) = geometry.flip.filter(|&o| o != 0) {
                let mut turned = super::overwrite_buffer(&mut spare, camera.pixels.len());
                lx_op_flip::process(o, lx_op_flip::Rect::new(rect[2] as i32, rect[3] as i32),
                    4, &camera.pixels, &mut turned).map_err(|e| format!("flip: {e:?}"))?;
                camera.replace_pixels(turned);
                let [x, y, w, h] = cut.unwrap();
                camera.roi = lx_op_demosaic_rcd::Roi::new(x.into(), y.into(), w.into(), h.into());
            }
        }
    }
    // Geometry::plan has already translated the sensor request. A same-size
    // crop only rebases its origin. Perform a real flip once before Exposure
    // and keep it across changes to later controls, including Clarity.
    if global && later_hit.is_none() && haze_rect.is_none()
        && (live.is_some() || fit.is_some() || cache.as_deref().is_some_and(|c| c.after_clarity.is_some()))
        && geometry.warp.is_none() && geometry.rotate.is_none()
        && (geometry.crop.is_some() || geometry.flip.is_some())
        && (lens.is_none() || camera.lens_done)
        && let Some(cache) = cache.as_deref_mut()
    {
        let mut remaining = consumed.as_ref().unwrap_or(history).clone();
        for op in ["flip", "crop"] {
            if remaining.effective(&Instance::base(op)).is_ok_and(|s| s.enabled) {
                remaining.set_enabled(op, false).map_err(|e| e.to_string())?;
            }
        }
        if strips::leading_exposure(source, &remaining, false, haze.is_some(), camera.lens_done)?.is_some() {
            if geometry.flip.is_some_and(|o| o != 0) {
                let key = super::cache_hash(history, fit, |op| super::through_camera(op)
                    || matches!(op, "crop" | "hazeremoval" | "cacorrectrgb"))?;
                if let Some((_, frame)) = cache.warped.as_ref().filter(|(k, _)| *k == key) {
                    camera = frame.clone();
                } else {
                    geometry.process(&Instance::base("flip"), &mut camera)?;
                    cache.warped = Some((key, camera.clone()));
                }
            }
            camera.roi = demosaic_roi(geometry.after_crop);
            consumed = Some(remaining);
        }
    }
    let pre_history = consumed.as_ref().unwrap_or(history);
    if let Some(request) = live {
        if global && !raster && !glow && vignette.is_none() && history.structure == 0.
            && geometry.warp.is_none() && geometry.rotate.is_none()
            && [camera.roi.width as u32, camera.roi.height as u32] == extent
            && let Some(exposure) = strips::leading_exposure(source, pre_history, false, haze.is_some(), camera.lens_done)?
        {
            let mut output = None;
            strips::run_points(source, history, &mut camera.pixels, &exposure, true, None,
                Some((extent, request, &mut output)))?;
            if let Some(image) = output { return Ok(Arc::new(image)); }
        }
        // Unsupported history. No partial result may enter the stock cache.
        return Ok(Arc::new(ImageF32 { w: 0, h: 0, channels: 4, data: Vec::new() }));
    }
    // Nobody sees the pictures between the stages of an unobserved export, so
    // its leading point stages run together in the camera buffer.
    let mut points = None;
    if history.structure == 0. && export.as_ref().is_some_and(|plan| !plan.observed)
        && !raster && !needs_masks && presence.is_none() && cache.is_none()
        && let Some(exposure) = strips::single_exposure(source, history, true, camera.lens_done)?
    {
        let own_size = export_destination
            == Some(Roi::new(0, 0, camera.roi.width as i32, camera.roi.height as i32, 1.0));
        points = strips::run_points(source, history, &mut camera.pixels, &exposure, own_size, None, None)?;
    } else if history.structure == 0. && export.is_none() && !raster && presence.is_none()
        && later_hit.is_none() && color.is_none() && adjust_colorout.is_none()
        && (haze.is_some() || ((fit.is_some() || cache.as_deref().is_some_and(|c| c.retain_detail))
            && current.iter().any(|(id, _)| matches!(id.operation.as_str(), "bilat" | "atrous" | "colorequal"))))
        && (!needs_masks || global)
        && let Some(exposure) = strips::leading_exposure(source, unturned.as_ref().filter(|_| haze.is_some()).unwrap_or(pre_history), false, haze.is_some(), camera.lens_done)?
    {
        points = strips::run_points(source, history, &mut camera.pixels, &exposure, false, Some(&mut spare), None)?;
        if !needs_masks && let (Some(points), Some(cache)) = (&points, cache.as_deref_mut()) {
            let roi = camera.roi;
            cache.retire_colorin(&mut spare);
            cache.store_stage_shared(stage_key(&points.last)?, camera.pixels.clone(),
                roi.width as u32, roi.height as u32, points.in_lab, roi);
        }
    }
    let from_checkpoint = later_hit.is_some();
    let (roi, mut src, mut in_lab) = if let Some(points) = &points {
        (camera.roi, std::mem::take(&mut camera.pixels), points.in_lab)
    } else if let Some(frame) = later_hit {
        if let Some(dimensions_cached) = cache.as_deref().and_then(|cache| cache.cached_dimensions()) {
            dimensions = dimensions_cached;
        }
        (frame.roi, Arc::clone(&frame.pixels), frame.in_lab)
    } else if let Some((roi, pixels)) = color {
        (roi, pixels, true)
    } else {
        let mut in_lab = true;
        if raster {
            // V50Jpeg puts Color Input before the RGB prelude. Keep the Lab
            // result until an active stage needs working RGB, as the export pipe does.
            let lab = colorin_lab(source, history, &camera)?;
            observe("colorin", &lab);
            let mut needs_rgb = geometry.flip.is_some();
            for instance in history.order().entries().iter()
                .skip_while(|instance| instance.operation != "colorin")
                .skip(1)
                .take_while(|instance| instance.operation != "channelmixerrgb")
                .filter(|instance| instance.operation != "flip")
            {
                needs_rgb |= history.render_effective(instance).map_err(|error| error.to_string())?.enabled;
            }
            if needs_rgb {
                camera.replace_pixels(lab_to_working(&lab));
                in_lab = false;
            } else {
                camera.replace_pixels(lab);
            }
        }
        // Only fuse a single point exposure with the default tail. Any
        // spatial, blended, repeated or independently observed stage takes
        // the ordinary ordered walk, as does export with its own bias.
        if !raster && !needs_masks && export.is_none() && presence.is_none()
            && adjust_colorout.is_none() && let Some(cache) = cache.as_deref_mut()
            && let Some(exposure) = strips::single_exposure(source, pre_history, false, camera.lens_done)?
            && !glow
            && history.structure == 0.
            && let Some(image) = strips::render_default(vignette,
                source, history, fit_key, &camera, cache, &mut spare, Some(&exposure),
            )?
        {
            return Ok(image);
        }
        if let Some((_, _, _, exposure)) = &haze {
            let mut out = super::overwrite_buffer(&mut spare, camera.pixels.len());
            lx_op_exposure::process(exposure, &camera.pixels, camera.roi.samples(), 4, &mut out);
            camera.replace_pixels(out);
        } else {
            let prelude = if raster { ("colorin", "channelmixerrgb") } else { ("demosaic", "colorin") };
            pre_color_suffix(
                source,
                pre_history,
                &mut camera,
                prelude,
                Some(dimensions),
                lens.as_mut(),
                Some(&geometry),
                export.is_some(),
                masks.as_mut(),
                if raster { Some(&working_profile) } else { camera_profile.as_ref() },
                presence.as_deref_mut(),
                cache.as_deref_mut().map(|cache| &mut cache.fringes),
                light,
                &mut spare,
                |_, _, _| {},
                |name, frame| {
                    observe(name, &frame.pixels);
                },
            )?;
        }
        let roi = camera.roi;
        let cached_colorin = if !needs_masks && presence.is_none() && !color_cached {
            cache.as_deref().and_then(|cache| cache.cached_colorin(history, fit_key).ok().flatten())
        } else {
            None
        };
        let pixels = if let Some(frame) = cached_colorin {
            in_lab = frame.in_lab;
            Arc::clone(&frame.pixels)
        } else if raster {
            camera.pixels
        } else {
            if !needs_masks && export.is_none() && presence.is_none() && adjust_colorout.is_none()
                && let Some(cache) = cache.as_deref_mut()
                && !glow
            && history.structure == 0.
            && let Some(image) = strips::render_default(vignette,
                    source, history, fit_key, &camera, cache, &mut spare, None,
                )?
            {
                return Ok(image);
            }
            let colorin_started = Instant::now();
            let lab = colorin_lab(source, history, &camera)?;
            if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                eprintln!(
                    "lx-pipe stage colorin {}x{} {:.2} ms",
                    camera.roi.width,
                    camera.roi.height,
                    colorin_started.elapsed().as_secs_f64() * 1e3
                );
            }
            observe("colorin", &lab);
            if spare.len() < 3 && let Ok(buf) = Arc::try_unwrap(camera.pixels) {
                spare.push(buf);
            }
            Arc::new(lab)
        };
        (roi, pixels, in_lab)
    };

    let colorin = history
        .effective(&Instance::base("colorin"))
        .map_err(|e| e.to_string())?;
    if word(&colorin.params, 528) != lx_op_colorin::ProfileKind::LinRec2020 as u32 {
        return Err("native color suffix requires linear Rec.2020".into());
    }

    let mut width = roi.width as usize;
    let mut height = roi.height as usize;
    let mut samples = width * height;
    if !needs_masks && presence.is_none() {
        if let Some(frame) = cache.as_deref().and_then(|cache| {
            cache.cached_colorin(history, fit_key).ok().flatten()
        }) {
            width = frame.w as usize;
            height = frame.h as usize;
            samples = width * height;
        }
    }
    // Pixels resumed from a later stage are not the colorin result.
    if !needs_masks && presence.is_none() && !color_cached && !from_checkpoint && points.is_none() {
        if let Some(cache) = cache.as_mut() {
            if cache.cached_colorin(history, fit_key)?.is_none() {
                cache.store_colorin_shared(
                    history,
                    fit_key,
                    Arc::clone(&src),
                    width as u32,
                    height as u32,
                    in_lab,
                    roi,
                )?;
            }
        }
    }
    let mixer_before_clarity = needs_masks && cache.as_deref().is_some_and(|c| c.after_clarity.is_some())
        && current.iter().any(|(id, _)| id.operation == "colorequal");
    let mut resume_stage = None;
    // A pixel-only checkpoint cannot republish the upstream raster masks
    // consumed by a later blend. A complete stock hit remains safe.
    if !needs_masks && let Some(cache) = cache.as_deref() {
        for (instance, hash) in current {
            if let Some(frame) = cache.cached_stage(hash) {
                resume_stage = Some((instance, frame));
            }
        }
    }
    let resume_last = resume_stage.as_ref().map(|(last, _)| last.clone())
        .or(points.map(|points| points.last));
    if let Some((last, frame)) = resume_stage {
        if !needs_masks && export.is_none() && presence.is_none() && adjust_colorout.is_none()
            && !glow && let Some(plan) = vignette && let Some(cache) = cache.as_deref_mut()
            && let Some(image) = strips::render_vignette(history, fit_key, &last, &frame, cache, &mut spare, plan)?
        {
            return Ok(image);
        }
        if !needs_masks && export.is_none() && presence.is_none() && adjust_colorout.is_none()
            && let Some(cache) = cache.as_deref_mut()
            && vignette.is_none() && !glow
            && let Some(image) = strips::render_balance(history, fit_key, &last, &frame, cache, &mut spare)?
        {
            return Ok(image);
        }
        src = Arc::clone(&frame.pixels);
        in_lab = frame.in_lab;
        width = frame.w as usize;
        height = frame.h as usize;
        samples = width * height;
    }
    // Only a render that starts at the Mixer is a step of a Mixer drag. An
    // edit further up brings a new picture each time, with nothing to share.
    let checkpoint = (from_checkpoint && resume_last.is_some()).then(|| Arc::as_ptr(&src));
    let raster_without_tone = raster && (vignette.is_some() || glow) && !history.order().entries().iter().any(|id|
        matches!(id.operation.as_str(),"sigmoid"|"agx"|"filmicrgb"|"basecurve") && history.render_effective(id).is_ok_and(|s|s.enabled));
    let mut output = Vec::new();
    let first = if raster { "channelmixerrgb" } else { "colorin" };
    for instance in history
        .order()
        .entries()
        .iter()
        .skip_while(|instance| instance.operation != first)
        .skip(usize::from(!raster))
        .skip_while(|instance| resume && Some(*instance) != color_target.as_ref())
        .skip_while(|instance| {
            resume_last.as_ref().is_some_and(|last| *instance != last)
        })
        .skip(usize::from(resume_last.is_some()))
    {
        let state = history.render_effective(instance).map_err(|e| e.to_string())?;
        // First linear Rec.2020 boundary, before creative colour and display mapping.
        if history.structure != 0. && instance.priority == 0 && instance.operation == "channelmixerrgb" {
            if in_lab {
                src = Arc::new(lab_to_working(&src));
                in_lab = false;
            }
            let key = structure_key(source, history, fit)?;
            let mut kept = cache.as_deref().and_then(|c| c.structure.as_ref())
                .filter(|(k,_)| *k == key).map(|(_,g)| Arc::clone(g));
            if window.is_some() && kept.is_none() {
                // A window cannot estimate either global guided filter.
                let mut whole = super::StockCache::default();
                render_stock_cached_shared(&mut whole, source, history, None)?;
                let (_, grid) = whole.structure.take().ok_or("missing whole Structure grid")?;
                if let Some(c) = cache.as_deref_mut() { c.structure=Some((key,grid.clone())); }
                kept=Some(grid);
            }
            let bases = if let Some(grid) = kept {
                grid.window(&src, effect_origin.map(|v|v as usize), width, height)
            } else {
                let (grid,bases)=lx_gc_structure::Guidance::prepare_at(&src,width,height,glow_long,history.structure_input);
                if let Some(c)=cache.as_deref_mut() { c.structure=Some((key,Arc::new(grid))); }
                bases
            };
            bases.apply_with_gain(Arc::make_mut(&mut src).as_mut_slice(), history.structure, history.structure_input, history.structure_gain);
        }
        if !state.enabled {
            // Raster photos normally bypass adaptation. Apply only the creative
            // matrix at the same boundary, without enabling a camera transform.
            if history.calibration.is_some() && instance.priority == 0
                && instance.operation == "channelmixerrgb"
                && let Some(m) = super::camera_look::calibration(history) {
                if in_lab {
                    src = Arc::new(lab_to_working(&src));
                    in_lab = false;
                }
                lx_par::par_bands_mut(Arc::make_mut(&mut src).as_mut_slice(), 4, 1024,
                    |_, band| m.strip(band));
            }
            continue;
        }
        crate::cancel::check()?;
        let operation = instance.operation.as_str();
        let stage_started = Instant::now();
        let needs_lab = match operation {
            "finalscale" if fit.is_some() => continue,
            "finalscale" => false,
            "sharpen" | "shadhi" | "atrous" | "bilat" | "colorout" => true,
            "channelmixerrgb" | "colorbalancergb" | "colorequal" | "sigmoid" | "agx"
            | "rgbcurve" | "basecurve" | "filmicrgb" | "hazeremoval" => false,
            _ => {
                return Err(format!(
                    "unsupported color stage {operation}[{}]",
                    instance.priority
                ));
            }
        };
        if raster_without_tone && operation=="colorout" {
            if in_lab {src=Arc::new(lab_to_working(&src));in_lab=false;}
            if glow {apply_glow(&mut src,width,height,glow_long,history,cache.as_deref_mut(),fit_key,outside.as_ref())?;}
            let frame = if window.is_some() || cut.is_some() { extent } else { [width as u32,height as u32] };
            if let Some(plan)=lx_gc_effects::vignette::Plan::new(history.effects,frame,effect_origin) {
                plan.apply(Arc::make_mut(&mut src).as_mut_slice(),width);
            }
        }
        // Clarity needs Lab everywhere. Texture leaves Lab, Mixer leaves
        // working RGB. Neither path needs a full tone-mapped RGB plane.
        if global && needs_masks && (in_lab || mixer_before_clarity)
            && operation == "sigmoid" && instance.priority == 0
            && cache.as_deref().is_some_and(|c| c.after_clarity.is_some())
            && !glow && vignette.is_none() && !history.uses_profile_curve()
            && history.finishing_look().is_none() && word(&state.blend, 0) == 0
            && history.order().entries().iter().skip_while(|id| *id != instance).skip(1)
                .find(|id| history.render_effective(id).is_ok_and(|s| s.enabled))
                .is_some_and(|id| id.operation == "bilat")
            && let Some(lab) = Arc::get_mut(&mut src)
        {
            tone_lab_strips(lab, sigmoid::commit_params(&sigmoid_params(&state.params)?), in_lab);
            in_lab = true;
            if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                eprintln!("lx-pipe stage lab-sigmoid-lab {width}x{height} {:.2} ms",
                    stage_started.elapsed().as_secs_f64() * 1e3);
            }
            continue;
        }
        if needs_lab != in_lab {
            let convert_started = Instant::now();
            let mut converted = super::overwrite_buffer(&mut spare, src.len());
            if needs_lab {
                lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, &src, &mut converted);
                observe("working-to-lab", &converted);
            } else {
                lab_to_working_into(&src, &mut converted);
                observe("lab-to-working", &converted);
            }
            let retired = std::mem::replace(&mut src, Arc::new(converted));
            if spare.len() < 3 && let Ok(buf) = Arc::try_unwrap(retired) {
                spare.push(buf);
            }
            if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                eprintln!(
                    "lx-pipe stage {} {}x{} {:.2} ms",
                    if needs_lab { "working-to-lab" } else { "lab-to-working" },
                    width,
                    height,
                    convert_started.elapsed().as_secs_f64() * 1e3
                );
            }
            in_lab = needs_lab;
        }
        // A zoomed drag with Clarity: exact around the visible part, estimated beyond.
        if operation == "colorequal" && global && fit.is_none() && presence.is_none() && word(&state.blend, 0) == 0
            && let Some(keep) = history.near_mixer
            && let Some(cache) = cache.as_deref_mut()
            && cache.after_clarity.is_some_and(|inner|
                crate::near_mixer::covers(keep, inner, [width as u32, height as u32]))
        {
            if Arc::get_mut(&mut src).is_none() {
                let mut copy = super::overwrite_buffer(&mut spare, src.len());
                lx_par::par_bands_mut(&mut copy, 4, 16_384, |first, band|
                    band.copy_from_slice(&src[first * 4..][..band.len()]));
                src = Arc::new(copy);
            }
            let data = lx_op_colorequal::commit_single_thread_reference(
                &edit_params::color_equalizer(&state.params)?, Some(&lx_op_colorequal::WORK_REC2020));
            if !crate::near_mixer::run(&data, &lx_op_colorequal::WORK_REC2020, Arc::get_mut(&mut src).unwrap(),
                [width as u32, height as u32], keep, roi.scale, &mut cache.near_mixer)
            {
                return Err("colorequal could not process the frame".into());
            }
            if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                eprintln!("lx-pipe stage near-mixer {width}x{height} {:.2} ms",
                    stage_started.elapsed().as_secs_f64() * 1e3);
            }
            continue;
        }
        let tone_stage=instance.priority==0 && matches!(operation,"sigmoid"|"agx"|"filmicrgb"|"basecurve");
        if tone_stage && glow {apply_glow(&mut src,width,height,glow_long,history,cache.as_deref_mut(),fit_key,outside.as_ref())?;}
        if tone_stage && let Some(plan)=vignette.filter(|v|v.scene()) {
            plan.apply(Arc::make_mut(&mut src).as_mut_slice(),width);
        }
        if !resume && Some(instance) == color_target.as_ref()
            && let Some(checkpoint) = presence.as_mut().and_then(|replay| replay.checkpoint.as_mut())
        {
            checkpoint.color = Some(ColorCheckpoint {
                instance: instance.clone(),
                roi,
                pixels: Arc::clone(&src),
            });
        }
        if operation == "finalscale" {
            if let Some(destination) = export_destination {
                let input = Roi::new(0, 0, width as i32, height as i32, 1.0);
                if destination != input {
                    width = destination.width as usize;
                    height = destination.height as usize;
                    samples = width
                        .checked_mul(height)
                        .ok_or("native export size overflow")?;
                    let len = samples
                        .checked_mul(4)
                        .ok_or("native export size overflow")?;
                    output.clear();
                    output
                        .try_reserve_exact(len)
                        .map_err(|error| error.to_string())?;
                    output.resize(len, 0.0);
                    finalscale::process(
                        Interpolator::FRESH_CONFIG,
                        Sampling::Export,
                        &mut output,
                        &destination,
                        src.as_slice(),
                        &input,
                    )
                    .map_err(|error| format!("Finalscale: {error:?}"))?;
                    src = Arc::new(std::mem::take(&mut output));
                }
            }
            // Unity finalscale still requests RGB, even when the preceding
            // module (such as shadhi) produced Lab.
            observe(operation, src.as_slice());
            if !needs_masks && presence.is_none() {
                if let Some(cache) = cache.as_mut() {
                    let hash = stage_key(instance)?;
                    cache.store_stage_shared(
                        hash,
                        src.clone(),
                        width as u32,
                        height as u32,
                        in_lab,
                        roi,
                    );
                }
            }
            continue;
        }
        // A global Laplacian with only the display conversion left needs
        // the full Lab input, but never a full-size output or mask plane.
        if operation == "bilat" && global && fit.is_none()
            && let Some(rect) = cache.as_deref().and_then(|c| c.after_clarity)
            && history.order().entries().iter().skip_while(|id| *id != instance).skip(1)
                // The CPU suffix returns at colorout. Display-only entries
                // beyond it never receive the cropped Lab picture.
                .take_while(|id| id.operation != "colorout")
                .all(|id| id.operation == "finalscale"
                    || history.render_effective(id).is_ok_and(|state| !state.enabled))
            && let Ok(blend) = BlendParams::from_bytes(&state.blend)
            && blend.mask_mode == BlendParams::UNIFORM
            && masks.as_ref().is_some_and(|m| matches!(m.blend_space(instance),
                Ok(Some(HistoryBlendSpace::Color(ColorSpace::Lab)))))
            && let params = edit_params::local_contrast(&state.params)?
            && params.mode == lx_op_bilat::Mode::LocalLaplacian
        {
            let [x, y, w, h] = rect.map(|n| n as usize);
            if w == 0 || h == 0 || x + w > width || y + h > height {
                return Err("Clarity window outside the photo".into());
            }
            let input = MaskRoi { x: 0, y: 0, width, height, scale: roi.scale };
            let region = MaskRoi { x: x as i32, y: y as i32, width: w, height: h, ..input };
            let mut result = super::overwrite_buffer(&mut spare, w * h * 4);
            lx_op_bilat::process_window(&src, &mut result, width, height, &params, [x, y, w, h]);
            let weights = vec![(blend.opacity * 0.01).clamp(0., 1.); w * h];
            let mask = lx_blend::MaskPlane::new(region, &weights).map_err(|e| e.to_string())?;
            lx_blend::lab::blend(&src, input, &mut result, region, mask,
                lx_blend::BlendMode::from_bits(blend.mode), false).map_err(|e| e.to_string())?;
            if let Ok(buf) = Arc::try_unwrap(src) { spare.push(buf); }
            if let Some(cache) = cache.as_deref_mut() {
                cache.clarity_spare = spare.extract_if(.., |v| v.len() == width * height * 4)
                    .take(2).collect();
            }
            src = Arc::new(result);
            width = w;
            height = h;
            samples = w * h;
            observe(operation, &src);
            if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                eprintln!("lx-pipe stage bilat {w}x{h} {:.2} ms", stage_started.elapsed().as_secs_f64() * 1e3);
            }
            continue;
        }
        // The export Lab return below needs no RGB destination.
        if operation != "colorout" || export.is_none() {
            output = match operation {
                "colorequal" | "bilat" | "atrous" if cache.as_deref().is_some_and(|c| c.retain_detail) =>
                    super::overwrite_buffer(&mut spare, src.len()),
                "channelmixerrgb" | "sigmoid" | "colorbalancergb" | "colorout" =>
                    super::overwrite_buffer(&mut spare, src.len()),
                _ => vec![0.0; src.len()],
            };
        }
        let mut texture_blended = false;
        match operation {
            "channelmixerrgb" => {
                let (params, context, profiles) =
                    super::color::commit_channel_context(source, history, instance)?;
                if let Some(gpu) = presence_output(presence.as_deref_mut(), instance, "channelmixerrgb", |pipe| {
                    pipe.eval_channelmixerrgb(
                        src.as_slice(), width as u32, height as u32, &params, &context, &profiles,
                    )
                }) {
                    output = gpu;
                    if let Some(look) = super::camera_look::prepare(source, history, instance) {
                        look.apply(&mut output);
                    }
                } else {
                    mix_channels_into(source, history, instance, src.as_slice(), &mut output)?;
                }
            }
            "sharpen" => {
                let bytes: &[u8; 12] = state
                    .params
                    .as_slice()
                    .try_into()
                    .map_err(|_| "invalid sharpen v1 parameters")?;
                let params = lx_op_sharpen::Params {
                    radius: f32::from_bits(word(bytes, 0)),
                    amount: f32::from_bits(word(bytes, 4)),
                    threshold: f32::from_bits(word(bytes, 8)),
                };
                if let Some(gpu) = presence_output(presence.as_deref_mut(), instance, "sharpen", |pipe| {
                    pipe.eval_sharpen(src.as_slice(), width as u32, height as u32, &params, roi.scale, 1.0)
                }) {
                    output = gpu;
                } else {
                    // The shipped kernel leaves the interior fourth lane unwritten.
                    lx_op_sharpen::process(
                        &lx_op_sharpen::commit(&params),
                        src.as_slice(),
                        width,
                        height,
                        roi.scale,
                        1.0,
                        &mut output,
                    );
                }
            }
            "shadhi" => {
                observe("shadhi-input", src.as_slice());
                let params = lx_op_shadhi::params_from_history(5, &state.params)
                    .ok_or("invalid shadhi v5 parameters")?;
                let data = lx_op_shadhi::commit(&params);
                if let Some(gpu) = presence_output(presence.as_deref_mut(), instance, "shadhi", |pipe| {
                    pipe.eval_shadhi(src.as_slice(), width as u32, height as u32, &data, roi.scale, 1.0)
                }) {
                    output = gpu;
                } else {
                    lx_op_shadhi::process(
                        &data,
                        src.as_slice(),
                        width,
                        height,
                        roi.scale,
                        1.0,
                        &mut output,
                    );
                }
            }
            "colorbalancergb" => {
                let (params, controls) = edit_params::color_balance(&state.params)?;
                let profile = lx_op_colorbalancergb::WorkProfile::linear_rec2020();
                if let Some(gpu) = presence_output(presence.as_deref_mut(), instance, "colorbalancergb", |pipe| {
                    pipe.eval_colorbalance_with(src.as_slice(), width as u32, height as u32, &params, &profile, controls)
                }) {
                    output = gpu;
                } else {
                    lx_op_colorbalancergb::process_into(
                        src.as_slice(),
                        &mut output,
                        width,
                        height,
                        &params,
                        &profile,
                    );
                    controls.apply_parallel(&mut output);
                }
            }
            "colorequal" => {
                let params = edit_params::color_equalizer(&state.params)?;
                let profile = Some(&lx_op_colorequal::WORK_REC2020);
                if let Some(gpu) = presence_output(presence.as_deref_mut(), instance, "colorequal", |pipe| {
                    pipe.eval_colorequal(
                        src.as_slice(), width as u32, height as u32, &params, &lx_op_colorequal::WORK_REC2020, roi.scale,
                    )
                }) {
                    output = gpu;
                } else {
                    let data = lx_op_colorequal::commit_single_thread_reference(&params, profile);
                    let (w, h) = (width as i32, height as i32);
                    let done = if let Some(cache) = cache.as_deref_mut()
                        .filter(|_| checkpoint == Some(Arc::as_ptr(&src)))
                    {
                        let (kept, work) = cache.mixer_kept(&src);
                        lx_op_colorequal::process_kept(&data, profile, &src, &mut output, w, h, roi.scale, false, kept, work)
                    } else if let Some(cache) = cache.as_deref_mut() {
                        let whole = cache.after_clarity.is_some();
                        let work = cache.mixer_work();
                        work.set_whole_preview(whole);
                        lx_op_colorequal::process_preview(&data, profile, &src, &mut output, w, h, roi.scale, false, work)
                    } else {
                        lx_op_colorequal::process(&data, profile, &src, &mut output, w, h, roi.scale, false)
                    };
                    if !done {
                        return Err("colorequal could not process the frame".into());
                    }
                }
            }
            "sigmoid" if history.uses_profile_curve() => {
                let tone = super::camera_look::tone::prepare(history).unwrap();
                if let Some(gpu) = presence_output(presence.as_deref_mut(), instance, "sigmoid", |pipe| {
                    pipe.eval_profile_curve(src.as_slice(), width as u32, height as u32, &tone)
                }) {
                    output = gpu;
                } else {
                    tone.apply(src.as_slice(), &mut output);
                }
            }
            "sigmoid" => {
                let params = sigmoid_params(&state.params)?;
                let data = sigmoid::commit_params(&params);
                if let Some(gpu) = presence_output(presence.as_deref_mut(), instance, "sigmoid", |pipe| {
                    pipe.eval_sigmoid(src.as_slice(), width as u32, height as u32, &data)
                }) {
                    output = gpu;
                } else {
                    sigmoid::process(
                        &data,
                        src.as_slice(),
                        samples,
                        &mut output,
                    );
                }
            }
            "agx" => {
                let params = edit_params::agx(&state.params)?;
                if let Some(gpu) = presence_output(presence.as_deref_mut(), instance, "agx", |pipe| {
                    pipe.eval_agx(src.as_slice(), width as u32, height as u32, &params, lx_op_agx::WORK_REC2020)
                }) {
                    output = gpu;
                } else {
                    lx_op_agx::process(
                        &lx_op_agx::commit_params(&params),
                        lx_op_agx::WORK_REC2020,
                        src.as_slice(),
                        samples,
                        &mut output,
                    );
                }
            }
            "rgbcurve" => {
                let params = edit_params::rgbcurve(&state.params)?;
                if let Some(gpu) = presence_output(presence.as_deref_mut(), instance, "rgbcurve", |pipe| {
                    pipe.eval_rgbcurve(
                        src.as_slice(), width as u32, height as u32, &params, &Default::default(),
                    )
                }) {
                    output = gpu;
                } else {
                    lx_op_rgbcurve::process_into(
                        src.as_slice(),
                        &mut output,
                        width,
                        height,
                        &params,
                        &Default::default(),
                    );
                }
            }
            "atrous" => {
                let params = lx_op_atrous::Params::from_history(2, &state.params)
                    .ok_or("invalid atrous parameters")?;
                let frame = lx_op_atrous::Frame {
                    width, height,
                    full_width: dimensions.prepared[0] as usize,
                    full_height: dimensions.prepared[1] as usize,
                    scale: roi.scale,
                    input_scale: 1.0,
                };
                let gpu = presence_output(presence.as_deref_mut(), instance, "Texture", |pipe| {
                    pipe.develop_atrous(src.as_slice(), &params, frame)
                });
                if let Some(gpu) = gpu {
                    output = gpu;
                } else {
                    // A uniform Lab L blend keeps the original a and b. Check the
                    // actual blend space even on export, where there is no drag cache.
                    let uniform_l = BlendParams::from_bytes(&state.blend).ok().filter(|p|
                        (global || export.is_some()) && p.mask_mode == BlendParams::UNIFORM
                        && p.mode == 0x1a && masks.as_ref().is_some_and(|m| matches!(
                            m.blend_space(instance), Ok(Some(HistoryBlendSpace::Color(ColorSpace::Lab))))));
                    let mut local = lx_op_atrous::Scratch::default();
                    let scratch = cache.as_deref_mut().map_or(&mut local, |c| &mut c.texture);
                    if global && let Some(blend) = &uniform_l {
                        // Global histories have no raster consumers. Avoid a full
                        // mask allocation and a second Lab read and write.
                        lx_op_atrous::process_uniform_l(&src, &mut output, &params, frame, scratch,
                            (blend.opacity * 0.01).clamp(0., 1.));
                        texture_blended = true;
                    } else if uniform_l.is_some() {
                        lx_op_atrous::process_lightness(&src, &mut output, &params, frame, scratch);
                    } else {
                        lx_op_atrous::process_with_scratch(&src, &mut output, &params, frame, scratch);
                    }
                }
            }
            "hazeremoval" => {
                let params = lx_op_hazeremoval::Params::from_history(3, &state.params)
                    .ok_or("invalid hazeremoval parameters")?;
                if let Some(gpu) = presence_haze(
                    presence.as_deref_mut(), instance,
                    src.as_slice(), [width as u32, height as u32], params, roi.scale,
                ) {
                    output = gpu;
                } else {
                    let process = match light {
                        HazeLight::Shipped => lx_op_hazeremoval::process,
                        HazeLight::Exact => lx_op_hazeremoval::process_exact,
                    };
                    process(src.as_slice(), &mut output, width, height, params, roi.scale, 1.0);
                }
            }
            "bilat" => {
                let params = edit_params::local_contrast(&state.params)?;
                let gpu = presence_output(presence.as_deref_mut(), instance, "Clarity", |pipe| {
                    pipe.develop_clarity_shared(&src, [width as u32, height as u32], &params, roi.scale)
                });
                if let Some(gpu) = gpu {
                    output = gpu;
                } else {
                    lx_par::par_bands_mut(&mut output, 4, 4096, |_, band| band.fill(0.0));
                    lx_op_bilat::process_single_thread_reference(
                        src.as_slice(), &mut output, width, height, &params, 1.0, roi.scale,
                    );
                }
            }
            "basecurve" => {
                let params = edit_params::basecurve(&state.params)?;
                if history.look.is_some() && params.exposure_fusion==0 {
                    lx_op_basecurve::process_before_look(&lx_op_basecurve::commit_params(&params),
                        &src,&lx_op_basecurve::rec2020_profile(),&mut output);
                } else if let Some(gpu) = presence_output(presence.as_deref_mut(), instance, "basecurve", |pipe| {
                    pipe.eval_basecurve_with_scale(
                        src.as_slice(), width as u32, height as u32, &params, roi.scale, 1.0,
                    )
                }) {
                    output = gpu;
                } else {
                    let profile = lx_op_basecurve::rec2020_profile();
                    lx_op_basecurve::process(
                        &lx_op_basecurve::commit_params(&params),
                        src.as_slice(),
                        width,
                        height,
                        roi.scale,
                        1.0,
                        Some(&profile),
                        &mut output,
                    );
                }
            }
            "filmicrgb" => {
                let params = edit_params::filmic(&state.params)?;
                let context = lx_op_filmicrgb::pixels::Ctx {
                    roi_width: width,
                    roi_height: height,
                    roi_scale: roi.scale,
                    iscale: 1.0,
                    buf_w: dimensions.prepared[0],
                    buf_h: dimensions.prepared[1],
                    fast_pipe: false,
                    work: Some(&LIN_REC2020),
                    export: Some(&LIN_REC2020),
                };
                let data = lx_op_filmicrgb::commit_params(&params);
                if let Some(gpu) = presence_output(presence.as_deref_mut(), instance, "filmicrgb", |pipe| {
                    pipe.eval_filmic(src.as_slice(), &data, &context)
                }) {
                    output = gpu;
                } else {
                    output.fill(0.0);
                    lx_op_filmicrgb::pixels::process(
                        &data,
                        &context,
                        src.as_slice(),
                        samples,
                        &mut output,
                    );
                }
            }
            "colorout" => {
                if export.is_some() {
                    if export_destination.is_some_and(|roi| {
                        [width, height] != [roi.width as usize, roi.height as usize]
                    }) {
                        return Err("native export did not reach finalscale before colorout".into());
                    }
                    return ImageF32::new(width as u32, height as u32, 4, Arc::unwrap_or_clone(src))
                        .map(Arc::new)
                        .map_err(|error| error.to_string());
                }
                let adjusted;
                let lab = if let Some(adjust) = adjust_colorout.take() {
                    let mut buf = Arc::try_unwrap(src).unwrap_or_else(|shared| shared.as_ref().clone());
                    adjust(&mut buf);
                    adjusted = buf;
                    adjusted.as_slice()
                } else {
                    src.as_slice()
                };
                if output.len() != lab.len() {
                    output.clear();
                    output.resize(lab.len(), 0.0);
                }
                linear_rec2020_output(lab, &mut output)?;
                observe(operation, &output);
                if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                    eprintln!(
                        "lx-pipe stage {operation} {}x{} {:.2} ms",
                        width,
                        height,
                        stage_started.elapsed().as_secs_f64() * 1e3
                    );
                }
                let image = Arc::new(
                    ImageF32::new(width as u32, height as u32, 4, output)
                        .map_err(|error| error.to_string())?,
                );
                if let Some(cache) = cache.as_mut() {
                    cache.store_stock_shared(history, fit_key, Arc::clone(&image))?;
                }
                return Ok(image);
            }
            _ => unreachable!(),
        }
        if instance.priority==0 && matches!(operation,"sigmoid"|"agx"|"filmicrgb"|"basecurve") && let Some((_,l,a,table))=history.finishing_look() {
            lx_par::par_bands_mut(&mut output,4,1024,|_,strip| l.strip(strip,a,table));
        }
        if tone_stage && let Some(plan)=vignette.filter(|v|!v.scene()) { plan.apply(&mut output,width); }
        if !texture_blended && let Some(masks) = &mut masks {
            let space = masks.blend_space(instance).map_err(|error| error.to_string())?;
            if let Some(space) = space {
                let blend_lab = match space {
                    HistoryBlendSpace::Color(space) => matches!(space, ColorSpace::Lab),
                    HistoryBlendSpace::Raw => return Err("color stage cannot blend RAW".into()),
                };
                if blend_lab != in_lab {
                    src = Arc::new(convert_blend_space(blend_lab, src.as_slice()));
                    output = convert_blend_space(blend_lab, &output);
                    in_lab = blend_lab;
                }
                masks.apply(instance, BlendStage {
                    input: src.as_slice(),
                    output: &mut output,
                    input_scale: 1.0,
                    scene: RgbMaskSpace::Scene(Some(&working_profile)),
                    display: RgbMaskSpace::Display(None),
                    details: None,
                }).map_err(|error| error.to_string())?;
            }
        }
        let retired = std::mem::replace(&mut src, Arc::new(std::mem::take(&mut output)));
        if spare.len() < 3 && let Ok(buf) = Arc::try_unwrap(retired) {
            spare.push(buf);
        }
        observe(operation, src.as_slice());
        if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
            eprintln!(
                "lx-pipe stage {operation} {}x{} {:.2} ms",
                width,
                height,
                stage_started.elapsed().as_secs_f64() * 1e3
            );
        }
        if !needs_masks && presence.is_none() {
            if let Some(cache) = cache.as_mut() {
                let hash = stage_key(instance)?;
                cache.store_stage_shared(
                    hash,
                    src.clone(),
                    width as u32,
                    height as u32,
                    in_lab,
                    roi,
                );
            }
        }
    }
    Err("missing native colorout".into())
}

fn apply_glow(src:&mut Arc<Vec<f32>>,w:usize,h:usize,long:usize,history:&History,cache:Option<&mut super::StockCache>,fit:Option<[u32;2]>,outside:Option<&(Arc<Vec<f32>>,[usize;3],[usize;2])>)->Result<(),String>{
    if let Some((grid,[fw,fh,l],origin))=outside {
        let plan=lx_gc_effects::glow::Plan::commit(history.effects,*fw,*fh,*l);
        plan.apply_scaled(Arc::make_mut(src).as_mut_slice(),grid,w,*origin,*l as f32 / long.max(1) as f32);
        return Ok(());
    }
    let plan=lx_gc_effects::glow::Plan::commit(history.effects,w,h,long);
    let mut local=None;
    let slot=cache.map_or(&mut local,|c|&mut c.glow);
    let key=glow_key(history,fit,w,h,long)?;
    if slot.as_ref().is_none_or(|(k,_,_)|*k!=key) {
        *slot=Some((key,Arc::new(plan.spread_rgba(src)),[w,h,long]));
    }
    plan.apply_rgba(Arc::make_mut(src).as_mut_slice(),&slot.as_ref().unwrap().1,w,[0,0]);
    Ok(())
}

pub(super) fn glow_key(history:&History,fit:Option<[u32;2]>,w:usize,h:usize,long:usize)->Result<u64,String>{
    let mut key=super::cache_hash(history,fit,|op|!matches!(op,"sigmoid"|"agx"|"basecurve"|"filmicrgb"|"colorout"|"finalscale"))?;
    let v=history.effects;
    for x in [w,h,long,v.glow_style as usize,v.selected_glow().size.to_bits() as usize,v.selected_glow().highlights.to_bits() as usize] {key=super::hash::mix_u64(key,x as u64);}
    Ok(key)
}

fn presence_output(
    replay: Option<&mut PresenceReplay<'_>>,
    instance: &Instance,
    operation: &str,
    run: impl FnOnce(&mut GpuPipe) -> Result<Vec<f32>, crate::gpu::GpuError>,
) -> Option<Vec<f32>> {
    let replay = replay.filter(|replay| replay.all_twins || replay.instances.contains(instance))?;
    run_presence_stage((replay.pipe, &mut replay.readback), operation, run)
}

pub(super) fn presence_exposure(
    replay: Option<&mut PresenceReplay<'_>>,
    instance: &Instance,
    pixels: &[f32],
    extent: [u32; 2],
    data: &lx_op_exposure::Data,
) -> Option<Vec<f32>> {
    presence_output(replay, instance, "exposure", |pipe| {
        pipe.eval_exposure(pixels, extent[0], extent[1], data)
    })
}

pub(super) fn presence_haze(
    replay: Option<&mut PresenceReplay<'_>>,
    instance: &Instance,
    pixels: &[f32],
    extent: [u32; 2],
    params: lx_op_hazeremoval::Params,
    scale: f32,
) -> Option<Vec<f32>> {
    presence_output(replay, instance, "Dehaze", |pipe| {
        pipe.develop_hazeremoval(pixels, extent, params, scale)
    })
}

fn run_presence_stage(
    (pipe, readback): (&mut GpuPipe, &mut u64),
    operation: &str,
    run: impl FnOnce(&mut GpuPipe) -> Result<Vec<f32>, crate::gpu::GpuError>,
) -> Option<Vec<f32>> {
    let start = std::time::Instant::now();
    let result = run(pipe);
    if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
        match &result {
            Ok(_) => eprintln!("Native GPU {operation} stage {:?}", start.elapsed()),
            Err(error) => eprintln!("Native GPU {operation} fallback: {error}"),
        }
    }
    result.ok().inspect(|pixels| *readback += pixels.len() as u64 * 4)
}

fn convert_blend_space(to_lab: bool, pixels: &[f32]) -> Vec<f32> {
    if to_lab {
        let mut lab = vec![0.0; pixels.len()];
        lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, pixels, &mut lab);
        lab
    } else {
        lab_to_working(pixels)
    }
}

/// No enabled stage between the demosaic and the lens.
fn lens_follows_demosaic(history: &History) -> Result<bool, String> {
    for id in history.order().entries().iter().skip_while(|id| id.operation != "demosaic").skip(1) {
        if id.operation == "lens" { return Ok(id.priority == 0); }
        if history.render_effective(id).map_err(|e| e.to_string())?.enabled { return Ok(false); }
    }
    Ok(false)
}

fn mask_stages<'a>(
    history: &History,
    start: lx_op_demosaic_rcd::Roi,
    lens: Option<&'a LensStage>,
    geometry_plan: &Geometry,
    crop_buffer: lx_op_crop::Roi,
) -> Result<(Vec<MaskStage<'a>>, Vec<Instance>), String> {
    let instances = history.order().entries();
    let camera_roi = MaskRoi {
        x: start.x as i32,
        y: start.y as i32,
        width: start.width as usize,
        height: start.height as usize,
        scale: start.scale,
    };
    let mut stages = Vec::new();
    let mut ids = Vec::new();
    let mut roi = camera_roi;
    for instance in instances {
        let state = history.render_effective(instance).map_err(|error| error.to_string())?;
        if !state.enabled {
            continue;
        }
        let input = roi;
        let geometry = match instance.operation.as_str() {
            "rawprepare" => {
                let [left, top, ..] = super::rawprepare_params(&state)?.crop;
                MaskGeometry::RawPrepare { left, top }
            }
            "lens" if lens.is_some() => {
                let lens = lens.unwrap();
                roi = as_mask_roi(lens.output);
                MaskGeometry::Lens { data: &lens.data, pipe: lens.pipe }
            }
            "rotatepixels" if geometry_plan.rotate.is_some() => {
                roi = as_mask_roi(geometry_plan.before_warp);
                MaskGeometry::RotatePixels {
                    data: geometry_plan.rotate.unwrap(), buffer_scale: 1.0, input_scale: 1.0,
                }
            }
            "ashift" if geometry_plan.warp.is_some() => {
                roi = as_mask_roi(geometry_plan.before_flip);
                MaskGeometry::Ashift(geometry_plan.warp.unwrap())
            }
            "flip" if geometry_plan.flip.is_some() => {
                roi = as_mask_roi(geometry_plan.after_flip);
                MaskGeometry::Flip {
                    orientation: geometry_plan.flip.unwrap(),
                    buffer_dimensions: geometry_plan.flip_dimensions,
                }
            }
            "crop" if instance.priority == 0 && geometry_plan.crop.is_some() => {
                let (data, pipe) = geometry_plan.crop.unwrap();
                roi = as_mask_roi(geometry_plan.after_crop);
                MaskGeometry::Crop { data, pipe, buffer: crop_buffer }
            }
            _ => MaskGeometry::None,
        };
        stages.push(MaskStage {
            instance: stages.len() as u64,
            active: true,
            writes_raster: modules()[instance.operation.as_str()].flags & (1 << 1) != 0,
            input,
            output: roi,
            geometry,
        });
        ids.push(instance.clone());
    }
    Ok((stages, ids))
}

fn as_mask_roi(roi: Roi) -> MaskRoi {
    MaskRoi {
        x: roi.x, y: roi.y, width: roi.width as usize, height: roi.height as usize, scale: roi.scale,
    }
}

/// Run the stock Sigmoid and linear Rec.2020 output suffix for the offscreen
/// Bayer checkpoint. Full has a unity finalscale and Fit scales at demosaic.
pub fn stock_output(
    history: &History,
    adapted: &[f32],
    full: bool,
    mut observe: impl FnMut(&str, &[f32]),
) -> Result<Vec<f32>, String> {
    let mut output = vec![0.0; adapted.len()];
    let samples = adapted.len() / 4;
    let mut mapped = false;
    for instance in history
        .order()
        .entries()
        .iter()
        .skip_while(|instance| instance.operation != "channelmixerrgb")
        .skip(1)
    {
        let state = history
            .render_effective(instance)
            .map_err(|error| error.to_string())?;
        if !state.enabled {
            continue;
        }
        match (instance.operation.as_str(), instance.priority) {
            ("sigmoid", 0) if history.uses_profile_curve() => {
                super::camera_look::tone::prepare(history).unwrap().apply(adapted, &mut output);
                if let Some((_,l,a,table))=history.finishing_look() {lx_par::par_bands_mut(&mut output,4,1024,|_,strip|l.strip(strip,a,table));}
                observe("sigmoid", &output);
                mapped = true;
            }
            ("sigmoid", 0) => {
                let params = sigmoid_params(&state.params)?;
                sigmoid::process(
                    &sigmoid::commit_params(&params),
                    adapted,
                    samples,
                    &mut output,
                );
                if let Some((_,l,a,table))=history.finishing_look() {lx_par::par_bands_mut(&mut output,4,1024,|_,strip|l.strip(strip,a,table));}
                observe("sigmoid", &output);
                mapped = true;
            }
            ("finalscale", 0) if mapped => {
                if full {
                    // At unity finalscale copies all four working RGB words.
                    observe("finalscale", &output);
                }
            }
            ("colorout", 0) if mapped => {
                let mut lab = vec![0.0; adapted.len()];
                lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, &output, &mut lab);
                observe("working-to-lab", &lab);
                linear_rec2020_output(&lab, &mut output)?;
                observe("colorout", &output);
                return Ok(output);
            }
            (operation, priority) => {
                return Err(format!(
                    "unsupported stock suffix stage {operation}[{priority}]"
                ));
            }
        }
    }
    Err("missing stock sigmoid or colorout".into())
}

pub(super) fn linear_rec2020_output(lab: &[f32], output: &mut [f32]) -> Result<(), String> {
    let piece = colorout::commit(
        colorout::ProfileType::LinRec2020,
        colorout::Intent::RelativeColorimetric,
    )
    .map_err(|error| error.to_string())?;
    colorout::process(&piece, lab, output, 4, lab.len() / 4)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn tone_lab_strips(lab: &mut [f32], data: sigmoid::Data, in_lab: bool) {
    let tone = sigmoid::strip_processor(data);
    lx_par::par_bands_mut(lab, 4, 1024, |_, band| {
        let mut rgb = [0.; 4096];
        let mut mapped = [0.; 4096];
        for pixels in band.chunks_mut(4096) {
            let rgb = &mut rgb[..pixels.len()];
            let mapped = &mut mapped[..pixels.len()];
            if in_lab {
                lab_to_working_into(pixels, rgb);
                tone(rgb, mapped);
            } else {
                tone(pixels, mapped);
            }
            lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, mapped, pixels);
        }
    });
}

#[test]
fn tone_lab_strips_match_whole_planes() {
    for (w, h) in [(5, 3), (257, 129), (1025, 31)] {
        for color_processing in [0, 1] {
            let params = sigmoid::Params { color_processing, ..Default::default() };
            let mut lab: Vec<_> = (0..w * h * 4).map(|i| (i * 73 % 251) as f32 - 40.).collect();
            let rgb = lab_to_working(&lab);
            let mut mapped = vec![0.; lab.len()];
            sigmoid::process(&sigmoid::commit_params(&params), &rgb, w * h, &mut mapped);
            let mut expected = vec![0.; lab.len()];
            lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, &mapped, &mut expected);
            tone_lab_strips(&mut lab, sigmoid::commit_params(&params), true);
            let mut from_rgb = rgb;
            tone_lab_strips(&mut from_rgb, sigmoid::commit_params(&params), false);
            for (a, b) in from_rgb.iter().zip(&expected) { assert_eq!(a.to_bits(), b.to_bits()); }
            for (a, b) in lab.iter().zip(expected) { assert_eq!(a.to_bits(), b.to_bits()); }
        }
    }
}

fn tone_processor(history: &History, params: &[u8])
    -> Result<impl Fn(&[f32], &mut [f32]) + Sync + use<>, String>
{
    let curve = super::camera_look::tone::prepare(history);
    let normal = if curve.is_none() {
        Some(sigmoid::strip_processor(sigmoid::commit_params(&sigmoid_params(params)?)))
    } else { None };
    let look = history.finishing_look().map(|(_, look, amount, table)| (look.clone(), amount, table));
    Ok(move |src: &[f32], dst: &mut [f32]| {
        match &curve {
            Some(t) => t.strip(src, dst),
            None => normal.as_ref().unwrap()(src, dst),
        }
        if let Some((look, amount, table)) = &look { look.strip(dst, *amount, *table); }
    })
}

pub(super) fn sigmoid_params(bytes: &[u8]) -> Result<sigmoid::Params, String> {
    let bytes: &[u8; 56] = bytes
        .try_into()
        .map_err(|_| "invalid sigmoid v3 parameter size")?;
    let value = |offset| f32::from_bits(word(bytes, offset));
    Ok(sigmoid::Params {
        middle_grey_contrast: value(0),
        contrast_skewness: value(4),
        display_white_target: value(8),
        display_black_target: value(12),
        color_processing: word(bytes, 16) as i32,
        hue_preservation: value(20),
        red_inset: value(24),
        red_rotation: value(28),
        green_inset: value(32),
        green_rotation: value(36),
        blue_inset: value(40),
        blue_rotation: value(44),
        purity: value(48),
        base_primaries: word(bytes, 52) as i32,
    })
}

#[test]
fn uniform_texture_matches_lab_blend() {
    let mut scratch = lx_op_atrous::Scratch::default();
    for (width, height) in [(67, 53), (5, 3), (128, 97)] {
        let frame = lx_op_atrous::Frame {
            width, height, full_width: 6032, full_height: 4032, scale: 1., input_scale: 1.,
        };
        let roi = MaskRoi { x: 0, y: 0, width, height, scale: 1. };
        let mut params = lx_op_atrous::Params::default();
        params.y[0][2] = 0.7;
        let mut input: Vec<_> = (0..width * height * 4).map(|i| (i % 197) as f32 - 42.).collect();
        input[0] = -0.;
        input[1] = f32::from_bits(1);
        input[6] = f32::NAN;
        let mut processed = vec![0.; input.len()];
        lx_op_atrous::process(&input, &mut processed, &params, frame);
        for weight in [0., 0.375, 1.] {
            let weights = vec![weight; width * height];
            let mask = lx_blend::MaskPlane::new(roi, &weights).unwrap();
            let mut expected = processed.clone();
            lx_blend::lab::blend(&input, roi, &mut expected, roi, mask,
                lx_blend::BlendMode::from_bits(0x1a), false).unwrap();
            let mut actual = vec![f32::NAN; input.len()];
            lx_op_atrous::process_uniform_l(&input, &mut actual, &params, frame, &mut scratch, weight);
            for (a, b) in actual.iter().zip(expected) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
        }
    }
}
