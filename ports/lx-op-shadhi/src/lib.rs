//! CPU port of darktable 5.6.2 shadows and highlights.
//! Arithmetic grouping follows verified shipped GCC lowering.

mod gaussian;

pub use gaussian::{Coefficients as GaussianCoefficients, coefficients as gaussian_coefficients};

use lx_bilateral_grid::{FloatMode, Grid, Oracle};

pub const GAUSSIAN: i32 = 0;
pub const BILATERAL: i32 = 1;
pub const UNBOUND_SHADOWS_L: u32 = 1;
pub const UNBOUND_SHADOWS_A: u32 = 2;
pub const UNBOUND_SHADOWS_B: u32 = 4;
pub const UNBOUND_HIGHLIGHTS_L: u32 = 8;
pub const UNBOUND_HIGHLIGHTS_A: u32 = 16;
pub const UNBOUND_HIGHLIGHTS_B: u32 = 32;
pub const UNBOUND_GAUSSIAN: u32 = 64;
pub const UNBOUND_BILATERAL: u32 = 128;

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Params {
    pub order: i32,
    pub radius: f32,
    pub shadows: f32,
    pub whitepoint: f32,
    pub highlights: f32,
    pub reserved2: f32,
    pub compress: f32,
    pub shadows_ccorrect: f32,
    pub highlights_ccorrect: f32,
    pub flags: u32,
    pub low_approximation: f32,
    pub shadhi_algo: i32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            order: 0,
            radius: 100.0,
            shadows: 50.0,
            whitepoint: 0.0,
            highlights: -50.0,
            reserved2: 0.0,
            compress: 50.0,
            shadows_ccorrect: 100.0,
            highlights_ccorrect: 50.0,
            flags: 127,
            low_approximation: 0.000001,
            shadhi_algo: BILATERAL,
        }
    }
}

/// Read a little-endian darktable v1-v5 history parameter block.
/// Versions 1-4 use the sign of radius to select the blur algorithm.
pub fn params_from_history(version: u32, bytes: &[u8]) -> Option<Params> {
    let size = match version {
        1 => 28,
        2 => 36,
        3 => 40,
        4 => 44,
        5 => 48,
        _ => return None,
    };
    if bytes.len() != size {
        return None;
    }
    let word = |i: usize| u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    let float = |i| f32::from_bits(word(i));
    let radius = float(1);
    let mut p = Params {
        order: word(0) as i32,
        radius: if version == 5 { radius } else { radius.abs() },
        shadows: float(2),
        whitepoint: float(3),
        highlights: float(4),
        reserved2: float(5),
        compress: float(6),
        shadows_ccorrect: if version >= 2 { float(7) } else { 100.0 },
        highlights_ccorrect: if version >= 2 { float(8) } else { 0.0 },
        flags: if version >= 3 { word(9) } else { 0 },
        low_approximation: if version >= 4 { float(10) } else { 0.01 },
        shadhi_algo: if version == 5 {
            word(11) as i32
        } else if radius < 0.0 {
            BILATERAL
        } else {
            GAUSSIAN
        },
    };
    if version == 1 {
        p.shadows *= 0.5;
        p.highlights *= -0.5;
    }
    Some(p)
}
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Data {
    pub order: i32,
    pub radius: f32,
    pub shadows: f32,
    pub highlights: f32,
    pub whitepoint: f32,
    pub compress: f32,
    pub shadows_ccorrect: f32,
    pub highlights_ccorrect: f32,
    pub flags: u32,
    pub low_approximation: f32,
    pub shadhi_algo: i32,
}

pub fn commit(p: &Params) -> Data {
    Data {
        order: p.order,
        radius: p.radius,
        shadows: p.shadows,
        highlights: p.highlights,
        whitepoint: p.whitepoint,
        compress: p.compress,
        shadows_ccorrect: p.shadows_ccorrect,
        highlights_ccorrect: p.highlights_ccorrect,
        flags: p.flags,
        low_approximation: p.low_approximation,
        shadhi_algo: p.shadhi_algo,
    }
}

// Darktable's shipped CPU uses FTZ/DAZ. Each worker restores its caller's
// MXCSR even during unwinding. The exact subnormal gate is x86/x86_64.
fn sign(x: f32) -> f32 {
    if x < 0.0 {
        -1.0
    } else {
        1.0
    }
}

fn clamp(x: f32, min: f32, max: f32) -> f32 {
    if x >= min {
        x.min(max)
    } else {
        min
    }
}

/// Four-channel Lab, with Gaussian-filtered lane 3 or copied bilateral lane 3.
/// Bilateral accumulation uses a single reference slice.
pub fn process(
    d: &Data,
    input: &[f32],
    width: usize,
    height: usize,
    roi_scale: f32,
    iscale: f32,
    output: &mut [f32],
) {
    let len = width.saturating_mul(height).saturating_mul(4);
    if len == 0 || input.len() < len || output.len() < len {
        return;
    }
    let input = &input[..len];
    let output = &mut output[..len];
    let _float_mode = FloatMode::enter();
    let sigma = d.radius.max(0.1) * roi_scale / iscale;
    if !sigma.is_finite() || sigma <= 0.0 {
        return;
    }
    let unbound = (d.shadhi_algo == GAUSSIAN && d.flags & UNBOUND_GAUSSIAN != 0)
        || (d.shadhi_algo == BILATERAL && d.flags & UNBOUND_BILATERAL != 0);
    let shadows = 2.0 * (d.shadows * 0.01).clamp(-1.0, 1.0);
    let highlights = 2.0 * (d.highlights * 0.01).clamp(-1.0, 1.0);
    let whitepoint = (1.0 - d.whitepoint * 0.01).max(0.01);
    let compress = (d.compress * 0.01).clamp(0.0, 0.99);
    let correction = |value: f32, strength: f32| {
        (((value * 0.01).clamp(0.0, 1.0) as f64 - 0.5) * sign(strength) as f64 + 0.5) as f32
    };
    let mixer = Mixer {
        d,
        unbound,
        shadows,
        highlights,
        inv_whitepoint: 1.0 / whitepoint,
        compress,
        inv_compress: 1.0 / (compress - 1.0),
        sc: correction(d.shadows_ccorrect, shadows),
        hc: correction(d.highlights_ccorrect, -highlights),
    };
    if d.shadhi_algo != GAUSSIAN {
        let grid = Grid::new(
            input,
            width,
            height,
            sigma,
            100.0,
            Oracle::ShadowsHighlights,
        );
        grid.slice(input, output, -1.0, |pixel, l| mixer.apply(pixel, l));
        return;
    }

    gaussian::blur(input, output, width, height, sigma, d.order, unbound);
    lx_par::par_bands_mut(output, width * 4, 2, |y0, band| {
        let _float_mode = FloatMode::enter();
        let start = y0 * width * 4;
        for (src, dst) in input[start..start + band.len()]
            .chunks_exact(4)
            .zip(band.chunks_exact_mut(4))
        {
            let pixel = [src[0], src[1], src[2], dst[3]];
            dst.copy_from_slice(&mixer.apply(pixel, dst[0]));
        }
    });
}

struct Mixer<'a> {
    d: &'a Data,
    unbound: bool,
    shadows: f32,
    highlights: f32,
    inv_whitepoint: f32,
    compress: f32,
    inv_compress: f32,
    sc: f32,
    hc: f32,
}

impl Mixer<'_> {
    #[inline]
    fn apply(&self, pixel: [f32; 4], l: f32) -> [f32; 4] {
        let mut a = [pixel[0] * 0.01, pixel[1] / 128.0, pixel[2] / 128.0];
        let mut mask = (100.0 - l) * 0.01;
        if a[0] > 0.0 {
            a[0] *= self.inv_whitepoint;
        }
        if mask > 0.0 {
            mask *= self.inv_whitepoint;
        }
        let hx = clamp(1.0 + mask * self.inv_compress, 0.0, 1.0);
        let sx = clamp(self.inv_compress * (self.compress - mask), 0.0, 1.0);
        overlay(
            &mut a,
            mask,
            -self.highlights,
            hx,
            1.0 - self.hc,
            self.hc,
            self.d,
            self.unbound,
            3,
        );
        overlay(
            &mut a,
            mask,
            self.shadows,
            sx,
            self.sc,
            1.0 - self.sc,
            self.d,
            self.unbound,
            0,
        );
        [a[0] * 100.0, a[1] * 128.0, a[2] * 128.0, pixel[3]]
    }
}

fn overlay(
    a: &mut [f32; 3],
    mask: f32,
    strength: f32,
    transform: f32,
    lcorrect: f32,
    hcorrect: f32,
    d: &Data,
    unbound: bool,
    shift: u32,
) {
    let mut remaining = strength * strength;
    while remaining > 0.0 {
        // Both passes use the highlight input-L flag in the CPU source.
        let la = if d.flags & UNBOUND_HIGHLIGHTS_L != 0 {
            a[0]
        } else {
            clamp(a[0], 0.0, 1.0)
        };
        let mut lb = if d.flags & UNBOUND_HIGHLIGHTS_L == 0 {
            if strength < 0.0 {
                1.0 - mask
            } else {
                mask
            }
        } else {
            (mask - 0.5) * sign(strength) * sign(1.0 - la) + 0.5
        };
        if !unbound {
            lb = clamp(lb, 0.0, 1.0);
        }
        let reference = |x: f32| {
            let denom = if x.abs() > d.low_approximation {
                x.abs()
            } else {
                d.low_approximation
            };
            (1.0 / denom).copysign(x)
        };
        let lref = reference(la);
        let href = reference(1.0 - la);
        let opacity = remaining.min(1.0) * transform;
        remaining -= 1.0;
        let mixed = if la > 0.5 {
            1.0 - (1.0 - 2.0 * (la - 0.5)) * (1.0 - lb)
        } else {
            2.0 * la * lb
        };
        a[0] = la * (1.0 - opacity) + mixed * opacity;
        if d.flags & (1 << shift) == 0 {
            a[0] = clamp(a[0], 0.0, 1.0);
        }
        let factor = a[0] * (lref * lcorrect) + (1.0 - a[0]) * (href * hcorrect);
        for k in 1..3 {
            a[k] = a[k] * (1.0 - opacity) + (a[k] * opacity) * factor;
            if d.flags & (1 << (shift + k as u32)) == 0 {
                a[k] = clamp(a[k], -1.0, 1.0);
            }
        }
    }
}
