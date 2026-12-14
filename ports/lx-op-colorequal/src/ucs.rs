//! darktable UCS 22 conversions used by colorequal (`colorspaces_inline_conversions.h:1274-1428`,
//! `darktable_ucs_22_helpers.h`). Scalar f32, source association order. `powf` / `expf` /
//! `atan2f` / `sinf` / `cosf` / `tanf` are UCRT.

use crate::crt::{self, clampf, gmax, gmin, DT_2PI_F, FLT_MIN, LUT_ELEM, M_PI_F, NORM_MIN};

const L_RANGE: f32 = 2.098883786377;
const L_LIMIT: f32 = 2.09885;
const CHROMA_SCALE: f32 = 15.932993652962535;
const L_EXP: f32 = 0.6523997524738018;
const M_EXP: f32 = 0.6007557017508491;
const M_INV: f32 = 0.8322850678616855;
const Y_EXP: f32 = 0.631651345306265;
const Y_OFF: f32 = 1.12426773749357;
const Y_INV: f32 = 1.5831518565279648;
const HK: f32 = 1.33654221029386;

pub fn y_to_l(y: f32) -> f32 {
    let y_hat = crt::pow(y, Y_EXP);
    L_RANGE * y_hat / (y_hat + Y_OFF)
}

fn l_to_y(l: f32) -> f32 {
    crt::pow(Y_OFF * l / (L_RANGE - l), Y_INV)
}

/// `dt_D65_XYZ_to_xyY`. XYZ is max'd with zero (`_mm_max_ps` against a zero vector:
/// a NaN lane becomes 0). The sum is `(X+Y)+Z`.
pub fn xyz_to_xyy(xyz: [f32; 3]) -> [f32; 3] {
    let x = xyz[0].max(0.0);
    let y = xyz[1].max(0.0);
    let z = xyz[2].max(0.0);
    let sum = (x + y) + z;
    let d65x = 0.31271f64 as f32;
    let d65y = 0.32902f64 as f32;
    if sum > 0.0 {
        [x / sum, y / sum, y]
    } else {
        [d65x, d65y, y]
    }
}

fn safe_div(v: f32) -> f32 {
    if v >= 0.0 { gmax(FLT_MIN, v) } else { gmin(-FLT_MIN, v) }
}

/// `xyY_to_dt_UCS_UV`. Returns UV'.
pub fn xyy_to_uv(xyy: [f32; 3]) -> [f32; 2] {
    let x_factors = [-0.783941002840055, 0.745273540913283, 0.318707282433486];
    let y_factors = [0.277512987809202, -0.205375866083878, 2.16743692732158];
    let offsets = [0.153836578598858, -0.165478376301988, 0.291320554395942];
    let mut uvd = [0.0f32; 3];
    for c in 0..3 {
        uvd[c] = (x_factors[c] * xyy[0] + y_factors[c] * xyy[1]) + offsets[c];
    }
    let div = safe_div(uvd[2]);
    uvd[0] /= div;
    uvd[1] /= div;
    let factors = [1.39656225667, 1.4513954287];
    let half = [1.49217352929, 1.52488637914];
    let mut uv_star = [0.0f32; 2];
    for c in 0..2 {
        uv_star[c] = factors[c] * uvd[c] / (uvd[c].abs() + half[c]);
    }
    [
        -1.124983854323892 * uv_star[0] - 0.980483721769325 * uv_star[1],
        1.86323315098672 * uv_star[0] + 1.971853092390862 * uv_star[1],
    ]
}

/// `dt_UCS_LUV_to_JCH`. JCH = (J, C, h).
pub fn luv_to_jch(l_star: f32, l_white: f32, uv: [f32; 2]) -> [f32; 3] {
    let m2 = uv[0] * uv[0] + uv[1] * uv[1];
    let j = l_star / l_white;
    let c = ((CHROMA_SCALE * crt::pow(l_star, L_EXP)) * crt::pow(m2, M_EXP)) / l_white;
    let h = crt::atan2(uv[1], uv[0]);
    [j, c, h]
}

pub fn jch_to_hsb(jch: [f32; 3]) -> [f32; 3] {
    let b = jch[0] * (crt::pow(jch[1], HK) + 1.0);
    let s = if b > 0.0 { jch[1] / b } else { 0.0 };
    [jch[2], s, b]
}

pub fn hsb_to_jch(hsb: [f32; 3]) -> [f32; 3] {
    let c = hsb[1] * hsb[2];
    let j = hsb[2] / (crt::pow(c, HK) + 1.0);
    [j, c, hsb[0]]
}

fn jch_to_xyy(jch: [f32; 3], l_white: f32) -> [f32; 3] {
    let l_star = clampf(jch[0] * l_white, 0.0, L_LIMIT);
    // `-ffast-math` rewrites `x / (scale * pow)` as `(x * (1/scale)) / pow`.
    let m = if l_star != 0.0 {
        let pow_l = crt::pow(l_star, L_EXP);
        crt::pow(((jch[1] * l_white) * (1.0 / CHROMA_SCALE)) / pow_l, M_INV)
    } else {
        0.0
    };
    let u = m * crt::cos(jch[2]);
    let v = m * crt::sin(jch[2]);
    let uv_star = [
        -5.037522385190711 * u - 2.504856328185843 * v,
        4.760029407436461 * u + 2.874012963239247 * v,
    ];
    let factors = [1.39656225667, 1.4513954287];
    let half = [1.49217352929, 1.52488637914];
    let mut uv = [0.0f32; 2];
    for c in 0..2 {
        uv[c] = -half[c] * uv_star[c] / (uv_star[c].abs() - factors[c]);
    }
    let u_factors = [0.167171472114775, -0.150959086409163, 0.940254742367256];
    let v_factors = [0.141299802443708, -0.155185060382272, 1.0];
    let offsets = [-0.00801531300850582, -0.00843312433578007, -0.0256325967652889];
    let mut xyd = [0.0f32; 3];
    for c in 0..3 {
        xyd[c] = (u_factors[c] * uv[0] + v_factors[c] * uv[1]) + offsets[c];
    }
    let div = safe_div(xyd[2]);
    [xyd[0] / div, xyd[1] / div, l_to_y(l_star)]
}

pub fn xyy_to_xyz(xyy: [f32; 3]) -> [f32; 3] {
    let bad = xyy[1] == 0.0;
    if bad {
        [0.0, 0.0, 0.0]
    } else {
        [
            xyy[2] * xyy[0] / xyy[1],
            xyy[2],
            // `-ffast-math` rewrites `1 - x - y` as `1 - (x + y)`.
            xyy[2] * (1.0 - (xyy[0] + xyy[1])) / xyy[1],
        ]
    }
}

pub fn hsb_to_xyz(hsb: [f32; 3], l_white: f32) -> [f32; 3] {
    xyy_to_xyz(jch_to_xyy(hsb_to_jch(hsb), l_white))
}

/// `lookup_gamut`. `floor`/`ceil` are the double libm calls, then narrowed.
pub fn lookup(lut: &[f32; LUT_ELEM], hue: f32) -> f32 {
    let x_test = (LUT_ELEM as f32) * (hue + M_PI_F) / DT_2PI_F;
    let x_prev = crt::floor_f64(x_test as f64) as f32;
    let x_next = crt::ceil_f64(x_test as f64) as f32;
    let xi = (x_prev as i32) & (LUT_ELEM as i32 - 1);
    let xii = (x_next as i32) & (LUT_ELEM as i32 - 1);
    let y_prev = lut[xi as usize];
    let delta = if xi != xii {
        (x_test - x_prev) * (lut[xii as usize] - y_prev)
    } else {
        0.0
    };
    y_prev + delta
}

fn soft_clip(x: f32, soft: f32, hard: f32) -> f32 {
    let norm = hard - soft;
    if x > soft {
        soft + (1.0 - crt::exp(-(x - soft) / norm)) * norm
    } else {
        x
    }
}

/// `gamut_map_HSB`. Writes the clipped saturation back into `hsb[1]`.
pub fn gamut_map(hsb: &mut [f32; 3], gamut: &[f32; LUT_ELEM], l_white: f32) {
    let jch = hsb_to_jch(*hsb);
    let max_colorfulness = lookup(gamut, jch[2]);
    let max_chroma = ((CHROMA_SCALE * crt::pow(jch[0] * l_white, L_EXP))
        * crt::pow(max_colorfulness, M_EXP))
        / l_white;
    let boundary = jch_to_hsb([jch[0], max_chroma, jch[2]]);
    hsb[1] = soft_clip(hsb[1], 0.8 * boundary[1], boundary[1]);
}

fn delta_h(h1: f32, h2: f32) -> f32 {
    let mut diff = h1 - h2;
    diff += if diff < -M_PI_F { DT_2PI_F } else { 0.0 };
    diff -= if diff > M_PI_F { DT_2PI_F } else { 0.0 };
    diff
}

fn in_unit(t: f32) -> bool {
    // `t == CLAMP(t, 0, 1)` for a finite t.
    t >= 0.0 && t <= 1.0
}

/// `dt_UCS_22_build_gamut_LUT`. Serial accumulation in angle order, which is the
/// OpenMP reduction at one thread. A multi-thread `reduction(+:)` reassociates
/// bins whose samples cross a chunk boundary.
pub fn build_gamut_lut(input: &[[f32; 4]; 4], lut: &mut [f32; LUT_ELEM]) {
    lut.fill(0.0);
    let mut sampler = [0.0f32; LUT_ELEM];
    let d65 = [0.31271f64 as f32, 0.32902f64 as f32];

    let red = xyz_to_xyy(dot_matrix([1.0, 0.0, 0.0], input));
    let green = xyz_to_xyy(dot_matrix([0.0, 1.0, 0.0], input));
    let blue = xyz_to_xyy(dot_matrix([0.0, 0.0, 1.0], input));
    let h_red = crt::atan2(red[1] - d65[1], red[0] - d65[0]);
    let h_green = crt::atan2(green[1] - d65[1], green[0] - d65[0]);
    let h_blue = crt::atan2(blue[1] - d65[1], blue[0] - d65[0]);

    let steps = 50 * LUT_ELEM;
    for i in 0..steps {
        let angle = -M_PI_F + (i as f32) / (steps as f32) * DT_2PI_F;
        let tan_angle = crt::tan(angle);
        let t1 = delta_h(angle, h_blue) / delta_h(h_red, h_blue);
        let t2 = delta_h(angle, h_red) / delta_h(h_green, h_red);
        let t3 = delta_h(angle, h_green) / delta_h(h_blue, h_green);
        let (x_t, y_t) = if in_unit(t1) {
            let t = (d65[1] - blue[1] + tan_angle * (blue[0] - d65[0]))
                / (red[1] - blue[1] + tan_angle * (blue[0] - red[0]));
            (blue[0] + t * (red[0] - blue[0]), blue[1] + t * (red[1] - blue[1]))
        } else if in_unit(t2) {
            let t = (d65[1] - red[1] + tan_angle * (red[0] - d65[0]))
                / (green[1] - red[1] + tan_angle * (red[0] - green[0]));
            (red[0] + t * (green[0] - red[0]), red[1] + t * (green[1] - red[1]))
        } else if in_unit(t3) {
            let t = (d65[1] - green[1] + tan_angle * (green[0] - d65[0]))
                / (blue[1] - green[1] + tan_angle * (green[0] - blue[0]));
            (green[0] + t * (blue[0] - green[0]), green[1] + t * (blue[1] - green[1]))
        } else {
            (0.0, 0.0)
        };
        let uv = xyy_to_uv([x_t, y_t, 1.0]);
        let hue = crt::atan2(uv[1], uv[0]);
        let mut index = crt::round((LUT_ELEM as f32 - 1.0) * (hue + M_PI_F) / DT_2PI_F) as i32;
        if index < 0 {
            index += LUT_ELEM as i32;
        }
        if index >= LUT_ELEM as i32 {
            index -= LUT_ELEM as i32;
        }
        let index = index as usize;
        lut[index] += uv[0] * uv[0] + uv[1] * uv[1];
        sampler[index] += 1.0;
    }
    for k in 0..LUT_ELEM {
        lut[k] /= crt::fmax(1.0, sampler[k]);
    }
}

pub fn min3(p: &[f32]) -> f32 { crt::fmin(crt::fmin(p[0], p[1]), p[2]) }
pub fn max3(p: &[f32]) -> f32 { crt::fmax(crt::fmax(p[0], p[1]), p[2]) }

pub fn saturation_of(rgb: &[f32]) -> f32 {
    let dmin = min3(rgb);
    let dmax = max3(rgb);
    let delta = dmax - dmin;
    if dmax > NORM_MIN && delta > NORM_MIN { delta / dmax } else { 0.0 }
}

/// `scalar_product` after `-ffast-math` SSE pairing. The even lanes are added
/// first and the middle term is added on the right: `(t0 + t2) + t1`.
pub fn dot_row(v: &[f32], row: &[f32; 4]) -> f32 {
    let t0 = v[0] * row[0];
    let t1 = v[1] * row[1];
    let t2 = v[2] * row[2];
    (t0 + t2) + t1
}

pub fn dot_matrix(v: [f32; 3], m: &[[f32; 4]; 4]) -> [f32; 3] {
    [dot_row(&v, &m[0]), dot_row(&v, &m[1]), dot_row(&v, &m[2])]
}

/// `dt_colormatrix_mul`, rows 0..2, channels 0..3. `sum` starts at 0 and adds
/// `m1[k][j] * m2[j][i]` for `j` in 0..2.
pub fn mat_mul(m1: &[[f32; 4]; 4], m2: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut dst = [[0.0f32; 4]; 4];
    for k in 0..3 {
        for i in 0..4 {
            let mut sum = 0.0;
            for j in 0..3 {
                sum += m1[k][j] * m2[j][i];
            }
            dst[k][i] = sum;
        }
    }
    dst
}

/// Scharr magnitude. The s4 colorequal object calls `hypotf`, not the
/// `__FAST_MATH__` `sqrtf` shortcut (`common/math.h:405-412`).
pub fn scharr(p: &[f32], center: usize, w: i32) -> f32 {
    let w = w as isize;
    let c = center as isize;
    let at = |d: isize| p[(c + d) as usize];
    let gx = (47.0 / 255.0) * (((at(-w - 1) - at(-w + 1)) + at(w - 1)) - at(w + 1))
        + (162.0 / 255.0) * (at(-1) - at(1));
    let gy = (47.0 / 255.0) * (((at(-w - 1) - at(w - 1)) + at(-w + 1)) - at(w + 1))
        + (162.0 / 255.0) * (at(-w) - at(w));
    crt::hypot(gx, gy)
}
