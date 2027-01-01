//! Repairs live in uncorrected sensor coordinates. Both axes use units of prepared width.
use super::{
    CameraRgb, History, LensGeometry, RawSource, StockCache, hash, render_stock_cached_shared,
};
use lx_gc_retouch::{Image, Patch, Rect, Replay, Retouch};
use lx_op_finalscale::Roi;
use std::{
    collections::VecDeque,
    sync::{Arc, Weak},
};

// A Fit rectangle must sample at the phase of the whole camera picture.
// Preparing a new Export resize from its top left would discard the fractional origin.
type SensorRoi = lx_op_demosaic_rcd::Roi;
pub(super) struct Sampling {
    pub sensor: SensorRoi,
    output: SensorRoi,
    axes: [lx_op_finalscale::AxisPlan; 2],
}
impl Sampling {
    pub fn new(output: SensorRoi, full: [u32; 2]) -> Result<Self, String> {
        let axis = |start: i64, len: i64, n: u32| -> Result<_, String> {
            let mut plan = lx_op_finalscale::prepare_plan(
                lx_op_finalscale::Interpolator::FRESH_CONFIG,
                n as i32,
                len as i32,
                start as i32,
                output.scale,
            )
            .map_err(|e| e.to_string())?
            .ok_or("invalid repair scale")?;
            let low = (*plan.index.iter().min().ok_or("empty repair axis")? - 48).max(0);
            let high = (*plan.index.iter().max().unwrap() + 49).min(n as i32);
            for index in &mut plan.index {
                *index -= low;
            }
            Ok((i64::from(low), i64::from(high - low), plan))
        };
        let (x, w, hp) = axis(output.x, output.width, full[0])?;
        let (y, h, vp) = axis(output.y, output.height, full[1])?;
        Ok(Self {
            sensor: SensorRoi::new(x, y, w, h),
            output,
            axes: [hp, vp],
        })
    }
    pub fn resize(self, camera: &mut CameraRgb) {
        let mut data = vec![0.; self.output.samples() * 4];
        lx_op_finalscale::interp::filtered::<4>(
            &mut data,
            &camera.pixels,
            4 * self.sensor.width as usize,
            self.output.width as usize,
            self.output.height as usize,
            &self.axes[0],
            &self.axes[1],
        );
        camera.roi = self.output;
        camera.replace_pixels(data);
    }
}

const LIMIT: usize = 64 << 20;

#[derive(Default)]
pub(crate) struct Store {
    replay: Replay,
    reduced: Vec<lx_gc_retouch::Fill>,
    key: Option<(u64, u32)>,
    reads: VecDeque<(Rect, Vec<f32>)>,
    dirty: Vec<std::ops::Range<usize>>,
    output: Option<(Weak<Vec<f32>>, Retouch, Rect, Arc<Vec<f32>>)>,
}

fn map_point(p: [f32; 2], w: f32, lens: &LensGeometry, forward: bool) -> [f32; 2] {
    let px = p.map(|v| v * w);
    let q = if forward {
        lens.corrected(px)
    } else {
        lens.uncorrected(px)
    };
    q.map(|v| v / w)
}

fn corrected(p: &mut Patch, w: f32, lens: &LensGeometry) {
    let center = p.center();
    let source = p
        .source
        .map(|s| map_point([center[0] + s[0], center[1] + s[1]], w, lens, true));
    for point in p
        .points
        .iter_mut()
        .chain(p.more.iter_mut().flat_map(|s| s.points.iter_mut()))
    {
        *point = map_point(*point, w, lens, true);
    }
    let c = p.center();
    p.source = source.map(|s| [s[0] - c[0], s[1] - c[1]]);
}

fn contains(a: Rect, b: Rect) -> bool {
    b.x >= a.x && b.y >= a.y && b.x + b.w <= a.x + a.w && b.y + b.h <= a.y + a.h
}
fn copy(a: Rect, pixels: &[f32], b: Rect, out: &mut [f32]) {
    for (y, row) in out.chunks_exact_mut(b.w * 4).enumerate() {
        let i = 4 * ((b.y - a.y + y) * a.w + b.x - a.x);
        row.copy_from_slice(&pixels[i..i + 4 * b.w]);
    }
}

// Stop the ordinary camera route immediately after fringes. Suppress downstream
// analysis (e.g. Glow) and remove destination geometry from the ROI planner.
fn read(
    source: &RawSource,
    h: &History,
    cache: &mut StockCache,
    r: Rect,
    scale: f32,
) -> Result<Vec<f32>, String> {
    let mut input = h.clone();
    input.retouch = Retouch::default();
    input.effects = Default::default();
    input.geometry_drag = false;
    input.near_mixer = None;
    for name in ["crop", "flip", "ashift"] {
        if input
            .active_rows()
            .iter()
            .any(|row| row.instance.operation == name && row.enabled)
        {
            input.set_enabled(name, false).map_err(|e| e.to_string())?;
        }
    }
    cache.bind_source(source.cache_id);
    let mut local = cache.capture_cache(Roi::new(
        r.x as i32, r.y as i32, r.w as i32, r.h as i32, scale,
    ));
    let frame = render_stock_cached_shared(&mut local, source, &input, None)?;
    cache.keep_prefix(local);
    if [frame.w as usize, frame.h as usize] != [r.w, r.h] {
        return Err("unexpected repair input rectangle".into());
    }
    Ok(Arc::unwrap_or_clone(frame).data)
}

pub(crate) fn upstream(source: &RawSource, h: &History) -> Result<u64, String> {
    let mut key = hash::mix_u64(
        super::cache_hash(h, None, |op| {
            super::through_camera(op) && !matches!(op, "ashift" | "flip")
        })?,
        source.cache_id,
    );
    if let Some(p) = super::cacorrect::residual(h)? {
        key = hash::mix_bytes(key, &p);
    }
    if let Some(n) = h.profiled_noise {
        key = hash::mix_bytes(key, &n);
    }
    Ok(key)
}

impl Store {
    pub(crate) fn prepare(
        &mut self,
        source: &RawSource,
        h: &History,
        full: [u32; 2],
        scale: f32,
        view: Rect,
        camera: Option<&[f32]>,
        cache: &mut StockCache,
    ) -> Result<(), String> {
        let key = upstream(source, h)?;
        let tag = Some((key, scale.to_bits()));
        if self.key != tag {
            if self.key.map(|k| k.1) != tag.map(|k| k.1) {
                self.reduced.clear();
            }
            self.key = tag;
            self.reads.clear();
            self.output = None;
        }
        let [w, height] = full.map(|x| (x as f64 * scale as f64 + 0.0005).floor().max(1.) as usize);
        let size = (w.max(view.x + view.w), height.max(view.y + view.h));
        let mut edit = h.retouch.clone();
        if let Some(lens) = LensGeometry::new(source, h, full.map(|x| x as i32))? {
            for p in &mut edit.patches {
                corrected(p, full[0] as f32, &lens);
            }
        }
        if scale != 1. {
            self.reduced.retain(|f| {
                edit.patches
                    .iter()
                    .any(|p| p.fill.as_ref().is_some_and(|v| v.key == f.key))
            });
            for p in &mut edit.patches {
                if let Some(f) = &mut p.fill {
                    let gains = f.gains;
                    if let Some(prev) = self.reduced.iter().find(|v| v.key == f.key) {
                        *f = prev.clone();
                        f.gains = gains;
                    } else {
                        *f = reduced(f, full, size, scale)?;
                        self.reduced.push(f.clone());
                    }
                }
            }
        }
        // A dense grid of spots otherwise repeats camera preparation for
        // each tiny rectangle. Limit the union to the existing reader budget
        // and avoid filling large empty gaps on sparse edits.
        if self.reads.is_empty() && edit.patches.len() >= 4 {
            let mut area = 0;
            let mut bounds: Option<Rect> = None;
            for a in Replay::inputs(size, &edit, view) {
                if camera.is_some() && scale == 1. && contains(view, a) {
                    continue;
                }
                area += a.w * a.h;
                bounds = Some(bounds.map_or(a, |b| {
                    let x = a.x.min(b.x);
                    let y = a.y.min(b.y);
                    Rect {
                        x,
                        y,
                        w: (a.x + a.w).max(b.x + b.w) - x,
                        h: (a.y + a.h).max(b.y + b.h) - y,
                    }
                }));
            }
            if let Some(a) = bounds
                && a.w * a.h <= (LIMIT / 16).min(area * 3)
            {
                let pixels = read(source, h, cache, a, scale)?;
                self.reads.push_front((a, pixels));
            }
        }
        let reads = &mut self.reads;
        self.replay
            .prepare(key, size, &edit, view, |r, out| -> Result<(), String> {
                if let Some(frame) = camera
                    && scale == 1.
                    && contains(view, r)
                {
                    copy(view, frame, r, out);
                    return Ok(());
                }
                if let Some(i) = reads.iter().position(|(a, _)| contains(*a, r)) {
                    let entry = reads.remove(i).unwrap();
                    copy(entry.0, &entry.1, r, out);
                    reads.push_front(entry);
                    return Ok(());
                }
                let pad = (48. * scale).ceil() as usize;
                let x = r.x.saturating_sub(pad);
                let y = r.y.saturating_sub(pad);
                let a = Rect {
                    x,
                    y,
                    w: (r.x + r.w + pad).min(size.0) - x,
                    h: (r.y + r.h + pad).min(size.1) - y,
                };
                let pixels = read(source, h, cache, a, scale)?;
                copy(a, &pixels, r, out);
                reads.push_front((a, pixels));
                let mut bytes = 0;
                reads.retain(|(_, p)| {
                    bytes += 4 * p.capacity();
                    bytes <= LIMIT
                });
                Ok(())
            })?;
        Ok(())
    }
    pub(crate) fn versioned_runs(&mut self, view: Rect, emit: impl FnMut(u64, usize, &[f32])) {
        self.replay.versioned_runs(view, emit);
    }
    pub(crate) fn finish_runs(&mut self) {
        self.replay.trim(LIMIT);
    }
    pub(crate) fn runs(&mut self, view: Rect, emit: impl FnMut(usize, &[f32])) {
        self.replay.runs(view, emit);
        self.replay.trim(LIMIT);
    }
    pub(super) fn apply(
        &mut self,
        source: &RawSource,
        h: &History,
        full: [u32; 2],
        camera: &mut CameraRgb,
        cache: &mut StockCache,
    ) -> Result<bool, String> {
        let r = camera.roi;
        if r.x < 0 || r.y < 0 {
            return Err("negative repair origin".into());
        }
        let view = Rect {
            x: r.x as usize,
            y: r.y as usize,
            w: r.width as usize,
            h: r.height as usize,
        };
        let input = Arc::downgrade(&camera.pixels);
        if let Some((base, edit, rect, pixels)) = &self.output
            && base.ptr_eq(&input)
            && *edit == h.retouch
            && view == *rect
        {
            camera.pixels = pixels.clone();
            return Ok(false);
        }
        self.prepare(source, h, full, r.scale, view, Some(&camera.pixels), cache)?;
        // With an unchanged upstream plane, restore only last frame's covered
        // spans. Shared outputs are immutable, so fall back to a fresh copy if
        // a downstream reader still owns the old camera.
        let mut dirty = std::mem::take(&mut self.dirty);
        let mut data = if let Some((old, _, rect, plane)) = self.output.take()
            && old.ptr_eq(&input)
            && view == rect
            && let Some(mut data) = Arc::into_inner(plane)
        {
            for span in dirty.drain(..) {
                data[span.clone()].copy_from_slice(&camera.pixels[span]);
            }
            data
        } else {
            dirty.clear();
            let mut data = vec![0.; camera.pixels.len()];
            lx_par::par_bands_mut(&mut data, 4, 4096, |i, row| {
                row.copy_from_slice(&camera.pixels[4 * i..4 * i + row.len()])
            });
            data
        };
        self.runs(view, |i, p| {
            let span = i..i + p.len();
            data[span.clone()].copy_from_slice(p);
            dirty.push(span);
        });
        self.dirty = dirty;
        camera.replace_pixels(data);
        self.output = Some((input, h.retouch.clone(), view, camera.pixels.clone()));
        Ok(true)
    }
}

/// Worker entry point. Resolve a source exactly once, in original width units.
pub fn choose_repair_source(
    source: &RawSource,
    h: &History,
    cache: &mut StockCache,
    patch: &mut Patch,
) -> Result<(), String> {
    if patch.operation().is_none() || patch.source.is_some() {
        return Ok(());
    }
    next_repair_source(source, h, cache, patch)
}

pub fn next_repair_source(
    source: &RawSource,
    h: &History,
    cache: &mut StockCache,
    patch: &mut Patch,
) -> Result<(), String> {
    let [l, t, r, b] = source.input.crop;
    let full = [source.input.width - l - r, source.input.height - t - b];
    let [w, height] = full.map(|n| n as usize);
    let lens = LensGeometry::new(source, h, full.map(|n| n as i32))?;
    let mut p = patch.clone();
    if let Some(lens) = &lens {
        corrected(&mut p, w as f32, lens);
    }
    let mut region = p.region(w, height).ok_or("empty repair")?;
    let pad = (3.2 * region.radius()).ceil() as usize;
    let x = region.x.saturating_sub(pad);
    let y = region.y.saturating_sub(pad);
    let view = Rect {
        x,
        y,
        w: (region.x + region.width + pad).min(w) - x,
        h: (region.y + region.height + pad).min(height) - y,
    };
    region.x -= x;
    region.y -= y;
    let mut data = read(source, h, cache, view, 1.)?;
    if !h.retouch.is_empty() {
        let mut store = cache.repair_search.take().unwrap_or_default();
        store.prepare(source, h, full, 1., view, Some(&data), cache)?;
        store.runs(view, |i, p| data[i..i + p.len()].copy_from_slice(p));
        cache.repair_search = Some(store);
    }
    let (dx, dy) = if p.source.is_some() {
        let image = Image {
            w: view.w,
            h: view.h,
            data: &mut data,
        };
        if !p.next_source_region(&image, &region, w) {
            return Ok(());
        }
        p.offset(w).ok_or("missing repair offset")?
    } else {
        lx_gc_retouch::find_source(
            &Image {
                w: view.w,
                h: view.h,
                data: &mut data,
            },
            &region,
        )
    };
    let c = p.center();
    let mut q = [c[0] + dx as f32 / w as f32, c[1] + dy as f32 / w as f32];
    if let Some(lens) = &lens {
        q = map_point(q, w as f32, lens, false);
    }
    let origin = patch.center();
    patch.source = Some([q[0] - origin[0], q[1] - origin[1]]);
    Ok(())
}

/// Full-resolution, lens-registered mask for the model window.
pub fn repair_region(
    source: &RawSource,
    h: &History,
    p: &Patch,
) -> Result<(lx_gc_retouch::Region, usize, usize), String> {
    let [l, t, r, b] = source.input.crop;
    let full = [source.input.width - l - r, source.input.height - t - b];
    let [w, height] = full.map(|n| n as usize);
    let mut p = p.clone();
    if let Some(lens) = LensGeometry::new(source, h, full.map(|n| n as i32))? {
        corrected(&mut p, w as f32, &lens);
    }
    Ok((p.region(w, height).ok_or("Empty AI repair")?, w, height))
}
/// History contains only the preceding repairs, at As Shot.
pub fn repair_input(
    source: &RawSource,
    h: &History,
    cache: &mut StockCache,
    view: Rect,
) -> Result<Vec<f32>, String> {
    let [l, t, r, b] = source.input.crop;
    let full = [source.input.width - l - r, source.input.height - t - b];
    let mut data = read(source, h, cache, view, 1.)?;
    if !h.retouch.is_empty() {
        let mut store = cache.repair_search.take().unwrap_or_default();
        store.prepare(source, h, full, 1., view, Some(&data), cache)?;
        store.runs(view, |i, p| data[i..i + p.len()].copy_from_slice(p));
        cache.repair_search = Some(store);
    }
    Ok(data)
}

// Resample a zero-extended delta with the same global phase as the camera.
fn reduced(
    fill: &lx_gc_retouch::Fill,
    full: [u32; 2],
    size: (usize, usize),
    scale: f32,
) -> Result<lx_gc_retouch::Fill, String> {
    let a = fill.rect;
    let axis = |x: usize, w: usize, n: usize| {
        let lo = ((x as f32 * scale) as usize).saturating_sub(4).min(n - 1);
        let hi = (((x + w) as f32 * scale).ceil() as usize + 4).min(n);
        (lo, hi - lo)
    };
    let (x, w) = axis(a.x, a.w, size.0);
    let (y, h) = axis(a.y, a.h, size.1);
    let mut roi = SensorRoi::new(x as i64, y as i64, w as i64, h as i64);
    roi.scale = scale;
    let s = Sampling::new(roi, full)?;
    let b = s.sensor;
    let mut data = vec![0.; b.samples() * 4];
    for py in a.y.max(b.y as usize)..(a.y + a.h).min((b.y + b.height) as usize) {
        for px in a.x.max(b.x as usize)..(a.x + a.w).min((b.x + b.width) as usize) {
            let j = 4 * ((py - b.y as usize) * b.width as usize + px - b.x as usize);
            let i = 3 * ((py - a.y) * a.w + px - a.x);
            for c in 0..3 {
                data[j + c] = half::f16::from_bits(fill.rgb[i + c]).to_f32();
            }
        }
    }
    let mut out = vec![0.; 4 * w * h];
    lx_op_finalscale::interp::filtered::<4>(
        &mut out,
        &data,
        4 * b.width as usize,
        w,
        h,
        &s.axes[0],
        &s.axes[1],
    );
    let rgb = out
        .chunks_exact(4)
        .flat_map(|p| p[..3].iter().map(|v| half::f16::from_f32(*v).to_bits()))
        .collect();
    Ok(lx_gc_retouch::Fill {
        rgb,
        rect: Rect { x, y, w, h },
        ..fill.clone()
    })
}
