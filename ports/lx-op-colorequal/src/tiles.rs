use super::{
    lut,
    parbuf::{Scratch, SyncBuf},
    process_in, walk, Data, Profile, Work,
};
use std::sync::Mutex;
#[cfg(target_arch = "x86_64")]
use super::stream;

#[derive(Default)]
pub(super) struct Tile {
    input: Vec<f32>,
    output: Vec<f32>,
    scratch: Scratch,
    strip: Vec<f32>,
}

/// Whether the blurs are so narrow that a part of the picture with a margin
/// gives the result of the whole.
fn local(data: &Data, [w, h]: [usize; 2], scale: f32, fast: bool) -> bool {
    w * h >= 65536 && !fast && data.use_filter && data.chroma_size == 1.5 && data.param_size == 1.
        && scale > 0. && scale <= 1.
}

/// Whether this processor walks such a picture in strips.
fn in_strips([w, h]: [usize; 2]) -> bool { lx_vmath::angles() && w >= 16 && h >= 16 }

/// Whether [`process_preview`] is faster than the steps that keep their planes.
/// Those read 14 values per pixel from memory, the strips work in the cache.
pub(super) fn beats_kept(data: &Data, size: [usize; 2], scale: f32, fast: bool) -> bool {
    size[0] * size[1] > 1_250_000 && local(data, size, scale, fast) && in_strips(size)
}

/// Cached preview path. Stock, stage captures and the kept-slider walk
/// can still run the original full recurrences.
#[allow(clippy::too_many_arguments)]
pub fn process_preview(
    data: &Data,
    profile: Option<&Profile>,
    input: &[f32],
    output: &mut [f32],
    width: i32,
    height: i32,
    scale: f32,
    fast: bool,
    work: &mut Work,
) -> bool {
    let Some(profile) = profile else { return false };
    let (w, h) = (width.max(0) as usize, height.max(0) as usize);
    if input.len() < 4 * w * h || output.len() < 4 * w * h {
        return false;
    }
    if !local(data, [w, h], scale, fast) {
        return process_in(data, Some(profile), input, output, width, height, scale, fast, work);
    }
    // The widest sigma is max(0.5, scale). Include the warm-up of
    // both guided filters and the saturation/Scharr chain.
    let halo = (24. * scale.max(0.5)).ceil() as usize;
    #[cfg(target_arch = "x86_64")]
    if in_strips([w, h]) {
        if strips(data, profile, input, output, [w, h], halo, scale, work) {
            return true;
        }
        // Infinite, undefined and absurd values keep the order of the original.
        return process_in(data, Some(profile), input, output, width, height, scale, fast, work);
    }
    if
        // The finite-input warm-up bound does not cover exceptional
        // samples. Preserve the original clamp and propagation order.
        lx_par::par_map_index((w*h).div_ceil(16384), 1, |i| {
            let start = i*16384;
            input[4*start..4*(start+16384).min(w*h)].iter().fold(false, |bad, f| bad | !f.is_finite())
        }).contains(&true)
    {
        return process_in(
            data,
            Some(profile),
            input,
            output,
            width,
            height,
            scale,
            fast,
            work,
        );
    }
    tiles(data, profile, input, output, [w, h], halo, scale, work, |_| true);
    true
}

/// The original walk, tile by tile, for the tiles that `wanted` picks by their core.
#[allow(clippy::too_many_arguments)]
fn tiles(
    data: &Data, profile: &Profile, input: &[f32], output: &mut [f32], [w, h]: [usize; 2], halo: usize, scale: f32,
    work: &mut Work, wanted: impl Fn([usize; 4]) -> bool + Sync,
) {
    let (tw, th) = if scale <= 0.6 { (160usize, 96usize) } else { (192, 128) };
    let capacity = (tw + 2 * halo).min(w) * (th + 2 * halo).min(h);
    let nx = w.div_ceil(tw);
    let weights = lut::satweights(data.contrast);
    work.0 = Scratch::default();
    let pool = Mutex::new(&mut work.2);
    let dest = SyncBuf::from_mut(output);
    lx_par::par_index(nx * h.div_ceil(th), 1, |index| {
        let (x, y) = (index % nx * tw, index / nx * th);
        let core = [x, y, tw.min(w - x), th.min(h - y)];
        if !wanted(core) { return; }
        let mut tile = pool.lock().unwrap().pop().unwrap_or_default();
        // SAFETY: the jobs have disjoint cores inside the validated output.
        unsafe { tile.walk(data, profile, &weights, input, &dest, [w, h], halo, scale, core, capacity) };
        pool.lock().unwrap().push(tile);
    });
}

impl Tile {
    /// The original walk over a tile with its margins. Only the core is written.
    ///
    /// SAFETY: the core lies inside both pictures, and nobody else touches it in `dest`.
    #[allow(clippy::too_many_arguments)]
    unsafe fn walk(
        &mut self, data: &Data, profile: &Profile, weights: &[f32], input: &[f32], dest: &SyncBuf<'_>,
        [w, h]: [usize; 2], halo: usize, scale: f32, [x, y, cw, ch]: [usize; 4], capacity: usize,
    ) {
        lx_par::within_tile(|| {
            let (left, top) = (x.saturating_sub(halo), y.saturating_sub(halo));
            let stride = (x + cw + halo).min(w) - left;
            let rows = (y + ch + halo).min(h) - top;
            let n = stride * rows;
            self.scratch.tile(n, capacity);
            if self.input.len() < 4 * capacity {
                self.input.resize(4 * capacity, 0.);
                self.output.resize(4 * capacity, 0.);
            }
            for row in 0..rows {
                let start = 4 * ((top + row) * w + left);
                self.input[4 * row * stride..][..4 * stride].copy_from_slice(&input[start..][..4 * stride]);
            }
            walk(data, profile, &self.input[..4 * n], &mut self.output[..4 * n], stride as i32, rows as i32,
                scale, false, &mut self.scratch, weights, Some([x - left, y - top, cw, ch]));
            for row in y..y + ch {
                let from = &self.output[4 * ((row - top) * stride + x - left)..][..4 * cw];
                // SAFETY: the caller owns this row of the core.
                unsafe { std::ptr::copy_nonoverlapping(from.as_ptr(), dest.ptr().add(4 * (row * w + x)), 4 * cw) };
            }
        })
    }
}

/// The numbers of the original walk for one picture.
#[cfg(target_arch = "x86_64")]
pub(super) fn plan<'a>(data: &'a Data, profile: &Profile, weights: &'a [f32], scale: f32) -> stream::Plan<'a> {
    use super::{crt, ucs, CAT_D50_TO_D65, CAT_D65_TO_D50};
    let corr_shift = 0.01 * data.max_brightness * crt::gmin(5.0, data.param_size.sqrt());
    let sigma = |size: f32| crt::gmax(0.2, size * (0.5 * scale));
    stream::Plan::new(
        data,
        ucs::mat_mul(&CAT_D50_TO_D65, &profile.matrix_in),
        ucs::mat_mul(&profile.matrix_out, &CAT_D65_TO_D50),
        ucs::y_to_l(data.white_level),
        data.threshold,
        data.threshold + corr_shift,
        (4.0 * data.max_brightness.sqrt()) * crt::sqrf(scale),
        weights,
        [crt::gmax(0.5, scale), sigma(data.chroma_size), sigma(data.param_size)],
    )
}

/// The picture in column strips, each cut into a few long pieces. See [`super::stream`].
/// False when the input holds a value that the strips do not cover.
#[cfg(target_arch = "x86_64")]
#[allow(clippy::too_many_arguments)]
fn strips(
    data: &Data, profile: &Profile, input: &[f32], output: &mut [f32], [w, h]: [usize; 2], halo: usize, scale: f32,
    work: &mut Work,
) -> bool {
    use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
    let weights = lut::satweights(data.contrast);
    let plan = plan(data, profile, &weights, scale);
    // Strips of 192 pixels keep their planes near a megabyte, half the second
    // level cache of a performance core. About 192 pieces share out evenly.
    const WIDTH: usize = 192;
    let nx = w.div_ceil(WIDTH);
    let length = h.div_ceil((192 / nx).max(1)).max(64).next_multiple_of(8);
    work.0 = Scratch::default();
    let pool = Mutex::new(&mut work.2);
    let dest = SyncBuf::from_mut(output);
    let ends: Vec<AtomicU8> = (0..nx * h.div_ceil(length)).map(|_| AtomicU8::new(0)).collect();
    let range = AtomicU8::new(0);
    lx_par::par_index(ends.len(), 1, |index| {
        if range.load(Relaxed) != 0 { return; }
        let (x, y) = (index % nx * WIDTH, index / nx * length);
        let (left, top) = (x.saturating_sub(halo), y.saturating_sub(halo));
        let area = [left, top, (x + WIDTH + halo).min(w) - left, (y + length + halo).min(h) - top];
        let core = [x, y, WIDTH.min(w - x), length.min(h - y)];
        let mut tile = pool.lock().unwrap().pop().unwrap_or_default();
        // SAFETY: the caller checked the processor and both lengths. Each job
        // writes its own core, and a picture or margin of 12 keeps each side above two.
        match unsafe { stream::strip(&plan, &mut tile.strip, input.as_ptr(), dest.ptr(), w, area, core) } {
            stream::Outcome::Done => {}
            stream::Outcome::Range => range.store(1, Relaxed),
            stream::Outcome::Flat => {
                ends[index].store(1, Relaxed);
                // It may have stopped above a value that is out of range.
                let good = (y..y + core[3]).all(|row| stream::covers(&input[4 * (row * w + x)..][..4 * core[2]]));
                if !good { range.store(1, Relaxed); }
            }
        }
        pool.lock().unwrap().push(tile);
    });
    if range.into_inner() != 0 { return false; }
    let flat = |x: usize, y: usize| ends[y / length * nx + x / WIDTH].load(Relaxed) != 0;
    if ends.iter().any(|end| end.load(Relaxed) != 0) {
        tiles(data, profile, input, output, [w, h], halo, scale, work, |[x, y, cw, ch]| {
            (y / length..=(y + ch - 1) / length).any(|j| (x / WIDTH..=(x + cw - 1) / WIDTH).any(|i| flat(i * WIDTH, j * length)))
        });
    }
    true
}
