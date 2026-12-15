//! CPU port of darktable 5.6.2 `rgbcurve` processing (GPL-3.0-or-later).
//! Curve types follow `common/curve_tools.c`. Pixels are independent; `lx_par`
//! chunks them after the curves are built. `LX_THREADS=1` is the single loop.

pub use lx_par::threads as kernel_threads;

pub const MODULE_VERSION: u32 = 1;
pub const MAX_NODES: usize = 20;
pub const LUT_SIZE: usize = 65_536;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Node {
    pub x: f32,
    pub y: f32,
}

/// darktable `curve_type`: 0 Catmull-Rom, 1 monotone Hermite, 2 cubic spline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum CurveType {
    Centripetal = 0,
    MonotoneHermite = 1,
    CubicSpline = 2,
}
impl Default for CurveType {
    fn default() -> Self {
        Self::MonotoneHermite
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Autoscale {
    AutomaticRgb = 0,
    ManualRgb = 1,
}
impl Default for Autoscale {
    fn default() -> Self {
        Self::AutomaticRgb
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum PreserveColors {
    None = 0,
    Luminance = 1,
    Max = 2,
    Average = 3,
    Sum = 4,
    Norm = 5,
    Power = 6,
}
impl Default for PreserveColors {
    fn default() -> Self {
        Self::Luminance
    }
}

/// Mirrors `dt_iop_rgbcurve_params_t`; arrays retain all 20 serialized anchor slots.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub curve_nodes: [[Node; MAX_NODES]; 3],
    pub curve_num_nodes: [i32; 3],
    pub curve_type: [CurveType; 3],
    pub curve_autoscale: Autoscale,
    pub compensate_middle_grey: bool,
    pub preserve_colors: PreserveColors,
}
impl Default for Params {
    fn default() -> Self {
        let mut p = Self {
            curve_nodes: [[Node::default(); MAX_NODES]; 3],
            curve_num_nodes: [2; 3],
            curve_type: [CurveType::default(); 3],
            curve_autoscale: Autoscale::default(),
            compensate_middle_grey: false,
            preserve_colors: PreserveColors::default(),
        };
        for ch in 0..3 {
            p.curve_nodes[ch][1] = Node { x: 1.0, y: 1.0 };
        }
        p
    }
}

/// Profile data for the linear Rec.2020 working space.
/// `luminance` corresponds to row 1 of `matrix_in`. If `input_trc` is set, each
/// channel is linearized by its 65536-sample LUT (with the provided power fit above 1).
#[derive(Clone, Debug, PartialEq)]
pub struct WorkProfile {
    pub luminance: [f32; 3],
    pub matrix_in: [[f32; 3]; 3],
    pub matrix_out: [[f32; 3]; 3],
    pub input_trc: Option<[Vec<f32>; 3]>,
    pub trc_unbounded: [[f32; 3]; 3],
}
impl Default for WorkProfile {
    fn default() -> Self {
        Self {
            // darktable's linear Rec.2020 work profile is an LCMS-built ICC profile: Rec.2020 primaries with a D65
            // white, colorants Bradford-adapted to the D50 PCS and stored as s15.16. matrix_in is RGB -> XYZ(D50);
            // dt_ioppr_get_rgb_matrix_luminance uses its row 1. (The textbook D65 row 0.2627/0.6780/0.0593 is wrong
            // here.) matrix_out is its inverse.
            luminance: [0.279037476, 0.675338745, 0.0456085205],
            matrix_in: [[0.673477173, 0.165664673, 0.125045776], [0.279037476, 0.675338745, 0.0456085205], [-0.00193786621, 0.0299835205, 0.796844482]],
            matrix_out: [[1.64722973, -0.393599073, -0.235965302], [-0.682610016, 1.64761775, 0.0128156642], [0.0296910662, -0.0629534673, 1.25389395]],
            input_trc: None,
            trc_unbounded: [[1.0, 1.0, 1.0]; 3],
        }
    }
}

#[derive(Clone)]
struct LutCurve {
    table: Vec<f32>,
    exp: [f32; 3],
}

fn estimate_exp(x: &[f32; 4], y: &[f32; 4]) -> [f32; 3] {
    let x0 = x[3];
    let y0 = y[3];
    let mut g = 0.0f32;
    let mut cnt = 0;
    for k in 0..3 {
        let yy = y[k] / y0;
        let xx = x[k] / x0;
        if yy > 0.0 && xx > 0.0 {
            g += (y[k] / y0).ln() / (x[k] / x0).ln();
            cnt += 1;
        }
    }
    if cnt > 0 {
        g *= 1.0 / (cnt as f32);
    } else {
        g = 1.0;
    }
    [1.0 / x0, y0, g]
}
#[inline]
fn eval_exp(c: [f32; 3], x: f32) -> f32 {
    c[1] * (x * c[0]).powf(c[2])
}

fn spline_second(x: &[f32], y: &[f32]) -> Vec<f32> {
    let n = x.len();
    if n == 2 {
        return vec![0.0, 0.0];
    }
    // darktable's tridiagonal solver for cubic spline with zero second derivatives at ends.
    let mut lower = vec![0.0; n];
    let mut diag = vec![0.0; n];
    let mut upper = vec![0.0; n];
    let mut rhs = vec![0.0; n];
    diag[0] = 1.0;
    diag[n - 1] = 1.0;
    for i in 1..n - 1 {
        let h0 = x[i] - x[i - 1];
        let h1 = x[i + 1] - x[i];
        lower[i] = h0 / 6.0;
        diag[i] = (h0 + h1) / 3.0;
        upper[i] = h1 / 6.0;
        rhs[i] = (y[i + 1] - y[i]) / h1 - (y[i] - y[i - 1]) / h0;
    }
    for i in 1..n {
        let m = lower[i] / diag[i - 1];
        diag[i] -= m * upper[i - 1];
        rhs[i] -= m * rhs[i - 1];
    }
    let mut r = vec![0.0; n];
    r[n - 1] = rhs[n - 1] / diag[n - 1];
    for i in (0..n - 1).rev() {
        r[i] = (rhs[i] - upper[i] * r[i + 1]) / diag[i];
    }
    r
}
fn tangents(x: &[f32], y: &[f32], ty: CurveType) -> Vec<f32> {
    let n = x.len();
    if ty == CurveType::CubicSpline {
        return spline_second(x, y);
    }
    let mut d = vec![0.0; n];
    for i in 0..n - 1 {
        d[i] = (y[i + 1] - y[i]) / (x[i + 1] - x[i]);
    }
    d[n - 1] = d[n - 2];
    if ty == CurveType::Centripetal {
        let mut m = vec![0.0; n];
        m[0] = d[0];
        for i in 1..n - 1 {
            m[i] = (y[i + 1] - y[i - 1]) / (x[i + 1] - x[i - 1]);
        }
        m[n - 1] = d[n - 2];
        return m;
    }
    let mut m = vec![0.0; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        m[i] = (d[i - 1] + d[i]) * 0.5;
    }
    for i in 0..n - 1 {
        if d[i].abs() < 1e-6 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let a = m[i] / d[i];
            let b = m[i + 1] / d[i];
            let tau = a * a + b * b;
            if tau > 9.0 {
                let q = 3.0 / tau.sqrt();
                m[i] = q * a * d[i];
                m[i + 1] = q * b * d[i];
            }
        }
    }
    m
}
fn interpolate(x: &[f32], y: &[f32], t: &[f32], ty: CurveType, v: f32) -> f32 {
    let n = x.len();
    let mut i = n - 2;
    for j in 0..n - 1 {
        if v < x[j + 1] {
            i = j;
            break;
        }
    }
    let h = x[i + 1] - x[i];
    let dx = v - x[i];
    if ty == CurveType::CubicSpline {
        y[i] + dx
            * ((y[i + 1] - y[i]) / h - (t[i + 1] / 6.0 + t[i] / 3.0) * h
                + dx * (0.5 * t[i] + dx * ((t[i + 1] - t[i]) / (6.0 * h))))
    } else {
        let u = dx / h;
        let u2 = u * u;
        let u3 = u * u2;
        let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
        let h10 = u3 - 2.0 * u2 + u;
        let h01 = -2.0 * u3 + 3.0 * u2;
        let h11 = u3 - u2;
        h00 * y[i] + h10 * h * t[i] + h01 * y[i + 1] + h11 * h * t[i + 1]
    }
}
fn make_curve(p: &Params, ch: usize) -> LutCurve {
    let n = (p.curve_num_nodes[ch] as usize).clamp(2, MAX_NODES);
    let mut x: Vec<f32> = (0..n).map(|i| p.curve_nodes[ch][i].x).collect();
    let mut y: Vec<f32> = (0..n).map(|i| p.curve_nodes[ch][i].y).collect();
    if p.compensate_middle_grey {
        let profile = WorkProfile::default();
        for v in &mut x { *v = uncompensate_middle_grey(*v, &profile); }
        for v in &mut y { *v = uncompensate_middle_grey(*v, &profile); }
    }
    let ty = p.curve_type[ch];
    let tan = tangents(&x, &y, ty);
    // darktable CurveDataSample + dt_draw_curve_smaple_values (curve_tools.c, gui/draw.h): x is sampled at
    // i / (res - 1); y is quantised to int(curve * 65535 + 0.5), clamped to the box; first/last points are integer
    // truncations; the table value is sample / 65536 (not 65535), so even the identity curve shifts slightly.
    let mut table = vec![0.0; LUT_SIZE];
    let res = 1.0f32 / (LUT_SIZE as f32 - 1.0);
    let out_max = 65535.0f32;
    let first_x = (x[0] * (LUT_SIZE as f32 - 1.0)) as i32;
    let first_y = (y[0] * out_max) as i32;
    let last_x = (x[n - 1] * (LUT_SIZE as f32 - 1.0)) as i32;
    let last_y = (y[n - 1] * out_max) as i32;
    let (min_y, max_y) = (0i32, out_max as i32);
    for i in 0..LUT_SIZE {
        let s = if (i as i32) < first_x {
            first_y
        } else if (i as i32) > last_x {
            last_y
        } else {
            let v = (interpolate(&x, &y, &tan, ty, i as f32 * res) * out_max + 0.5) as i32;
            v.clamp(min_y, max_y)
        };
        table[i] = s as f32 * (1.0 / 65536.0);
    }
    let xm = x[n - 1];
    let xx = [0.7 * xm, 0.8 * xm, 0.9 * xm, xm];
    let yy = xx.map(|v| {
        let idx = ((v * 65536.0) as i32).clamp(0, 65535) as usize;
        table[idx]
    });
    LutCurve {
        table,
        exp: estimate_exp(&xx, &yy),
    }
}
// darktable's middle-grey scale uses the Rec.2020 RGB -> XYZ -> Lab L* transfer.
fn uncompensate_middle_grey(v: f32, p: &WorkProfile) -> f32 {
    // dt_Lab_to_XYZ followed by the profile's XYZ D50 -> RGB matrix.
    let fy = (100.0 * v + 16.0) / 116.0;
    let f = |t: f32| if t.powi(3) > 216.0 / 24389.0 { t.powi(3) } else { (116.0 * t - 16.0) / (24389.0 / 27.0) };
    let xyz = [0.9642 * f(fy), f(fy), 0.8251 * f(fy)];
    p.matrix_out[0][0] * xyz[0] + p.matrix_out[0][1] * xyz[1] + p.matrix_out[0][2] * xyz[2]
}
#[inline]
fn apply(c: &LutCurve, x: f32) -> f32 {
    if x < 1.0 / c.exp[0] {
        c.table[((x * 65536.0) as i32).clamp(0, 65535) as usize]
    } else {
        eval_exp(c.exp, x)
    }
}
fn profile_luminance(rgb: &[f32], p: &WorkProfile) -> f32 {
    let mut lin = [rgb[0], rgb[1], rgb[2]];
    if let Some(luts) = &p.input_trc {
        for c in 0..3 {
            lin[c] = if rgb[c] < 1.0 {
                let i = ((rgb[c] * 65535.0) as i32).clamp(0, 65535) as usize;
                luts[c][i]
            } else {
                eval_exp(p.trc_unbounded[c], rgb[c])
            };
        }
    }
    p.matrix_in[1][0] * lin[0] + p.matrix_in[1][1] * lin[1] + p.matrix_in[1][2] * lin[2]
}
fn norm(rgb: &[f32], mode: PreserveColors, profile: &WorkProfile) -> f32 {
    match mode {
        PreserveColors::Luminance => profile_luminance(rgb, profile),
        PreserveColors::Max => rgb[0].max(rgb[1]).max(rgb[2]),
        PreserveColors::Average => (rgb[0] + rgb[1] + rgb[2]) / 3.0,
        PreserveColors::Sum => rgb[0] + rgb[1] + rgb[2],
        PreserveColors::Norm => (rgb[0] * rgb[0] + rgb[1] * rgb[1] + rgb[2] * rgb[2]).sqrt(),
        PreserveColors::Power => {
            let r = rgb[0] * rgb[0];
            let g = rgb[1] * rgb[1];
            let b = rgb[2] * rgb[2];
            (rgb[0] * r + rgb[1] * g + rgb[2] * b) / (r + g + b)
        }
        PreserveColors::None => (rgb[0] + rgb[1] + rgb[2]) / 3.0,
    }
}

/// One channel's committed LUT. `table` is 65536 samples; `exp` is the unbounded fit.
pub struct CurveSample {
    pub table: Vec<f32>,
    pub exp: [f32; 3],
}

/// The three channel LUTs `process` builds. The GPU twin uploads these and does the lookup.
pub fn commit_curves(p: &Params) -> [CurveSample; 3] {
    [0, 1, 2].map(|ch| {
        let curve = make_curve(p, ch);
        CurveSample { table: curve.table, exp: curve.exp }
    })
}

/// `commit_params` equivalent followed by the per-pixel CPU `process` path.
/// `input.len()` must be `w*h*4`; malformed lengths return an empty vector.
pub fn process(
    input: &[f32],
    w: usize,
    h: usize,
    params: &Params,
    work_profile: &WorkProfile,
) -> Vec<f32> {
    if input.len() != w.saturating_mul(h).saturating_mul(4) {
        return Vec::new();
    }
    let curves = [
        make_curve(params, 0),
        make_curve(params, 1),
        make_curve(params, 2),
    ];
    let mut out = vec![0.0; input.len()];
    lx_par::par_bands_mut(&mut out, 4, 1_024, |i0, band| {
        for (i, dst) in band.chunks_exact_mut(4).enumerate() {
            let src = &input[(i0 + i) * 4..(i0 + i) * 4 + 4];
            match params.curve_autoscale {
                Autoscale::ManualRgb => {
                    for c in 0..3 {
                        dst[c] = apply(&curves[c], src[c]);
                    }
                }
                Autoscale::AutomaticRgb if params.preserve_colors == PreserveColors::None => {
                    for c in 0..3 {
                        dst[c] = apply(&curves[0], src[c]);
                    }
                }
                Autoscale::AutomaticRgb => {
                    let lum = norm(src, params.preserve_colors, work_profile);
                    let mut ratio = 1.0;
                    if lum > 0.0 {
                        ratio = apply(&curves[0], lum) / lum;
                    }
                    for c in 0..3 {
                        dst[c] = ratio * src[c];
                    }
                }
            }
            dst[3] = src[3];
        }
    });
    out
}
