//! DNG camera colour at the output of the base chromatic adaptation.
//! Matrices are row-major. All inversions and white-point arithmetic run once in f64.
use super::{RawSource, color};
use lx_history::{History, Instance};
use lx_op_channelmixerrgb as cat;
use lx_profiles::{CameraProfile, identity_matrix};
use std::sync::Arc;

type M = [f64; 9];
type V = [f64; 3];
const PRO_TO_XYZ: M = [
    0.7976749, 0.1351917, 0.0313534, 0.2880402, 0.7118741, 0.0000857, 0., 0., 0.82521,
];
fn rows(a: cat::Matrix) -> M {
    std::array::from_fn(|i| a[i / 3][i % 3] as f64)
}
fn diag(v: V) -> M {
    [v[0], 0., 0., 0., v[1], 0., 0., 0., v[2]]
}
fn mv(a: M, b: V) -> V {
    std::array::from_fn(|i| a[i * 3] * b[0] + a[i * 3 + 1] * b[1] + a[i * 3 + 2] * b[2])
}
fn mul(a: M, b: M) -> M {
    std::array::from_fn(|i| {
        let r = i / 3 * 3;
        let c = i % 3;
        a[r] * b[c] + a[r + 1] * b[c + 3] + a[r + 2] * b[c + 6]
    })
}
fn inv([a, b, c, d, e, f, g, h, i]: M) -> Option<M> {
    let adj = [
        e * i - f * h,
        c * h - b * i,
        b * f - c * e,
        f * g - d * i,
        a * i - c * g,
        c * d - a * f,
        d * h - e * g,
        b * g - a * h,
        a * e - b * d,
    ];
    let det = a * adj[0] + b * adj[3] + c * adj[6];
    (det.abs() > 1e-14).then(|| adj.map(|v| v / det))
}
fn normalize(a: M) -> M {
    let sums = mv(a, [1.; 3]);
    std::array::from_fn(|i| a[i] / sums[i / 3])
}
fn temperature(code: u16) -> f64 {
    match code {
        3 | 17 => 2856.,
        18 => 4874.,
        19 => 6774.,
        20 | 9 => 5500.,
        21 | 10 => 6500.,
        22 | 11 => 7500.,
        23 => 5000.,
        2 | 14 => 4150.,
        12 => 6400.,
        13 => 5000.,
        15 => 3525.,
        16 => 2925.,
        24 => 3200.,
        _ => 5500.,
    }
}
fn weight(p: &CameraProfile, cct: f64) -> f64 {
    let Some(second) = p.illuminant2 else {
        return 0.;
    };
    let a = temperature(p.illuminant1).recip();
    let b = temperature(second).recip();
    if a == b {
        0.
    } else {
        ((cct.recip() - a) / (b - a)).clamp(0., 1.)
    }
}
fn dng(p: &CameraProfile, w: f64, neutral: V) -> Option<M> {
    let blend =
        |a: M, b: Option<M>| b.map_or(a, |b| std::array::from_fn(|i| a[i] + w * (b[i] - a[i])));
    let calibration = blend(p.calibration1.unwrap_or(identity_matrix()), p.calibration2);
    if let Some(f) = p.forward_matrix1 {
        let to_reference = inv(calibration)?;
        let wb = diag(mv(to_reference, neutral).map(f64::recip));
        Some(mul(blend(f, p.forward_matrix2), mul(wb, to_reference)))
    } else {
        let xyz = inv(mul(calibration, p.color_matrix_at(w)))?;
        let b = rows(cat::XYZ_TO_BRADFORD_LMS);
        let src = mv(b, mv(xyz, neutral));
        let dst = mv(b, mv(PRO_TO_XYZ, [1.; 3]));
        let scale = diag(std::array::from_fn(|i| dst[i] / src[i]));
        Some(mul(inv(b)?, mul(scale, mul(b, xyz))))
    }
}

pub(crate) struct Look {
    pub calibration: Option<lx_op_sigmoid::primaries::Matrix>,
    pub hash: [u8; 32],
    pub profile: Option<Arc<CameraProfile>>,
    /// The table of a chosen look follows the one of the profile.
    pub extra: Option<Extra>,
    pub input: [f32; 9],
    pub output: [f32; 9],
    pub weight: f32,
    pub gain: f32,
}
pub(crate) fn prepare(source: &RawSource, history: &History, id: &Instance) -> Option<Look> {
    if id.priority != 0 {
        return None;
    }
    let look = prepare_profile(source, history, id);
    let Some(matrix) = calibration(history) else { return look };
    // Share the post-adaptation strip and resident dispatch. With no profile
    // or scene table there is no ProPhoto round trip or input sanitization.
    let mut look = look.unwrap_or(Look {
        calibration: None, hash: [0;32], profile: None, extra: None,
        input: [0.;9], output: [0.;9], weight: 0., gain: 1.,
    });
    look.calibration = Some(matrix);
    Some(look)
}

pub(super) fn calibration(history: &History) -> Option<lx_op_sigmoid::primaries::Matrix> {
    let v = history.calibration?;
    lx_op_sigmoid::primaries::Matrix::new(
        v[..6].try_into().unwrap(), std::array::from_fn(|i| std::array::from_fn(|j| v[6+i*3+j])))
}

fn prepare_profile(source: &RawSource, history: &History, id: &Instance) -> Option<Look> {
    let extra = history.scene_look().map(|(digest, look, amount)| (*digest, look.clone(), amount));
    let Some((hash, p)) = history.camera_profile.as_ref() else {
        let extra = extra?;
        let (_, _, work) = color::commit_channel_context(source, history, id).ok()?;
        return bare(extra, rows(work.rgb_to_xyz));
    };
    let (input, _) = color::commit_colorin(source, history).ok()?;
    let (params, ctx, work) = color::commit_channel_context(source, history, id).ok()?;
    let piece = cat::piece_at_process(&cat::commit_params(&params, &ctx), &ctx);
    let (basis, back, dest) = match piece.adaptation {
        cat::Adaptation::Cat16 => (
            rows(cat::XYZ_TO_CAT16_LMS),
            rows(cat::CAT16_LMS_TO_XYZ),
            [0.994535, 1.000997, 0.833036],
        ),
        cat::Adaptation::LinearBradford => (
            rows(cat::XYZ_TO_BRADFORD_LMS),
            rows(cat::BRADFORD_LMS_TO_XYZ),
            [0.996078, 1.020646, 0.818155],
        ),
        _ => (
            identity_matrix(),
            identity_matrix(),
            [0.964212, 1., 0.825188],
        ),
    };
    let illuminant = std::array::from_fn(|i| piece.illuminant[i] as f64);
    let white = mv(inv(basis)?, illuminant);
    let sum = white.iter().sum::<f64>();
    let cct = cat::xy_to_cct((white[0] / sum) as f32, (white[1] / sum) as f32) as f64;
    let w = weight(p, cct);
    let adapt = if piece.adaptation == cat::Adaptation::Rgb {
        identity_matrix()
    } else {
        mul(
            back,
            mul(
                diag(std::array::from_fn(|i| dest[i] / illuminant[i])),
                basis,
            ),
        )
    };
    let cam = std::array::from_fn(|i| input.cmatrix[i / 3 * 4 + i % 3] as f64);
    let gains = diag(std::array::from_fn(|i| ctx.chroma.d65_coeffs[i]));
    let t = mul(rows(work.xyz_to_rgb), mul(adapt, mul(cam, gains)));
    let mut look = build(*hash, p.clone(), t, rows(work.rgb_to_xyz), w)?;
    look.add(extra);
    Some(look)
}
type Extra = (Arc<lx_profiles::PreparedLook>, f32);
/// Only the table of a chosen look, without a camera profile.
fn bare((digest, table, amount): ([u8; 32], Arc<lx_profiles::PreparedLook>, f32), work: M) -> Option<Look> {
    let input = normalize(mul(inv(PRO_TO_XYZ)?, work));
    Some(Look {
        calibration: None,
        hash: digest,
        profile: None,
        input: input.map(|x| x as f32),
        output: inv(input)?.map(|x| x as f32),
        weight: 0.,
        gain: 1.,
        extra: Some((table, amount)),
    })
}
fn build(hash: [u8; 32], profile: Arc<CameraProfile>, t: M, work: M, w: f64) -> Option<Look> {
    // The inverse image of working white gives the chosen scene neutral, including custom WB.
    let undo = inv(t)?;
    let f = dng(&profile, w, mv(undo, [1.; 3]))?;
    let input = normalize(mul(inv(PRO_TO_XYZ)?, mul(f, undo))).map(|x| x as f32);
    // Use the inverse of the same white-normalized primaries transform.
    // Normalizing the inverse independently changes off-axis colours.
    let output = inv(normalize(mul(inv(PRO_TO_XYZ)?, work)))?.map(|x| x as f32);
    let gain = profile.baseline_exposure_offset.exp2();
    if !gain.is_finite() || !input.iter().all(|x| x.is_finite()) {
        return None;
    }
    Some(Look {
        calibration: None,
        hash,
        profile: Some(profile),
        extra: None,
        input,
        output,
        weight: w as f32,
        gain,
    })
}

mod kernel;
pub(crate) mod tone;
#[cfg(test)]
pub(crate) mod tests;
impl Look {
    pub(crate) fn add(&mut self, extra: Option<([u8; 32], Arc<lx_profiles::PreparedLook>, f32)>) {
        if let Some((digest, look, amount)) = extra {
            self.hash = lx_profiles::look_hash(&[self.hash, digest].concat());
            self.extra = Some((look, amount));
        }
    }
    pub(crate) fn apply(&self, pixels: &mut [f32]) {
        lx_par::par_bands_mut(pixels, 4, 1024, |_, band| self.strip(band));
    }
    pub(crate) fn strip(&self, pixels: &mut [f32]) {
        if self.profile.is_some() || self.extra.is_some() {
            self.profile_strip(pixels);
        }
        if let Some(m) = self.calibration { m.strip(pixels); }
    }
    fn profile_strip(&self, pixels: &mut [f32]) {
        #[cfg(target_arch = "x86_64")]
        let n = if lx_vmath::available() {
            unsafe { kernel::wide::run(self, pixels) }
        } else {
            0
        };
        #[cfg(not(target_arch = "x86_64"))]
        let n = 0;
        for px in pixels[n..].chunks_exact_mut(4) {
            let rgb = kernel::scalar::pixel(self, [px[0], px[1], px[2]]);
            px[..3].copy_from_slice(&rgb);
        }
    }
}
