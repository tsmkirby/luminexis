// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    BANDS, CURVES, Camera, Coefficients, NLM, ProfileDatabase, ProfileSource, RGB, WAVELETS,
    WAVELETS_AUTO, Y0U0V0, estimates, profile,
};

pub const HISTORY_VERSION: u32 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryError {
    Version(u32),
    Length { expected: usize, actual: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub radius: f32,
    pub nbhood: f32,
    pub strength: f32,
    pub shadows: f32,
    pub bias: f32,
    pub scattering: f32,
    pub central_pixel_weight: f32,
    pub overshooting: f32,
    pub coefficients: Coefficients,
    pub mode: i32,
    /// Curves are ordered ALL, R, G, B, Y0, U0V0.
    pub x: [[f32; BANDS]; CURVES],
    pub y: [[f32; BANDS]; CURVES],
    // Keep serialized gboolean words so history round-trips preserve their bits.
    pub wb_adaptive_anscombe: i32,
    pub fix_anscombe_and_nlmeans_norm: i32,
    pub use_new_vst: i32,
    pub wavelet_color_mode: i32,
    pub compensate_hilite_pres: i32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            radius: 1.0,
            nbhood: 7.0,
            strength: 1.0,
            shadows: 1.0,
            bias: 0.0,
            scattering: 0.0,
            central_pixel_weight: 0.1,
            overshooting: 1.0,
            coefficients: Coefficients {
                a: [0.0; 3],
                b: [0.0; 3],
            },
            mode: WAVELETS,
            x: [std::array::from_fn(|i| i as f32 * (1.0 / 6.0)); CURVES],
            y: [[0.5; BANDS]; CURVES],
            wb_adaptive_anscombe: 1,
            fix_anscombe_and_nlmeans_norm: 1,
            use_new_vst: 1,
            wavelet_color_mode: Y0U0V0,
            compensate_hilite_pres: 1,
        }
    }
}

impl Params {
    pub fn for_image(database: Option<&ProfileDatabase>, camera: Camera<'_>) -> Self {
        let compensate = camera.iso_shift() > 0;
        let resolved = profile::resolve(database, camera, compensate);
        let mut coefficients = resolved.coefficients;
        let (radius, scattering, shadows, bias) = estimates(coefficients.a[1]);
        if resolved.source != ProfileSource::Generic {
            coefficients.a[0] = -1.0;
        }
        Self {
            radius,
            scattering,
            shadows,
            bias,
            coefficients,
            compensate_hilite_pres: i32::from(compensate),
            ..Self::default()
        }
    }

    pub fn chroma_only() -> Self {
        let mut params = Self {
            strength: 1.2,
            shadows: 0.0,
            coefficients: Coefficients {
                a: [-1.0, 0.0, 0.0],
                b: [0.0; 3],
            },
            compensate_hilite_pres: 0,
            ..Self::default()
        };
        params.y[4] = [0.0; BANDS];
        params
    }

    /// Decode little-endian darktable history. Supply the uncompensated automatic
    /// profile when migrating an image history, or None for presets and styles.
    /// Version 9 uses the historical four-curve layout (296 bytes). A 416-byte
    /// intermediate emitted by the C migration helper is also supported.
    pub fn from_history(
        version: u32,
        bytes: &[u8],
        auto_profile: Option<Coefficients>,
    ) -> Result<Self, HistoryError> {
        let padded_v9 = version == 9 && bytes.len() == 416;
        let expected = match version {
            1 => 32,
            2 | 3 => 36,
            4 => 196,
            5 => 200,
            6 => 204,
            7 => 216,
            8 => 232,
            9 if padded_v9 => 416,
            9 => 296,
            10 | 11 => 412,
            12 => 416,
            _ => return Err(HistoryError::Version(version)),
        };
        // The migration callback reads only the v1–3 prefix.
        if bytes.len() < expected || (version >= 4 && bytes.len() != expected) {
            return Err(HistoryError::Length {
                expected,
                actual: bytes.len(),
            });
        }
        let mut words = bytes
            .chunks_exact(4)
            .map(|b| i32::from_le_bytes(b.try_into().unwrap()));
        let mut p = Self {
            radius: next_float(&mut words),
            compensate_hilite_pres: 0,
            use_new_vst: 0,
            central_pixel_weight: 0.0,
            fix_anscombe_and_nlmeans_norm: 0,
            wavelet_color_mode: RGB,
            ..Self::default()
        };
        if version >= 5 {
            p.nbhood = next_float(&mut words);
        }
        p.strength = next_float(&mut words);
        if version >= 8 {
            p.shadows = next_float(&mut words);
            p.bias = next_float(&mut words);
        }
        if version >= 6 {
            p.scattering = next_float(&mut words);
        }
        if version >= 7 {
            p.central_pixel_weight = next_float(&mut words);
        }
        if version >= 8 {
            p.overshooting = next_float(&mut words);
        }
        p.coefficients.a = std::array::from_fn(|_| next_float(&mut words));
        p.coefficients.b = std::array::from_fn(|_| next_float(&mut words));
        p.mode = if version == 1 {
            NLM
        } else {
            words.next().unwrap()
        };

        if version <= 3 && auto_profile.is_some_and(|auto| auto.same_bits(p.coefficients)) {
            p.coefficients.a[0] = -1.0;
        }
        if version < 9 {
            for curve in &mut p.y[..4] {
                curve[..2].fill(0.0);
            }
            if version >= 4 {
                // v9 regenerates x and shifts the five old force anchors right.
                words.nth(19).unwrap();
                for curve in &mut p.y[..4] {
                    for point in &mut curve[2..] {
                        *point = next_float(&mut words);
                    }
                }
            }
        } else {
            let stored_curves = if version >= 10 || padded_v9 {
                CURVES
            } else {
                4
            };
            let active_curves = if version >= 10 { CURVES } else { 4 };
            for curves in [&mut p.x, &mut p.y] {
                for curve in &mut curves[..active_curves] {
                    for point in curve {
                        *point = next_float(&mut words);
                    }
                }
                if active_curves != stored_curves {
                    words
                        .nth((stored_curves - active_curves) * BANDS - 1)
                        .unwrap();
                }
            }
        }
        if version >= 7 {
            p.wb_adaptive_anscombe = words.next().unwrap();
            p.fix_anscombe_and_nlmeans_norm = words.next().unwrap();
        }
        if version >= 8 {
            p.use_new_vst = words.next().unwrap();
        }
        if version >= 10 {
            p.wavelet_color_mode = words.next().unwrap();
        }
        if version == 10
            && matches!(p.mode, WAVELETS | WAVELETS_AUTO)
            && p.wavelet_color_mode == Y0U0V0
        {
            // The shipped fast-math build lowers division by 2.5 to a multiply.
            p.strength *= 0.4;
        }
        if version == 12 {
            p.compensate_hilite_pres = words.next().unwrap();
        }
        Ok(p)
    }

    pub fn to_history(&self) -> [u8; 416] {
        let mut bytes = [0; 416];
        let mut words = bytes.chunks_exact_mut(4);
        let mut write = |word: u32| words.next().unwrap().copy_from_slice(&word.to_le_bytes());
        for value in [
            self.radius,
            self.nbhood,
            self.strength,
            self.shadows,
            self.bias,
            self.scattering,
            self.central_pixel_weight,
            self.overshooting,
        ]
        .into_iter()
        .chain(self.coefficients.a)
        .chain(self.coefficients.b)
        {
            write(value.to_bits());
        }
        write(self.mode as u32);
        for value in self.x.iter().chain(&self.y).flatten() {
            write(value.to_bits());
        }
        for word in [
            self.wb_adaptive_anscombe,
            self.fix_anscombe_and_nlmeans_norm,
            self.use_new_vst,
            self.wavelet_color_mode,
            self.compensate_hilite_pres,
        ] {
            write(word as u32);
        }
        bytes
    }
}

fn next_float(words: &mut impl Iterator<Item = i32>) -> f32 {
    f32::from_bits(words.next().unwrap() as u32)
}
