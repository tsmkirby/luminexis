// SPDX-License-Identifier: GPL-3.0-or-later
//! Native, scene-linear profiled denoise based on darktable 5.6.2.

pub mod gpu;
mod history;
mod profile;
mod spatial;
mod vst;

pub use history::{HISTORY_VERSION, HistoryError, Params};
pub use profile::{Camera, Coefficients, ProfileDatabase, ProfileMatch, ProfileSource};
pub use spatial::{Geometry, PipeKind, Tiling, process, tiling};

pub const BANDS: usize = 7;
pub const CURVES: usize = 6;
pub type Pixel = [f32; 4];

pub const NLM: i32 = 0;
pub const WAVELETS: i32 = 1;
pub const VARIANCE: i32 = 2;
pub const NLM_AUTO: i32 = 3;
pub const WAVELETS_AUTO: i32 = 4;
pub const RGB: i32 = 0;
pub const Y0U0V0: i32 = 1;

#[derive(Clone, Debug)]
pub struct Committed {
    pub radius: f32,
    pub nbhood: f32,
    pub strength: f32,
    pub shadows: f32,
    pub bias: f32,
    pub scattering: f32,
    pub central_pixel_weight: f32,
    pub coefficients: Coefficients,
    pub mode: i32,
    pub wavelet_color_mode: i32,
    pub force: [[f32; BANDS]; CURVES],
    pub wb_adaptive_anscombe: bool,
    pub fix_anscombe_and_nlmeans_norm: bool,
    pub use_new_vst: bool,
}

pub fn commit(
    params: &Params,
    database: Option<&ProfileDatabase>,
    camera: Camera<'_>,
) -> Committed {
    let coefficients = if params.coefficients.a[0] == -1.0 {
        profile::resolve(database, camera, params.compensate_hilite_pres != 0).coefficients
    } else {
        params.coefficients
    };
    let (radius, scattering, shadows, bias) = if matches!(params.mode, NLM_AUTO | WAVELETS_AUTO) {
        estimates(coefficients.a[1] * params.overshooting)
    } else {
        (
            params.radius,
            params.scattering,
            params.shadows,
            params.bias,
        )
    };
    Committed {
        radius,
        nbhood: params.nbhood,
        strength: params.strength,
        shadows,
        bias,
        scattering,
        central_pixel_weight: params.central_pixel_weight,
        coefficients,
        mode: params.mode,
        wavelet_color_mode: params.wavelet_color_mode,
        force: std::array::from_fn(|c| sample_curve(&params.x[c], &params.y[c])),
        wb_adaptive_anscombe: params.wb_adaptive_anscombe != 0,
        fix_anscombe_and_nlmeans_norm: params.fix_anscombe_and_nlmeans_norm != 0,
        use_new_vst: params.use_new_vst != 0,
    }
}

fn estimates(a: f32) -> (f32, f32, f32, f32) {
    let log = f64::from(a.ln());
    (
        ((1.0 + a * 15000.0 + a * a * 300000.0) as u32).min(8) as f32,
        (3000.0 * a).min(1.0),
        (f64::from(0.1_f32) - 0.1 * log)
            .max(f64::from(0.7_f32))
            .min(f64::from(1.8_f32)) as f32,
        -((5.0 + 0.5 * log).max(0.0) as f32),
    )
}

fn sample_curve(x: &[f32; BANDS], y: &[f32; BANDS]) -> [f32; BANDS] {
    // The two guard writes in commit_params leave the sampler with seven active
    // anchors. Strictly increasing knots are required by catmull_rom_set.
    if x.windows(2).any(|pair| pair[1] <= pair[0]) {
        return [0.0; BANDS];
    }
    let tangents: [f32; BANDS] = std::array::from_fn(|i| {
        let left = i.saturating_sub(1);
        let right = (i + 1).min(BANDS - 1);
        (y[right] - y[left]) / (x[right] - x[left])
    });
    std::array::from_fn(|i| {
        let first = (x[0] * 6.0) as i32;
        let last = (x[6] * 6.0) as i32;
        let quantized = if (i as i32) < first {
            (y[0] * 65535.0) as i32
        } else if (i as i32) > last {
            (y[6] * 65535.0) as i32
        } else {
            let sample = i as f32 * (1.0_f32 / 6.0);
            let k = (0..5).find(|&k| sample < x[k + 1]).unwrap_or(5);
            let h = x[k + 1] - x[k];
            let dx = (sample - x[k]) / h;
            let dx2 = f64::from(dx * dx);
            let dx3 = f64::from(dx * (dx * dx));
            let h00 = (2.0 * dx3 - 3.0 * dx2 + 1.0) as f32;
            let h10 = (dx3 - 2.0 * dx2 + f64::from(dx)) as f32;
            let h01 = (-2.0 * dx3 + 3.0 * dx2) as f32;
            let h11 = (dx3 - dx2) as f32;
            let val =
                h00 * y[k] + h10 * h * tangents[k] + h01 * y[k + 1] + h11 * h * tangents[k + 1];
            ((f64::from(val * 65535.0) + 0.5) as i32).clamp(0, 65535)
        };
        f32::from(quantized as u16) * (1.0 / 65536.0)
    })
}
pub use spatial::{Statistics, WaveletWork};
