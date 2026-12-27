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

/// Port-local enum tags. Darktable history maps 0 to cubic, 1 to Catmull-Rom,
/// and 2 to monotone Hermite. Decode history explicitly.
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

/// Profile data for the working space. The default is the captured linear Rec.2020 profile.
/// `luminance` corresponds to row 1 of `matrix_in`. If `input_trc` is set, each
/// channel is linearized by its sampled LUT (with the provided power fit above 1).
/// A negative first sample marks a linear channel. Output TRCs use the same convention.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkProfile {
    pub luminance: [f32; 3],
    pub matrix_in: [[f32; 3]; 3],
    pub matrix_out: [[f32; 3]; 3],
    pub input_trc: Option<[Vec<f32>; 3]>,
    pub trc_unbounded: [[f32; 3]; 3],
    pub output_trc: Option<[Vec<f32>; 3]>,
    pub output_trc_unbounded: [[f32; 3]; 3],
}
impl Default for WorkProfile {
    fn default() -> Self {
        Self {
            // darktable's linear Rec.2020 work profile is an LCMS-built ICC profile: Rec.2020 primaries with a D65
            // white, colorants Bradford-adapted to the D50 PCS and captured in p463. matrix_in is RGB -> XYZ(D50);
            // dt_ioppr_get_rgb_matrix_luminance uses its row 1. (The textbook D65 row 0.2627/0.6780/0.0593 is wrong
            // here.) matrix_out is its inverse.
            luminance: [0.27904054522514343, 0.6753473281860352, 0.04561210051178932],
            matrix_in: [[0.6734747886657715, 0.16567546129226685, 0.12504972517490387], [0.27904054522514343, 0.6753473281860352, 0.04561210051178932], [-0.0019327097106724977, 0.029981441795825958, 0.7968512773513794]],
            matrix_out: [[1.6472502946853638, -0.3936258554458618, -0.2359713762998581], [-0.682616651058197, 1.6476095914840698, 0.01281304843723774], [0.029678674414753914, -0.06294584274291992, 1.2538849115371704]],
            input_trc: None,
            trc_unbounded: [[1.0, 1.0, 1.0]; 3],
            output_trc: None,
            output_trc_unbounded: [[1.0; 3]; 3],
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
    let inv_x0 = 1.0 / x0;
    let inv_y0 = 1.0 / y0;
    let mut g = 0.0f32;
    let mut cnt = 0;
    for k in 0..3 {
        let yy = y[k] * inv_y0;
        let xx = x[k] * inv_x0;
        if yy > 0.0 && xx > 0.0 {
            let term = yy.ln() / xx.ln();
            // The shipped unrolled fit assigns the first term directly, preserving -0.
            g = if k == 0 { term } else { g + term };
            cnt += 1;
        }
    }
    if cnt > 0 {
        g *= 1.0 / (cnt as f32);
    } else {
        g = 1.0;
    }
    [inv_x0, y0, g]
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
        lower[i] = (h0 as f64 * (1.0 / 6.0)) as f32;
        diag[i] = ((x[i + 1] - x[i - 1]) as f64 * (1.0 / 3.0)) as f32;
        upper[i] = (h1 as f64 * (1.0 / 6.0)) as f32;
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
    let mut m = vec![0.0; n + 1];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        m[i] = (d[i - 1] + d[i]) * 0.5;
    }
    for i in 0..n {
        if d[i].abs() < 2.0 * f32::MIN_POSITIVE {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let a = m[i] / d[i];
            let b = m[i + 1] / d[i];
            let tau = a * a + b * b;
            if tau > 9.0 {
                let q = 3.0 * d[i];
                m[i] = q * a / tau.sqrt();
                m[i + 1] = q * b / tau.sqrt();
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
    // The shipped curve_tools TU evaluates the cubic in f64 and factors
    // the Hermite weighted sum into endpoint and tangent contributions.
    if ty == CurveType::CubicSpline {
        let slope = ((y[i + 1] - y[i]) / h) as f64;
        let h = h as f64;
        let dx = dx as f64;
        let bend = h * (t[i] as f64 * (1.0 / 3.0) + t[i + 1] as f64 * (1.0 / 6.0));
        let cubic = (t[i + 1] - t[i]) as f64 * (1.0 / 6.0) / h;
        (y[i] as f64 + dx * ((dx * cubic + 0.5 * t[i] as f64) * dx - bend + slope)) as f32
    } else {
        let u = dx / h;
        let u2 = u * u;
        let u3 = u * u2;
        let h00 = (2.0 * u3 as f64 - 3.0 * u2 as f64 + 1.0) as f32;
        let h10 = (u3 as f64 + u as f64 - 2.0 * u2 as f64) as f32;
        let h01 = (3.0 * u2 as f64 - 2.0 * u3 as f64) as f32;
        let h11 = u3 - u2;
        h * (t[i] * h10 + t[i + 1] * h11) + (y[i] * h00 + y[i + 1] * h01)
    }
}
fn make_curve(p: &Params, ch: usize, profile: Option<&WorkProfile>) -> LutCurve {
    let n = (p.curve_num_nodes[ch] as usize).clamp(2, MAX_NODES);
    let mut x: Vec<f32> = (0..n).map(|i| p.curve_nodes[ch][i].x).collect();
    let mut y: Vec<f32> = (0..n).map(|i| p.curve_nodes[ch][i].y).collect();
    if let Some(profile) = profile.filter(|_| p.compensate_middle_grey) {
        for v in &mut x { *v = uncompensate_middle_grey(*v, profile); }
        for v in &mut y { *v = uncompensate_middle_grey(*v, profile); }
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
    let first_y = (y[0] * out_max) as i32 as u16 as i32;
    let last_x = (x[n - 1] * (LUT_SIZE as f32 - 1.0)) as i32;
    let last_y = (y[n - 1] * out_max) as i32 as u16 as i32;
    let (min_y, max_y) = (0i32, out_max as i32);
    lx_par::par_bands_mut(&mut table, 1, 2_048, |first, band| for (i, value) in band.iter_mut().enumerate() {
        let i = first + i;
        let s = if (i as i32) < first_x {
            first_y
        } else if (i as i32) > last_x {
            last_y
        } else {
            let v = ((interpolate(&x, &y, &tan, ty, i as f32 * res) * out_max) as f64 + 0.5) as i32;
            v.clamp(min_y, max_y)
        };
        *value = s as f32 * (1.0 / 65536.0);
    });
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
    let fy = (100.0 * v + 16.0) * (1.0 / 116.0);
    let f = if fy > 0.20689655172413796 { fy * (fy * fy) } else { (116.0 * fy - 16.0) * 0.0011070563923567533 };
    let xyz = [0.9642 * f, f, 0.8249 * f];
    let r = (p.matrix_out[0][0] * xyz[0] + p.matrix_out[0][1] * xyz[1]) + p.matrix_out[0][2] * xyz[2];
    match &p.output_trc {
        Some(luts) => apply_trc(r, &luts[0], p.output_trc_unbounded[0]),
        None => r,
    }
}
#[inline]
fn apply(c: &LutCurve, x: f32) -> f32 {
    if x < 1.0 / c.exp[0] {
        c.table[((x * 65536.0) as i32).clamp(0, 65535) as usize]
    } else {
        eval_exp(c.exp, x)
    }
}
fn apply_trc(v: f32, lut: &[f32], coeff: [f32; 3]) -> f32 {
    if lut[0] < 0.0 { return v; }
    if v >= 1.0 { return eval_exp(coeff, v); }
    let ft = (v * (lut.len() - 1) as f32).clamp(0.0, (lut.len() - 1) as f32);
    let t = (ft as usize).min(lut.len() - 2);
    // GCC reassociates 1 - (ft - t) as t + (1 - ft).
    lut[t] * (t as f32 + (1.0 - ft)) + lut[t + 1] * (ft - t as f32)
}
fn profile_luminance(rgb: &[f32], p: &WorkProfile) -> f32 {
    let mut lin = [rgb[0], rgb[1], rgb[2]];
    if let Some(luts) = &p.input_trc {
        for c in 0..3 { lin[c] = apply_trc(rgb[c], &luts[c], p.trc_unbounded[c]); }
    }
    p.matrix_in[1][0] * lin[0] + p.matrix_in[1][1] * lin[1] + p.matrix_in[1][2] * lin[2]
}
fn norm(rgb: &[f32], mode: PreserveColors, profile: Option<&WorkProfile>) -> f32 {
    match mode {
        PreserveColors::Luminance => match profile {
            Some(p) => profile_luminance(rgb, p),
            None => rgb[0] * 0.2225045 + rgb[1] * 0.7168786 + rgb[2] * 0.0606169,
        },
        PreserveColors::Max => rgb[0].max(rgb[1]).max(rgb[2]),
        PreserveColors::Average => (rgb[0] + rgb[1] + rgb[2]) * (1.0 / 3.0),
        PreserveColors::Sum => rgb[0] + rgb[1] + rgb[2],
        PreserveColors::Norm => (rgb[0] * rgb[0] + rgb[1] * rgb[1] + rgb[2] * rgb[2]).sqrt(),
        PreserveColors::Power => {
            let r = rgb[0] * rgb[0];
            let g = rgb[1] * rgb[1];
            let b = rgb[2] * rgb[2];
            (rgb[0] * r + rgb[1] * g + rgb[2] * b) / (r + g + b)
        }
        PreserveColors::None => (rgb[0] + rgb[1] + rgb[2]) * (1.0 / 3.0),
    }
}

/// One channel's committed LUT. `table` is 65536 samples; `exp` is the unbounded fit.
pub struct CurveSample {
    pub table: Vec<f32>,
    pub exp: [f32; 3],
}

/// The three channel LUTs `process` builds. The GPU twin uploads these and does the lookup.
pub fn commit_curves(p: &Params) -> [CurveSample; 3] {
    commit_curves_with_profile(p, Some(&WorkProfile::default()))
}

pub fn commit_curves_with_profile(p: &Params, profile: Option<&WorkProfile>) -> [CurveSample; 3] {
    [0, 1, 2].map(|ch| {
        let curve = make_curve(p, ch, profile);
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
    process_with_profile(input, w, h, params, Some(work_profile))
}

/// Process with an optional working profile, as in darktable?s pixelpipe.
pub fn process_with_profile(
    input: &[f32],
    w: usize,
    h: usize,
    params: &Params,
    work_profile: Option<&WorkProfile>,
) -> Vec<f32> {
    if input.len() != w.saturating_mul(h).saturating_mul(4) {
        return Vec::new();
    }
    let mut out = vec![0.0; input.len()];
    process_into_with_profile(input, &mut out, w, h, params, work_profile);
    out
}

/// Same maths as [`process`], writing into a caller-owned buffer.
pub fn process_into(
    input: &[f32],
    out: &mut [f32],
    w: usize,
    h: usize,
    params: &Params,
    work_profile: &WorkProfile,
) {
    process_into_with_profile(input, out, w, h, params, Some(work_profile));
}

fn process_into_with_profile(
    input: &[f32],
    out: &mut [f32],
    w: usize,
    h: usize,
    params: &Params,
    work_profile: Option<&WorkProfile>,
) {
    if input.len() != w.saturating_mul(h).saturating_mul(4) || out.len() != input.len() {
        return;
    }
    // Only the manual mode reads the second and third curve.
    let curve = |ch| match params.curve_autoscale {
        Autoscale::AutomaticRgb if ch > 0 => LutCurve { table: Vec::new(), exp: [0.0; 3] },
        _ => make_curve(params, ch, work_profile),
    };
    let curves = [curve(0), curve(1), curve(2)];
    lx_par::par_bands_mut(out, 4, 1_024, |i0, band| {
        process_band(input, i0, band, params, work_profile, &curves)
    });
}

fn process_band(
    input: &[f32],
    i0: usize,
    band: &mut [f32],
    params: &Params,
    work_profile: Option<&WorkProfile>,
    curves: &[LutCurve; 3],
) {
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
}

#[cfg(test)]
mod thread_invariance_tests {
    use super::*;

    #[test]
    fn serial_and_banded_processing_are_bit_exact() {
        // More than lx-par's 1,024-pixel threshold; awkward dimensions also
        // ensure the final partial band uses global input coordinates.
        let (w, h) = (1_037, 3);
        let input: Vec<f32> = (0..w * h).flat_map(|i| {
            let x = i as f32;
            [x * 0.0031, x * 0.0017 + 0.05, x * 0.0009 + 0.1, (i % 17) as f32 / 17.0]
        }).collect();
        let mut params = Params::default();
        params.preserve_colors = PreserveColors::Average;
        let profile = WorkProfile::default();
        let curves = [
            make_curve(&params, 0, Some(&profile)),
            make_curve(&params, 1, Some(&profile)),
            make_curve(&params, 2, Some(&profile)),
        ];
        let mut serial = vec![0.0; input.len()];
        process_band(&input, 0, &mut serial, &params, Some(&profile), &curves);
        let banded = process(&input, w, h, &params, &profile);
        assert_eq!(
            serial.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            banded.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            "serial and banded output differ (lx-par workers: {})",
            kernel_threads(),
        );
    }
}
