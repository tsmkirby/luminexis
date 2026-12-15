//! `dt_box_mean` for 1, 2 and 4 channels (`BOX:47-240`, `:361-388`), the separable moving
//! average the guided filter rests on.
//!
//! # What the shipped function computes
//!
//! `libdarktable.dll` exports `dt_box_mean` (ordinal `0824`). Its `_store_scaled` is not the
//! source's literal `out[c] = in[c] / scale`. `_Z9_box_meanILy2ELb0EEvPfyyyj._omp_fn.0` at
//! `1fd5d7340` holds each output in six instructions:
//!
//! ```text
//! cvtsi2ss %rdx,%xmm2       ; scale = (float)hits
//! movaps   %xmm6,%xmm0      ; xmm6 holds 1.0f
//! divss    %xmm2,%xmm0      ; inv = 1.0f / scale       <- one scalar rounding, hoisted
//! shufps   $0x0,%xmm0,%xmm0 ; broadcast to the lane quad
//! mulps    %xmm1,%xmm0      ; accumulator * inv         <- one rounding per lane
//! movlps   %xmm0,(%rsi,%rax,8)
//! ```
//!
//! `-freciprocal-math` (part of `-ffast-math`) hoisted the reciprocal out of the lane loop, so the
//! shipped gain is `acc * (1.0f / (float)hits)`, not `acc / (float)hits`. The two differ in the
//! last bit for about a third of the `hits` values this filter reaches, which is exactly the
//! pattern the guided-filter fixtures show. Each of the four store sites in a body carries its own
//! `divss` + `mulps` pair.
//!
//! No `rcpps` appears in any `box_mean` or `blur_vertical` body of the shipped object: the
//! reciprocal is a real `divss`. So this function has an exact expression in Rust, and it is
//! written here rather than compiled. That is the dividing line this port uses throughout —
//! compiled where the compiler chose an approximation (`variance_analyse`, `eigf.h`), Rust where
//! it did not.
//!
//! # The running sum
//!
//! It is not a window sum. The horizontal pass fills the window at row start, then for every step
//! does `L -= old` and `L += new` as two roundings; the vertical pass does the same over columns
//! through a circular scratch whose size is the next power of two above the window
//! (`BOX:255-256`). The add/subtract order and the one-reciprocal-per-output are both load-bearing.
//!
//! # Thread invariance
//!
//! Rows are independent in the horizontal pass and columns in the vertical one. `lx-par` bands
//! rows directly; the vertical pass runs over a column-major copy so each column is a contiguous
//! slice for a worker. The transpose moves values and never changes them, and `blur_vertical`
//! still walks one line of `ch` lanes exactly as the source walks `N*width`.

use lx_par::par_bands_mut;

/// In-place separable box mean over a `2*radius + 1` window.
///
/// `ch` is 1, 2 or 4 (`BOX:605-630`); `iterations` is the outer repeat count. The source's Kahan
/// variants (`ch | BOXFILTER_KAHAN_SUM`) are not reachable from toneequal and are not ported.
pub fn box_mean(buf: &mut [f32], height: usize, width: usize, ch: usize, radius: usize, iterations: u32) {
    if !matches!(ch, 1 | 2 | 4) || width == 0 || height == 0 {
        return;
    }
    if buf.len() < width * height * ch {
        return;
    }
    for _ in 0..iterations {
        horizontal_pass(buf, height, width, ch, radius);
        vertical_pass(buf, height, width, ch, radius);
    }
}

/// The C-ABI `dt_box_mean`, so the compiled `variance_analyse` uses *this* implementation rather
/// than a second copy compiled from `box_filters.cc`. `src/gcc/kernels.c` declares it and does not
/// link the vendored `box_filters.cc`, which keeps one box mean in the build and makes the guided
/// filter's input exactly the values this module's tests pin.
///
/// # Safety
///
/// `buf` must point at `width * height * ch` writable floats.
#[no_mangle]
pub unsafe extern "C" fn lx_te_dt_box_mean(
    buf: *mut f32,
    height: usize,
    width: usize,
    ch: u32,
    radius: usize,
    iterations: u32,
) {
    if buf.is_null() {
        return;
    }
    let n = width * height * ch as usize;
    // SAFETY: the caller guarantees `buf` has `n` writable floats, which the doc comment states
    // and `src/gcc/kernels.c` passes straight through from darktable's own signature.
    let slice = unsafe { core::slice::from_raw_parts_mut(buf, n) };
    box_mean(slice, height, width, ch as usize, radius, iterations);
}

/// `_store_scaled` as the shipped object lowers it: one scalar reciprocal, then a multiply per
/// lane.
#[inline]
fn store_scaled(out: &mut [f32], acc: &[f32; 4], hits: usize, ch: usize) {
    let inv = 1.0f32 / hits as f32;
    for c in 0..ch {
        out[c] = acc[c] * inv;
    }
}

/// `_blur_horizontal` (`BOX:185-239`) over one row of `width` pixels and `ch` lanes.
fn blur_horizontal(buf: &[f32], width: usize, radius: usize, ch: usize, scratch: &mut [f32], out: &mut [f32]) {
    let mut l = [0.0f32; 4];
    let mut hits: usize = 0;
    let wide = radius.min(width);

    // "add up the left half of the window"
    for x in 0..wide {
        hits += 1;
        for c in 0..ch {
            let v = buf[x * ch + c];
            scratch[x * ch + c] = v;
            l[c] += v;
        }
    }

    let mut x = 0usize;
    // "process the blur up to the point where we start removing values from the moving average"
    while x <= radius && (x + radius) < width {
        let np = x + radius;
        hits += 1;
        for c in 0..ch {
            let v = buf[np * ch + c];
            scratch[np * ch + c] = v;
            l[c] += v;
        }
        store_scaled(&mut out[x * ch..], &l, hits, ch);
        x += 1;
    }
    // "if radius > width/2, we have pixels for which we can neither add new values
    //  (x+radius >= width) nor remove old values (x-radius < 0)"
    while x <= radius && x < width {
        store_scaled(&mut out[x * ch..], &l, hits, ch);
        x += 1;
    }
    // "process the blur for the bulk of the scan line"
    while x + radius < width {
        let op = x - radius - 1;
        let np = x + radius;
        for c in 0..ch {
            l[c] -= scratch[op * ch + c];
            let v = buf[np * ch + c];
            scratch[np * ch + c] = v;
            l[c] += v;
        }
        store_scaled(&mut out[x * ch..], &l, hits, ch);
        x += 1;
    }
    // "process the right end where we have no more values to add to the running sum"
    while x < width {
        let op = x - radius - 1;
        hits -= 1;
        for c in 0..ch {
            l[c] -= scratch[op * ch + c];
        }
        store_scaled(&mut out[x * ch..], &l, hits, ch);
        x += 1;
    }
}

/// `_blur_vertical` (`BOX:242-305`) over one line of `ch` lanes.
///
/// `buf[y * ch + c]` is row `y`, lane `c`. The C walks a circular scratch of size
/// `2**ceil(lg2(2*radius+1))`, which is a cache optimisation with no arithmetic effect; this keeps
/// a vector of the same size and indexes it with the same mask.
fn blur_vertical(buf: &mut [f32], height: usize, ch: usize, radius: usize) {
    let mut mask = 1usize;
    let mut r = 2 * radius + 1;
    while r > 1 {
        mask = (mask << 1) | 1;
        r >>= 1;
    }
    let slots = mask + 1;
    let mut scratch = vec![0.0f32; slots * ch];
    let mut l = [0.0f32; 4];
    let mut hits: usize = 0;

    let wide = radius.min(height);
    for y in 0..wide {
        hits += 1;
        let s = (y & mask) * ch;
        for c in 0..ch {
            let v = buf[y * ch + c];
            scratch[s + c] = v;
            l[c] += v;
        }
    }

    let mut y = 0usize;
    while y <= radius && y + radius < height {
        let np = y + radius;
        hits += 1;
        let s = (np & mask) * ch;
        for c in 0..ch {
            let v = buf[np * ch + c];
            scratch[s + c] = v;
            l[c] += v;
        }
        store_scaled(&mut buf[y * ch..], &l, hits, ch);
        y += 1;
    }
    while y <= radius && y < height {
        store_scaled(&mut buf[y * ch..], &l, hits, ch);
        y += 1;
    }
    while y + radius < height {
        let np = y + radius;
        let op = y - radius - 1;
        let so = (op & mask) * ch;
        let sn = (np & mask) * ch;
        for c in 0..ch {
            l[c] -= scratch[so + c];
            let v = buf[np * ch + c];
            scratch[sn + c] = v;
            l[c] += v;
        }
        store_scaled(&mut buf[y * ch..], &l, hits, ch);
        y += 1;
    }
    while y < height {
        let op = y - radius - 1;
        hits -= 1;
        let so = (op & mask) * ch;
        for c in 0..ch {
            l[c] -= scratch[so + c];
        }
        store_scaled(&mut buf[y * ch..], &l, hits, ch);
        y += 1;
    }
}

/// `DT_OMP_FOR` over rows (`BOX:376-382`), with the source's per-thread row scratch.
fn horizontal_pass(buf: &mut [f32], height: usize, width: usize, ch: usize, radius: usize) {
    let row = width * ch;
    par_bands_mut(&mut buf[..row * height], row, 8, |_j0, band| {
        let mut scratch = vec![0.0f32; row];
        let mut out = vec![0.0f32; row];
        for src in band.chunks_mut(row) {
            blur_horizontal(src, width, radius, ch, &mut scratch, &mut out);
            src.copy_from_slice(&out);
        }
    });
}

/// `_blur_vertical_1ch` (`BOX:307-334`) with `stride = N*width` (`BOX:384`).
fn vertical_pass(buf: &mut [f32], height: usize, width: usize, ch: usize, radius: usize) {
    let stride = width * ch;
    // Column-major staging: `colmajor[(x * height + y) * ch + c]`.
    let mut colmajor = vec![0.0f32; stride * height];
    for y in 0..height {
        for x in 0..width {
            for c in 0..ch {
                colmajor[(x * height + y) * ch + c] = buf[y * stride + x * ch + c];
            }
        }
    }
    let line = height * ch;
    // One column is `line` floats, so the group size is `line` and a band is a run of whole
    // columns. Every column's accumulator is its own, so a band boundary cannot change a value.
    par_bands_mut(&mut colmajor, line, 8, |_x0, band| {
        for seg in band.chunks_mut(line) {
            blur_vertical(seg, height, ch, radius);
        }
    });
    for y in 0..height {
        for x in 0..width {
            for c in 0..ch {
                buf[y * stride + x * ch + c] = colmajor[(x * height + y) * ch + c];
            }
        }
    }
}
