//! CPU port of darktable 5.6.2 sigmoid (module params v3).
//! Scalar f32, in the s4 Release operation order. Pixels are independent;
//! `lx_par` splits them. `LX_THREADS=1` is the single loop.
//!
//! `commit_params` follows `libsigmoid.dll` (`commit_params` at RVA 0x1820),
//! which `-O3 -ffast-math` lowered away from the `powf` source. Pixel `powf`,
//! `fminf` and `fmaxf` are the UCRT imports that DLL uses; `sqrtss` is Rust
//! `f32::sqrt` (the rgb-ratio kernel emits `sqrtss`, not `sqrtf`).

pub use lx_par::threads as kernel_threads;

#[cfg(target_arch = "x86_64")]
mod wide;

/// UCRT math, the same imports `libsigmoid.dll` and `libdarktable.dll` tail-call.
mod crt {
    #[link(name = "ucrt")]
    unsafe extern "C" {
        fn expf(x: f32) -> f32;
        fn powf(x: f32, y: f32) -> f32;
        fn fminf(x: f32, y: f32) -> f32;
        fn fmaxf(x: f32, y: f32) -> f32;
        fn atan2f(y: f32, x: f32) -> f32;
        fn sinf(x: f32) -> f32;
        fn cosf(x: f32) -> f32;
    }
    #[inline]
    pub fn exp(x: f32) -> f32 { unsafe { expf(x) } }
    #[inline]
    pub fn pow(x: f32, y: f32) -> f32 { unsafe { powf(x, y) } }
    #[inline]
    pub fn min(x: f32, y: f32) -> f32 {
        // UCRT keeps the first signed zero on equality.
        #[cfg(all(windows, target_arch = "x86_64"))]
        if !x.is_nan() && !y.is_nan() { return if x <= y { x } else { y }; }
        unsafe { fminf(x, y) }
    }
    #[inline]
    pub fn max(x: f32, y: f32) -> f32 {
        // UCRT keeps the first signed zero on equality.
        #[cfg(all(windows, target_arch = "x86_64"))]
        if !x.is_nan() && !y.is_nan() { return if x >= y { x } else { y }; }
        unsafe { fmaxf(x, y) }
    }
    #[inline]
    pub fn atan2(y: f32, x: f32) -> f32 { unsafe { atan2f(y, x) } }
    #[inline]
    pub fn sin(x: f32) -> f32 { unsafe { sinf(x) } }
    #[inline]
    pub fn cos(x: f32) -> f32 { unsafe { cosf(x) } }
}

const fn fb(bits: u32) -> f32 { f32::from_bits(bits) }

// Constants materialised in libsigmoid.dll .rdata and consumed by commit_params.
// gcc folded powf(constant_base, x) to expf(log_const * x).
const LN_MG: f32 = fb(0xbfd8_5563);       // .rdata+0x9d0, log(MIDDLE_GREY)
const INV_MG_MINUS_1: f32 = fb(0x408d_7116); // .rdata+0x9d4, 1/MIDDLE_GREY - 1
const LN_MG_HI: f32 = fb(0xbfd8_5536);    // .rdata+0x9d8, log(MIDDLE_GREY+delta)
const LN_MG_LO: f32 = fb(0xbfd8_5591);    // .rdata+0x9dc, log(MIDDLE_GREY-delta)
const NEG_LN_5: f32 = fb(0xbfce_0210);    // .rdata+0xa04, -log(5)
const INV_MG: f32 = fb(0x40ad_7116);      // .rdata+0x9f4, 1/MIDDLE_GREY
const MG: f32 = fb(0x3e3c_ed91);          // .rdata+0x9f8, MIDDLE_GREY 0.1845f
const MG_HI: f32 = fb(0x3e3c_edd4);       // .rdata+0x9fc, MIDDLE_GREY+1e-6f
const MG_LO: f32 = fb(0x3e3c_ed4e);       // .rdata+0xa00, MIDDLE_GREY-1e-6f
const HUNDREDTH: f32 = fb(0x3c23_d70a);   // .rdata+0x9f0, 0.01f
const ONE_THIRD: f32 = fb(0x3eaa_aaab);   // .rdata+0x97c, reciprocal used instead of /3
const FLT_EPSILON: f32 = fb(0x3400_0000);
const FLT_MAX: f32 = fb(0x7f7f_ffff);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub middle_grey_contrast: f32, pub contrast_skewness: f32,
    pub display_white_target: f32, pub display_black_target: f32,
    pub color_processing: i32, pub hue_preservation: f32,
    pub red_inset: f32, pub red_rotation: f32,
    pub green_inset: f32, pub green_rotation: f32,
    pub blue_inset: f32, pub blue_rotation: f32,
    pub purity: f32, pub base_primaries: i32,
}
impl Default for Params {
    fn default() -> Self { Self { middle_grey_contrast:1.5, contrast_skewness:0.0,
        display_white_target:100.0, display_black_target:0.0152, color_processing:0,
        hue_preservation:100.0, red_inset:0.0, red_rotation:0.0, green_inset:0.0,
        green_rotation:0.0, blue_inset:0.0, blue_rotation:0.0, purity:0.0, base_primaries:0 } }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Data {
    pub white_target:f32, pub black_target:f32, pub paper_exposure:f32, pub film_fog:f32,
    pub film_power:f32, pub paper_power:f32, pub color_processing:i32, pub hue_preservation:f32,
    pub inset:[f32;3], pub rotation:[f32;3], pub purity:f32, pub base_primaries:i32,
}

/// Replace a NaN paper response with `magnitude`. Inf is kept.
/// `commit_params+0xA8` and the per-pixel kernel (`+0x4D4`): abs-bits compared
/// with 0x7f800000, `jns` keeps every non-NaN (`sigmoid.c:315`, `dt_isnan`).
#[inline]
fn nan_to(value: f32, magnitude: f32) -> f32 {
    if value.is_nan() { magnitude } else { value }
}

/// Per-pixel curve. `powf` is not lowered here (variable base); see
/// `process_loglogistic_*._omp_fn` calls to `__imp_powf`. `sigmoid.c:307-315`.
#[inline]
fn sigmoid(value: f32, magnitude: f32, paper_exp: f32, fog: f32, film_power: f32, paper_power: f32) -> f32 {
    // fmaxf(value, 0): kernel sets xmm0=value, xmm1=+0 before the call.
    let clamped = crt::max(value, 0.0);
    let film = crt::pow(fog + clamped, film_power);
    // paper_exp + film, then film/sum, then * magnitude. NaN test is after the multiply.
    let ratio = film / (paper_exp + film);
    // Zero skew gives unit paper power. Preserve the normal powf path for
    // exceptional values, including inf/inf, before the final NaN rule.
    let paper = magnitude * if paper_power == 1.0 && ratio.is_finite() {
        ratio
    } else {
        crt::pow(ratio, paper_power)
    };
    nan_to(paper, magnitude)
}

/// `commit_params` as scheduled in libsigmoid.dll, not the source-level `powf`.
/// Slope samples with exponent 1 are folded, and `film_power` is the ratio of
/// the raw finite differences: the shared `/ 2 / delta` cancels (`sigmoid.c:340-365`).
pub fn commit_params(p: &Params) -> Data {
    let contrast = p.middle_grey_contrast;
    // ref_paper_exposure = pow(MG, contrast) * (1/MG - 1), sigmoid.c:337-338.
    // commit_params+0x62 expf(LN_MG*contrast), +0x6F mul by INV_MG_MINUS_1.
    let ref_paper = INV_MG_MINUS_1 * crt::exp(LN_MG * contrast);
    // S(MG+delta): +0x80 expf(LN_MG_HI*contrast). Magnitude 1 is folded out.
    // Denominator is ref_paper+film (+0x96 addss, +0x9D divss). NaN -> 1 (+0xAE).
    let film_hi = crt::exp(LN_MG_HI * contrast);
    let s_hi = nan_to(film_hi / (ref_paper + film_hi), 1.0);
    // S(MG-delta): +0xBF. +0xC9 addss overwrites the ref_paper register.
    let film_lo = crt::exp(LN_MG_LO * contrast);
    let s_lo = nan_to(film_lo / (ref_paper + film_lo), 1.0);
    let ref_diff = s_hi - s_lo; // +0xE2 subss. Not divided by 2*delta.

    // paper_power = pow(5, -skew) = exp((-log 5)*skew). +0xF7. Stored at data+0x14.
    let paper_power = crt::exp(NEG_LN_5 * p.contrast_skewness);
    let inv_paper = 1.0 / paper_power; // +0x10B divss, reused (not recomputed per powf)
    // temp_white = 0.01*display_white. +0x121 mulss. Same bits as white_target later.
    let white_target = HUNDREDTH * p.display_white_target;
    // relation = pow(white/MG, 1/paper_power) - 1. +0x12F powf(INV_MG*white, inv_paper).
    // sigmoid.c:353-354. Reused below; the second source powf is deleted.
    let relation = crt::pow(INV_MG * white_target, inv_paper) - 1.0;
    // temp_paper_exposure = pow(MG, 1)*relation, exponent 1 folded to a mul. +0x142.
    let temp_exp = MG * relation;

    // Film power is 1, so film_response is the sample itself (no powf).
    // +0x163 powf((MG+delta)/(temp_exp+MG+delta), paper_power), then * magnitude.
    let t_hi = nan_to(crt::pow(MG_HI / (temp_exp + MG_HI), paper_power) * white_target, white_target);
    // +0x19C, the MG-delta sample. temp_exp register is then overwritten (+0x192 addss).
    let t_lo = nan_to(crt::pow(MG_LO / (temp_exp + MG_LO), paper_power) * white_target, white_target);
    let temp_diff = t_hi - t_lo;
    // film_power = ref_diff/temp_diff. +0x1D6. sigmoid.c:365 with the 2*delta cancelled.
    let film_power = ref_diff / temp_diff;

    let black_target = HUNDREDTH * p.display_black_target; // +0x1D1 mulss
    // white_black_relation = pow(black/white, -1/paper_power) - 1. +0x1E8.
    // The negate is xorps with -0 (.rdata+0x9e0), i.e. unary minus of inv_paper.
    let white_black = crt::pow(black_target / white_target, -inv_paper) - 1.0;
    // 1/film_power computed once (+0x1F1) and reused for both fog powers.
    // Source writes the division three times (sigmoid.c:375-377); the value does not change.
    let inv_film = 1.0 / film_power;
    let pow_wgr = crt::pow(relation, inv_film);       // +0x207
    let pow_wbr = crt::pow(white_black, inv_film);    // +0x219
    // film_fog = MG * pow_wgr / (pow_wbr - pow_wgr). +0x22E..+0x233.
    let film_fog = MG * pow_wgr / (pow_wbr - pow_wgr);
    // paper_exposure = pow(MG + fog, film_power) * relation. +0x23F addss is MG+fog
    // (sigmoid.c:378 writes fog+MG; one add, so the operands commute). +0x243 powf, +0x24F mul.
    let paper_exposure = crt::pow(MG + film_fog, film_power) * relation;

    // hue = min(max(0.01*hue, 0), 1). +0x272 fmaxf, +0x27B fminf. sigmoid.c:382.
    let hue = crt::min(crt::max(HUNDREDTH * p.hue_preservation, 0.0), 1.0);
    Data {
        white_target, black_target, paper_exposure, film_fog, film_power, paper_power,
        color_processing: p.color_processing,
        hue_preservation: hue,
        inset: [p.red_inset, p.green_inset, p.blue_inset],
        rotation: [p.red_rotation, p.green_rotation, p.blue_rotation],
        purity: p.purity,
        base_primaries: p.base_primaries,
    }
}

// --- profiles (ports/fixtures/work_profile_rec2020.json bit patterns) ---
// Pipe work profile for every sigmoid fixture is linear Rec.2020. Named bases
// that resolve to that same list entry (WORK, REC2020) take the identity
// pipe_to_base branch (sigmoid.c:417-441, pointer compare).

#[derive(Clone, Copy)]
struct Profile {
    /// matrix_in_transposed, 3x3. Columns are the stored rows.
    inn: [[f32; 3]; 3],
    out: [[f32; 3]; 3],
    primaries: [[f32; 2]; 3],
    white: [f32; 2],
}

const REC2020: Profile = Profile {
    inn: [
        [fb(0x3f2c_68d8), fb(0x3e8e_de67), fb(0xbafd_52fa)],
        [fb(0x3e29_a6d4), fb(0x3f2c_e390), fb(0x3cf5_9ba4)],
        [fb(0x3e00_0d09), fb(0x3d3a_d3c1), fb(0x3f4b_fe72)],
    ],
    out: [
        [fb(0x3fd2_d919), fb(0xbf2e_bff7), fb(0x3cf3_20b1)],
        [fb(0xbec9_8954), fb(0x3fd2_e4df), fb(0xbd80_e9c0)],
        [fb(0xbe71_a27b), fb(0x3c51_edd2), fb(0x3fa0_7f4d)],
    ],
    primaries: [
        [fb(0x3f35_0125), fb(0x3e95_fdb4)],
        [fb(0x3e42_c6f0), fb(0x3f46_7e68)],
        [fb(0x3e04_59c0), fb(0x3d41_19b4)],
    ],
    white: [fb(0x3eb0_fff9), fb(0x3eb7_925f)],
};

const SRGB: Profile = Profile {
    inn: [
        [fb(0x3edf_4039), fb(0x3e63_d244), fb(0x3c64_1a8c)],
        [fb(0x3ec5_2eee), fb(0x3f37_8798), fb(0x3dc6_d0ee)],
        [fb(0x3e12_78f1), fb(0x3d78_3d6e), fb(0x3f36_c21e)],
    ],
    out: [
        [fb(0x4048_974e), fb(0xbf7a_8ec5), fb(0x3d93_6463)],
        [fb(0xbfcf_024d), fb(0x3ff5_4363), fb(0xbe6a_8441)],
        [fb(0xbefb_3bf8), fb(0x3d08_f639), fb(0x3fb3_f097)],
    ],
    primaries: [
        [fb(0x3f26_0016), fb(0x3ea9_6615)],
        [fb(0x3ea4_70d5), fb(0x3f19_0de7)],
        [fb(0x3e1f_a29f), fb(0x3d87_462a)],
    ],
    white: [fb(0x3eb0_fff9), fb(0x3eb7_925f)],
};

const ADOBE: Profile = Profile {
    inn: [
        [fb(0x3f1c_17ea), fb(0x3e9f_49fd), fb(0x3c9f_7c87)],
        [fb(0x3e52_34a4), fb(0x3f20_2ca0), fb(0x3d79_5c81)],
        [fb(0x3e18_c2f3), fb(0x3d81_7307), fb(0x3f3e_9af9)],
    ],
    out: [
        [fb(0x3ffb_341f), fb(0xbf7a_8ec5), fb(0x3ceb_34f2)],
        [fb(0xbf1c_54b1), fb(0x3ff5_4365), fb(0xbe10_1545)],
        [fb(0xbeae_c90a), fb(0x3d08_f636), fb(0x3fac_b541)],
    ],
    primaries: [
        [fb(0x3f26_0017), fb(0x3ea9_6616)],
        [fb(0x3e6b_b2f5), fb(0x3f33_999b)],
        [fb(0x3e1f_a2a0), fb(0x3d87_462b)],
    ],
    white: [fb(0x3eb0_fff9), fb(0x3eb7_925f)],
};

const DISPLAY_P3: Profile = Profile {
    inn: [
        [fb(0x3f03_dea1), fb(0x3e76_f9e1), fb(0xba89_a3b2)],
        [fb(0x3e95_7f14), fb(0x3f31_374b), fb(0x3d2b_8ac6)],
        [fb(0x3e20_de92), fb(0x3d88_51e6), fb(0x3f48_b8cb)],
    ],
    out: [
        [fb(0x4019_db40), fb(0xbf57_9b99), fb(0x3d45_73ad)],
        [fb(0xbf7d_6c42), fb(0x3fe6_4038), fb(0xbdc7_7e5e)],
        [fb(0xbecb_9706), fb(0x3c83_6714), fb(0x3fa3_12ad)],
    ],
    primaries: [
        [fb(0x3f2e_5c5c), fb(0x3ea3_4749)],
        [fb(0x3e91_b10c), fb(0x3f2c_b4a8)],
        [fb(0x3e1f_a29f), fb(0x3d87_462a)],
    ],
    white: [fb(0x3eb0_fff9), fb(0x3eb7_925f)],
};

fn base_profile(base_primaries: i32) -> &'static Profile {
    // sigmoid.c:470-482. Anything other than sRGB / P3 / Adobe is linear Rec.2020.
    match base_primaries {
        2 => &DISPLAY_P3,
        3 => &ADOBE,
        4 => &SRGB,
        _ => &REC2020,
    }
}

/// Padded 4x4, only the 3x3 is meaningful. Row-major, matching `dt_colormatrix_t`.
type Mat = [[f32; 4]; 4];

fn mat_from_3(m: &[[f32; 3]; 3]) -> Mat {
    let mut o = [[0.0; 4]; 4];
    for r in 0..3 {
        for c in 0..3 { o[r][c] = m[r][c]; }
    }
    o
}

fn identity() -> Mat {
    // sigmoid.c:426-440. Fourth diagonal is 0, not 1 (`i < 3`).
    let mut m = [[0.0; 4]; 4];
    m[0][0] = 1.0;
    m[1][1] = 1.0;
    m[2][2] = 1.0;
    m
}

/// `dt_colormatrix_mul`, dttypes.h:205-217. j runs 0..2, accumulator starts at 0
/// and the +0 is dropped by -ffast-math, leaving (t0+t1)+t2. The sigmoid DLL
/// does this with `mulps`/`addps` (no FMA; baseline SSE2).
fn mat_mul(m1: &Mat, m2: &Mat) -> Mat {
    let mut dst = [[0.0; 4]; 4];
    for k in 0..3 {
        for i in 0..4 {
            let t0 = m1[k][0] * m2[0][i];
            let t1 = m1[k][1] * m2[1][i];
            let t2 = m1[k][2] * m2[2][i];
            dst[k][i] = (t0 + t1) + t2;
        }
    }
    dst
}

/// `dt_apply_transposed_color_matrix`, colorspaces_inline_conversions.h:121-127.
/// out[r] = m[0][r]*in[0] + m[1][r]*in[1] + m[2][r]*in[2].
fn apply(m: &Mat, inp: [f32; 3]) -> [f32; 3] {
    let mut o = [0.0; 3];
    for r in 0..3 {
        let a = m[0][r] * inp[0];
        let b = m[1][r] * inp[1];
        let c = m[2][r] * inp[2];
        o[r] = (a + b) + c;
    }
    o
}

/// `mat3SSEinv` as scheduled in libdarktable.dll (RVA 0xd08c0).
/// Determinant add order is (t10+t20)+(A00*c00), not the source's left fold.
/// Failure (`fabs(det) < 1e-7`) leaves the destination unwritten; callers that
/// zero-initialise therefore see zeros. A NaN det falls through (comiss does not `ja`).
fn mat3_inv(src: &Mat) -> Option<Mat> {
    let a00 = src[0][0]; let a01 = src[0][1]; let a02 = src[0][2];
    let a10 = src[1][0]; let a11 = src[1][1]; let a12 = src[1][2];
    let a20 = src[2][0]; let a21 = src[2][1]; let a22 = src[2][2];
    let c00 = a22 * a11 - a21 * a12;
    let t10 = (a21 * a02 - a22 * a01) * a10;
    let t20 = (a12 * a01 - a11 * a02) * a20;
    let det = (t10 + t20) + a00 * c00;
    let abs_det = fb(det.to_bits() & 0x7fff_ffff);
    if abs_det < 1e-7 {
        return None;
    }
    let inv = 1.0 / det;
    let mut d = [[0.0; 4]; 4];
    d[0][0] = c00 * inv;
    d[0][1] = (a21 * a02 - a22 * a01) * inv;
    d[0][2] = (a12 * a01 - a11 * a02) * inv;
    d[1][0] = (a20 * a12 - a22 * a10) * inv;
    d[1][1] = (a22 * a00 - a20 * a02) * inv;
    d[1][2] = (a10 * a02 - a12 * a00) * inv;
    d[2][0] = (a21 * a10 - a20 * a11) * inv;
    d[2][1] = (a20 * a01 - a21 * a00) * inv;
    d[2][2] = (a11 * a00 - a10 * a01) * inv;
    Some(d)
}

/// colorspaces.c:2561-2575.
fn sanitize_y(y: f32) -> f32 {
    if y < FLT_EPSILON && y >= 0.0 { FLT_EPSILON }
    else if y < 0.0 && y > -FLT_EPSILON { -FLT_EPSILON }
    else { y }
}

/// colorspaces.c:2577-2602. Inverse is zero-initialised, so a failed inverse
/// produces a zero scale and a zero matrix.
fn matrix_from_primaries(primaries: [[f32; 2]; 3], white: [f32; 2]) -> Mat {
    let mut pm = [[0.0; 4]; 4];
    for i in 0..3 {
        let y = sanitize_y(primaries[i][1]);
        pm[i][0] = primaries[i][0] / y;
        pm[i][1] = 1.0;
        // (1 - x - y) / y, left-associated as written.
        pm[i][2] = ((1.0 - primaries[i][0]) - y) / y;
    }
    let inv = mat3_inv(&pm).unwrap_or([[0.0; 4]; 4]);
    let y = sanitize_y(white[1]);
    let xyz = [white[0] / y, 1.0, ((1.0 - white[0]) - y) / y];
    let scale = apply(&inv, xyz);
    let mut out = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = scale[i] * pm[i][j];
        }
    }
    out
}

/// Edge parameter from `dt_rotate_and_scale_primary` (libdarktable RVA 0x355c0).
/// The source determinant `(x1-x2)*(y3-y4) - (x3-x4)*(y1-y2)` is rewritten as
/// `(B.y-A.y)*cos - (B.x-A.x)*sin`. `ucomiss` keeps a NaN denominator (the `== 0`
/// jump is skipped by `jp`). A negative `t` becomes FLT_MAX (`comiss` / `cmpless`).
fn edge_t(ax: f32, ay: f32, bx: f32, by: f32, wx: f32, wy: f32, cos_a: f32, sin_a: f32) -> f32 {
    let den = (by - ay) * cos_a - (bx - ax) * sin_a;
    if den == 0.0 {
        return FLT_MAX;
    }
    let num = (wx - ax) * (ay - by) - (wy - ay) * (ax - bx);
    let t = num / den;
    if t >= 0.0 { t } else { FLT_MAX }
}

/// Three unrolled edges, prim0→prim1, prim1→prim2, prim2→prim0. The first hit is
/// `minss`'d with FLT_MAX; each later hit is `minss`'d into the running minimum.
fn distance_to_edge(profile: &Profile, cos_a: f32, sin_a: f32) -> f32 {
    let wx = profile.white[0];
    let wy = profile.white[1];
    let p = profile.primaries;
    let t0 = edge_t(p[0][0], p[0][1], p[1][0], p[1][1], wx, wy, cos_a, sin_a);
    let best = if t0 < FLT_MAX { t0 } else { FLT_MAX };
    let t1 = edge_t(p[1][0], p[1][1], p[2][0], p[2][1], wx, wy, cos_a, sin_a);
    let best = if t1 < best { t1 } else { best };
    let t2 = edge_t(p[2][0], p[2][1], p[0][0], p[0][1], wx, wy, cos_a, sin_a);
    if t2 < best { t2 } else { best }
}

/// custom_primaries.c:76-94. `sincosf` in libdarktable is sinf then cosf on the
/// same angle (both UCRT). Product order is scaling * distance * cos.
fn rotate_and_scale(profile: &Profile, scaling: f32, rotation: f32, index: usize) -> [f32; 2] {
    let dx = profile.primaries[index][0] - profile.white[0];
    let dy = profile.primaries[index][1] - profile.white[1];
    let angle = crt::atan2(dy, dx) + rotation;
    let cos_a = crt::cos(angle);
    let sin_a = crt::sin(angle);
    let dist = distance_to_edge(profile, cos_a, sin_a);
    let dx_new = (scaling * dist) * cos_a;
    let dy_new = (scaling * dist) * sin_a;
    [dx_new + profile.white[0], dy_new + profile.white[1]]
}

/// sigmoid.c:394-468. Matrices are built once per process call.
fn adjusted_primaries(d: &Data) -> (Mat, Mat, Mat) {
    let base = base_profile(d.base_primaries);
    // WORK and REC2020 (and any other type that maps back to linear Rec.2020)
    // share the pipe's list entry, so the pointer compare takes the identity.
    let (pipe_to_base, base_to_pipe) = if matches!(d.base_primaries, 2 | 3 | 4) {
        let pipe_to_base = mat_mul(&mat_from_3(&REC2020.inn), &mat_from_3(&base.out));
        let base_to_pipe = mat3_inv(&pipe_to_base).unwrap_or([[0.0; 4]; 4]);
        (pipe_to_base, base_to_pipe)
    } else {
        (identity(), identity())
    };

    let mut custom = [[0.0; 2]; 3];
    for i in 0..3 {
        custom[i] = rotate_and_scale(base, 1.0 - d.inset[i], d.rotation[i], i);
    }
    let custom_to_xyz = matrix_from_primaries(custom, base.white);
    let base_to_rendering = mat_mul(&custom_to_xyz, &mat_from_3(&base.out));

    for i in 0..3 {
        let scaling = 1.0 - d.purity * d.inset[i];
        custom[i] = rotate_and_scale(base, scaling, d.rotation[i], i);
    }
    let custom_to_xyz = matrix_from_primaries(custom, base.white);
    let tmp = mat_mul(&custom_to_xyz, &mat_from_3(&base.out));
    // sigmoid.c:466 ignores the inverse's failure; a zeroed destination is the
    // defined stand-in (the builder zero-fills, this caller does not — fixtures
    // do not hit the 1e-7 determinant test).
    let rendering_to_base = mat3_inv(&tmp).unwrap_or([[0.0; 4]; 4]);
    let rendering_to_pipe = mat_mul(&rendering_to_base, &base_to_pipe);
    (pipe_to_base, base_to_rendering, rendering_to_pipe)
}

/// sigmoid.c:495-504. Average is ((r+g)+b)*(1/3), the kernel's hoisted reciprocal
/// (.rdata+0x97c), then fmaxf(avg, 0). min3f is fminf(fminf(r, g), b).
fn desaturate(px: [f32; 3]) -> [f32; 3] {
    let avg = crt::max(((px[0] + px[1]) + px[2]) * ONE_THIRD, 0.0);
    let mn = crt::min(crt::min(px[0], px[1]), px[2]);
    // Negative branch in the rgb kernel is avg/(avg-min), which equals
    // -avg/(min-avg) (sigmoid.c:499) because both signs flip.
    let factor = if mn < 0.0 { -avg / (mn - avg) } else { 1.0 };
    [
        avg + factor * (px[0] - avg),
        avg + factor * (px[1] - avg),
        avg + factor * (px[2] - avg),
    ]
}

/// sigmoid.c:513-564. Returns (min, mid, max) channel indices.
fn channel_order(v: [f32; 3]) -> (usize, usize, usize) {
    if v[0] >= v[1] {
        if v[1] > v[2] { (2, 1, 0) }
        else if v[2] > v[0] { (1, 0, 2) }
        else if v[2] > v[1] { (1, 2, 0) }
        else { (2, 1, 0) }
    } else if v[0] >= v[2] {
        (2, 0, 1)
    } else if v[2] > v[1] {
        (0, 1, 2)
    } else {
        (0, 2, 1)
    }
}

/// sigmoid.c:658-701. `rendering_RGB` is the ordering input, not the curved pixel.
fn preserve_hue(input: [f32; 3], pc: [f32; 3], h: f32) -> [f32; 3] {
    let (lo, mid, hi) = channel_order(input);
    let chroma = input[hi] - input[lo];
    let m = if chroma != 0.0 { (input[mid] - input[lo]) / chroma } else { 0.0 };
    let full = pc[lo] + (pc[hi] - pc[lo]) * m;
    let naive = (1.0 - h) * pc[mid] + h * full;
    // per-channel omp +0x2c3/+0x2e2: (pc[0]+pc[1])+pc[2].
    // Naive energy at +0x303 is (pc[min]+pc[max])+naive, not (pc[min]+naive)+pc[max].
    let energy = (pc[0] + pc[1]) + pc[2];
    let naive_energy = (pc[lo] + pc[hi]) + naive;
    let sum = input[lo] + input[mid];
    let blend = if sum != 0.0 { (2.0 * input[lo]) / sum } else { 0.0 };
    let target = blend * energy + (1.0 - blend) * naive_energy;
    let mut o = [0.0; 3];
    if naive <= pc[mid] {
        let corrected = ((1.0 - h) * pc[mid]
            + h * (m * pc[hi] + (1.0 - m) * (target - pc[hi])))
            / (1.0 + h * (1.0 - m));
        o[lo] = (target - pc[hi]) - corrected;
        o[mid] = corrected;
        o[hi] = pc[hi];
    } else {
        let corrected = ((1.0 - h) * pc[mid]
            + h * (pc[lo] * (1.0 - m) + m * (target - pc[lo])))
            / (1.0 + h * m);
        o[lo] = pc[lo];
        o[mid] = corrected;
        o[hi] = (target - pc[lo]) - corrected;
    }
    o
}

/// sigmoid.c:566-654. Luma is the desaturated mean, compared as f64 against 1e-9
/// (`cvtss2sd` / `comisd` at rgb-ratio omp +0x344). Gamut math uses `sqrtss`.
#[inline]
fn rgb_ratio_values(white_target: f32, black_target: f32, paper_exposure: f32,
    film_fog: f32, film_power: f32, paper_power: f32, rgb: [f32; 3]) -> [f32; 3] {
    let luma = ((rgb[0] + rgb[1]) + rgb[2]) * ONE_THIRD;
    let mapped = sigmoid(luma, white_target, paper_exposure, film_fog, film_power, paper_power);
    // 1e-9 is a double literal. 1e-9f itself compares below it.
    let pre = if (luma as f64) > 1e-9 {
        let s = mapped / luma;
        [s * rgb[0], s * rgb[1], s * rgb[2]]
    } else {
        [mapped; 3]
    };
    let (lo, _, hi) = channel_order(pre);
    let pixel_min = pre[lo];
    let pixel_max = pre[hi];
    // `const float epsilon = 1e-6` narrowed from a double. The rgb-ratio kernel
    // (omp +0x180) reassociates the epsilons:
    //   white denom = pixel_max + (eps - mapped)     rather than (pixel_max - mapped) + eps
    //   black denom = pixel_min + ((-eps) - mapped)  rather than (pixel_min - mapped) - eps
    //   hyper denom = (1+eps) - mapping^2            with 1+eps folded to 0x3f800008
    let epsilon = 1e-6f64 as f32;
    let neg_eps = -epsilon;
    let white = (white_target - mapped) / (pixel_max + (epsilon - mapped));
    let black = (black_target - mapped) / (pixel_min + (neg_eps - mapped));
    let border = crt::min(white, black);
    let mapping = (mapped - pixel_min) / (mapped + epsilon);
    let adj = 1.0 / ((mapping * border) + epsilon);
    // 1+eps folded in .rdata+0x990. 2*mapping is mapping+mapping (addss with itself).
    let one_plus_eps = fb(0x3f80_0008);
    let two_map = mapping + mapping;
    let hyper = (two_map / (one_plus_eps - (mapping * mapping))) * adj;
    let z = ((hyper * hyper) + 1.0).sqrt();
    let factor = (hyper / (z + 1.0)) * border;
    [
        mapped + factor * (pre[0] - mapped),
        mapped + factor * (pre[1] - mapped),
        mapped + factor * (pre[2] - mapped),
    ]
}

/// The three matrices [`process`] builds once per call on the per-channel path
/// (`color_processing == 0`): pipe→base, base→rendering, rendering→pipe.
/// `None` on the rgb-ratio path, which applies no matrix. The GPU twin uploads
/// these rather than recomputing the UCRT trig on the device.
pub fn rendering_matrices(d: &Data) -> Option<[[[f32; 4]; 4]; 3]> {
    if d.color_processing != 0 {
        return None;
    }
    let (pipe_to_base, base_to_rendering, rendering_to_pipe) = adjusted_primaries(d);
    Some([pipe_to_base, base_to_rendering, rendering_to_pipe])
}

/// Per-channel: sigmoid.c:727-760. RGB ratio: sigmoid.c:584-652.
/// The fourth `for_each_channel` slot is scratch; alpha is copied from the input.
/// Work profile is the captured linear Rec.2020 (every fixture).
pub fn process(d: &Data, input: &[f32], pixels: usize, out: &mut [f32]) {
    let n = pixels.saturating_mul(4);
    if input.len() < n || out.len() < n { return; }
    let matrices = (d.color_processing == 0).then(|| adjusted_primaries(d));
    process_prepared(d, &matrices, &input[..n], &mut out[..n]);
}

/// Prepare once for a walk over disjoint RGBA strips (sigmoid.c:725).
pub fn strip_processor(d: Data) -> impl Fn(&[f32], &mut [f32]) + Sync {
    let matrices = (d.color_processing == 0).then(|| adjusted_primaries(&d));
    move |src, dst| {
        assert_eq!(src.len(), dst.len());
        assert_eq!(src.len() % 4, 0);
        process_prepared(&d, &matrices, src, dst);
    }
}

fn process_prepared(d: &Data, matrices: &Option<(Mat, Mat, Mat)>, input: &[f32], out: &mut [f32]) {
    let n = out.len();
    lx_par::par_bands_mut(&mut out[..n], 4, 1_024, |i0, band| {
        let src = &input[i0 * 4..][..band.len()];
        #[cfg(target_arch = "x86_64")]
        // SAFETY: `available` includes the check for AVX2 and FMA.
        let done = if !lx_vmath::available() { 0 } else if let Some(m) = matrices {
            unsafe { wide::per_channel(d, m, src, band) }
        } else {
            unsafe { wide::ratio(d, src, band) }
        };
        #[cfg(not(target_arch = "x86_64"))]
        let done = 0;
        scalar(d, matrices.as_ref(), &src[done..], &mut band[done..]);
    });
}

#[test]
fn prepared_strips_match_whole_frame() {
    let src: Vec<_> = (0..4 * 2051).map(|i| (i % 113) as f32 / 71.0 - 0.1).collect();
    for color_processing in [0, 1] {
        let d = commit_params(&Params { color_processing, red_inset: 0.13, ..Params::default() });
        let mut expected = vec![0.0; src.len()];
        process(&d, &src, src.len() / 4, &mut expected);
        let render = strip_processor(d);
        let mut actual = vec![f32::NAN; src.len()];
        for (input, output) in src.chunks(4096).zip(actual.chunks_mut(4096)) {
            render(input, output);
        }
        for (a, b) in actual.iter().zip(expected) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }
}

fn scalar(d: &Data, matrices: Option<&(Mat, Mat, Mat)>, src: &[f32], dst: &mut [f32]) {
    let curve = |v| sigmoid(v, d.white_target, d.paper_exposure, d.film_fog, d.film_power, d.paper_power);
    for (src, dst) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        let px = [src[0], src[1], src[2]];
        let rgb = if let Some((pipe_to_base, base_to_rendering, rendering_to_pipe)) = matrices {
            let positive = desaturate(apply(pipe_to_base, px));
            let rendering = apply(base_to_rendering, positive);
            apply(rendering_to_pipe, preserve_hue(rendering, rendering.map(curve), d.hue_preservation))
        } else {
            rgb_ratio_values(d.white_target, d.black_target, d.paper_exposure, d.film_fog, d.film_power,
                d.paper_power, desaturate(px))
        };
        dst[..3].copy_from_slice(&rgb);
        dst[3] = src[3];
    }
}

/// Every lane of the eight-pixel path must return the scalar path's bits.
#[test]
fn eight_pixels_match_one_by_one() {
    let mut random = lx_vmath::testing::Random::new(1);
    for case in 0..60 {
        let mut p = Params { color_processing: case % 2, ..Params::default() };
        if case >= 4 {
            let mut unit = || random.unit();
            p.middle_grey_contrast = 0.7 + unit() * 2.0;
            p.contrast_skewness = if case % 3 == 0 { 0.0 } else { unit() * 2.0 - 1.0 };
            p.display_white_target = 20.0 + unit() * 400.0;
            p.display_black_target = unit() * 0.5;
            p.hue_preservation = unit() * 100.0;
            for v in [&mut p.red_inset, &mut p.green_inset, &mut p.blue_inset] { *v = unit() * 0.5; }
            for v in [&mut p.red_rotation, &mut p.green_rotation, &mut p.blue_rotation] { *v = unit() * 0.4 - 0.2; }
            p.purity = unit();
            p.base_primaries = case % 5;
        }
        let d = commit_params(&p);
        let matrices = (d.color_processing == 0).then(|| adjusted_primaries(&d));
        let input = random.pixels(1 << 15);
        let (mut fast, mut reference) = (vec![1.0; input.len()], vec![2.0; input.len()]);
        process(&d, &input, input.len() / 4, &mut fast);
        scalar(&d, matrices.as_ref(), &input, &mut reference);
        lx_vmath::testing::assert_same(&input, &fast, &reference, &format!("{p:?}"));
    }
}
pub mod primaries;
