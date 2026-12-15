//! Row stride for device images.
//!
//! A `vec4<f32>` row whose width is not a multiple of 16 starts 128 bytes off
//! a 256-byte boundary, and the full-resolution frames that miss that multiple
//! ran about twice as slow. Rounding the stride up to a multiple of 16 puts
//! every row on a 256-byte boundary. The CPU comparison stays tightly packed:
//! upload pads, readback unpacks. A width that is already a multiple of 16 is
//! unchanged, so the exposure twin stays bit-exact there.

/// Storage stride in pixels. 16 pixels × 16 bytes is 256 bytes.
pub fn row_stride(width: u32) -> u32 {
    width.div_ceil(16) * 16
}

/// Copy tightly packed RGBA32F rows into a row-padded buffer. Padding is left
/// untouched; kernels never read `x >= width`.
pub fn pad_rows(tight: &[f32], width: u32, height: u32, stride: u32) -> Vec<f32> {
    if stride == width {
        return tight.to_vec();
    }
    let mut out = vec![0.0f32; stride as usize * height as usize * 4];
    let row_src = width as usize * 4;
    let row_dst = stride as usize * 4;
    for y in 0..height as usize {
        let s = y * row_src;
        let d = y * row_dst;
        out[d..d + row_src].copy_from_slice(&tight[s..s + row_src]);
    }
    out
}

/// Drop the padding so the caller sees `width * height` pixels.
pub fn unpack_rows(padded: &[f32], width: u32, height: u32, stride: u32) -> Vec<f32> {
    if stride == width {
        return padded.to_vec();
    }
    let mut out = vec![0.0f32; width as usize * height as usize * 4];
    let row_src = stride as usize * 4;
    let row_dst = width as usize * 4;
    for y in 0..height as usize {
        let s = y * row_src;
        let d = y * row_dst;
        out[d..d + row_dst].copy_from_slice(&padded[s..s + row_dst]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stride_is_a_multiple_of_sixteen() {
        assert_eq!(row_stride(5976), 5984);
        assert_eq!(row_stride(6032), 6032);
        assert_eq!(row_stride(6064), 6064);
        assert_eq!(row_stride(1599), 1600);
        assert_eq!(row_stride(5496), 5504);
        assert_eq!(row_stride(512), 512);
        assert_eq!(row_stride(2), 16);
        assert_eq!(row_stride(1), 16);
    }

    #[test]
    fn pad_and_unpack_round_trip() {
        let width = 2u32;
        let height = 2u32;
        let stride = row_stride(width);
        let tight: Vec<f32> = (0..16).map(|i| i as f32).collect();
        let padded = pad_rows(&tight, width, height, stride);
        assert_eq!(padded.len(), stride as usize * height as usize * 4);
        assert_eq!(unpack_rows(&padded, width, height, stride), tight);
    }
}
