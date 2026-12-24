//! Display encode for the canvas: linear Rec.2020 RGBA f32 -> sRGB RGBA8.
//! Matrix + sRGB TRC only. TODO(display-ICC): replace with a full display
//! profile transform (monitor ICC via lcms2) and gamut mapping.

use lx_core::ImageF32;

/// Linear Rec.2020 -> linear sRGB (both D65), derived from the standard
/// RGB->XYZ matrices.
pub const REC2020_TO_SRGB: [[f32; 3]; 3] = [
    [1.660_491, -0.587_641_1, -0.072_849_9],
    [-0.124_550_5, 1.132_899_9, -0.008_349_4],
    [-0.018_150_8, -0.100_578_9, 1.118_729_7],
];

pub fn srgb_encode(l: f32) -> f32 {
    let l = l.clamp(0.0, 1.0);
    if l <= 0.003_130_8 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
}

/// Encode LUT: 4096 steps over [0,1] linear.
pub struct EncodeLut(Vec<u8>);

impl EncodeLut {
    pub fn new() -> Self {
        Self((0..=4096).map(|i| (srgb_encode(i as f32 / 4096.0) * 255.0 + 0.5) as u8).collect())
    }
    pub(crate) fn codes(&self) -> &[u8] {
        &self.0
    }
    #[inline]
    fn get(&self, l: f32) -> u8 {
        let i = (l.clamp(0.0, 1.0) * 4096.0 + 0.5) as usize;
        self.0[i]
    }
}

impl Default for EncodeLut {
    fn default() -> Self {
        Self::new()
    }
}

/// Writes `w*h*4` bytes (alpha 255) into `out`.
pub fn encode_rgba8(img: &ImageF32, lut: &EncodeLut, out: &mut [u8]) {
    encode_pixels(&img.data, img.channels as usize, lut, out);
}

pub(crate) fn encode_pixels(data: &[f32], ch: usize, lut: &EncodeLut, out: &mut [u8]) {
    let m = &REC2020_TO_SRGB;
    lx_par::par_bands_mut(out, 4, 1_024, |i0, band| {
        for (i, dst) in band.chunks_exact_mut(4).enumerate() {
            let src = &data[(i0 + i) * ch..(i0 + i) * ch + ch];
            let (r, g, b) = (src[0], src[1], src[2]);
            dst[0] = lut.get(m[0][0] * r + m[0][1] * g + m[0][2] * b);
            dst[1] = lut.get(m[1][0] * r + m[1][1] * g + m[1][2] * b);
            dst[2] = lut.get(m[2][0] * r + m[2][1] * g + m[2][2] * b);
            dst[3] = 255;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matrix_rows_sum_to_one_white_preserved() {
        for row in REC2020_TO_SRGB {
            assert!((row.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        }
    }
    #[test]
    fn trc_endpoints_and_midgrey() {
        assert_eq!(srgb_encode(0.0), 0.0);
        assert!((srgb_encode(1.0) - 1.0).abs() < 1e-6);
        assert!((srgb_encode(0.18) - 0.4614).abs() < 1e-3);
    }
    #[test]
    fn encodes_grey_and_clips() {
        let img = ImageF32::new(2, 1, 4, vec![0.18, 0.18, 0.18, 0.0, 5.0, -1.0, 0.0, 0.0]).unwrap();
        let mut out = [0u8; 8];
        encode_rgba8(&img, &EncodeLut::new(), &mut out);
        assert!((out[0] as i32 - 118).abs() <= 1 && out[0] == out[1] && out[1] == out[2]);
        assert_eq!(out[3], 255);
        assert_eq!(out[4], 255);
        assert_eq!(out[5], 0);
    }
}
