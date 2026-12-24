//! Scalar/vector helpers copied from darktable `common/math.h` and `common/dttypes.h`.
//! Float widths match the C sources. The vector pow is darktable's polynomial
//! approximation (`dt_vector_log2` / `dt_vector_exp2`), not libm `powf`.
//! `dt_vector_round` follows the SSE2 path (`_mm_cvtps_epi32`, ties-to-even),
//! which is what the x86_64 release build uses. `dt_fast_hypotf` is libm
//! `hypotf`: Release uses `-ffast-math -fno-finite-math-only`, and that GCC
//! leaves `__FAST_MATH__` undefined.

pub const LUT_ELEM: usize = 512;
pub const M_PI_F: f32 = 3.14159265358979323846;
pub const DT_2PI_F: f32 = 6.28318530717958647693;
pub const M_PI_2_F: f32 = 1.57079632679489661923;
/// C `FLT_MIN`.
pub const FLT_MIN: f32 = 1.17549435082228750797e-38;

pub type Pix = [f32; 4];
pub type Mat = [[f32; 4]; 4];

/// GLib `MAX`: NaN compares false, so the second argument is returned.
#[inline]
pub fn maxf(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// GLib `MIN`.
#[inline]
pub fn minf(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// C `fmaxf` (a NaN argument is skipped).
#[inline]
pub fn fmaxf(a: f32, b: f32) -> f32 {
    if a.is_nan() { b } else if b.is_nan() { a } else if a > b { a } else { b }
}

/// C `fminf`.
#[inline]
pub fn fminf(a: f32, b: f32) -> f32 {
    if a.is_nan() { b } else if b.is_nan() { a } else if a < b { a } else { b }
}

/// `CLAMPF` from `common/math.h`.
#[inline]
pub fn clampf(a: f32, mn: f32, mx: f32) -> f32 {
    if a >= mn { if a <= mx { a } else { mx } } else { mn }
}

#[inline]
pub fn sqf(x: f32) -> f32 {
    x * x
}

#[inline]
pub fn deg2radf(deg: f32) -> f32 {
    deg * 1.745329424738884e-2
}

/// `dt_fast_hypotf` when `__FAST_MATH__` is unset.
///
/// darktable's Release flags are `-ffast-math -fno-finite-math-only`. On the
/// GCC used for that build the second flag leaves `__FAST_MATH__` undefined,
/// so the header calls libm `hypotf` (the plugin's `process` does too).
#[inline]
pub fn fast_hypot(x: f32, y: f32) -> f32 {
    x.hypot(y)
}

/// 3-channel dot, matching `scalar_product`.
#[inline]
pub fn scalar_product(a: Pix, b: Pix) -> f32 {
    (a[0] * b[0] + a[2] * b[2]) + a[1] * b[1]
}

/// `dt_vector_clipneg`: every channel, including alpha, against 0.
#[inline]
pub fn clipneg(v: &mut Pix) {
    for c in 0..4 {
        v[c] = maxf(v[c], 0.0);
    }
}

#[inline]
pub fn expand3(m: [[f32; 3]; 3]) -> Mat {
    let mut o = [[0.0; 4]; 4];
    for r in 0..3 {
        for c in 0..3 {
            o[r][c] = m[r][c];
        }
    }
    o
}

/// `dt_colormatrix_mul`: `dst = m1 * m2` for the padded 3×3, writing 3 rows.
pub fn colormatrix_mul(m1: Mat, m2: Mat) -> Mat {
    let mut dst = [[0.0; 4]; 4];
    for k in 0..3 {
        for i in 0..4 {
            let mut sum = 0.0;
            for j in 0..3 {
                sum = m1[k][j] * m2[j][i] + sum;
            }
            dst[k][i] = sum;
        }
    }
    dst
}

/// `dt_colormatrix_transpose`.
pub fn colormatrix_transpose(src: Mat) -> Mat {
    let mut dst = [[0.0; 4]; 4];
    for c in 0..4 {
        dst[0][c] = src[c][0];
        dst[1][c] = src[c][1];
        dst[2][c] = src[c][2];
        dst[3][c] = src[c][3];
    }
    dst
}

/// `dt_apply_transposed_color_matrix`. Channel 3 is written (usually 0).
/// The CPU process path uses packed multiplies and two packed additions: the
/// `M[1]·v[1]` and `M[0]·v[0]` products are added first, then `M[2]·v[2]`.
#[inline]
pub fn apply_transposed(input: Pix, matrix: Mat) -> Pix {
    let mut out = [0.0; 4];
    for r in 0..4 {
        let a = matrix[0][r] * input[0];
        let b = matrix[1][r] * input[1];
        let c = matrix[2][r] * input[2];
        out[r] = (b + a) + c;
    }
    out
}

/// `dot_product`: three rows, three-channel dots. Channel 3 stays 0.
#[inline]
pub fn dot_product(v: Pix, m: Mat) -> Pix {
    let mut o = [0.0; 4];
    for i in 0..3 {
        o[i] = scalar_product(v, m[i]);
    }
    o
}

/// C `roundf` (half away from zero) then conversion to `int`.
#[inline]
pub fn roundf_i32(x: f32) -> i32 {
    x.round() as i32
}

/// `dt_vector_log2` with `LOG_POLY_DEGREE == 5`.
#[inline]
pub fn vector_log2(x: Pix) -> Pix {
    let mut res = [0.0; 4];
    for c in 0..4 {
        let bits = x[c].to_bits();
        let mant = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
        let exp = ((bits & 0x7f80_0000) >> 23) as i32 - 127;
        // Horner form, contracted like GCC `-ffp-contract=fast`.
        let logmant = (((0.0596515482674574969533_f32 * mant - 0.465725644288844778798_f32)
            * mant
            + 1.48116647521213171641_f32)
            * mant
            - 2.52074962577807006663_f32)
            * mant
            + 2.8882704548164776201_f32;
        res[c] = logmant * (mant - 1.0) + exp as f32;
    }
    res
}

/// SSE2 `dt_vector_round`: ties-to-even, then back to f32.
#[inline]
fn vector_round_ties_even(x: Pix) -> Pix {
    let mut o = [0.0; 4];
    for c in 0..4 {
        o[c] = x[c].round_ties_even();
    }
    o
}

/// `dt_vector_exp2` with `EXP_POLY_DEGREE == 4`.
#[inline]
pub fn vector_exp2(input: Pix) -> Pix {
    const LOWER: f32 = -126.99999;
    const UPPER: f32 = 129.00000;
    let mut x = [0.0; 4];
    for c in 0..4 {
        x[c] = minf(input[c], UPPER);
        x[c] = maxf(x[c], LOWER);
    }
    let mut x_adj = [0.0; 4];
    for c in 0..4 {
        x_adj[c] = x[c] - 0.5;
    }
    let ipart = vector_round_ties_even(x_adj);
    let mut fpart = [0.0; 4];
    for c in 0..4 {
        fpart[c] = x[c] - ipart[c];
    }
    let mut res = [0.0; 4];
    for c in 0..4 {
        let ip = ipart[c] as i32;
        let bits = ((127 + ip) as u32) << 23;
        let expipart = f32::from_bits(bits);
        let f = fpart[c];
        let expfpart = (((1.3534167e-2_f32 * f + 5.2011464e-2_f32) * f
            + 2.4144275e-1_f32)
            * f
            + 6.9300383e-1_f32)
            * f
            + 1.0000026_f32;
        res[c] = expipart * expfpart;
    }
    res
}

/// `dt_vector_powf`: `2^(log2(x) * p)` via the approximations above.
#[inline]
pub fn vector_powf(input: Pix, power: Pix) -> Pix {
    let mut log = vector_log2(input);
    for c in 0..4 {
        log[c] *= power[c];
    }
    vector_exp2(log)
}
