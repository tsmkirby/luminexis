//! CPU port of darktable 5.6.2 base curve (module params v6).
//!
//! Per-pixel curve application is split across `lx_par`. The exposure-fusion
//! pyramid still walks exposures from coarse to fine in order; only the pixels
//! inside one exposure run together. The 5-tap blur sum stays in tap order.
//! `LX_THREADS=1` runs each of those loops on the caller.
//!
//! Scalar f32 throughout, in the `-O3 -ffast-math` operation order the s4 build
//! emitted (baseline SSE2, no FMA), not the source order. Two independent inputs
//! for that order are `docs/ports/basecurve.md` and the disassembly of
//! `spikes/s4_dt_build/install/lib/darktable/plugins/libbasecurve.dll`
//! (`.text` VMA `0x2d04e1000`) plus its helpers in `libdarktable.dll`
//! (`.text` VMA `0x1fd5c1000`): `CurveDataSample` RVA `0x3a060`,
//! `catmull_rom_val` RVA `0x38ec0`, `spline_cubic_val` RVA `0x38fd0`,
//! `catmull_rom_set` RVA `0x390e0`, `monotone_hermite_set` RVA `0x392c0`,
//! `d3_np_fs` RVA `0x396a0`, `spline_cubic_set` RVA `0x399a0`.
//!
//! `powf`, `exp2f`, `logf`, `fmaxf`, `fminf` are the UCRT imports those DLLs
//! tail-call; Rust's own `f32` methods do not reproduce them.

pub use lx_par::threads as kernel_threads;

/// UCRT math, the same imports `libbasecurve.dll` / `libdarktable.dll` tail-call.
mod crt {
    #[link(name = "ucrt")]
    unsafe extern "C" {
        fn exp2f(x: f32) -> f32;
        fn logf(x: f32) -> f32;
        fn powf(x: f32, y: f32) -> f32;
        fn fmaxf(x: f32, y: f32) -> f32;
        fn fminf(x: f32, y: f32) -> f32;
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
    pub fn pow(x: f32, y: f32) -> f32 {
        unsafe { powf(x, y) }
    }
    #[inline]
    pub fn max(x: f32, y: f32) -> f32 {
        unsafe { fmaxf(x, y) }
    }
    #[inline]
    pub fn min(x: f32, y: f32) -> f32 {
        unsafe { fminf(x, y) }
    }
}

const fn fb(bits: u32) -> f32 {
    f32::from_bits(bits)
}

// Constants materialised in libbasecurve.dll .rdata (offsets are relative to the
// section's VMA, 0x2d04ef000; verified byte-for-byte), except THREE which comes
// from libdarktable.dll's copy of monotone_hermite_set.
const ONE: f32 = fb(0x3f80_0000); // +0x5188
const HALF: f32 = fb(0x3f00_0000); // +0x52d4
const THREE: f32 = fb(0x4040_0000); // libdarktable .rdata+0x7f28, the limiter's 3.0f
const FOUR: f32 = fb(0x4080_0000); // +0x51d0, the 4.0f in gauss_expand
const C65536: f32 = fb(0x4780_0000); // +0x5194
const INV_65536: f32 = fb(0x3780_0000); // +0x51f0, the LUT map's 1/65536
const C0_1: f32 = fb(0x3dcc_cccd); // +0x5190
const C0_54: f32 = fb(0x3f0a_3d71); // +0x51bc
const C0_2: f32 = fb(0x3e4c_cccd); // +0x51b8
const C1E_4: f32 = fb(0x38d1_b717); // +0x51a8
const C1E_8: f32 = fb(0x322b_cc77); // +0x5180
const C0_0625: f32 = fb(0x3d80_0000); // +0x5320, 1/16
const C0_25: f32 = fb(0x3e80_0000); // +0x5324, 4/16
const C0_375: f32 = fb(0x3ec0_0000); // +0x5328, 6/16
/// +0x5198, `(float)(1/3)`: the average norm's reciprocal multiply.
const ONE_THIRD: f32 = fb(0x3eaa_aaab);
const C256: f32 = fb(0x4380_0000); // +0x525c
/// `#define EPSILON 2 * FLT_MIN` (`curve_tools.c:29`), `.rdata+0x50` of
/// `libdarktable.dll`.
const EPSILON: f32 = fb(0x0100_0000);
/// `dt_fast_expf`'s two integer endpoints converted to float: `i1 = 0x3f800000`
/// and `i2 - i1 = 0x402DF854 - 0x3F800000 = 11401300`. Both are exact in f32.
const FAST_EXP_I1: f32 = 1_065_353_216.0; // (float)0x3f800000
const FAST_EXP_DELTA: f32 = 11_401_300.0; // (float)(0x402DF854 - 0x3F800000)

// ---------------------------------------------------------------------------
// params / data
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Node {
    pub x: f32,
    pub y: f32,
}

pub const MAXNODES: usize = 20;
pub const CUBIC_SPLINE: i32 = 0;
pub const CATMULL_ROM: i32 = 1;
pub const MONOTONE_HERMITE: i32 = 2;

pub const NORM_NONE: i32 = 0;
pub const NORM_LUMINANCE: i32 = 1;
pub const NORM_MAX: i32 = 2;
pub const NORM_AVERAGE: i32 = 3;
pub const NORM_SUM: i32 = 4;
pub const NORM_EUCLIDEAN: i32 = 5;
pub const NORM_POWER: i32 = 6;

/// `dt_iop_basecurve_params_t`, history v6 (520 bytes, little endian).
#[derive(Clone, Debug)]
pub struct Params {
    /// Three curves; only row 0 reaches `process`.
    pub basecurve: [[Node; MAXNODES]; 3],
    pub basecurve_nodes: [i32; 3],
    pub basecurve_type: [i32; 3],
    pub exposure_fusion: i32,
    pub exposure_stops: f32,
    pub exposure_bias: f32,
    pub preserve_colors: i32,
}

impl Default for Params {
    /// `init()` (`basecurve.c:1482`) plus the introspection defaults.
    fn default() -> Self {
        let mut p = Self {
            basecurve: [[Node::default(); MAXNODES]; 3],
            basecurve_nodes: [2, 0, 0],
            basecurve_type: [MONOTONE_HERMITE; 3],
            exposure_fusion: 0,
            exposure_stops: 1.0,
            exposure_bias: 1.0,
            preserve_colors: NORM_LUMINANCE,
        };
        p.basecurve[0][1].x = 1.0;
        p.basecurve[0][1].y = 1.0;
        p
    }
}

pub const TABLE_LEN: usize = 0x1_0000;

/// `dt_iop_basecurve_data_t` (`basecurve.c:327`), minus the `curve` object, which
/// only exists so `commit_params` can rebuild the LUT.
pub struct Data {
    pub basecurve_type: i32,
    pub basecurve_nodes: i32,
    pub table: Box<[f32; TABLE_LEN]>,
    pub unbounded_coeffs: [f32; 3],
    pub exposure_fusion: i32,
    pub exposure_stops: f32,
    pub exposure_bias: f32,
    pub preserve_colors: i32,
}

// ---------------------------------------------------------------------------
// work profile, as `dt_ioppr_get_rgb_matrix_luminance` reads it
// ---------------------------------------------------------------------------

/// Per-channel input TRC, as `dt_ioppr_apply_trc` sees it: a 65536-sample LUT
/// plus the power fit used above 1.0.
#[derive(Clone)]
pub struct Trc {
    pub lut: Box<[f32; TABLE_LEN]>,
    pub coeffs: [f32; 3],
}

/// The slice of `dt_iop_order_iccprofile_info_t` that `apply_curve` touches.
#[derive(Clone)]
pub struct WorkProfile {
    /// `matrix_in` row 1: the RGB->XYZ D50 luminance row.
    pub y: [f32; 3],
    /// `lut_in` per channel; `None` is the `lut[c][0] < 0` "marked linear" case.
    pub trc: [Option<Trc>; 3],
    pub lutsize: i32,
}

impl WorkProfile {
    fn nonlinearlut(&self) -> bool {
        self.trc.iter().any(|t| t.is_some())
    }
}

/// The work profile every fixture's module-level lookup resolved to: the export
/// pipe's colourin `type_work = linear Rec.2020`
/// (`ports/fixtures/work_profile_rec2020.json`). `dt_ioppr_get_iop_work_profile_info`
/// walks the develop's module list and the colourin parameters rather than the
/// pipe, so the harness's `work_profile_type` override never reaches the module.
pub fn rec2020_profile() -> WorkProfile {
    WorkProfile {
        // matrix_in row 1, bit patterns from work_profile_rec2020.json.
        y: [fb(0x3e8e_de67), fb(0x3f2c_e390), fb(0x3d3a_d3c1)],
        trc: [None, None, None],
        lutsize: TABLE_LEN as i32,
    }
}

/// `dt_camera_rgb_luminance` (`colorspaces_inline_conversions.h:806`), the
/// fallback `dt_rgb_norm` takes when the profile lookup returns NULL.
pub const CAMERA_RGB_LUMINANCE: [f32; 3] = [fb(0x3e63_d866), fb(0x3f37_855b), fb(0x3d78_496d)];

// ---------------------------------------------------------------------------
// curve_tools.c
// ---------------------------------------------------------------------------

/// `(int)` of a float, i.e. `cvttss2si`: truncation toward zero, and `INT_MIN`
/// for NaN or out-of-range, which `CLAMP` then folds to the lower bound.
#[inline]
fn f2i(v: f32) -> i32 {
    if v.is_nan() || v >= 2147483648.0 || v < -2147483648.0 {
        i32::MIN
    } else {
        v as i32
    }
}

#[inline]
fn clamp_lut(i: i32) -> usize {
    if i < 0 {
        0
    } else if i > 0xffff {
        0xffff
    } else {
        i as usize
    }
}

/// The first interval whose upper knot is strictly above `xval`, defaulting to
/// the last interval `n-2`. `catmull_rom_val` scans `n-2` intervals,
/// `spline_cubic_val` scans `n-1`; the asm keeps that difference.
#[inline]
fn find_interval(n: usize, x: &[f32; MAXNODES], scan: usize, xval: f32) -> usize {
    let mut ival = n - 2;
    for i in 0..scan {
        if x[i + 1] > xval {
            ival = i;
            break;
        }
    }
    ival
}

/// `catmull_rom_val` (RVA `0x38ec0`). The basis is formed in double from the
/// f32 `dx`, `dx^2`, `dx^3` and narrowed back, then accumulated in f32 as
/// `((h10*m0 + h11*m1) * h) + (h00*y0 + h01*y1)`.
fn catmull_rom_val(
    n: usize,
    x: &[f32; MAXNODES],
    xval: f32,
    y: &[f32; MAXNODES],
    tangents: &[f32],
) -> f32 {
    let ival = find_interval(n, x, n - 2, xval);
    let (m0, m1) = (tangents[ival], tangents[ival + 1]);
    let h = x[ival + 1] - x[ival];
    let dx = (xval - x[ival]) / h;
    let dx2 = dx * dx;
    let dx3 = dx * dx2;

    let d1 = dx as f64;
    let d2 = dx2 as f64;
    let d3 = dx3 as f64;
    let h00 = ((2.0 * d3) - (3.0 * d2)) + 1.0;
    let h10 = (d1 + d3) - (2.0 * d2);
    let h01 = (3.0 * d2) - (2.0 * d3);
    let h11 = d3 - d2;

    let t = (h10 as f32) * m0 + (h11 as f32) * m1;
    t * h + ((h00 as f32) * y[ival] + (h01 as f32) * y[ival + 1])
}

/// `spline_cubic_val` (RVA `0x38fd0`). Everything after the knot lookup runs in
/// double: `y0 + dt*((dt*(dt*D + 0.5*ypp0) - E) + F)`.
fn cubic_val(n: usize, t: &[f32; MAXNODES], tval: f32, y: &[f32; MAXNODES], ypp: &[f32]) -> f32 {
    let ival = find_interval(n, t, n - 1, tval);
    let dt = tval - t[ival];
    let h = t[ival + 1] - t[ival];
    let (y0, y1) = (y[ival], y[ival + 1]);
    let (p0, p1) = (ypp[ival], ypp[ival + 1]);

    let d_h = h as f64;
    // (ypp0/3 + ypp1/6) * h, then the source's `(ypp1-ypp0) / (6*h)`.
    let e = (p0 as f64) * (1.0 / 3.0) * d_h + (p1 as f64) * (1.0 / 6.0) * d_h;
    let d = (p1 - p0) as f64 / (6.0 * d_h);
    let f = (y1 - y0) / h;

    let d_dt = dt as f64;
    (y0 as f64 + d_dt * (((0.5 * (p0 as f64) + d * d_dt) * d_dt - e) + f as f64)) as f32
}

/// `catmull_rom_set` (RVA `0x390e0`): neighbour secants, one-sided at the ends.
fn catmull_rom_set(n: usize, x: &[f32; MAXNODES], y: &[f32; MAXNODES]) -> Option<Vec<f32>> {
    if n <= 1 {
        return None;
    }
    for i in 0..n - 1 {
        if x[i + 1] <= x[i] {
            return None;
        }
    }
    let mut m = vec![0.0f32; n];
    m[0] = (y[1] - y[0]) / (x[1] - x[0]);
    for i in 1..n - 1 {
        m[i] = (y[i + 1] - y[i - 1]) / (x[i + 1] - x[i - 1]);
    }
    m[n - 1] = (y[n - 1] - y[n - 2]) / (x[n - 1] - x[n - 2]);
    Some(m)
}

/// `monotone_hermite_set` (RVA `0x392c0`). The 3.0 factor is multiplied into
/// `delta` once (three * delta) and the pair is divided by the broadcast
/// `sqrt(tau)`; the limiter compares `|delta| < 2*FLT_MIN` and `tau > 9`.
fn monotone_hermite_set(n: usize, x: &[f32; MAXNODES], y: &[f32; MAXNODES]) -> Option<Vec<f32>> {
    if n <= 1 {
        return None;
    }
    for i in 0..n - 1 {
        if x[i + 1] <= x[i] {
            return None;
        }
    }
    let mut delta = vec![0.0f32; n];
    let mut m = vec![0.0f32; n + 1];
    for i in 0..n - 1 {
        delta[i] = (y[i + 1] - y[i]) / (x[i + 1] - x[i]);
    }
    delta[n - 1] = delta[n - 2];
    m[0] = delta[0];
    m[n - 1] = delta[n - 1];
    for i in 1..n - 1 {
        m[i] = (delta[i - 1] + delta[i]) * HALF;
    }
    for i in 0..n {
        if delta[i].abs() < EPSILON {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let alpha = m[i] / delta[i];
            let beta = m[i + 1] / delta[i];
            let tau = beta * beta + alpha * alpha;
            if tau > 9.0 {
                let s = tau.sqrt();
                let three_delta = THREE * delta[i];
                m[i] = (alpha * three_delta) / s;
                m[i + 1] = (beta * three_delta) / s;
            }
        }
    }
    Some(m)
}

/// `spline_cubic_set` (RVA `0x399a0`) with `ibcbeg = ibcend = 2`, `ybc = 0`.
/// The `/ 3.0` and `/ 6.0` became multiplies by the double reciprocals,
/// narrowed to f32.
fn cubic_set(n: usize, t: &[f32; MAXNODES], y: &[f32; MAXNODES]) -> Option<Vec<f32>> {
    if n <= 1 {
        return None;
    }
    for i in 0..n - 1 {
        if t[i + 1] <= t[i] {
            return None;
        }
    }
    let mut a = vec![0.0f32; 3 * n];
    let mut b = vec![0.0f32; n];
    // Second derivative 0 at both ends (ibcbeg = ibcend = 2, ybc = 0).
    b[0] = 0.0;
    a[1] = 1.0;
    for i in 1..n - 1 {
        b[i] = (y[i + 1] - y[i]) / (t[i + 1] - t[i]) - (y[i] - y[i - 1]) / (t[i] - t[i - 1]);
        a[2 + (i - 1) * 3] = ((t[i] - t[i - 1]) as f64 * (1.0 / 6.0)) as f32;
        a[1 + i * 3] = ((t[i + 1] - t[i - 1]) as f64 * (1.0 / 3.0)) as f32;
        a[(i + 1) * 3] = ((t[i + 1] - t[i]) as f64 * (1.0 / 6.0)) as f32;
    }
    b[n - 1] = 0.0;
    a[2 + (n - 2) * 3] = 0.0;
    a[1 + (n - 1) * 3] = 1.0;
    if n == 2 {
        return Some(vec![0.0, 0.0]);
    }
    d3_np_fs(n, &mut a, &mut b)
}

/// `d3_np_fs` (RVA `0x396a0`): no pivoting, fails on a zero diagonal.
fn d3_np_fs(n: usize, a: &mut [f32], b: &mut [f32]) -> Option<Vec<f32>> {
    for i in 0..n {
        if a[1 + i * 3] == 0.0 {
            return None;
        }
    }
    let mut x = b.to_vec();
    for i in 1..n {
        let xmult = a[2 + (i - 1) * 3] / a[1 + (i - 1) * 3];
        a[1 + i * 3] -= xmult * a[i * 3];
        x[i] -= xmult * x[i - 1];
    }
    x[n - 1] /= a[1 + (n - 1) * 3];
    for i in (0..n - 1).rev() {
        x[i] = (x[i] - a[(i + 1) * 3] * x[i + 1]) / a[1 + i * 3];
    }
    Some(x)
}

/// `dt_draw_curve_new(0.0, 1.0, type)` + `add_point` in `commit_params`, then
/// `CurveDataSample` and `dt_draw_curve_smaple_values` with `min = 0.0f`,
/// `max = 1.0f`, `res = 0x10000`.
///
/// `None` where `CurveDataSample` returns `CT_ERROR` (a spline setup failure);
/// `commit_params` ignores that return code, so a zero table stands in.
fn calc_table(nodes: &[Node], n_in: i32, ctype: i32) -> Option<Box<[f32; TABLE_LEN]>> {
    let min_x = 0.0f32;
    let min_y = 0.0f32;
    let max_x = 1.0f32;
    let max_y = 1.0f32;
    let box_w = max_x - min_x;
    let box_h = max_y - min_y;

    let mut x = [0.0f32; MAXNODES];
    let mut y = [0.0f32; MAXNODES];
    let n: usize;
    if n_in == 0 {
        x[0] = min_x;
        y[0] = min_y;
        x[1] = max_x;
        y[1] = max_y;
        n = 2;
    } else {
        n = (n_in as usize).min(MAXNODES);
        for i in 0..n {
            x[i] = nodes[i].x * box_w + min_x;
            y[i] = nodes[i].y * box_h + min_y;
        }
    }

    let sampling_res = TABLE_LEN as i32;
    let output_res = 0x1_0000i32;
    let res = 1.0f32 / ((sampling_res - 1) as f32);
    let first_point_x = f2i(x[0] * ((sampling_res - 1) as f32));
    let first_point_y = f2i(y[0] * ((output_res - 1) as f32));
    let last_point_x = f2i(x[n - 1] * ((sampling_res - 1) as f32));
    let last_point_y = f2i(y[n - 1] * ((output_res - 1) as f32));
    let max_y_i = f2i(max_y * ((output_res - 1) as f32));
    let min_y_i = f2i(min_y * ((output_res - 1) as f32));

    let tangents = match ctype {
        CUBIC_SPLINE => cubic_set(n, &x, &y)?,
        CATMULL_ROM => catmull_rom_set(n, &x, &y)?,
        _ => monotone_hermite_set(n, &x, &y)?,
    };

    // `m_samplingRes == res`, so `dt_draw_curve_smaple_values` maps every sample
    // through `min + s * ((max-min) * (1/0x10000))`.
    let scale = (max_x - min_x) * INV_65536;
    let mut table = Box::new([0.0f32; TABLE_LEN]);
    for i in 0..TABLE_LEN {
        let ii = i as i32;
        let s = if ii < first_point_x {
            first_point_y
        } else if ii > last_point_x {
            last_point_y
        } else {
            let xval = (i as f32) * res;
            let v = match ctype {
                CUBIC_SPLINE => cubic_val(n, &x, xval, &y, &tangents),
                _ => catmull_rom_val(n, &x, xval, &y, &tangents),
            };
            // `interpolate_val(...) * (outputRes-1) + 0.5` in double, then
            // `cvttsd2si`, then the signed clamps against maxY / minY.
            let val = v * ((output_res - 1) as f32);
            let val = val as f64 + 0.5;
            let mut val = if val.is_nan() || val >= 2147483648.0 || val < -2147483648.0 {
                i32::MIN
            } else {
                val as i32
            };
            if val > max_y_i {
                val = max_y_i;
            }
            if val < min_y_i {
                val = min_y_i;
            }
            val
        };
        table[i] = (s as f32) * scale + min_x;
    }
    Some(table)
}

// ---------------------------------------------------------------------------
// develop/imageop_math.h
// ---------------------------------------------------------------------------

/// `dt_iop_estimate_exp` (`imageop_math.h:98`) as scheduled in `commit_params`
/// (RVA `0x1920..0x1b2b`): `logf(y*(1/y0)) / logf(x*(1/x0))`, the reciprocals
/// formed once and the sum scaled by `1.0f/cnt`.
fn estimate_exp(x: &[f32; 4], y: &[f32; 4], coeff: &mut [f32; 3]) {
    let x0 = x[3];
    let y0 = y[3];
    let inv_x0 = ONE / x0;
    let inv_y0 = ONE / y0;
    let mut g = 0.0f32;
    let mut cnt = 0i32;
    for k in 0..3 {
        let yy = y[k] * inv_y0;
        let xx = x[k] * inv_x0;
        if yy > 0.0 && xx > 0.0 {
            g += crt::log(yy) / crt::log(xx);
            cnt += 1;
        }
    }
    if cnt > 0 {
        g *= ONE / (cnt as f32);
    } else {
        g = 1.0;
    }
    coeff[0] = inv_x0;
    coeff[1] = y0;
    coeff[2] = g;
}

/// `dt_iop_eval_exp` (`imageop_math.h:133`).
#[inline]
fn eval_exp(coeff: &[f32; 3], x: f32) -> f32 {
    coeff[1] * crt::pow(x * coeff[0], coeff[2])
}

// ---------------------------------------------------------------------------
// commit_params
// ---------------------------------------------------------------------------

/// `commit_params` (RVA `0x18d0`). A `CurveDataSample` failure leaves the LUT
/// at whatever the fresh allocation held (zeroed here); `commit_params` ignores
/// the return code, which is what the duplicate-node diagnostic fixture shows.
pub fn commit_params(p: &Params) -> Data {
    let ch = 0usize;
    let n_in = p.basecurve_nodes[ch];
    let table =
        calc_table(&p.basecurve[ch], n_in, p.basecurve_type[ch]).unwrap_or_else(|| Box::new([0.0f32; TABLE_LEN]));

    // xm = the last node's abscissa; the four probes are 0.7/0.8/0.9/1.0 * xm.
    let last = if n_in > 0 { (n_in as usize - 1).min(MAXNODES - 1) } else { 0 };
    let xm = p.basecurve[ch][last].x;
    let xs = [
        fb(0x3f33_3333) * xm, // 0.7f
        fb(0x3f4c_cccd) * xm, // 0.8f
        fb(0x3f66_6666) * xm, // 0.9f
        ONE * xm,
    ];
    let ys = [
        table[clamp_lut(f2i(xs[0] * C65536))],
        table[clamp_lut(f2i(xs[1] * C65536))],
        table[clamp_lut(f2i(xs[2] * C65536))],
        table[clamp_lut(f2i(xs[3] * C65536))],
    ];
    let mut unbounded_coeffs = [0.0f32; 3];
    estimate_exp(&xs, &ys, &mut unbounded_coeffs);

    Data {
        basecurve_type: p.basecurve_type[ch],
        basecurve_nodes: n_in,
        table,
        unbounded_coeffs,
        exposure_fusion: p.exposure_fusion,
        exposure_stops: p.exposure_stops,
        exposure_bias: p.exposure_bias,
        preserve_colors: p.preserve_colors,
    }
}

// ---------------------------------------------------------------------------
// rgb_norms.h / iop_profile.h
// ---------------------------------------------------------------------------

/// `extrapolate_lut` (`iop_profile.h:269`).
fn extrapolate_lut(lut: &[f32; TABLE_LEN], v: f32, lutsize: i32) -> f32 {
    let hi = (lutsize - 1) as f32;
    let ft = (v * (lutsize - 1) as f32).clamp(0.0, hi);
    let t = if ft < (lutsize - 2) as f32 { ft } else { (lutsize - 2) as f32 };
    let t = t as i32 as usize;
    let f = ft - t as f32;
    lut[t] * (ONE - f) + lut[t + 1] * f
}

/// `dt_ioppr_apply_trc` + the row-1 dot product of
/// `dt_ioppr_get_rgb_matrix_luminance` (`iop_profile.h:284`).
fn profile_luminance(rgb: [f32; 3], profile: &WorkProfile) -> f32 {
    if profile.nonlinearlut() {
        let mut lin = rgb;
        for c in 0..3 {
            if let Some(trc) = &profile.trc[c] {
                lin[c] = if rgb[c] < 1.0 {
                    extrapolate_lut(&trc.lut, rgb[c], profile.lutsize)
                } else {
                    eval_exp(&trc.coeffs, rgb[c])
                };
            }
        }
        (profile.y[0] * lin[0] + profile.y[1] * lin[1]) + profile.y[2] * lin[2]
    } else {
        (profile.y[0] * rgb[0] + profile.y[1] * rgb[1]) + profile.y[2] * rgb[2]
    }
}

/// `dt_rgb_norm` (`rgb_norms.h:33`) in source order. The fixtures reproduce from
/// the un-reassociated expression: the luminance row and the other norms are
/// left-associated and the exposure gain multiplies the finished norm
/// (`apply_curve`: `lum = mul * dt_rgb_norm(...)`).
fn rgb_norm(inp: [f32; 3], norm: i32, profile: Option<&WorkProfile>) -> f32 {
    let [r, g, b] = inp;
    match norm {
        NORM_LUMINANCE => match profile {
            Some(p) => profile_luminance(inp, p),
            None => (CAMERA_RGB_LUMINANCE[0] * r + CAMERA_RGB_LUMINANCE[1] * g)
                + CAMERA_RGB_LUMINANCE[2] * b,
        },
        NORM_MAX => crt::max(r, crt::max(g, b)),
        NORM_EUCLIDEAN => ((r * r + g * g) + b * b).sqrt(),
        NORM_SUM => (r + g) + b,
        NORM_POWER => {
            let rr = r * r;
            let gg = g * g;
            let bb = b * b;
            ((r * rr + g * gg) + b * bb) / ((rr + gg) + bb)
        }
        // NORM_AVERAGE (`apply_curve._omp_fn.0+0xc00`): the sum times the
        // `.rdata+0x1ec4` reciprocal, `* 0.33333334f`, then the gain.
        _ => ((r + g) + b) * ONE_THIRD,
    }
}

// ---------------------------------------------------------------------------
// per-pixel curve application
// ---------------------------------------------------------------------------

// Keep the original quantized port for ordinary histories. A following
// creative LUT can magnify single-bin jumps between the two engines.
#[inline]
fn point_sample<const SMOOTH:bool>(d:&Data,x:f32)->f32{
    let q=x*C65536;
    let i=clamp_lut(f2i(q));
    let a=d.table[i];
    if SMOOTH && i+1<TABLE_LEN && q>0. {a+(d.table[i+1]-a)*(q-i as f32)} else {a}
}

pub fn process_before_look(d:&Data,input:&[f32],profile:&WorkProfile,out:&mut [f32]){
    assert_eq!(d.exposure_fusion,0);
    let n=input.len()/4;
    if d.preserve_colors==NORM_NONE {
        apply_legacy_curve::<true>(input,out,n,1.,d);
    }else{
        apply_curve::<true>(input,out,n,d.preserve_colors,1.,d,Some(profile));
    }
}

/// `apply_legacy_curve` (`basecurve.c:988`, kernel RVA `0x1840`).
fn apply_legacy_curve<const SMOOTH:bool>(input: &[f32], out: &mut [f32], npixels: usize, mul: f32, d: &Data) {
    lx_par::par_bands_mut(&mut out[..npixels * 4], 4, 1_024, |k0, band| {
        for (i, px) in band.chunks_exact_mut(4).enumerate() {
            let o = (k0 + i) * 4;
            for c in 0..3 {
                let f = input[o + c] * mul;
                px[c] = if f < 1.0 {
                    crt::max(point_sample::<SMOOTH>(d,f), 0.0)
                } else {
                    crt::max(eval_exp(&d.unbounded_coeffs, f), 0.0)
                };
            }
            px[3] = input[o + 3];
        }
    });
}

/// `apply_curve` (`basecurve.c:1015`, kernel RVA `0x1a70`).
fn apply_curve<const SMOOTH:bool>(
    input: &[f32],
    out: &mut [f32],
    npixels: usize,
    preserve_colors: i32,
    mul: f32,
    d: &Data,
    profile: Option<&WorkProfile>,
) {
    lx_par::par_bands_mut(&mut out[..npixels * 4], 4, 1_024, |k0, band| {
        for (i, dst) in band.chunks_exact_mut(4).enumerate() {
            let o = (k0 + i) * 4;
            let px = [input[o], input[o + 1], input[o + 2]];
            let lum = mul * rgb_norm(px, preserve_colors, profile);
            let mut ratio = 1.0f32;
            if lum > 0.0 {
                let curve_lum = if lum < 1.0 {
                    point_sample::<SMOOTH>(d,lum)
                } else {
                    eval_exp(&d.unbounded_coeffs, lum)
                };
                ratio = mul * curve_lum / lum;
            }
            for c in 0..3 {
                dst[c] = crt::max(ratio * px[c], 0.0);
            }
            dst[3] = input[o + 3];
        }
    });
}

// ---------------------------------------------------------------------------
// exposure fusion
// ---------------------------------------------------------------------------

/// `dt_fast_expf` (`common/math.h:418`) in source order: `i1 + x*(i2 - i1)`,
/// truncated toward zero, floored at bit zero.
#[inline]
fn fast_expf(x: f32) -> f32 {
    let k = f2i(x * FAST_EXP_DELTA + FAST_EXP_I1);
    f32::from_bits(if k > 0 { k as u32 } else { 0 })
}

/// `exposure_increment` (`basecurve.c:565`). `-ffast-math` hoisted the constant
/// `(bias-1)*0.5` and reassociated the sum, giving
/// `exp2f((((bias-1)*0.5f)*N + e) * stops)`; `powf(2, x)` with a constant base
/// became `exp2f`. Sequence at `process_fusion+0x435`: `subss`, `mulss 0.5f`,
/// `mulss N`, `cvtsi2ss e`, `addss`, `mulss stops`, `call exp2f`.
#[inline]
fn exposure_increment(stops: f32, e: i32, fusion: i32, bias: f32) -> f32 {
    let offset = (bias - ONE) * HALF * (fusion as f32);
    crt::exp2((offset + (e as f32)) * stops)
}

/// `compute_features` (`basecurve.c:1049`), in source order.
fn compute_features(col: &mut [f32], npixels: usize) {
    lx_par::par_bands_mut(&mut col[..npixels * 4], 4, 1_024, |_, band| {
        for px in band.chunks_exact_mut(4) {
            let (r, g, b) = (px[0], px[1], px[2]);
            let max = crt::max(r, crt::max(g, b));
            let min = crt::min(r, crt::min(g, b));
            let sat = C0_1 + C0_1 * (max - min) / crt::max(C1E_4, max);

            let c = C0_54;
            let mut v = (r - c).abs();
            v = crt::max((g - c).abs(), v);
            v = crt::max((b - c).abs(), v);
            let var = HALF;
            let e = C0_2 + fast_expf(-v * v / (var * var));
            px[3] = sat * e;
        }
    });
}

/// Horizontal pass of the separable blur, one row. `tmp_row` is that row of the
/// zeroed scratch buffer. Input indices are the original absolute expressions.
fn blur_row_h(input: &[f32], tmp_row: &mut [f32], j: usize, wd: usize, w: &[f32; 5]) {
    let row = j * wd;
    for i in 0..2.min(wd) {
        for ii in 0..5 {
            let d = ii as i32 - 2;
            let src = (-((i as i32) + d)).max((i as i32) + d) as usize;
            let dst = 4 * i;
            let s = 4 * (row + src);
            for c in 0..4 {
                tmp_row[dst + c] += input[s + c] * w[ii];
            }
        }
    }
    for i in 2..wd.saturating_sub(2) {
        for ii in 0..5 {
            let d = ii as i32 - 2;
            let dst = 4 * i;
            let s = 4 * (((row + i) as i32 + d) as usize);
            for c in 0..4 {
                tmp_row[dst + c] += input[s + c] * w[ii];
            }
        }
    }
    for i in wd.saturating_sub(2)..wd {
        for ii in 0..5 {
            let d = ii as i32 - 2;
            let v = (i as i32) + d;
            let src = v.min(wd as i32 - (v - wd as i32 + 1)) as usize;
            let dst = 4 * i;
            let s = 4 * (row + src);
            for c in 0..4 {
                tmp_row[dst + c] += input[s + c] * w[ii];
            }
        }
    }
}

/// Vertical pass, one output row. Each row reads the completed horizontal
/// buffer and writes a disjoint output row. The five taps remain in source order.
fn blur_row_v(tmp: &[f32], output_row: &mut [f32], j: usize, wd: usize, ht: usize, w: &[f32; 5]) {
    for i in 0..wd {
        for c in 0..4 {
            let mut value = 0.0f32;
            let segments = [
                j < 2.min(ht),
                (2..ht.saturating_sub(2)).contains(&j),
                (ht.saturating_sub(2)..ht).contains(&j),
            ];
            for (segment, active) in segments.into_iter().enumerate() {
                if !active {
                    continue;
                }
                for jj in 0..5 {
                    let d = jj as i32 - 2;
                    let v = j as i32 + d;
                    let src = match segment {
                        0 => (-v).max(v) as usize,
                        1 => v as usize,
                        _ => v.min(ht as i32 - (v - ht as i32 + 1)) as usize,
                    };
                    value += tmp[4 * (src * wd + i) + c] * w[jj];
                }
            }
            output_row[4 * i + c] = value;
        }
    }
}

/// The separable [1,4,6,4,1]/16 blur (`basecurve.c:1076`, kernels RVA `0x2f70`
/// and `0x32a0`), with the source's absolute-coordinate mirror on both edges.
/// Rows of the horizontal pass are independent, then columns of the vertical
/// pass. The 5-tap sum inside a pixel stays in tap order.
fn gauss_blur(input: &[f32], output: &mut [f32], wd: usize, ht: usize) {
    if wd == 0 || ht == 0 {
        return;
    }
    let w = [C0_0625, C0_25, C0_375, C0_25, C0_0625];
    let mut tmp = vec![0.0f32; 4 * wd * ht];
    let row_floats = wd * 4;
    lx_par::par_bands_mut(&mut tmp, row_floats, 1, |j0, band| {
        for (r, tmp_row) in band.chunks_exact_mut(row_floats).enumerate() {
            blur_row_h(input, tmp_row, j0 + r, wd, &w);
        }
    });

    let row_floats = wd * 4;
    lx_par::par_bands_mut(&mut output[..row_floats * ht], row_floats, 1, |j0, band| {
        for (r, output_row) in band.chunks_exact_mut(row_floats).enumerate() {
            blur_row_v(&tmp, output_row, j0 + r, wd, ht, &w);
        }
    });
}

/// `gauss_expand` (`basecurve.c:1123`, kernel RVA `0x3670`): 4x the coarse
/// samples at even-even sites, zero elsewhere, then the same blur.
fn gauss_expand(input: &[f32], fine: &mut [f32], wd: usize, ht: usize) {
    let cw = (wd - 1) / 2 + 1;
    let row_floats = wd * 4;
    lx_par::par_bands_mut(&mut fine[..row_floats * ht], row_floats, 1, |j0, band| {
        for (r, row) in band.chunks_exact_mut(row_floats).enumerate() {
            let j = j0 + r;
            row.fill(0.0);
            if j % 2 == 0 {
                for i in (0..wd).step_by(2) {
                    let dst = 4 * i;
                    let s = 4 * ((j / 2) * cw + i / 2);
                    for c in 0..4 {
                        row[dst + c] = FOUR * input[s + c];
                    }
                }
            }
        }
    });
    // The DLL blurs through a scratch buffer, so the input must stay intact.
    let blurred = fine.to_vec();
    gauss_blur(&blurred, fine, wd, ht);
}

/// `gauss_reduce` (`basecurve.c:1147`): blur, take even samples, and optionally
/// hand back the Laplacian in `detail`.
fn gauss_reduce(input: &[f32], coarse: &mut [f32], detail: Option<&mut [f32]>, wd: usize, ht: usize) {
    let cw = (wd - 1) / 2 + 1;
    let ch = (ht - 1) / 2 + 1;
    let mut blurred = vec![0.0f32; 4 * wd * ht];
    gauss_blur(input, &mut blurred, wd, ht);
    let coarse_row_floats = cw * 4;
    lx_par::par_bands_mut(&mut coarse[..coarse_row_floats * ch], coarse_row_floats, 1, |j0, band| {
        for (r, row) in band.chunks_exact_mut(coarse_row_floats).enumerate() {
            let j = j0 + r;
            for i in 0..cw {
                let s = 4 * (2 * j * wd + 2 * i);
                row[4 * i..4 * i + 4].copy_from_slice(&blurred[s..s + 4]);
            }
        }
    });
    if let Some(detail) = detail {
        gauss_expand(coarse, detail, wd, ht);
        let row_floats = wd * 4;
        lx_par::par_bands_mut(&mut detail[..row_floats * ht], row_floats, 1, |j0, band| {
            for (r, dst_row) in band.chunks_exact_mut(row_floats).enumerate() {
                let start = (j0 + r) * row_floats;
                let src_row = &input[start..start + row_floats];
                for (dst, src) in dst_row.iter_mut().zip(src_row) {
                    *dst = *src - *dst;
                }
            }
        });
    }
}

/// `process_fusion` (`basecurve.c:1185`, RVA `0x19f0`). `out` doubles as the
/// module's scratch buffer, as in the source.
/// A named, owned snapshot of one exposure-fusion intermediate. The vectors use
/// the same RGBA layout as the working pyramid; dimensions are level dimensions.
#[derive(Clone, Debug)]
pub struct FusionTap {
    pub name: String,
    pub exposure: usize,
    pub level: usize,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<f32>,
}

/// Capture fusion intermediates for differential diagnosis. This deliberately
/// lives beside the normal implementation so taps observe the actual buffers.
pub fn process_fusion_tapped(
    d: &Data,
    input: &[f32],
    out: &mut [f32],
    wd: usize,
    ht: usize,
    scale: f32,
    iscale: f32,
    profile: Option<&WorkProfile>,
    taps: Option<&mut Vec<FusionTap>>,
) {
    let mut taps = taps;
    const MAX_LEVELS: usize = 8;
    let mut col: Vec<Vec<f32>> = vec![Vec::new(); MAX_LEVELS];
    let mut comb: Vec<Vec<f32>> = vec![Vec::new(); MAX_LEVELS];

    let rad = {
        let r = (C256 * scale / iscale).ceil() as i32;
        r.min(wd as i32)
    };
    let mut w = wd;
    let mut h = ht;
    let mut step = 1i32;
    let mut num_levels = MAX_LEVELS;
    for k in 0..MAX_LEVELS {
        col[k] = vec![0.0f32; 4 * w * h];
        comb[k] = vec![0.0f32; 4 * w * h];
        w = (w - 1) / 2 + 1;
        h = (h - 1) / 2 + 1;
        step *= 2;
        if step > rad || w < 4 || h < 4 {
            num_levels = k + 1;
            break;
        }
    }

    let npixels = wd * ht;
    for e in 0..=d.exposure_fusion {
        let mul = exposure_increment(d.exposure_stops, e, d.exposure_fusion, d.exposure_bias);
        if d.preserve_colors == NORM_NONE {
            apply_legacy_curve::<false>(input, &mut col[0], npixels, mul, d);
        } else {
            apply_curve::<false>(input, &mut col[0], npixels, d.preserve_colors, mul, d, profile);
        }

        compute_features(&mut col[0], npixels);
        if let Some(taps) = taps.as_deref_mut() { taps.push(FusionTap { name: "features".into(), exposure: e as usize, level: 0, width: wd, height: ht, pixels: col[0].clone() }); }

        // The unconditional first reduction targets col[1]; with a single level
        // that destination is NULL in the C and the module faults, so the port
        // simply skips it (no fixture reaches that case).
        if num_levels >= 2 {
            let (head, tail) = col.split_at_mut(1);
            gauss_reduce(&head[0], &mut tail[0], Some(out), wd, ht);
            if let Some(taps) = taps.as_deref_mut() { taps.push(FusionTap { name: "laplacian".into(), exposure: e as usize, level: 0, width: wd, height: ht, pixels: out[..npixels * 4].to_vec() }); }
        }
        // Weight times the Laplacian magnitude: `.1f + sqrtf(r^2 + g^2 + b^2)`
        // GCC uses two addition trees according to the oracle OpenMP partition.
        {
            let lap = &out[..npixels * 4];
            lx_par::par_bands_mut(&mut col[0][..npixels * 4], 4, 256, |k0, band| {
                for (i, px) in band.chunks_exact_mut(4).enumerate() {
                    let x = (k0 + i) * 4;
                    let pixel = k0 + i;
                    // GIMPLE process_fusion._omp_fn.0: packed groups of four
                    // use (r²+g²)+b²; only the first scalar tail lane uses r²+(g²+b²).
                    // Preserve the 32-way static partition of the fixture oracle
                    // independently of the Rust execution worker count.
                    let base = npixels / 32;
                    let extra = npixels % 32;
                    let long_end = (base + 1) * extra;
                    let (local, count) = if pixel < long_end {
                        (pixel % (base + 1), base + 1)
                    } else {
                        ((pixel - long_end) % base, base)
                    };
                    let r2 = lap[x] * lap[x];
                    let g2 = lap[x + 1] * lap[x + 1];
                    let b2 = lap[x + 2] * lap[x + 2];
                    let packed_end = (count - 1) / 4 * 4;
                    let l = if packed_end == 0 || local != packed_end {
                        (r2 + g2) + b2
                    } else {
                        r2 + (g2 + b2)
                    }.sqrt();
                    px[3] *= C0_1 + l;
                }
            });
            if let Some(taps) = taps.as_deref_mut() { taps.push(FusionTap { name: "weight".into(), exposure: e as usize, level: 0, width: wd, height: ht, pixels: col[0].clone() }); }
        }

        let (mut w, mut h) = (wd, ht);
        for k in 1..num_levels {
            let (head, tail) = col.split_at_mut(k);
            gauss_reduce(&head[k - 1], &mut tail[0], None, w, h);
            if let Some(taps) = taps.as_deref_mut() { taps.push(FusionTap { name: "gaussian".into(), exposure: e as usize, level: k, width: w, height: h, pixels: tail[0].clone() }); }
            w = (w - 1) / 2 + 1;
            h = (h - 1) / 2 + 1;
        }

        for k in (0..num_levels).rev() {
            let (mut w, mut h) = (wd, ht);
            for _ in 0..k {
                w = (w - 1) / 2 + 1;
                h = (h - 1) / 2 + 1;
            }
            if k != num_levels - 1 {
                gauss_expand(&col[k + 1], out, w, h);
            }
            let n = w * h;
            let coarsest = k == num_levels - 1;
            let src = &col[k][..n * 4];
            let expanded = &out[..n * 4];
            lx_par::par_bands_mut(&mut comb[k][..n * 4], 4, 256, |x0, band| {
                for (i, px) in band.chunks_exact_mut(4).enumerate() {
                    let q = (x0 + i) * 4;
                    let weight = src[q + 3];
                    if coarsest {
                        for c in 0..3 {
                            px[c] += weight * src[q + c];
                        }
                    } else {
                        for c in 0..3 {
                            px[c] += weight * (src[q + c] - expanded[q + c]);
                        }
                    }
                    px[3] += weight;
                }
            });
            if let Some(taps) = taps.as_deref_mut() { taps.push(FusionTap { name: "combined".into(), exposure: e as usize, level: k, width: w, height: h, pixels: comb[k][..n * 4].to_vec() }); }
        }
    }

    // Normalise and reconstruct coarse to fine.
    for k in (0..num_levels).rev() {
        let (mut w, mut h) = (wd, ht);
        for _ in 0..k {
            w = (w - 1) / 2 + 1;
            h = (h - 1) / 2 + 1;
        }
        let n = w * h;
        lx_par::par_bands_mut(&mut comb[k][..n * 4], 4, 256, |_, band| {
            for px in band.chunks_exact_mut(4) {
                if px[3] > C1E_8 {
                    for c in 0..3 {
                        px[c] /= px[3];
                    }
                }
            }
        });
        if k < num_levels - 1 {
            gauss_expand(&comb[k + 1], out, w, h);
            let expanded = &out[..n * 4];
            lx_par::par_bands_mut(&mut comb[k][..n * 4], 4, 256, |x0, band| {
                for (i, px) in band.chunks_exact_mut(4).enumerate() {
                    let q = (x0 + i) * 4;
                    for c in 0..3 {
                        px[c] += expanded[q + c];
                    }
                }
            });
        }
    }

    {
        let base = &comb[0][..npixels * 4];
        lx_par::par_bands_mut(&mut out[..npixels * 4], 4, 256, |k0, band| {
            for (i, px) in band.chunks_exact_mut(4).enumerate() {
                let q = (k0 + i) * 4;
                px[0] = crt::max(base[q], 0.0);
                px[1] = crt::max(base[q + 1], 0.0);
                px[2] = crt::max(base[q + 2], 0.0);
                px[3] = input[q + 3];
            }
        });
    }
}

/// Normal fusion entry point without diagnostic copies.
pub fn process_fusion(
    d: &Data, input: &[f32], out: &mut [f32], wd: usize, ht: usize,
    scale: f32, iscale: f32, profile: Option<&WorkProfile>,
) {
    process_fusion_tapped(d, input, out, wd, ht, scale, iscale, profile, None);
}

/// `process` (`basecurve.c:1381`, RVA `0x1830`).
pub fn process(
    d: &Data,
    input: &[f32],
    wd: usize,
    ht: usize,
    scale: f32,
    iscale: f32,
    profile: Option<&WorkProfile>,
    out: &mut [f32],
) {
    let npixels = wd * ht;
    if input.len() < 4 * npixels || out.len() < 4 * npixels {
        return;
    }
    if d.exposure_fusion != 0 {
        process_fusion(d, input, out, wd, ht, scale, iscale, profile);
    } else if d.preserve_colors == NORM_NONE {
        apply_legacy_curve::<false>(input, out, npixels, 1.0, d);
    } else {
        apply_curve::<false>(input, out, npixels, d.preserve_colors, 1.0, d, profile);
    }
}
