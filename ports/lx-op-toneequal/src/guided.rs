//! The filter chain, called through to darktable's own sources.
//!
//! # Why these are compiled and not written in Rust
//!
//! Every function here divides, and the s4 build turns those divisions into the SSE
//! *approximations* with a single Newton step. The DLL shows it:
//!
//! | site | approximation | refinement |
//! |---|---|---|
//! | `variance_analyse._omp_fn.0` `0x1f0ff3dac` | `rcpps` | `(r + r) - r * (x * r)` |
//! | `eigf_blending._omp_fn.0` `0x1f0ff14f0` | `rcpps` | same |
//! | `eigf_blending._omp_fn.0` `0x1f0ff152d` | `rsqrtps` | `x*r`, `x*r*y`, `+3`, `*r`, `*0.5` |
//! | `apply_linear_blending_w_geomean` `0x1f0ff46c9` | `rsqrtps` | same shape |
//!
//! `rcpps` and `rsqrtps` are documented to about 12 bits of mantissa. Their result is not an
//! IEEE operation: it is a specific instruction's table lookup and interpolation on a specific
//! microarchitecture, and the Newton step then amplifies whatever they returned, so the composed
//! value depends on them bit for bit. Rust cannot emit either instruction on stable, and no Rust
//! expression denotes their output. Transcribing would mean shipping a kernel that is close and
//! claiming parity — the exact failure P4-11 recorded for `colorequal`, where a faithful
//! transcription of `process` left every fixture differing in the last bits across the whole
//! image.
//!
//! So the filters are not transcribed. The sources are copied under `src/gcc/`, compiled in one
//! translation unit with the s4 flags (`src/gcc/kernels.c`, `build.rs`), and called from here. The
//! wrappers in `src/gcc/kernels.c` add no arithmetic; they only give Rust a C-ABI name.
//!
//! The one filter primitive whose lowering *is* exact is `dt_box_mean`: the shipped object keeps a
//! real `divss` reciprocal there rather than `rcpps`, so it lives in Rust (`src/boxfilter.rs`) and
//! this module re-exports it. [`fast_clamp`] and [`quantize`]'s no-op branch are Rust for the same
//! reason — `minss`/`maxss` and a copy are both exactly expressible.
//!
//! # Geometry the caller must respect
//!
//! Both surface blurs downsample by a fixed factor (`FGF:284-287`, `EIGF:242-249`); a height or
//! width below it leaves a zero-sized temporary that the C then indexes. The Rust callers check
//! that first and return `Error::DegenerateGeometry` (`docs/ports/toneequal.md`, hazard 1).

use crate::native::{self, load_gomp};

/// `dt_iop_guided_filter_blending_t` (`FGF:42-46`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blending {
    Linear,
    Geomean,
}

impl Blending {
    fn code(self) -> i32 {
        match self {
            Blending::Linear => 0,
            Blending::Geomean => 1,
        }
    }
}

/// `fast_clamp` (`FGF:85-91`): `fmaxf(fminf(value, top), bottom)`.
#[inline]
pub fn fast_clamp(value: f32, bottom: f32, top: f32) -> f32 {
    crate::crt::maxss(crate::crt::minss(value, top), bottom)
}

/// `quantize` (`FGF:233-265`). `sampling == 0` is a copy; `1` is the whole-EV fast track.
pub fn quantize(image: &[f32], out: &mut [f32], num_elem: usize, sampling: f32, clip_min: f32, clip_max: f32) {
    if num_elem == 0 || image.len() < num_elem || out.len() < num_elem {
        return;
    }
    if sampling == 0.0 {
        // The source copies; doing it here keeps the no-op path off the FFI boundary.
        out[..num_elem].copy_from_slice(&image[..num_elem]);
        return;
    }
    load_gomp();
    unsafe {
        native::lx_te_quantize(image.as_ptr(), out.as_mut_ptr(), num_elem, sampling, clip_min, clip_max);
    }
}

/// `dt_box_mean` (`BOX:603-630`): the box mean the variance analysis uses, from this crate rather
/// than a second compiled copy. See `boxfilter.rs` for why that is exact here.
pub fn box_mean(buf: &mut [f32], height: usize, width: usize, ch: usize, radius: usize, iterations: u32) {
    crate::boxfilter::box_mean(buf, height, width, ch, radius, iterations);
}

/// `dt_gaussian_mean_blur` (`GAUSS:62-78`): the IIR blur `eigf.h` blurs its statistics with.
pub fn gaussian_mean_blur(buf: &mut [f32], width: i32, height: i32, ch: i32, sigma: f32) {
    if width <= 0 || height <= 0 || !(1..=4).contains(&ch) {
        return;
    }
    if buf.len() < (width as usize * height as usize * ch as usize) {
        return;
    }
    load_gomp();
    unsafe { native::lx_te_gaussian_mean_blur(buf.as_mut_ptr(), width, height, ch, sigma) };
}

/// `interpolate_bilinear` (`FGF:94-153`), `ch` lanes per pixel.
#[allow(clippy::too_many_arguments)]
pub fn interpolate_bilinear(
    input: &[f32],
    width_in: usize,
    height_in: usize,
    output: &mut [f32],
    width_out: usize,
    height_out: usize,
    ch: usize,
) {
    if width_in == 0 || height_in == 0 || width_out == 0 || height_out == 0 || ch == 0 {
        return;
    }
    if input.len() < width_in * height_in * ch || output.len() < width_out * height_out * ch {
        return;
    }
    load_gomp();
    unsafe {
        native::lx_te_interpolate_bilinear(
            input.as_ptr(),
            width_in,
            height_in,
            output.as_mut_ptr(),
            width_out,
            height_out,
            ch,
        );
    }
}

/// `variance_analyse` (`FGF:155-202`): the patch statistics behind `a` and `b`.
pub fn variance_analyse(
    guide: &[f32],
    mask: &[f32],
    ab: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
    feathering: f32,
) {
    if width == 0 || height == 0 || ab.len() < width * height * 2 {
        return;
    }
    load_gomp();
    unsafe {
        native::lx_te_variance_analyse(
            guide.as_ptr(),
            mask.as_ptr(),
            ab.as_mut_ptr(),
            width,
            height,
            radius as i32,
            feathering,
        );
    }
}

/// `apply_linear_blending` (`FGF:206-216`).
pub fn apply_linear_blending(image: &mut [f32], ab: &[f32], num_elem: usize) {
    if num_elem == 0 || image.len() < num_elem || ab.len() < num_elem * 2 {
        return;
    }
    load_gomp();
    unsafe { native::lx_te_apply_linear_blending(image.as_mut_ptr(), ab.as_ptr(), num_elem) };
}

/// `apply_linear_blending_w_geomean` (`FGF:220-232`).
pub fn apply_linear_blending_w_geomean(image: &mut [f32], ab: &[f32], num_elem: usize) {
    if num_elem == 0 || image.len() < num_elem || ab.len() < num_elem * 2 {
        return;
    }
    load_gomp();
    unsafe { native::lx_te_apply_linear_blending_w_geomean(image.as_mut_ptr(), ab.as_ptr(), num_elem) };
}

/// `fast_surface_blur` (`FGF:267-343`), in place on a one-channel image.
///
/// Returns `false` when the fixed downsample of four would leave an empty temporary, which is the
/// case the source does not define.
#[allow(clippy::too_many_arguments)]
pub fn fast_surface_blur(
    image: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
    feathering: f32,
    iterations: i32,
    filter: Blending,
    scale: f32,
    quantization: f32,
    quantize_min: f32,
    quantize_max: f32,
) -> bool {
    if width < 4 || height < 4 || image.len() < width * height || iterations < 1 {
        return false;
    }
    load_gomp();
    unsafe {
        native::lx_te_fast_surface_blur(
            image.as_mut_ptr(),
            width,
            height,
            radius as i32,
            feathering,
            iterations,
            filter.code(),
            scale,
            quantization,
            quantize_min,
            quantize_max,
        );
    }
    true
}

/// `fast_eigf_surface_blur` (`EIGF:231-303`), in place on a one-channel image.
///
/// `sigma` here is the committed `radius` (`TE:909-929` passes `d->radius`, an `int`, into a
/// `float` parameter). The downsample factor is `clamp(sigma, 1, 4)` and the resized sigma is
/// `max(sigma / factor, 1)` (`EIGF:242-243`).
#[allow(clippy::too_many_arguments)]
pub fn fast_eigf_surface_blur(
    image: &mut [f32],
    width: usize,
    height: usize,
    sigma: f32,
    feathering: f32,
    iterations: i32,
    filter: Blending,
    scale: f32,
    quantization: f32,
    quantize_min: f32,
    quantize_max: f32,
) -> bool {
    if width == 0 || height == 0 || image.len() < width * height || iterations < 1 {
        return false;
    }
    let scaling = crate::crt::maxss(crate::crt::minss(sigma, 4.0), 1.0);
    if (height as f32) < scaling || (width as f32) < scaling {
        return false;
    }
    load_gomp();
    unsafe {
        native::lx_te_fast_eigf_surface_blur(
            image.as_mut_ptr(),
            width,
            height,
            sigma,
            feathering,
            iterations,
            filter.code(),
            scale,
            quantization,
            quantize_min,
            quantize_max,
        );
    }
    true
}
