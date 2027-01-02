use super::{
    lut,
    parbuf::{Scratch, SyncBuf},
    process_in, walk, Data, Profile, Work,
};
use std::sync::Mutex;

#[derive(Default)]
pub(super) struct Tile {
    input: Vec<f32>,
    output: Vec<f32>,
    scratch: Scratch,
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
    if w * h < 65536
        || fast
        || !data.use_filter
        || data.chroma_size != 1.5
        || data.param_size != 1.
        || !(scale > 0. && scale <= 1.)
        // The finite-input warm-up bound does not cover exceptional
        // samples. Preserve the original clamp and propagation order.
        || lx_par::par_map_index((w*h).div_ceil(16384), 1, |i| {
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
    let (tw, th) = if scale <= 0.6 {
        (160usize, 96usize)
    } else {
        (192, 128)
    };
    // The widest sigma is max(0.5, scale). Include the warm-up of
    // both guided filters and the saturation/Scharr chain.
    let halo = (24. * scale.max(0.5)).ceil() as usize;
    let capacity = (tw + 2 * halo).min(w) * (th + 2 * halo).min(h);
    let nx = w.div_ceil(tw);
    let weights = lut::satweights(data.contrast);
    work.0 = Scratch::default();
    let pool = Mutex::new(&mut work.2);
    let dest = SyncBuf::from_mut(output);
    lx_par::par_index(nx * h.div_ceil(th), 1, |index| {
        lx_par::within_tile(|| {
            let x = index % nx * tw;
            let y = index / nx * th;
            let left = x.saturating_sub(halo);
            let top = y.saturating_sub(halo);
            let stride = (x + tw + halo).min(w) - left;
            let rows = (y + th + halo).min(h) - top;
            let n = stride * rows;
            let mut tile = pool.lock().unwrap().pop().unwrap_or_default();
            tile.scratch.tile(n, capacity);
            if tile.input.len() < 4 * capacity {
                tile.input.resize(4 * capacity, 0.);
                tile.output.resize(4 * capacity, 0.);
            }
            for row in 0..rows {
                let start = 4 * ((top + row) * w + left);
                tile.input[4 * row * stride..][..4 * stride]
                    .copy_from_slice(&input[start..][..4 * stride]);
            }
            walk(
                data,
                profile,
                &tile.input[..4 * n],
                &mut tile.output[..4 * n],
                stride as i32,
                rows as i32,
                scale,
                false,
                &mut tile.scratch,
                &weights,
                Some([x - left, y - top, tw.min(w - x), th.min(h - y)]),
            );
            let count = 4 * tw.min(w - x);
            for row in y..(y + th).min(h) {
                let start = 4 * ((row - top) * stride + x - left);
                let src = &tile.output[start..][..count];
                // SAFETY: each job owns exactly its core, clipped to the validated output.
                // No worker reads the destination or writes its halo.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        src.as_ptr(),
                        dest.ptr().add(4 * (row * w + x)),
                        count,
                    )
                };
            }
            pool.lock().unwrap().push(tile);
        })
    });
    true
}
