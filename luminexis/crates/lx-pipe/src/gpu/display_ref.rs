//! CPU display encode, the reference for the display twin.
//!
//! Copied from `lx-app/src/display.rs` (matrix, 4096-step sRGB LUT, round to
//! u8). This crate cannot depend on `lx-app`, which already depends on it.
//! The GPU shader indexes the same LUT.

/// Linear Rec.2020 -> linear sRGB (both D65), the same literals as `display.rs`.
pub const REC2020_TO_SRGB: [[f32; 3]; 3] = [
    [1.660_491, -0.587_641_1, -0.072_849_9],
    [-0.124_550_5, 1.132_899_9, -0.008_349_4],
    [-0.018_150_8, -0.100_578_9, 1.118_729_7],
];

pub fn srgb_encode(l: f32) -> f32 {
    let l = l.clamp(0.0, 1.0);
    if l <= 0.003_130_8 {
        12.92 * l
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

/// Encode LUT: 4096 steps over [0, 1] linear. Index 4096 is the endpoint.
pub struct EncodeLut(Vec<u8>);

impl EncodeLut {
    pub fn new() -> Self {
        Self((0..=4096).map(|i| (srgb_encode(i as f32 / 4096.0) * 255.0 + 0.5) as u8).collect())
    }

    #[inline]
    pub fn get(&self, l: f32) -> u8 {
        let i = (l.clamp(0.0, 1.0) * 4096.0 + 0.5) as usize;
        self.0[i]
    }

    /// The table the shader indexes, one `u32` per step so the binding is aligned.
    pub fn gpu_table(&self) -> Vec<u32> {
        self.0.iter().map(|b| u32::from(*b)).collect()
    }
}

impl Default for EncodeLut {
    fn default() -> Self {
        Self::new()
    }
}

/// Writes `pixels * 4` bytes (alpha 255) into `out`. `src` is packed RGBA f32.
pub fn encode_rgba8(src: &[f32], lut: &EncodeLut, out: &mut [u8]) {
    for (px, dst) in src.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
        let (r, g, b) = (px[0], px[1], px[2]);
        let m = &REC2020_TO_SRGB;
        dst[0] = lut.get(m[0][0] * r + m[0][1] * g + m[0][2] * b);
        dst[1] = lut.get(m[1][0] * r + m[1][1] * g + m[1][2] * b);
        dst[2] = lut.get(m[2][0] * r + m[2][1] * g + m[2][2] * b);
        dst[3] = 255;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_rows_sum_near_one() {
        for row in REC2020_TO_SRGB {
            assert!((row.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn grey_and_clip_match_the_app_encode() {
        let lut = EncodeLut::new();
        let src = [0.18_f32, 0.18, 0.18, 0.0, 5.0, -1.0, 0.0, 0.0];
        let mut out = [0u8; 8];
        encode_rgba8(&src, &lut, &mut out);
        assert!((out[0] as i32 - 118).abs() <= 1 && out[0] == out[1] && out[1] == out[2]);
        assert_eq!(out[3], 255);
        // Same pixel the app test checks: red clips, green clips to 0.
        // Blue is not 0: the matrix folds the clipped red into it (~code 25).
        assert_eq!(out[4], 255);
        assert_eq!(out[5], 0);
        assert_eq!(out[7], 255);
        assert_eq!(lut.gpu_table().len(), 4097);
    }
}
