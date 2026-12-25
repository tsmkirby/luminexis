//! darktable UCS 22 conversions used by colorequal (`colorspaces_inline_conversions.h:1274-1428`,
//! `darktable_ucs_22_helpers.h`). Scalar f32, source association order. `powf` / `expf` /
//! `atan2f` / `sinf` / `cosf` / `tanf` are UCRT.

use crate::crt::{self, clampf, gmax, gmin, DT_2PI_F, FLT_MIN, LUT_ELEM, M_PI_F, NORM_MIN};

pub const L_RANGE: f32 = 2.098883786377;
pub const L_LIMIT: f32 = 2.09885;
pub const CHROMA_SCALE: f32 = 15.932993652962535;
pub const L_EXP: f32 = 0.6523997524738018;
pub const M_EXP: f32 = 0.6007557017508491;
pub const M_INV: f32 = 0.8322850678616855;
pub const Y_EXP: f32 = 0.631651345306265;
pub const Y_OFF: f32 = 1.12426773749357;
pub const Y_INV: f32 = 1.5831518565279648;
pub const HK: f32 = 1.33654221029386;
pub const X_FACTORS: [f32; 3] = [-0.783941002840055, 0.745273540913283, 0.318707282433486];
pub const Y_FACTORS: [f32; 3] = [0.277512987809202, -0.205375866083878, 2.16743692732158];
pub const OFFSETS: [f32; 3] = [0.153836578598858, -0.165478376301988, 0.291320554395942];
pub const UV_FACTORS: [f32; 2] = [1.39656225667, 1.4513954287];
pub const UV_HALF: [f32; 2] = [1.49217352929, 1.52488637914];
pub const U_FACTORS: [f32; 3] = [0.167171472114775, -0.150959086409163, 0.940254742367256];
pub const V_FACTORS: [f32; 3] = [0.141299802443708, -0.155185060382272, 1.0];
pub const XYD_OFFSETS: [f32; 3] = [-0.00801531300850582, -0.00843312433578007, -0.0256325967652889];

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
    let mut uvd = [0.0f32; 3];
    for c in 0..3 {
        uvd[c] = (X_FACTORS[c] * xyy[0] + Y_FACTORS[c] * xyy[1]) + OFFSETS[c];
    }
    let div = safe_div(uvd[2]);
    uvd[0] /= div;
    uvd[1] /= div;
    let mut uv_star = [0.0f32; 2];
    for c in 0..2 {
        uv_star[c] = UV_FACTORS[c] * uvd[c] / (uvd[c].abs() + UV_HALF[c]);
    }
    [
        -1.124983854323892 * uv_star[0] - 0.980483721769325 * uv_star[1],
        1.86323315098672 * uv_star[0] + 1.971853092390862 * uv_star[1],
    ]
}

/// Fused LUV ? JCH ? HSB in process._omp_fn.1 (GIMPLE 8950?9300).
pub fn luv_to_hsb(l_star: f32, l_white: f32, uv: [f32; 2], filtered: bool) -> ([f32; 3], f32) {
    let m2 = uv[0] * uv[0] + uv[1] * uv[1];
    let recip = 1.0 / l_white;
    let c = (crt::pow(l_star, L_EXP) * crt::pow(m2, M_EXP)) * (recip * CHROMA_SCALE);
    let h = crt::atan2(uv[1], uv[0]);
    let factor = 1.0 + crt::pow(c, HK);
    let b = if filtered { (l_star * factor) * recip } else { l_star * (recip * factor) };
    let sat = if b > 0.0 { c / b } else { 0.0 };
    ([h, sat, b], c)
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

fn jch_to_xyz(jch: [f32; 3], l_white: f32) -> [f32; 3] {
    let l_star = clampf(jch[0] * l_white, 0.0, L_LIMIT);
    // process._omp_fn.2 uses a negative power and folded reciprocal chroma scale.
    let m = if l_star != 0.0 {
        let pow_l = crt::pow(l_star, -L_EXP);
        crt::pow(((l_white * (1.0 / CHROMA_SCALE)) * jch[1]) * pow_l, M_INV)
    } else {
        0.0
    };
    let u = m * crt::cos(jch[2]);
    let v = m * crt::sin(jch[2]);
    let uv_star = [
        -5.037522385190711 * u - 2.504856328185843 * v,
        4.760029407436461 * u + 2.874012963239247 * v,
    ];
    let mut uv = [0.0f32; 2];
    for c in 0..2 {
        uv[c] = -UV_HALF[c] * uv_star[c] / (uv_star[c].abs() - UV_FACTORS[c]);
    }
    let mut xyd = [0.0f32; 3];
    for c in 0..3 {
        xyd[c] = (U_FACTORS[c] * uv[0] + V_FACTORS[c] * uv[1]) + XYD_OFFSETS[c];
    }
    let div = safe_div(xyd[2]);
    let y = xyd[1] / div;
    if y == 0.0 { return [0.0; 3]; }
    let luminance = l_to_y(l_star);
    [(xyd[0] / div) * luminance / y, luminance, (1.0 - ((xyd[1] + xyd[0]) / div)) * luminance / y]
}

pub fn hsb_to_xyz(hsb: [f32; 3], l_white: f32) -> [f32; 3] {
    jch_to_xyz(hsb_to_jch(hsb), l_white)
}

/// `lookup_gamut`. `floor`/`ceil` are the double libm calls, then narrowed.
pub fn lookup(lut: &[f32; LUT_ELEM], hue: f32) -> f32 {
    let x_test = (hue + M_PI_F) * 81.48732757568359375;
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
    let max_chroma = (CHROMA_SCALE / l_white) * (crt::pow(jch[0] * l_white, L_EXP) * crt::pow(max_colorfulness, M_EXP));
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

/// `dt_UCS_22_build_gamut_LUT`. The original fixture capture uses 32 OpenMP
/// chunks of 800 samples. Accumulate those same chunks in a fixed order
/// independently of the current worker count.
pub fn build_gamut_lut(input: &[[f32; 4]; 4], lut: &mut [f32; LUT_ELEM]) {
    build_gamut_lut_with_chunks::<32>(input, lut);
}

pub(super) fn build_gamut_lut_single_thread(input: &[[f32; 4]; 4], lut: &mut [f32; LUT_ELEM]) {
    build_gamut_lut_with_chunks::<1>(input, lut);
}

fn build_gamut_lut_with_chunks<const CHUNKS: usize>(
    input: &[[f32; 4]; 4],
    lut: &mut [f32; LUT_ELEM],
) {
    lut.fill(0.0);
    let mut sampler = [0.0f32; LUT_ELEM];
    let mut partial = [[0.0f32; LUT_ELEM]; CHUNKS];
    let d65 = [0.31271f64 as f32, 0.32902f64 as f32];

    let red = xyz_to_xyy(dot_matrix([1.0, 0.0, 0.0], input));
    let green = xyz_to_xyy(dot_matrix([0.0, 1.0, 0.0], input));
    let blue = xyz_to_xyy(dot_matrix([0.0, 0.0, 1.0], input));
    let h_red = crt::atan2(red[1] - d65[1], red[0] - d65[0]);
    let h_green = crt::atan2(green[1] - d65[1], green[0] - d65[0]);
    let h_blue = crt::atan2(blue[1] - d65[1], blue[0] - d65[0]);

    let steps = 50 * LUT_ELEM;
    for i in 0..steps {
        let angle = (i as f32) * 2.4543693871237338e-4 - M_PI_F;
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
        let mut index = crt::round((hue + M_PI_F) * 81.3281707763671875) as i32;
        if index < 0 {
            index += LUT_ELEM as i32;
        }
        if index >= LUT_ELEM as i32 {
            index -= LUT_ELEM as i32;
        }
        let index = index as usize;
        partial[i / (steps / CHUNKS)][index] += uv[0] * uv[0] + uv[1] * uv[1];
        sampler[index] += 1.0;
    }
    for k in 0..LUT_ELEM {
        for chunk in &partial { lut[k] += chunk[k]; }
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
    let gx = (47.0 / 255.0) * ((at(-w - 1) + at(w - 1)) - (at(-w + 1) + at(w + 1)))
        + (162.0 / 255.0) * (at(-1) - at(1));
    let gy = (47.0 / 255.0) * ((at(-w - 1) + at(-w + 1)) - (at(w - 1) + at(w + 1)))
        + (162.0 / 255.0) * (at(-w) - at(w));
    crt::hypot(gx, gy)
}

