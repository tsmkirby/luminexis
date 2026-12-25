//! CPU port of darktable 5.6.2 `colorin` matrix path (module params v7).
//!
//! Scalar f32 in the s4 operation order. `mat3inv` follows `libdarktable.dll`
//! (`mat3inv` VMA `0x1fd691c20`: float `divss` reciprocal, determinant summed
//! as `(c21 + c31) + c11`). Colourants are the unquantized lcms2 2.20
//! RGB→XYZ matrix (Bradford to D50) cast to f32 — `cmsReadTag` of a profile
//! just created does not present s15.16-rounded values. Per-pixel loops are
//! native Rust. The lcms2 pixel fallback (`process_lcms2_*`) uses lx-cms.
//!
//! `cbrtf`, `pow`, `powf`, `logf`, `exp2f`, `fminf` are the UCRT imports the s4
//! DLLs tail-call.

pub use lx_par::threads as kernel_threads;

#[cfg(target_arch = "x86_64")]
mod wide;

mod crt {
    #[link(name = "ucrt")]
    unsafe extern "C" {
        fn cbrtf(x: f32) -> f32;
        fn powf(x: f32, y: f32) -> f32;
        #[link_name = "pow"]
        fn pow_f64(x: f64, y: f64) -> f64;
        fn logf(x: f32) -> f32;
        fn exp2f(x: f32) -> f32;
        fn fminf(x: f32, y: f32) -> f32;
        fn fmaxf(x: f32, y: f32) -> f32;
    }
    #[inline]
    pub fn cbrt(x: f32) -> f32 { unsafe { cbrtf(x) } }
    #[inline]
    pub fn pow(x: f32, y: f32) -> f32 { unsafe { powf(x, y) } }
    pub fn powd(x: f64, y: f64) -> f64 { unsafe { pow_f64(x, y) } }
    #[inline]
    pub fn log(x: f32) -> f32 { unsafe { logf(x) } }
    #[inline]
    pub fn exp2(x: f32) -> f32 { unsafe { exp2f(x) } }
    #[inline]
    pub fn min(x: f32, y: f32) -> f32 { unsafe { fminf(x, y) } }
    #[inline]
    pub fn max(x: f32, y: f32) -> f32 { unsafe { fmaxf(x, y) } }
}

/// `dt_mark_colormatrix_invalid` writes this payload (`0x7fc00000`).
pub const INVALID_MATRIX: f32 = f32::from_bits(0x7fc0_0000);

pub const LUT_SAMPLES: usize = 0x10000;

/// `colorspaces.h` profile enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ProfileKind {
    File = 0,
    Srgb = 1,
    AdobeRgb = 2,
    LinRec709 = 3,
    LinRec2020 = 4,
    Xyz = 5,
    Lab = 6,
    EmbeddedIcc = 9,
    EmbeddedMatrix = 10,
    StandardMatrix = 11,
    EnhancedMatrix = 12,
}

/// `colorin.c` gamut-clipping enum. `Off` leaves `nrgb` null.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Normalize {
    Off = 0,
    Srgb = 1,
    AdobeRgb = 2,
    LinRec709 = 3,
    LinRec2020 = 4,
}

/// What `commit_params` was given after the enhanced/vendor/alternate fallback.
///
/// `XyzToCam` is the matrix `create_xyzimatrix_profile` inverts (standard
/// Adobe matrix, or the embedded D65 matrix). Built-in profiles supply
/// primaries directly.
#[derive(Clone, Copy, Debug)]
pub enum MatrixSource {
    /// Row-major XYZ→camera, 3×3.
    XyzToCam([f32; 9]),
    Builtin(ProfileKind),
}

#[derive(Clone, Debug)]
pub struct CommitRequest {
    pub source: MatrixSource,
    /// Working profile the pipe stores. Captures use linear Rec.2020.
    pub work: ProfileKind,
    pub normalize: Normalize,
    pub blue_mapping: bool,
    /// Image supports a colour matrix (`dt_image_is_matrix_correction_supported`).
    pub matrix_correction_supported: bool,
}

/// Committed matrix-path state. LUTs are present only when a channel is nonlinear.
#[derive(Clone, Debug)]
pub struct Piece {
    /// Row-major `dt_colormatrix_t` (4×4, last row and column zero).
    pub cmatrix: [f32; 16],
    pub nmatrix: [f32; 16],
    pub lmatrix: [f32; 16],
    pub unbounded: [[f32; 3]; 3],
    pub blue_mapping: bool,
    /// `dt_image_is_matrix_correction_supported`. Blue mapping runs only when both are set.
    pub matrix_correction_supported: bool,
    pub nonlinear_lut: bool,
    pub matrix_valid: bool,
    /// `type == LAB`: `process` copies pixels.
    pub lab_copy: bool,
    /// `mat3SSEinv(work colourants) * cmatrix`. Independent of gamut clipping.
    pub working: [[f32; 3]; 3],
    lut: Option<Box<[[f32; LUT_SAMPLES]; 3]>>,
    icc: Option<IccFallback>,
}

impl Piece {
    /// 3×3 camera→XYZ D50. Lab is the nonlinear step after this matrix.
    pub fn camera_to_lab(&self) -> [[f32; 3]; 3] {
        let mut m = [[0.0; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                m[r][c] = self.cmatrix[r * 4 + c];
            }
        }
        m
    }

    /// 3×3 camera→working RGB: `mat3SSEinv(work colourants) * cmatrix`.
    pub fn camera_to_working(&self) -> [[f32; 3]; 3] {
        self.working
    }

    /// Matrix-path `process`. `corr` is the late white-balance correction
    /// (`D65/as_shot`, already cast to f32). Blue mapping ignores it, matching
    /// `_process_cmatrix_bm`. `corr = [1,1,1,1]` is the uncorrected path.
    ///
    /// An invalid matrix dispatches to the committed ICC transform. An invalid
    /// piece without a transform returns `false`.
    pub fn process(&self, input: &[f32], output: &mut [f32], corr: [f32; 4]) -> bool {
        let n = input.len().min(output.len());
        let n = n - n % 4;
        if self.lab_copy {
            output[..n].copy_from_slice(&input[..n]);
            return true;
        }
        if !self.matrix_valid {
            return self.icc.as_ref().is_some_and(|icc| icc.process(&input[..n], &mut output[..n], corr, self.blue_mapping && self.matrix_correction_supported));
        }
        let blue = self.blue_mapping && self.matrix_correction_supported;
        let nonlinear = self.nonlinear_lut;
        let clipping = self.nmatrix[0].is_finite();
        lx_par::par_bands_mut(&mut output[..n], 4, 1024, |i0, band| {
            render(self, corr, blue, nonlinear, clipping, &input[i0 * 4..][..band.len()], band);
        });
        true
    }
}

fn render(p: &Piece, corr: [f32; 4], blue: bool, nonlinear: bool, clipping: bool, src: &[f32], dst: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    let done = if !lx_vmath::available() || (nonlinear || blue && p.lut.is_some()) { 0 } else {
        // SAFETY: `available` includes the check for AVX2 and FMA.
        unsafe { wide::camera(p, corr, blue, clipping, src, dst) }
    };
    #[cfg(not(target_arch = "x86_64"))]
    let done = 0;
    scalar(p, corr, blue, nonlinear, clipping, &src[done..], &mut dst[done..]);
}

fn scalar(p: &Piece, corr: [f32; 4], blue: bool, nonlinear: bool, clipping: bool, src: &[f32], dst: &mut [f32]) {
    for (src, dst) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        dst.copy_from_slice(&pixel(p, [src[0], src[1], src[2], src[3]], corr, blue, nonlinear, clipping));
    }
}

fn pixel(p: &Piece, px: [f32; 4], corr: [f32; 4], blue: bool, nonlinear: bool, clipping: bool) -> [f32; 4] {
    if blue {
        // `_process_cmatrix_bm`: LUT or raw, then blue mapping, then matrix. `corr` is unused.
        let mut cam = [0.0; 4];
        for c in 0..3 {
            cam[c] = shaped(p, c, px[c]);
        }
        apply_blue_mapping(&mut cam);
        if !clipping {
            let xyz = mul_rows(&p.cmatrix, cam, Sum::Blue);
            xyz_to_lab(xyz)
        } else {
            // nmatrix is `a + (c + b)`; lmatrix is the fast `(b + a) + c`.
            let nrgb = clip4(mul_rows(&p.nmatrix, cam, Sum::BlueClip));
            let xyz = mul_rows(&p.lmatrix, nrgb, Sum::Fast);
            xyz_to_lab(xyz)
        }
    } else {
        let cam = [px[0] * corr[0], px[1] * corr[1], px[2] * corr[2], 1.0];
        let cam = if nonlinear { shape_cam(p, cam) } else { cam };
        if !clipping {
            let xyz = mul_rows(&p.cmatrix, cam, Sum::Fast);
            xyz_to_lab(xyz)
        } else {
            let nrgb = clip4(mul_rows(&p.nmatrix, cam, Sum::Fast));
            let xyz = mul_rows(&p.lmatrix, nrgb, Sum::Fast);
            xyz_to_lab(xyz)
        }
    }
}

fn shaped(p: &Piece, c: usize, v: f32) -> f32 {
    let Some(lut) = p.lut.as_ref() else { return v };
    if lut[c][0] < 0.0 {
        v
    } else if v < 1.0 {
        lerp_lut(&lut[c], v)
    } else {
        eval_exp(&p.unbounded[c], v)
    }
}

fn shape_cam(p: &Piece, mut cam: [f32; 4]) -> [f32; 4] {
    for c in 0..3 {
        cam[c] = shaped(p, c, cam[c]);
    }
    cam
}

/// `colorin.c` `_lerp_lut`. `v < 1`.
fn lerp_lut(lut: &[f32; LUT_SAMPLES], v: f32) -> f32 {
    let z = crt::max(v, 0.0);
    let ft = z * (LUT_SAMPLES as f32 - 1.0);
    let t = ft as i32 as usize;
    let f = ft - t as f32;
    let l1 = lut[t];
    let l2 = lut[t + 1];
    l1 * (1.0 - f) + l2 * f
}

fn eval_exp(coeff: &[f32; 3], x: f32) -> f32 {
    coeff[1] * crt::pow(x * coeff[0], coeff[2])
}

/// `colorin.c` `_apply_blue_mapping`, in the association libcolorin.dll
/// actually emits. `amount / (1 - bound_z) = 0.22` is one constant
/// (`0x3e6147ae`), and `YY / bound_Y` is `YY + YY`.
fn apply_blue_mapping(cam: &mut [f32; 4]) {
    let yy = (cam[0] + cam[1]) + cam[2];
    if yy > 0.0 {
        let zz = cam[2] / yy;
        let bound = 0.5f32;
        if zz > bound {
            let lim = crt::min(1.0, yy + yy);
            let gain = f32::from_bits(0x3e61_47ae);
            let t = ((zz - bound) * gain) * lim;
            cam[1] += t;
            cam[2] -= t;
        }
    }
}

/// `dt_apply_color_matrix_by_row` after the kernel packs columns of the
/// matrix into rows. `out[r] = M[r][0]*R + M[r][1]*G + M[r][2]*B`, no FMA.
///
/// libcolorin.dll does not use the source's left association.
/// Fast and proper add `(G*col1 + R*col0) + B*col2`.
/// Blue mapping, no gamut clip, adds `(B*col2 + G*col1) + R*col0`.
/// Blue mapping's clip to the normalize space adds `R*col0 + (B*col2 + G*col1)`,
/// then the Lab matrix uses the fast order.
#[derive(Clone, Copy)]
enum Sum {
    Fast,
    Blue,
    BlueClip,
}

fn mul_rows(cmatrix: &[f32; 16], cam: [f32; 4], sum: Sum) -> [f32; 4] {
    let mut xyz = [0.0; 4];
    for r in 0..3 {
        let a = cmatrix[r * 4] * cam[0];
        let b = cmatrix[r * 4 + 1] * cam[1];
        let c = cmatrix[r * 4 + 2] * cam[2];
        xyz[r] = match sum {
            Sum::Fast => (b + a) + c,
            Sum::Blue => (c + b) + a,
            Sum::BlueClip => a + (c + b),
        };
    }
    xyz
}

/// UCRT cbrtf for positive normal Lab inputs, with separate f32 operations.
/// Other runtimes and exceptional values retain their platform implementation.
#[inline(always)]
#[cfg(all(windows, target_arch = "x86_64"))]
fn normal_root(x: f32) -> f32 {
    let bits = x.to_bits();
    let e = (bits >> 23) as i32 - 126;
    // ceil(e / 3) over the normal exponent range.
    let q = ((e + 302) * 43691 >> 17) - 100;
    let m = f32::from_bits((bits & 0x7fffff) | (((126 + e - 3 * q) as u32) << 23));
    let a = m * f32::from_bits(0x3e79a416) + f32::from_bits(0x3f754413);
    let c = a * m + f32::from_bits(0x3da1a0cf);
    let est = c / (m + f32::from_bits(0x3e8f2a5a));
    let d = est * est + (0.5 * m) / est;
    let r = (est + (1.5 * m) / d) * 0.5;
    f32::from_bits((r.to_bits() as i32 + (q << 23)) as u32)
}

/// One guard per group keeps the positive-normal polynomial vectorizable.
#[inline(always)]
pub fn lab_roots<const N: usize>(values: [f32; N]) -> [f32; N] {
    #[cfg(all(windows, target_arch = "x86_64"))]
    if values.iter().all(|&x| x.is_normal() && x > 0.0) {
        return values.map(normal_root);
    }
    values.map(crt::cbrt)
}

/// `dt_XYZ_to_Lab` (`colorspaces_inline_conversions.h`). UCRT `cbrtf`.
fn xyz_to_lab(xyz: [f32; 4]) -> [f32; 4] {
    // Constant-folded in libcolorin.dll .rdata (not a runtime divss).
    let d50_inv = [
        f32::from_bits(0x3f84_c0a6),
        1.0,
        f32::from_bits(0x3f9b_2b9b),
        0.0,
    ];
    let epsilon = f32::from_bits(0x3c11_1aa7);
    let kappa = f32::from_bits(0x4461_d2f7);
    let mut f = [0.0; 4];
    let v: [f32; 4] = std::array::from_fn(|i| xyz[i] * d50_inv[i]);
    let roots = lab_roots([v[0], v[1], v[2]].map(|x| if x > epsilon { x } else { 1.0 }));
    for i in 0..4 {
        let x = v[i];
        f[i] = if x > epsilon {
            roots[i]
        } else {
            // `-ffast-math` turns `/ 116` into a multiply by the folded reciprocal.
            let inv_116 = 1.0f32 / 116.0;
            (kappa * x + 16.0) * inv_116
        };
    }
    let tmp1 = [f[1], f[0], f[2], f[3]];
    let tmp2 = [0.0, f[1], f[1], 0.0];
    let coeff = [116.0, 500.0, -200.0, 0.0];
    let offset = [16.0, 0.0, 0.0, 0.0];
    let mut lab = [0.0; 4];
    for c in 0..4 {
        lab[c] = (coeff[c] * (tmp1[c] - tmp2[c])) - offset[c];
    }
    lab
}

/// Linear working RGB to Lab, as used at the CPU colour-space boundary in
/// `common/iop_profile.c`. The matrix rows map working RGB to XYZ D50.
pub fn linear_rgb_to_lab(matrix: &[[f32; 4]; 4], input: &[f32], output: &mut [f32]) {
    let n = (input.len().min(output.len()) / 4) * 4;
    let rows: [f32; 16] = std::array::from_fn(|i| matrix[i / 4][i % 4]);
    lx_par::par_bands_mut(&mut output[..n], 4, 1024, |start, band| {
        let src = &input[start * 4..][..band.len()];
        #[cfg(target_arch = "x86_64")]
        // SAFETY: `available` includes the check for AVX2 and FMA.
        let done = if lx_vmath::available() { unsafe { wide::working(&rows, src, band) } } else { 0 };
        #[cfg(not(target_arch = "x86_64"))]
        let done = 0;
        working_scalar(&rows, &src[done..], &mut band[done..]);
    });
}

fn working_scalar(rows: &[f32; 16], src: &[f32], dst: &mut [f32]) {
    for (src, dst) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        dst.copy_from_slice(&xyz_to_lab(mul_rows(rows, [src[0], src[1], src[2], 0.0], Sum::Fast)));
    }
}

fn clip4(mut v: [f32; 4]) -> [f32; 4] {
    for c in 0..4 {
        v[c] = crt::min(crt::max(v[c], 0.0), 1.0);
    }
    v
}

/// Scene-referred exposure that sits between demosaic and colorin.
/// `exposure = 0.7`, `black = -2^-12` for a non-monochrome RAW.
/// Returns `(black, scale)` with `scale = 1 / (exp2f(-0.7) - black)`.
pub fn scene_exposure_scale() -> (f32, f32) {
    let black = -1.0f32 / 4096.0;
    let white = crt::exp2(-0.7);
    let scale = 1.0 / (white - black);
    (black, scale)
}

/// Late correction ` (float)(D65_double / as_shot_double) `.
///
/// `D65` is the bogus daylight from `dt_colorspaces_conversion_matrices_rgb`
/// (dcraw `cam_xyz_coeff` on the XYZ→camera matrix). `as_shot` is the applied
/// white balance. Channel 3 is included because `process` builds a 4-wide coeff.
pub fn late_correction(xyz_to_cam: &[f32; 9], as_shot: [f64; 4]) -> [f32; 4] {
    let d65 = bogus_d65(xyz_to_cam);
    let mut corr = [0.0; 4];
    for k in 0..4 {
        corr[k] = (d65[k] / as_shot[k]) as f32;
    }
    corr
}

/// `mul[i] = 1/row_sum`, then green-normalised. Doubles, matching temperature.c.
pub fn bogus_d65(xyz_to_cam: &[f32; 9]) -> [f64; 4] {
    const RGB_TO_XYZ: [[f64; 3]; 3] = [
        [0.412453, 0.357580, 0.180423],
        [0.212671, 0.715160, 0.072169],
        [0.019334, 0.119193, 0.950227],
    ];
    let mut mul = [0.0; 4];
    for i in 0..3 {
        let mut num = 0.0;
        for j in 0..3 {
            let mut rgb = 0.0;
            for k in 0..3 {
                rgb += xyz_to_cam[i * 3 + k] as f64 * RGB_TO_XYZ[k][j];
            }
            num += rgb;
        }
        mul[i] = 1.0 / num;
    }
    mul[3] = 1.0;
    if mul[1] != 0.0 {
        let g = mul[1];
        mul[0] /= g;
        mul[2] /= g;
        mul[3] /= g;
        mul[1] = 1.0;
    }
    mul
}

pub fn commit(req: &CommitRequest) -> Piece {
    let lab_copy = matches!(req.source, MatrixSource::Builtin(ProfileKind::Lab));
    if lab_copy {
        let mut cmatrix = [0.0; 16];
        cmatrix[0] = INVALID_MATRIX;
        let mut nmatrix = [0.0; 16];
        nmatrix[0] = INVALID_MATRIX;
        let mut lmatrix = [0.0; 16];
        lmatrix[0] = INVALID_MATRIX;
        return Piece {
            cmatrix,
            nmatrix,
            lmatrix,
            unbounded: [[0.0, 0.0, 0.0]; 3],
            blue_mapping: req.blue_mapping,
            matrix_correction_supported: req.matrix_correction_supported,
            nonlinear_lut: false,
            matrix_valid: false,
            lab_copy: true,
            working: [[0.0; 3]; 3],
            lut: None,
            icc: None,
        };
    }

    let (colorants, curves) = match req.source {
        MatrixSource::XyzToCam(m) => (profile_from_xyz_to_cam(&m), Curve::Linear),
        MatrixSource::Builtin(kind) => builtin(kind),
    };
    let cmatrix = pad3(colorants);
    let mut lut = None;
    let mut unbounded = [[-1.0, 0.0, 0.0]; 3];
    let mut nonlinear = false;
    if let Curve::Parametric(params) = curves {
        let mut samples = Box::new([[0.0; LUT_SAMPLES]; 3]);
        for c in 0..3 {
            // `-ffast-math` rewrites `k / (LUT_SAMPLES - 1)` as a multiply
            // by the reciprocal. That is not the same as a divss.
            let inv = 1.0f32 / (LUT_SAMPLES as f32 - 1.0);
            for k in 0..LUT_SAMPLES {
                let x = k as f32 * inv;
                samples[c][k] = eval_parametric(params, x);
            }
            if samples[c][0] >= 0.0 {
                nonlinear = true;
                unbounded[c] = estimate_exp(&samples[c]);
            }
        }
        lut = Some(samples);
    }

    let (nmatrix, lmatrix) = if req.normalize == Normalize::Off {
        let mut n = [0.0; 16];
        n[0] = INVALID_MATRIX;
        let mut l = [0.0; 16];
        l[0] = INVALID_MATRIX;
        (n, l)
    } else {
        let kind = match req.normalize {
            Normalize::Srgb => ProfileKind::Srgb,
            Normalize::AdobeRgb => ProfileKind::AdobeRgb,
            Normalize::LinRec709 => ProfileKind::LinRec709,
            Normalize::LinRec2020 => ProfileKind::LinRec2020,
            Normalize::Off => unreachable!(),
        };
        let (work_in, _) = builtin(kind);
        // Output profile inverts with mat3SSEinv (float reciprocal).
        let omat = mat3sseinv_pad(&pad3(work_in));
        let nmatrix = colormatrix_mul(&omat, &cmatrix);
        let lmatrix = pad3(work_in);
        (nmatrix, lmatrix)
    };

    let working = working_of(&cmatrix, req.work);
    Piece {
        cmatrix,
        nmatrix,
        lmatrix,
        unbounded,
        blue_mapping: req.blue_mapping,
        matrix_correction_supported: req.matrix_correction_supported,
        nonlinear_lut: nonlinear,
        matrix_valid: cmatrix[0].is_finite(),
        lab_copy: false,
        working,
        lut,
        icc: None,
    }
}

fn working_of(cmatrix: &[f32; 16], work: ProfileKind) -> [[f32; 3]; 3] {
    let (work_in, _) = builtin(work);
    let omat = mat3sseinv_pad(&pad3(work_in));
    let n = colormatrix_mul(&omat, cmatrix);
    let mut m = [[0.0; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            m[r][c] = n[r * 4 + c];
        }
    }
    m
}

#[derive(Clone, Copy)]
enum Curve {
    Linear,
    /// lcms2 parametric type 4: `Y = (aX+b)^g` above `d`, else `cX`.
    Parametric([f64; 5]),
}

/// `libdarktable.dll` `mat3inv`. `src` and the result are row-major 3×3.
fn mat3inv_dll(src: &[f32; 9]) -> [f32; 9] {
    let a = |y: usize, x: usize| src[(y - 1) * 3 + (x - 1)];
    let c11 = a(3, 3) * a(2, 2) - a(3, 2) * a(2, 3);
    let t21 = (a(3, 2) * a(1, 3) - a(3, 3) * a(1, 2)) * a(2, 1);
    let t31 = (a(2, 3) * a(1, 2) - a(2, 2) * a(1, 3)) * a(3, 1);
    let det = (t21 + t31) + a(1, 1) * c11;
    let inv_det = 1.0f32 / det;
    let mut dst = [0.0; 9];
    let put = |dst: &mut [f32; 9], y: usize, x: usize, v: f32| {
        dst[(y - 1) * 3 + (x - 1)] = v;
    };
    put(&mut dst, 1, 1, inv_det * (a(3, 3) * a(2, 2) - a(3, 2) * a(2, 3)));
    put(&mut dst, 1, 2, inv_det * (a(3, 2) * a(1, 3) - a(3, 3) * a(1, 2)));
    put(&mut dst, 1, 3, inv_det * (a(2, 3) * a(1, 2) - a(2, 2) * a(1, 3)));
    put(&mut dst, 2, 1, inv_det * (a(3, 1) * a(2, 3) - a(3, 3) * a(2, 1)));
    put(&mut dst, 2, 2, inv_det * (a(3, 3) * a(1, 1) - a(3, 1) * a(1, 3)));
    put(&mut dst, 2, 3, inv_det * (a(2, 1) * a(1, 3) - a(2, 3) * a(1, 1)));
    put(&mut dst, 3, 1, inv_det * (a(3, 2) * a(2, 1) - a(3, 1) * a(2, 2)));
    put(&mut dst, 3, 2, inv_det * (a(3, 1) * a(1, 2) - a(3, 2) * a(1, 1)));
    put(&mut dst, 3, 3, inv_det * (a(2, 2) * a(1, 1) - a(2, 1) * a(1, 2)));
    dst
}

/// `matrices.c` `mat3SSEinv`. Float reciprocal, source association. Padded 4×4.
fn mat3sseinv_pad(src: &[f32; 16]) -> [f32; 16] {
    let a = |y: usize, x: usize| src[(y - 1) * 4 + (x - 1)];
    let det = a(1, 1) * (a(3, 3) * a(2, 2) - a(3, 2) * a(2, 3))
        - a(2, 1) * (a(3, 3) * a(1, 2) - a(3, 2) * a(1, 3))
        + a(3, 1) * (a(2, 3) * a(1, 2) - a(2, 2) * a(1, 3));
    let inv_det = 1.0f32 / det;
    let mut dst = [0.0; 16];
    let put = |dst: &mut [f32; 16], y: usize, x: usize, v: f32| {
        dst[(y - 1) * 4 + (x - 1)] = v;
    };
    put(&mut dst, 1, 1, inv_det * (a(3, 3) * a(2, 2) - a(3, 2) * a(2, 3)));
    put(&mut dst, 1, 2, -inv_det * (a(3, 3) * a(1, 2) - a(3, 2) * a(1, 3)));
    put(&mut dst, 1, 3, inv_det * (a(2, 3) * a(1, 2) - a(2, 2) * a(1, 3)));
    put(&mut dst, 2, 1, -inv_det * (a(3, 3) * a(2, 1) - a(3, 1) * a(2, 3)));
    put(&mut dst, 2, 2, inv_det * (a(3, 3) * a(1, 1) - a(3, 1) * a(1, 3)));
    put(&mut dst, 2, 3, -inv_det * (a(2, 3) * a(1, 1) - a(2, 1) * a(1, 3)));
    put(&mut dst, 3, 1, inv_det * (a(3, 2) * a(2, 1) - a(3, 1) * a(2, 2)));
    put(&mut dst, 3, 2, -inv_det * (a(3, 2) * a(1, 1) - a(3, 1) * a(1, 2)));
    put(&mut dst, 3, 3, inv_det * (a(2, 2) * a(1, 1) - a(2, 1) * a(1, 2)));
    dst
}

/// `dt_colormatrix_mul`: `dst[k][i] = sum_j m1[k][j] * m2[j][i]`, j inner, left-associated.
fn colormatrix_mul(m1: &[f32; 16], m2: &[f32; 16]) -> [f32; 16] {
    let mut dst = [0.0; 16];
    for k in 0..3 {
        for i in 0..4 {
            let mut sum = 0.0;
            for j in 0..3 {
                sum += m1[k * 4 + j] * m2[j * 4 + i];
            }
            dst[k * 4 + i] = sum;
        }
    }
    dst
}

fn pad3(m: [[f32; 3]; 3]) -> [f32; 16] {
    let mut p = [0.0; 16];
    for r in 0..3 {
        for c in 0..3 {
            p[r * 4 + c] = m[r][c];
        }
    }
    p
}

/// Camera-matrix profile: invert, chromaticity, `cmsXYZ2xyY` of darktable's D65, Bradford.
fn profile_from_xyz_to_cam(xyz_to_cam: &[f32; 9]) -> [[f32; 3]; 3] {
    let im = mat3inv_dll(xyz_to_cam);
    let mut prim = [(0.0f64, 0.0f64); 3];
    for k in 0..3 {
        let norm = (im[k] + im[3 + k]) + im[6 + k];
        let x = im[k] / norm;
        let y = im[3 + k] / norm;
        prim[k] = (x as f64, y as f64);
    }
    // `colorspaces.c` `d65`, then `cmsXYZ2xyY`.
    let white = xyz_to_xyy([0.95045471, 1.0, 1.08905029]);
    rgb_to_xyz_d50(white, prim)
}

fn builtin(kind: ProfileKind) -> ([[f32; 3]; 3], Curve) {
    // `colorspaces.h` `D65xyY`. ProPhoto would use D50; it is not on this path.
    let d65 = (0.31271, 0.32902);
    let (prim, curve) = match kind {
        ProfileKind::Srgb | ProfileKind::LinRec709 => (
            [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)],
            if kind == ProfileKind::Srgb {
                // `cmsBuildParametricToneCurve` type 4, sRGB decoding curve.
                Curve::Parametric([2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045])
            } else {
                Curve::Linear
            },
        ),
        ProfileKind::AdobeRgb => (
            [(0.64, 0.33), (0.21, 0.71), (0.15, 0.06)],
            Curve::Parametric([2.19921875, 1.0, 0.0, 0.0, 0.0]),
        ),
        ProfileKind::LinRec2020 => ([(0.708, 0.292), (0.170, 0.797), (0.131, 0.046)], Curve::Linear),
        ProfileKind::Lab | ProfileKind::Xyz | ProfileKind::File | ProfileKind::EmbeddedIcc
        | ProfileKind::EmbeddedMatrix | ProfileKind::StandardMatrix | ProfileKind::EnhancedMatrix => {
            ([(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)], Curve::Linear)
        }
    };
    (rgb_to_xyz_d50(d65, prim), curve)
}

fn xyz_to_xyy(xyz: [f64; 3]) -> (f64, f64) {
    let sum = (xyz[0] + xyz[1]) + xyz[2];
    (xyz[0] / sum, xyz[1] / sum)
}

/// lcms2 `_cmsBuildRGB2XYZtransferMatrix` + Bradford adaptation to D50, then `(float)` cast.
fn rgb_to_xyz_d50(white_xy: (f64, f64), prim_xy: [(f64, f64); 3]) -> [[f32; 3]; 3] {
    let (xn, yn) = white_xy;
    let (xr, yr) = prim_xy[0];
    let (xg, yg) = prim_xy[1];
    let (xb, yb) = prim_xy[2];
    let prim = [
        [xr, xg, xb],
        [yr, yg, yb],
        [1.0 - xr - yr, 1.0 - xg - yg, 1.0 - xb - yb],
    ];
    let inv = mat_inv_d(prim);
    let wp = [xn / yn, 1.0, (1.0 - xn - yn) / yn];
    let coef = mat_vec(inv, wp);
    let mut r = [
        [coef[0] * xr, coef[1] * xg, coef[2] * xb],
        [coef[0] * yr, coef[1] * yg, coef[2] * yb],
        [
            coef[0] * (1.0 - xr - yr),
            coef[1] * (1.0 - xg - yg),
            coef[2] * (1.0 - xb - yb),
        ],
    ];
    let dn = xyy_to_xyz([white_xy.0, white_xy.1, 1.0]);
    let bradford = adapt(dn, [0.9642, 1.0, 0.8249]);
    r = mat_mul(bradford, r);
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = r[i][j] as f32;
        }
    }
    out
}

fn xyy_to_xyz(xyy: [f64; 3]) -> [f64; 3] {
    [
        (xyy[0] / xyy[1]) * xyy[2],
        xyy[2],
        ((1.0 - xyy[0] - xyy[1]) / xyy[1]) * xyy[2],
    ]
}

const BRADFORD: [[f64; 3]; 3] = [
    [0.8951, 0.2664, -0.1614],
    [-0.7502, 1.7135, 0.0367],
    [0.0389, -0.0685, 1.0296],
];

/// Von Kries: `B^{-1} * diag(dst/src) * B`.
fn adapt(from: [f64; 3], to: [f64; 3]) -> [[f64; 3]; 3] {
    let inv = mat_inv_d(BRADFORD);
    let cs = mat_vec(BRADFORD, from);
    let cd = mat_vec(BRADFORD, to);
    let cone = [
        [cd[0] / cs[0], 0.0, 0.0],
        [0.0, cd[1] / cs[1], 0.0],
        [0.0, 0.0, cd[2] / cs[2]],
    ];
    mat_mul(inv, mat_mul(cone, BRADFORD))
}

fn mat_vec(a: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        (a[0][0] * v[0] + a[0][1] * v[1]) + a[0][2] * v[2],
        (a[1][0] * v[0] + a[1][1] * v[1]) + a[1][2] * v[2],
        (a[2][0] * v[0] + a[2][1] * v[1]) + a[2][2] * v[2],
    ]
}

fn mat_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = (a[i][0] * b[0][j] + a[i][1] * b[1][j]) + a[i][2] * b[2][j];
        }
    }
    r
}

fn mat_inv_d(a: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let c0 = a[1][1] * a[2][2] - a[1][2] * a[2][1];
    let c1 = -a[1][0] * a[2][2] + a[1][2] * a[2][0];
    let c2 = a[1][0] * a[2][1] - a[1][1] * a[2][0];
    let det = (a[0][0] * c0 + a[0][1] * c1) + a[0][2] * c2;
    [
        [
            c0 / det,
            (a[0][2] * a[2][1] - a[0][1] * a[2][2]) / det,
            (a[0][1] * a[1][2] - a[0][2] * a[1][1]) / det,
        ],
        [
            c1 / det,
            (a[0][0] * a[2][2] - a[0][2] * a[2][0]) / det,
            (a[0][2] * a[1][0] - a[0][0] * a[1][2]) / det,
        ],
        [
            c2 / det,
            (a[0][1] * a[2][0] - a[0][0] * a[2][1]) / det,
            (a[0][0] * a[1][1] - a[0][1] * a[1][0]) / det,
        ],
    ]
}

/// lcms2 2.20 `cmsEvalToneCurveFloat`: the parametric equation runs in f64
/// (`pow`) and the result is cast to f32. A float input promotes to f64 before
/// the `x >= d` test, so a float that equals `d` in f32 can still take the
/// linear segment. Gamma-only (type 1) when `a == 1` and `b == d == 0`.
fn eval_parametric(p: [f64; 5], x: f32) -> f32 {
    let xd = x as f64;
    if p[1] == 1.0 && p[2] == 0.0 && p[4] == 0.0 {
        crt::powd(xd, p[0]) as f32
    } else if xd >= p[4] {
        crt::powd(p[1] * xd + p[2], p[0]) as f32
    } else {
        (p[3] * xd) as f32
    }
}

fn estimate_exp(lut: &[f32; LUT_SAMPLES]) -> [f32; 3] {
    let x = [0.7f32, 0.8, 0.9, 1.0];
    let mut y = [0.0; 4];
    for i in 0..4 {
        y[i] = lerp_lut_commit(lut, x[i]);
    }
    let x0 = x[3];
    let y0 = y[3];
    let mut g = 0.0;
    let mut cnt = 0.0;
    for k in 0..3 {
        let yy = y[k] / y0;
        let xx = x[k] / x0;
        if yy > 0.0 && xx > 0.0 {
            g += crt::log(y[k] / y0) / crt::log(x[k] / x0);
            cnt += 1.0;
        }
    }
    if cnt != 0.0 {
        g *= 1.0 / cnt;
    } else {
        g = 1.0;
    }
    [1.0 / x0, y0, g]
}

/// `lerp_lut` used while fitting unbounded coeffs (`colorin.c` `lerp_lut`, not `_lerp_lut`).
fn lerp_lut_commit(lut: &[f32; LUT_SAMPLES], v: f32) -> f32 {
    let ft = crt::min(crt::max(v * (LUT_SAMPLES as f32 - 1.0), 0.0), LUT_SAMPLES as f32 - 1.0);
    let t_lim = LUT_SAMPLES as f32 - 2.0;
    let t = if ft < t_lim { ft } else { t_lim };
    let ti = t as i32 as usize;
    let f = ft - ti as f32;
    lut[ti] * (1.0 - f) + lut[ti + 1] * f
}


/// An invalid-matrix input profile, with optional normalization through RGB.
#[derive(Clone, Debug)]
struct IccFallback {
    first: lx_cms::Transform,
    normalized_to_lab: Option<lx_cms::Transform>,
}
impl IccFallback {
    fn process(&self, input: &[f32], output: &mut [f32], corr: [f32; 4], blue: bool) -> bool {
        lx_par::par_bands_mut(output, 4, 1024, |i, band| {
            let source = &input[i * 4..i * 4 + band.len()];
            if blue {
                for (src, dst) in source.chunks_exact(4).zip(band.chunks_exact_mut(4)) {
                    let mut pixel = [src[0], src[1], src[2], dst[3]];
                    apply_blue_mapping(&mut pixel);
                    dst.copy_from_slice(&pixel);
                }
                self.first.apply_in_place_serial(band).expect("whole pixel band");
            } else if corr[..3] != [1.0; 3] {
                let mut scratch = source.to_vec();
                for pixel in scratch.chunks_exact_mut(4) {
                    for c in 0..4 { pixel[c] *= corr[c]; }
                }
                self.first.apply_serial(&scratch, band).expect("whole pixel band");
            } else {
                self.first.apply_serial(source, band).expect("whole pixel band");
            }
            if let Some(second) = &self.normalized_to_lab {
                for value in band.iter_mut() { *value = crt::min(crt::max(*value, 0.0), 1.0); }
                second.apply_in_place_serial(band).expect("whole pixel band");
            }
        });
        true
    }
}

/// Commit the lcms2 fallback after profile resolution and matrix rejection.
/// The caller provides the selected normalization profile, if any.
pub fn commit_icc(profile: &lx_cms::Profile, format: lx_cms::Format,
    normalization: Option<&lx_cms::Profile>, intent: lx_cms::Intent,
    blue_mapping: bool, matrix_correction_supported: bool) -> Result<Piece, lx_cms::Error> {
    use lx_cms::{Flags, Format, Profile, Transform};
    let lab = Profile::lab();
    let direct = match Transform::new(profile, format, &lab, Format::LabA, intent, Flags::NONE) {
        Ok(transform) => transform,
        Err(_) => {
            // C:1530-1544: unsupported input is replaced by linear Rec709.
            return Ok(commit(&CommitRequest { source: MatrixSource::Builtin(ProfileKind::LinRec709),
                work: ProfileKind::LinRec2020, normalize: Normalize::Off, blue_mapping, matrix_correction_supported }));
        }
    };
    // The source also constructs the direct transform when normalization is selected.
    // If either clipping transform fails, it drops the normalization and uses that direct transform.
    let normalized = normalization.and_then(|profile_norm| {
        let first = Transform::new(profile, format, profile_norm, Format::Rgba, intent, Flags::NONE).ok()?;
        let second = Transform::new(profile_norm, Format::Rgba, &lab, Format::LabA, intent, Flags::NONE).ok()?;
        Some((first, second))
    });
    let (first, normalized_to_lab) = match normalized {
        Some((first, second)) => (first, Some(second)),
        None => (direct, None),
    };
    let mut piece = commit(&CommitRequest { source: MatrixSource::Builtin(ProfileKind::Lab),
        work: ProfileKind::LinRec2020, normalize: Normalize::Off, blue_mapping, matrix_correction_supported });
    piece.lab_copy = false;
    piece.icc = Some(IccFallback { first, normalized_to_lab });
    Ok(piece)
}

/// Every lane of the eight-pixel path must return the scalar path's bits.
#[test]
fn eight_pixels_match_one_by_one() {
    let mut random = lx_vmath::testing::Random::new(4);
    let mut matrix = |scale: f32| -> [f32; 16] {
        std::array::from_fn(|i| if i % 4 == 3 || i > 11 { 0.0 } else if i % 5 == 0 { 1.0 } else { (random.unit() - 0.5) * scale })
    };
    for case in 0..40 {
        let p = Piece {
            cmatrix: matrix(0.6), nmatrix: matrix(0.6), lmatrix: matrix(0.6), unbounded: [[0.0; 3]; 3],
            blue_mapping: true, matrix_correction_supported: true, nonlinear_lut: false, matrix_valid: true,
            lab_copy: false, working: [[0.0; 3]; 3], lut: None, icc: None,
        };
        let corr = if case % 3 == 0 { [1.0; 4] } else { [1.1, 0.97, 1.4, 1.0] };
        let rows = matrix(0.4);
        let input = lx_vmath::testing::Random::new(case).pixels(1 << 14);
        let (mut fast, mut reference) = (vec![1.0; input.len()], vec![2.0; input.len()]);
        for (blue, clipping) in [(false, false), (false, true), (true, false), (true, true)] {
            render(&p, corr, blue, false, clipping, &input, &mut fast);
            scalar(&p, corr, blue, false, clipping, &input, &mut reference);
            lx_vmath::testing::assert_same(&input, &fast, &reference, &format!("blue {blue}, clipping {clipping}"));
        }
        linear_rgb_to_lab(&std::array::from_fn(|r| std::array::from_fn(|c| rows[r * 4 + c])), &input, &mut fast);
        working_scalar(&rows, &input, &mut reference);
        lx_vmath::testing::assert_same(&input, &fast, &reference, "working RGB");
    }
}
