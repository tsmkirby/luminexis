//! CPU port of darktable 5.6.2 filmic rgb (module params v6, spline handling v1-v3,
//! colour science v3-v7). Scalar f32 in the s4 Release operation order; `lx_par`
//! splits pixels. `LX_THREADS=1` runs the single loop.
//!
//! The oracle is `libfilmicrgb.dll` (`-O3 -ffast-math -fno-finite-math-only`,
//! baseline SSE2, no FMA). Where the compiler departed from the C source the
//! comment says so and cites the RVA of the instruction. `powf`, `expf`,
//! `exp2f`, `logf`, `log2f`, `sinf`, `cosf`, `atan2f` are the UCRT imports that
//! DLL tail-calls; `rsqrtss`/`rcpss` are the SSE instructions it emits,
//! reproduced with the same Newton steps.

pub use lx_par::threads as kernel_threads;

pub mod color;
pub mod pixels;

/// UCRT math, the imports `libfilmicrgb.dll` tail-calls (`.idata` hint table).
pub mod crt {
    #[link(name = "ucrt")]
    extern "C" {
        fn expf(x: f32) -> f32;
        fn exp2f(x: f32) -> f32;
        fn logf(x: f32) -> f32;
        fn log2f(x: f32) -> f32;
        fn powf(x: f32, y: f32) -> f32;
        fn fmaxf(x: f32, y: f32) -> f32;
        fn fminf(x: f32, y: f32) -> f32;
        fn sinf(x: f32) -> f32;
        fn cosf(x: f32) -> f32;
        fn atan2f(y: f32, x: f32) -> f32;
    }
    #[inline]
    pub fn exp(x: f32) -> f32 {
        unsafe { expf(x) }
    }
    #[inline]
    pub fn exp2(x: f32) -> f32 {
        unsafe { exp2f(x) }
    }
    #[inline]
    pub fn log(x: f32) -> f32 {
        unsafe { logf(x) }
    }
    #[inline]
    pub fn log2(x: f32) -> f32 {
        unsafe { log2f(x) }
    }
    #[inline]
    pub fn pow(x: f32, y: f32) -> f32 {
        unsafe { powf(x, y) }
    }
    #[inline]
    pub fn fmax(x: f32, y: f32) -> f32 {
        unsafe { fmaxf(x, y) }
    }
    #[inline]
    pub fn fmin(x: f32, y: f32) -> f32 {
        unsafe { fminf(x, y) }
    }
    #[inline]
    pub fn sin(x: f32) -> f32 {
        unsafe { sinf(x) }
    }
    #[inline]
    pub fn cos(x: f32) -> f32 {
        unsafe { cosf(x) }
    }
    #[inline]
    pub fn atan2(y: f32, x: f32) -> f32 {
        unsafe { atan2f(y, x) }
    }
}

const fn fb(bits: u32) -> f32 {
    f32::from_bits(bits)
}

pub const MAX_NUM_SCALES: i32 = 10;
/// `NORM_MIN` (common/math.h:30), 2^-16.
pub const NORM_MIN: f32 = 1.52587890625e-05;
pub const FLT_MIN: f32 = fb(0x0080_0000);
pub const FLT_MAX: f32 = fb(0x7f7f_ffff);
const SAFETY_MARGIN: f32 = 0.01;

/// Enum values copied from `iop/filmicrgb.c:97-131` and
/// `develop/noise_generator.h:22-27`.
pub mod method {
    pub const NONE: i32 = 0;
    pub const MAX_RGB: i32 = 1;
    pub const LUMINANCE: i32 = 2;
    pub const POWER_NORM: i32 = 3;
    pub const EUCLIDEAN_NORM_V1: i32 = 4;
    pub const EUCLIDEAN_NORM_V2: i32 = 5;
}

pub use method::EUCLIDEAN_NORM_V1 as METHOD_EUCLIDEAN_NORM_V1;
pub use method::MAX_RGB as METHOD_MAX_RGB;
pub use method::NONE as METHOD_NONE;

pub const CURVE_POLY_4: i32 = 0;
pub const CURVE_POLY_3: i32 = 1;
pub const CURVE_RATIONAL: i32 = 2;

pub const COLORSSCIENCE_V1: i32 = 0;
pub const COLORSSCIENCE_V2: i32 = 1;
pub const COLORSSCIENCE_V3: i32 = 2;
pub const COLORSSCIENCE_V4: i32 = 3;
pub const COLORSSCIENCE_V5: i32 = 4;

pub const SPLINE_V1: i32 = 0;
pub const SPLINE_V2: i32 = 1;
pub const SPLINE_V3: i32 = 2;

pub const NOISE_UNIFORM: i32 = 0;
pub const NOISE_GAUSSIAN: i32 = 1;
pub const NOISE_POISSONIAN: i32 = 2;

/// `dt_iop_filmicrgb_params_t` (filmicrgb.c:167-198), 116 bytes, all 4-byte.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub grey_point_source: f32,
    pub black_point_source: f32,
    pub white_point_source: f32,
    pub reconstruct_threshold: f32,
    pub reconstruct_feather: f32,
    pub reconstruct_bloom_vs_details: f32,
    pub reconstruct_grey_vs_color: f32,
    pub reconstruct_structure_vs_texture: f32,
    pub security_factor: f32,
    pub grey_point_target: f32,
    pub black_point_target: f32,
    pub white_point_target: f32,
    pub output_power: f32,
    pub latitude: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub balance: f32,
    pub noise_level: f32,
    pub preserve_color: i32,
    pub version: i32,
    pub auto_hardness: i32,
    pub custom_grey: i32,
    pub high_quality_reconstruction: i32,
    pub noise_distribution: i32,
    pub shadows: i32,
    pub highlights: i32,
    pub compensate_icc_black: i32,
    pub spline_version: i32,
    pub enable_highlight_reconstruction: i32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            grey_point_source: 18.45,
            black_point_source: -8.0,
            white_point_source: 4.0,
            reconstruct_threshold: 0.0,
            reconstruct_feather: 3.0,
            reconstruct_bloom_vs_details: 100.0,
            reconstruct_grey_vs_color: 100.0,
            reconstruct_structure_vs_texture: 0.0,
            security_factor: 0.0,
            grey_point_target: 18.45,
            black_point_target: 0.01517634,
            white_point_target: 100.0,
            output_power: 4.0,
            latitude: 0.01,
            contrast: 1.0,
            saturation: 0.0,
            balance: 0.0,
            noise_level: 0.2,
            preserve_color: method::POWER_NORM,
            version: COLORSSCIENCE_V5,
            auto_hardness: 1,
            custom_grey: 0,
            high_quality_reconstruction: 1,
            noise_distribution: NOISE_GAUSSIAN,
            shadows: CURVE_POLY_4,
            highlights: CURVE_POLY_4,
            compensate_icc_black: 0,
            spline_version: SPLINE_V3,
            enable_highlight_reconstruction: 0,
        }
    }
}

/// `dt_iop_filmic_rgb_spline_t` (filmicrgb.c:139-147).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spline {
    pub m1: [f32; 4],
    pub m2: [f32; 4],
    pub m3: [f32; 4],
    pub m4: [f32; 4],
    pub m5: [f32; 4],
    pub latitude_min: f32,
    pub latitude_max: f32,
    pub y: [f32; 5],
    pub x: [f32; 5],
    pub curve_type: [i32; 2],
}

impl Default for Spline {
    fn default() -> Self {
        Self {
            m1: [0.0; 4],
            m2: [0.0; 4],
            m3: [0.0; 4],
            m4: [0.0; 4],
            m5: [0.0; 4],
            latitude_min: 0.0,
            latitude_max: 0.0,
            y: [0.0; 5],
            x: [0.0; 5],
            curve_type: [0; 2],
        }
    }
}

/// `dt_iop_filmicrgb_data_t` (filmicrgb.c:284-309). `max_grad` and
/// `white_source` are never written by `commit_params` and stay at the zeroed
/// `dt_calloc1_align_type` values, as the fixture dump shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Data {
    pub max_grad: f32,
    pub white_source: f32,
    pub grey_source: f32,
    pub black_source: f32,
    pub reconstruct_threshold: f32,
    pub reconstruct_feather: f32,
    pub reconstruct_bloom_vs_details: f32,
    pub reconstruct_grey_vs_color: f32,
    pub reconstruct_structure_vs_texture: f32,
    pub normalize: f32,
    pub dynamic_range: f32,
    pub saturation: f32,
    pub output_power: f32,
    pub contrast: f32,
    pub sigma_toe: f32,
    pub sigma_shoulder: f32,
    pub noise_level: f32,
    pub preserve_color: i32,
    pub version: i32,
    pub spline_version: i32,
    pub high_quality_reconstruction: i32,
    pub spline: Spline,
    pub noise_distribution: i32,
    pub enable_highlight_reconstruction: i32,
}

// --- the min/max/clamp spellings the module uses ---

/// `MAX(a,b)` is glib's `((a) > (b) ? (a) : (b))`, emitted as `maxss`.
#[inline]
pub fn mx(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}
/// `MIN(a,b)` is glib's `((a) < (b) ? (a) : (b))`, emitted as `minss`.
#[inline]
pub fn mn(a: f32, b: f32) -> f32 {
    if a < b {
        a
    } else {
        b
    }
}
/// `CLAMP(x, low, high)` (glib/gmacros.h:984): tests `high` first, then `low`.
#[inline]
pub fn clamp_glib(x: f32, low: f32, high: f32) -> f32 {
    if x > high {
        high
    } else if x < low {
        low
    } else {
        x
    }
}
/// `CLAMPF(a,mn,mx)` (common/math.h:80): NaN-safe, tests `low` first.
#[inline]
pub fn clampf(x: f32, low: f32, high: f32) -> f32 {
    if x >= low {
        if x <= high {
            x
        } else {
            high
        }
    } else {
        low
    }
}
/// `CLIP(x)` (common/math.h:73): `(x >= 0) ? ((x <= 1) ? x : 1) : 0`.
#[inline]
pub fn clip01(x: f32) -> f32 {
    if x >= 0.0 {
        if x <= 1.0 {
            x
        } else {
            1.0
        }
    } else {
        0.0
    }
}
/// `clamp_simd` (openmp_maths.h:84): `fminf(fmaxf(x, 0), 1)`.
#[inline]
pub fn clip_simd(x: f32) -> f32 {
    crt::fmin(crt::fmax(x, 0.0), 1.0)
}

#[inline]
pub fn sqf(x: f32) -> f32 {
    x * x
}

/// `fmaxabsf` (openmp_maths.h:68): the larger magnitude, keeping its sign.
#[inline]
pub fn fmaxabs(a: f32, b: f32) -> f32 {
    if a.abs() > b.abs() {
        a
    } else if b.is_nan() {
        0.0
    } else {
        b
    }
}

/// `rsqrtss` plus one Newton-Raphson step, the way gcc folds
/// `sqrtf(x)` and `1/sqrtf(x)` (`compute_spline+0x24E`..`+0x268`,
/// `filmic_split_v2_v3+0x21B`): `s = rsqrtss(t)`; `y = (t*s*s - 3) * (s * -0.5)`.
#[inline]
pub fn rsqrt_newton(t: f32) -> f32 {
    let s = rsqrt_table::rsqrt(t);
    let a = (t * s) * s;
    let b = s * -0.5;
    (a + -3.0) * b
}

mod rsqrt_table;

/// `rcpss` plus one Newton step, `r*(2 - t*r)`
/// (`filmic_split_v1._omp_fn.0+0x330`: `rcpps`, `mulps`, `addps`, `subps`).
#[inline]
pub fn rcp_newton(t: f32) -> f32 {
    let r = rcp_table::rcpss(t);
    rcp_table::newton(t, r)
}

mod rcp_table;

/// `filmic_spline` (filmicrgb.c:936-998): Horner, affine inside the latitude
/// bounds, `r = xi*(xi*M2 + 1)` on the rational branches.
#[inline]
pub fn filmic_spline(x: f32, s: &Spline) -> f32 {
    if x < s.latitude_min {
        if s.curve_type[0] == CURVE_POLY_4 {
            s.m1[0] + x * (s.m2[0] + x * (s.m3[0] + x * (s.m4[0] + x * s.m5[0])))
        } else if s.curve_type[0] == CURVE_POLY_3 {
            s.m1[0] + x * (s.m2[0] + x * (s.m3[0] + x * s.m4[0]))
        } else {
            let xi = s.latitude_min - x;
            let rat = xi * (xi * s.m2[0] + 1.0);
            s.m4[0] - s.m1[0] * rat / (rat + s.m3[0])
        }
    } else if x > s.latitude_max {
        if s.curve_type[1] == CURVE_POLY_4 {
            s.m1[1] + x * (s.m2[1] + x * (s.m3[1] + x * (s.m4[1] + x * s.m5[1])))
        } else if s.curve_type[1] == CURVE_POLY_3 {
            s.m1[1] + x * (s.m2[1] + x * (s.m3[1] + x * s.m4[1]))
        } else {
            let xi = x - s.latitude_max;
            let rat = xi * (xi * s.m2[1] + 1.0);
            s.m4[1] + s.m1[1] * rat / (rat + s.m3[1])
        }
    } else {
        s.m1[2] + x * s.m2[2]
    }
}

// --- gauss_solve (iop/gaussian_elimination.h), f64, flat A[k + n*i] ---

const ORDER_4: usize = 5;
const ORDER_3: usize = 4;

fn gauss_make_triangular(a: &mut [f64], p: &mut [usize], n: usize) -> bool {
    p[n - 1] = n - 1;
    for k in 0..n {
        let mut m = k;
        for i in (k + 1)..n {
            if a[k + n * i].abs() > a[k + n * m].abs() {
                m = i;
            }
        }
        p[k] = m;
        let t1 = a[k + n * m];
        a[k + n * m] = a[k + n * k];
        a[k + n * k] = t1;
        if t1 != 0.0 {
            // `-ffast-math` hoists the shared divisor: `divsd` builds 1/t1 once
            // (`gauss_solve.constprop.0.isra.0+0x1CE`) and every row element is
            // `-(A * recip)` (`mulsd` then `xorpd` at `+0x1E3`).
            let recip = 1.0 / t1;
            for i in (k + 1)..n {
                a[k + n * i] = -(a[k + n * i] * recip);
            }
            if k != m {
                for i in (k + 1)..n {
                    let t2 = a[i + n * m];
                    a[i + n * m] = a[i + n * k];
                    a[i + n * k] = t2;
                }
            }
            for j in (k + 1)..n {
                for i in (k + 1)..n {
                    a[i + n * j] += a[k + j * n] * a[i + k * n];
                }
            }
        } else {
            return false;
        }
    }
    true
}

fn gauss_solve_triangular(a: &[f64], p: &[usize], b: &mut [f64], n: usize) {
    for k in 0..(n - 1) {
        let m = p[k];
        let t = b[m];
        b[m] = b[k];
        b[k] = t;
        for i in (k + 1)..n {
            b[i] += a[k + n * i] * t;
        }
    }
    for k in (1..n).rev() {
        b[k] /= a[k + n * k];
        let t = b[k];
        for i in 0..k {
            b[i] -= a[k + n * i] * t;
        }
    }
    b[0] /= a[0];
}

fn gauss_solve(a: &mut [f64], b: &mut [f64], n: usize) {
    let mut p = vec![0usize; n];
    if gauss_make_triangular(a, &mut p, n) {
        gauss_solve_triangular(a, &p, b, n);
    }
}

const LN_MG: f32 = fb(0xbfd8_5563); // log(0.1845), .rdata 0x2a520e514

/// `dt_iop_filmic_rgb_compute_spline` (RVA 0x2cc0). Returns the spline and the
/// `clamping` flag the GUI uses.
pub fn compute_spline(p: &Params) -> (Spline, bool) {
    let inv_power = 1.0 / p.output_power;
    // +0x30..+0x67: custom_grey chooses between the constant-base power and the
    // user's target; gcc folds `powf(0.1845f, x)` to `expf(log(0.1845f)*x)`.
    let grey_display = if p.custom_grey != 0 {
        let clamped = if p.grey_point_target > p.white_point_target {
            p.white_point_target
        } else {
            mx(p.grey_point_target, p.black_point_target)
        };
        crt::pow(clamped * 0.01, inv_power)
    } else {
        crt::exp(LN_MG * inv_power)
    };

    let black_source = p.black_point_source;
    let white_source = p.white_point_source;
    let dynamic_range = white_source - black_source;
    let grey_log = black_source.abs() / dynamic_range;

    // target luminances after the curve. V1 ignores the output power.
    let (black_display, white_display) = if p.spline_version == SPLINE_V1 {
        (
            clamp_glib(p.black_point_target, 0.0, p.grey_point_target) * 0.01,
            mx(p.white_point_target, p.grey_point_target) * 0.01,
        )
    } else {
        let b = if p.black_point_target > p.grey_point_target {
            p.grey_point_target
        } else {
            mx(p.black_point_target, 0.0)
        };
        (
            crt::pow(b * 0.01, inv_power),
            crt::pow(
                mx(p.white_point_target, p.grey_point_target) * 0.01,
                inv_power,
            ),
        )
    };

    // balance = CLAMP(balance, -50, 50) / 100; the ±50 clamps fold to ±0.5
    // (`+0x2E8` loads .rdata 0x2a520e918).
    let balance = if p.balance > 50.0 {
        0.5
    } else {
        mx(p.balance, -50.0) * 0.01
    };

    let mut toe_log;
    let mut shoulder_log;
    let mut toe_display;
    let mut shoulder_display;
    let mut contrast;
    let mut clamping = false;

    if p.spline_version < SPLINE_V3 {
        // latitude is a fraction of the source dynamic range, scheduled as
        // (lat * range) * 0.01f (`+0x118`..`+0x124`); the 100 clamp folds to
        // `range` itself.
        let lat_range = if p.latitude > 100.0 {
            dynamic_range
        } else {
            (mx(p.latitude, 0.0) * dynamic_range) * 0.01
        };
        let lat_frac = lat_range / dynamic_range;
        contrast = mn(mx(p.contrast, 1.00001), 6.0);
        toe_log = grey_log - (black_source / dynamic_range).abs() * lat_frac;
        shoulder_log = (white_source / dynamic_range).abs() * lat_frac + grey_log;
        let intercept = grey_display - grey_log * contrast;
        toe_display = toe_log * contrast + intercept;
        shoulder_display = shoulder_log * contrast + intercept;
        // norm = sqrtf(contrast^2 + 1), lowered to rsqrtss + Newton.
        let norm_inv = rsqrt_newton(contrast * contrast + 1.0);
        // coeff = -((2*lat_range)/dynamic_range) * balance.
        let coeff = ((lat_range + lat_range) / (black_source - white_source)) * balance;
        let d_toe = coeff * norm_inv;
        let d_disp = (contrast * norm_inv) * coeff;
        toe_log += d_toe;
        shoulder_log += d_toe;
        toe_display += d_disp;
        shoulder_display += d_disp;
    } else {
        let hardness = p.output_power;
        let latitude = clamp_glib(p.latitude, 0.0, 100.0) * 0.01;
        let slope = (p.contrast * dynamic_range) / 8.0;
        let mut min_contrast = 1.0;
        min_contrast = mx(
            min_contrast,
            (white_display - grey_display) / (1.0 - grey_log),
        );
        min_contrast = mx(min_contrast, (grey_display - black_display) / grey_log);
        min_contrast += SAFETY_MARGIN;
        contrast = slope / (hardness * crt::pow(grey_display, hardness - 1.0));
        let clamped = clamp_glib(contrast, min_contrast, 100.0);
        clamping = clamped != contrast;
        contrast = clamped;

        let intercept = grey_display - contrast * grey_log;
        let xmin = ((black_display + SAFETY_MARGIN * (white_display - black_display)) - intercept)
            / contrast;
        let xmax = ((white_display - SAFETY_MARGIN * (white_display - black_display)) - intercept)
            / contrast;
        toe_log = (1.0 - latitude) * grey_log + latitude * xmin;
        shoulder_log = (1.0 - latitude) * grey_log + latitude * xmax;
        let balance_correction = if balance > 0.0 {
            (2.0 * balance) * (shoulder_log - grey_log)
        } else {
            (2.0 * balance) * (grey_log - toe_log)
        };
        toe_log -= balance_correction;
        shoulder_log -= balance_correction;
        toe_log = crt::fmax(toe_log, xmin);
        shoulder_log = mn(shoulder_log, xmax);
        toe_display = toe_log * contrast + intercept;
        shoulder_display = shoulder_log * contrast + intercept;
    }

    let mut s = Spline::default();
    s.x = [0.0, toe_log, grey_log, shoulder_log, 1.0];
    s.y = [
        black_display,
        toe_display,
        grey_display,
        shoulder_display,
        white_display,
    ];
    s.latitude_min = s.x[1];
    s.latitude_max = s.x[3];
    s.curve_type = [p.shadows, p.highlights];
    // The affine middle segment is written before the two polynomial solves.
    s.m2[2] = contrast;
    s.m1[2] = s.y[1] - s.m2[2] * s.x[1];

    let tl = s.x[1] as f64;
    let tl2 = tl * tl;
    let tl3 = tl2 * tl;
    let tl4 = tl3 * tl;
    let sl = s.x[3] as f64;
    let sl2 = sl * sl;
    let sl3 = sl2 * sl;
    let sl4 = sl3 * sl;

    // toe
    if p.shadows == CURVE_POLY_4 {
        let mut a = [
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            tl4,
            tl3,
            tl2,
            tl,
            1.0,
            4.0 * tl3,
            3.0 * tl2,
            2.0 * tl,
            1.0,
            0.0,
            12.0 * tl2,
            6.0 * tl,
            2.0,
            0.0,
            0.0,
        ];
        let mut b = [s.y[0] as f64, 0.0, s.y[1] as f64, s.m2[2] as f64, 0.0];
        gauss_solve(&mut a, &mut b, ORDER_4);
        s.m5[0] = b[0] as f32;
        s.m4[0] = b[1] as f32;
        s.m3[0] = b[2] as f32;
        s.m2[0] = b[3] as f32;
        s.m1[0] = b[4] as f32;
    } else if p.shadows == CURVE_POLY_3 {
        let mut a = [
            0.0,
            0.0,
            0.0,
            1.0,
            tl3,
            tl2,
            tl,
            1.0,
            3.0 * tl2,
            2.0 * tl,
            1.0,
            0.0,
            6.0 * tl,
            2.0,
            0.0,
            0.0,
        ];
        let mut b = [s.y[0] as f64, s.y[1] as f64, s.m2[2] as f64, 0.0];
        gauss_solve(&mut a, &mut b, ORDER_3);
        s.m5[0] = 0.0;
        s.m4[0] = b[0] as f32;
        s.m3[0] = b[1] as f32;
        s.m2[0] = b[2] as f32;
        s.m1[0] = b[3] as f32;
    } else {
        // Rational toe, scheduled at `+0x421E`: note `0.5f*g/y` and
        // `(sqrt-1)*0.5f/x` are separate products before the sum.
        let x = s.x[1] - s.x[0];
        let y = s.y[1] - s.y[0];
        let g = contrast;
        let radicand = sqf(x * g / y + 1.0) - 4.0;
        let b = ((0.5 * g) / y) + ((sqrtf(radicand) - 1.0) * 0.5) / x;
        let yg = y / g;
        let inner = x + (sqf(x) * b);
        let c = (yg * inner) / (inner - yg);
        let a = c * g;
        s.m1[0] = a;
        s.m2[0] = b;
        s.m3[0] = c;
        s.m4[0] = s.y[1];
    }

    // shoulder
    if p.highlights == CURVE_POLY_3 {
        let mut a = [
            1.0,
            1.0,
            1.0,
            1.0,
            sl3,
            sl2,
            sl,
            1.0,
            3.0 * sl2,
            2.0 * sl,
            1.0,
            0.0,
            6.0 * sl,
            2.0,
            0.0,
            0.0,
        ];
        let mut b = [s.y[4] as f64, s.y[3] as f64, s.m2[2] as f64, 0.0];
        gauss_solve(&mut a, &mut b, ORDER_3);
        s.m5[1] = 0.0;
        s.m4[1] = b[0] as f32;
        s.m3[1] = b[1] as f32;
        s.m2[1] = b[2] as f32;
        s.m1[1] = b[3] as f32;
    } else if p.highlights == CURVE_POLY_4 {
        let mut a = [
            1.0,
            1.0,
            1.0,
            1.0,
            1.0,
            4.0,
            3.0,
            2.0,
            1.0,
            0.0,
            sl4,
            sl3,
            sl2,
            sl,
            1.0,
            4.0 * sl3,
            3.0 * sl2,
            2.0 * sl,
            1.0,
            0.0,
            12.0 * sl2,
            6.0 * sl,
            2.0,
            0.0,
            0.0,
        ];
        let mut b = [s.y[4] as f64, 0.0, s.y[3] as f64, s.m2[2] as f64, 0.0];
        gauss_solve(&mut a, &mut b, ORDER_4);
        s.m5[1] = b[0] as f32;
        s.m4[1] = b[1] as f32;
        s.m3[1] = b[2] as f32;
        s.m2[1] = b[3] as f32;
        s.m1[1] = b[4] as f32;
    } else {
        let x = s.x[4] - s.x[3];
        let y = s.y[4] - s.y[3];
        let g = contrast;
        let radicand = sqf(x * g / y + 1.0) - 4.0;
        let b = ((0.5 * g) / y) + ((sqrtf(radicand) - 1.0) * 0.5) / x;
        let yg = y / g;
        let inner = x + (sqf(x) * b);
        let c = (yg * inner) / (inner - yg);
        let a = c * g;
        s.m1[1] = a;
        s.m2[1] = b;
        s.m3[1] = c;
        s.m4[1] = s.y[3];
    }
    (s, clamping)
}

#[inline]
fn sqrtf(x: f32) -> f32 {
    x.sqrt()
}

const ONE_THIRD: f32 = fb(0x3eaa_aaab);

/// `commit_params` (RVA 0x17300), instruction for instruction.
pub fn commit_params(p: &Params) -> Data {
    let inv_power = 1.0 / p.output_power;
    // +0x1E0: custom_grey takes `grey_point_source/100`, otherwise 0.1845f.
    let grey_source = if p.custom_grey != 0 {
        p.grey_point_source * 0.01
    } else {
        0.1845
    };
    let grey_display = if p.custom_grey != 0 {
        crt::pow(p.grey_point_target * 0.01, inv_power)
    } else {
        crt::exp(LN_MG * inv_power)
    };

    let white_source = p.white_point_source;
    let black_source = p.black_point_source;
    let dynamic_range = white_source - black_source;
    let grey_log = black_source.abs() / dynamic_range;

    // +0x228: `contrast < grey_display / grey_log` under V3 keeps
    // `1.0001f * grey_display / grey_log` (`mulss` .rdata 0x2a520e904).
    let mut contrast = p.contrast;
    if p.spline_version < SPLINE_V3 {
        let floor = grey_display / grey_log;
        if contrast < floor {
            contrast = (grey_display * 1.0001) / grey_log;
        }
    }

    let (spline, _clamping) = compute_spline(p);

    // +0x101: `version <= 2` (V1..V3) is `saturation*0.02f + 1.0f`; the newer
    // sciences take `saturation*0.01f`.
    let saturation = if p.version <= COLORSSCIENCE_V3 {
        p.saturation * 0.02 + 1.0
    } else {
        p.saturation * 0.01
    };

    // +0x11A..+0x12C: both sigmas are `(x * (1/3f))^2`, packed into one `mulps`
    // and one `mulps` of itself; (1/3) is the .rdata reciprocal 0x2a520e908.
    let sigma_toe = sqf(spline.latitude_min * ONE_THIRD);
    let sigma_shoulder = sqf((1.0 - spline.latitude_max) * ONE_THIRD);

    let reconstruct_threshold = crt::exp2(white_source + p.reconstruct_threshold) * grey_source;
    let reconstruct_feather = crt::exp2(12.0 / p.reconstruct_feather);
    let normalize = reconstruct_feather / reconstruct_threshold;
    // (x*0.01f + 1) * 0.5f, the factor hoisted as the .rdata constant 0.5f.
    let reconstruct_structure_vs_texture = (p.reconstruct_structure_vs_texture * 0.01 + 1.0) * 0.5;
    let reconstruct_bloom_vs_details = (p.reconstruct_bloom_vs_details * 0.01 + 1.0) * 0.5;
    let reconstruct_grey_vs_color = (0.01 * p.reconstruct_grey_vs_color + 1.0) * 0.5;

    Data {
        max_grad: 0.0,
        white_source: 0.0,
        grey_source,
        black_source,
        reconstruct_threshold,
        reconstruct_feather,
        reconstruct_bloom_vs_details,
        reconstruct_grey_vs_color,
        reconstruct_structure_vs_texture,
        normalize,
        dynamic_range,
        saturation,
        output_power: p.output_power,
        contrast,
        sigma_toe,
        sigma_shoulder,
        noise_level: p.noise_level,
        preserve_color: p.preserve_color,
        version: p.version,
        spline_version: p.spline_version,
        high_quality_reconstruction: p.high_quality_reconstruction,
        spline,
        noise_distribution: p.noise_distribution,
        enable_highlight_reconstruction: p.enable_highlight_reconstruction,
    }
}
