use std::{arch::x86_64::*, mem::MaybeUninit};

use super::ycc;

/// # Safety
/// Requires SSSE3. The source must contain three bytes per pixel, and each
/// destination plane must have one byte per pixel.
#[target_feature(enable = "ssse3")]
pub(super) unsafe fn convert(
    rgb: &[u8],
    y: &mut [MaybeUninit<u8>],
    cb: &mut [MaybeUninit<u8>],
    cr: &mut [MaybeUninit<u8>],
) {
    let (groups, tail) = rgb.as_chunks::<24>();
    // Each load stays in its 24-byte group and each store writes eight samples.
    unsafe {
        for (group, rgb) in groups.iter().enumerate() {
            let a = _mm_loadu_si128(rgb.as_ptr().cast());
            let b = _mm_loadu_si128(rgb.as_ptr().add(8).cast());
            let r = channel::<0>(a, b);
            let g = channel::<1>(a, b);
            let b = channel::<2>(a, b);

            // Use signed multiply-adds. The three coefficients above 32767
            // are reduced by 65536, then restored after the right shift.
            let luma = weighted(r, g, b, g, [19595, -27066, 7471], 32768);
            let blue = weighted(r, g, b, b, [-11059, -21709, -32768], (128 << 16) + 32767);
            let red = weighted(r, g, b, r, [-32768, -27439, -5329], (128 << 16) + 32767);
            _mm_storel_epi64(y.as_mut_ptr().add(group * 8).cast(), luma);
            _mm_storel_epi64(cb.as_mut_ptr().add(group * 8).cast(), blue);
            _mm_storel_epi64(cr.as_mut_ptr().add(group * 8).cast(), red);
        }
    }
    for (i, &[r, g, b]) in tail.as_chunks::<3>().0.iter().enumerate() {
        let pixel = groups.len() * 8 + i;
        let converted = ycc(r, g, b);
        y[pixel].write(converted[0]);
        cb[pixel].write(converted[1]);
        cr[pixel].write(converted[2]);
    }
}

#[target_feature(enable = "ssse3")]
fn channel<const C: i8>(a: __m128i, b: __m128i) -> __m128i {
    let [lo, hi] = channel_masks::<C>();
    // Both masks contain 16 initialized bytes.
    unsafe {
        let lo = _mm_loadu_si128(lo.as_ptr().cast());
        let hi = _mm_loadu_si128(hi.as_ptr().cast());
        _mm_or_si128(_mm_shuffle_epi8(a, lo), _mm_shuffle_epi8(b, hi))
    }
}

const fn channel_masks<const C: i8>() -> [[i8; 16]; 2] {
    let lo = [
        C,
        -1,
        C + 3,
        -1,
        C + 6,
        -1,
        C + 9,
        -1,
        -1,
        -1,
        -1,
        -1,
        -1,
        -1,
        -1,
        -1,
    ];
    let hi = [
        -1,
        -1,
        -1,
        -1,
        -1,
        -1,
        -1,
        -1,
        C + 4,
        -1,
        C + 7,
        -1,
        C + 10,
        -1,
        C + 13,
        -1,
    ];
    [lo, hi]
}

#[inline]
#[target_feature(enable = "sse2")]
fn weighted(
    r: __m128i,
    g: __m128i,
    b: __m128i,
    restore: __m128i,
    [rc, gc, bc]: [i16; 3],
    bias: i32,
) -> __m128i {
    let rg = _mm_set1_epi32(i32::from(rc as u16) | (i32::from(gc) << 16));
    let b_weight = _mm_set1_epi32(i32::from(bc as u16));
    let zero = _mm_setzero_si128();
    let bias = _mm_set1_epi32(bias);
    let weighted = |rg_pairs, b_pairs| {
        let first = _mm_madd_epi16(rg_pairs, rg);
        let second = _mm_madd_epi16(b_pairs, b_weight);
        _mm_srai_epi32::<16>(_mm_add_epi32(_mm_add_epi32(first, second), bias))
    };
    let lo = weighted(_mm_unpacklo_epi16(r, g), _mm_unpacklo_epi16(b, zero));
    let hi = weighted(_mm_unpackhi_epi16(r, g), _mm_unpackhi_epi16(b, zero));
    let result = _mm_add_epi16(_mm_packs_epi32(lo, hi), restore);
    _mm_packus_epi16(result, zero)
}

/// # Safety
/// Requires AVX2. The three output slices must each have one byte per input
/// pixel, and the input must consist of complete RGB triples.
#[target_feature(enable = "avx2")]
pub(super) unsafe fn convert_avx2(
    rgb: &[u8],
    y: &mut [MaybeUninit<u8>],
    cb: &mut [MaybeUninit<u8>],
    cr: &mut [MaybeUninit<u8>],
) {
    let (groups, tail) = rgb.as_chunks::<48>();
    for (index, group) in groups.iter().enumerate() {
        // Each lane loads the same windows within its 24 RGB bytes as SSSE3.
        let (a, b) = unsafe {
            let load_lanes = |offset| {
                let low = _mm_loadu_si128(group.as_ptr().add(offset).cast());
                let high = _mm_loadu_si128(group.as_ptr().add(24 + offset).cast());
                _mm256_inserti128_si256::<1>(_mm256_castsi128_si256(low), high)
            };
            (load_lanes(0), load_lanes(8))
        };
        let r = channel_avx2::<0>(a, b);
        let g = channel_avx2::<1>(a, b);
        let b = channel_avx2::<2>(a, b);
        let luma = weighted_avx2(r, g, b, g, [19595, -27066, 7471], 32768);
        let blue = weighted_avx2(r, g, b, b, [-11059, -21709, -32768], (128 << 16) + 32767);
        let red = weighted_avx2(r, g, b, r, [-32768, -27439, -5329], (128 << 16) + 32767);
        // Each vector contains exactly 16 consecutive output samples.
        unsafe {
            _mm_storeu_si128(y.as_mut_ptr().add(index * 16).cast(), luma);
            _mm_storeu_si128(cb.as_mut_ptr().add(index * 16).cast(), blue);
            _mm_storeu_si128(cr.as_mut_ptr().add(index * 16).cast(), red);
        }
    }
    let offset = groups.len() * 16;
    // AVX2 implies SSSE3, and the remaining slices contain all tail pixels.
    unsafe { convert(tail, &mut y[offset..], &mut cb[offset..], &mut cr[offset..]) };
}

#[target_feature(enable = "avx2")]
fn channel_avx2<const C: i8>(a: __m256i, b: __m256i) -> __m256i {
    let [lo, hi] = channel_masks::<C>();
    // Both masks contain 16 initialized bytes.
    unsafe {
        let lo = _mm256_broadcastsi128_si256(_mm_loadu_si128(lo.as_ptr().cast()));
        let hi = _mm256_broadcastsi128_si256(_mm_loadu_si128(hi.as_ptr().cast()));
        _mm256_or_si256(_mm256_shuffle_epi8(a, lo), _mm256_shuffle_epi8(b, hi))
    }
}

#[target_feature(enable = "avx2")]
fn weighted_avx2(
    r: __m256i,
    g: __m256i,
    b: __m256i,
    restore: __m256i,
    [rc, gc, bc]: [i16; 3],
    bias: i32,
) -> __m128i {
    let rg = _mm256_set1_epi32(i32::from(rc as u16) | (i32::from(gc) << 16));
    let b_weight = _mm256_set1_epi32(i32::from(bc as u16));
    let bias = _mm256_set1_epi32(bias);
    let zero = _mm256_setzero_si256();
    let weighted = |rg_pairs, b_pairs| {
        let first = _mm256_madd_epi16(rg_pairs, rg);
        let second = _mm256_madd_epi16(b_pairs, b_weight);
        _mm256_srai_epi32::<16>(_mm256_add_epi32(_mm256_add_epi32(first, second), bias))
    };
    let lo = weighted(_mm256_unpacklo_epi16(r, g), _mm256_unpacklo_epi16(b, zero));
    let hi = weighted(_mm256_unpackhi_epi16(r, g), _mm256_unpackhi_epi16(b, zero));
    let result = _mm256_add_epi16(_mm256_packs_epi32(lo, hi), restore);
    _mm_packus_epi16(
        _mm256_castsi256_si128(result),
        _mm256_extracti128_si256::<1>(result),
    )
}

// Four-byte formats in jccolext-sse2/avx2 use the same fixed-point products
// as packed RGB. Each source dword contains one pixel, including its X byte.
pub(super) fn convert_four_channels(
    rgb: &[u8],
    mut output: [&mut [MaybeUninit<u8>]; 3],
    order: [usize; 4],
) {
    assert_eq!(rgb.len() % 4, 0);
    assert!(output.iter().all(|plane| plane.len() == rgb.len() / 4));
    let shifts = [8 * order[0], 8 * order[1], 8 * order[2]];
    let mut converted = 0;
    if is_x86_feature_detected!("avx2") {
        // AVX2 is available and each plane has exactly one sample per pixel.
        converted = unsafe { convert_four_avx2(rgb, &mut output, shifts) };
    }
    let mut remaining = output.each_mut().map(|plane| &mut plane[converted..]);
    let (groups, tail) = rgb[4 * converted..].as_chunks::<32>();
    // Each pair of loads stays within one eight-pixel group.
    unsafe {
        let mask = _mm_set1_epi32(255);
        let shifts = shifts.map(|shift| _mm_cvtsi32_si128(shift as i32));
        for (i, group) in groups.iter().enumerate() {
            let lo = _mm_loadu_si128(group.as_ptr().cast());
            let hi = _mm_loadu_si128(group.as_ptr().add(16).cast());
            let [r, g, b] = shifts.map(|shift| {
                let extract = |v| _mm_and_si128(_mm_srl_epi32(v, shift), mask);
                _mm_packs_epi32(extract(lo), extract(hi))
            });
            let y = weighted(r, g, b, g, [19595, -27066, 7471], 32768);
            let cb = weighted(r, g, b, b, [-11059, -21709, -32768], (128 << 16) + 32767);
            let cr = weighted(r, g, b, r, [-32768, -27439, -5329], (128 << 16) + 32767);
            for (plane, values) in remaining.iter_mut().zip([y, cb, cr]) {
                _mm_storel_epi64(plane.as_mut_ptr().add(8 * i).cast(), values);
            }
        }
    }
    for (i, pixel) in tail.as_chunks::<4>().0.iter().enumerate() {
        let values = ycc(pixel[order[0]], pixel[order[1]], pixel[order[2]]);
        for (plane, value) in remaining.iter_mut().zip(values) {
            plane[8 * groups.len() + i].write(value);
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe fn convert_four_avx2(
    rgb: &[u8],
    output: &mut [&mut [MaybeUninit<u8>]; 3],
    shifts: [usize; 3],
) -> usize {
    let groups = rgb.as_chunks::<64>().0;
    // Each load stays within a 16-pixel group. Each store writes 16 samples.
    unsafe {
        let mask = _mm256_set1_epi32(255);
        let shifts = shifts.map(|shift| _mm_cvtsi32_si128(shift as i32));
        for (i, group) in groups.iter().enumerate() {
            let a = _mm256_loadu_si256(group.as_ptr().cast());
            let b = _mm256_loadu_si256(group.as_ptr().add(32).cast());
            let lo = _mm256_permute2x128_si256::<0x20>(a, b);
            let hi = _mm256_permute2x128_si256::<0x31>(a, b);
            let [r, g, b] = shifts.map(|shift| {
                let extract = |v| _mm256_and_si256(_mm256_srl_epi32(v, shift), mask);
                _mm256_packs_epi32(extract(lo), extract(hi))
            });
            let y = weighted_avx2(r, g, b, g, [19595, -27066, 7471], 32768);
            let cb = weighted_avx2(r, g, b, b, [-11059, -21709, -32768], (128 << 16) + 32767);
            let cr = weighted_avx2(r, g, b, r, [-32768, -27439, -5329], (128 << 16) + 32767);
            for (plane, values) in output.iter_mut().zip([y, cb, cr]) {
                _mm_storeu_si128(plane.as_mut_ptr().add(16 * i).cast(), values);
            }
        }
    }
    16 * groups.len()
}

/// Horizontal pairs and alternating 1/2 biases from jcsample-avx2.asm.
#[target_feature(enable = "avx2")]
pub(super) unsafe fn downsample_row_2x2(top: &[u8], bottom: &[u8], output: &mut [u8]) {
    let mask = _mm256_set1_epi16(0xff);
    let bias = _mm256_set1_epi32(0x0002_0001);
    let groups = top.len() / 64;
    for index in 0..groups {
        // Each source group contains 64 samples and produces 32 samples.
        unsafe {
            let pair_sum = |offset| {
                let pairs = |row: &[u8]| {
                    let v = _mm256_loadu_si256(row.as_ptr().add(offset).cast());
                    _mm256_add_epi16(_mm256_and_si256(v, mask), _mm256_srli_epi16::<8>(v))
                };
                let sum = _mm256_add_epi16(pairs(top), pairs(bottom));
                _mm256_srli_epi16::<2>(_mm256_add_epi16(sum, bias))
            };
            let offset = index * 64;
            let packed = _mm256_packus_epi16(pair_sum(offset), pair_sum(offset + 32));
            let ordered = _mm256_permute4x64_epi64::<0xd8>(packed);
            _mm256_storeu_si256(output.as_mut_ptr().add(index * 32).cast(), ordered);
        }
    }
    for (index, value) in output.iter_mut().enumerate().skip(groups * 32) {
        let x = (index * 2).min(top.len() - 1);
        let x2 = (x + 1).min(top.len() - 1);
        let sum = u16::from(top[x]) + u16::from(top[x2]) + u16::from(bottom[x]) + u16::from(bottom[x2]);
        *value = ((sum + 1 + (index & 1) as u16) >> 2) as u8;
    }
}

// The pair sums and alternating rounding biases follow jcsample-avx2.asm.
#[target_feature(enable = "avx2")]
pub(super) unsafe fn downsample_block<const VERTICAL: bool>(
    samples: &[u8],
    stride: usize,
) -> [u8; 64] {
    let mask = _mm256_set1_epi16(0xff);
    let bias = _mm256_set1_epi32(if VERTICAL { 0x0002_0001 } else { 0x0001_0000 });
    let mut block = [0; 64];
    for (pair, result) in block.as_chunks_mut::<16>().0.iter_mut().enumerate() {
        let row = pair * if VERTICAL { 4 } else { 2 };
        // The caller checked the complete source rectangle. Each lane loads 16 samples.
        let load_rows = |row| unsafe {
            let first = _mm_loadu_si128(samples.as_ptr().add(row * stride).cast());
            let second = _mm_loadu_si128(
                samples
                    .as_ptr()
                    .add((row + if VERTICAL { 2 } else { 1 }) * stride)
                    .cast(),
            );
            _mm256_inserti128_si256::<1>(_mm256_castsi128_si256(first), second)
        };
        let first = load_rows(row);
        let mut sum =
            _mm256_add_epi16(_mm256_and_si256(first, mask), _mm256_srli_epi16::<8>(first));
        if VERTICAL {
            let second = load_rows(row + 1);
            let other = _mm256_add_epi16(
                _mm256_and_si256(second, mask),
                _mm256_srli_epi16::<8>(second),
            );
            sum = _mm256_add_epi16(sum, other);
        }
        let rounded = _mm256_add_epi16(sum, bias);
        let values = if VERTICAL {
            _mm256_srli_epi16::<2>(rounded)
        } else {
            _mm256_srli_epi16::<1>(rounded)
        };
        let packed = _mm_packus_epi16(
            _mm256_castsi256_si128(values),
            _mm256_extracti128_si256::<1>(values),
        );
        // The two output rows occupy exactly the 16 bytes in this chunk.
        unsafe { _mm_storeu_si128(result.as_mut_ptr().cast(), packed) };
    }
    block
}

/// # Safety
/// The input must contain a complete 16-by-8 or 16-by-16 rectangle.
pub(super) unsafe fn downsample_block_sse2<const VERTICAL: bool>(
    samples: &[u8],
    stride: usize,
) -> [u8; 64] {
    let mut block = [0; 64];
    // SSE2 is baseline on x86-64. Pair sums and biases follow jcsample-sse2.asm.
    unsafe {
        let mask = _mm_set1_epi16(0xff);
        let bias = _mm_set1_epi32(if VERTICAL { 0x0002_0001 } else { 0x0001_0000 });
        let row_sum = |row: usize| {
            let values = _mm_loadu_si128(samples.as_ptr().add(row * stride).cast());
            _mm_add_epi16(_mm_and_si128(values, mask), _mm_srli_epi16::<8>(values))
        };
        let downsample = |row| {
            let sum = if VERTICAL {
                _mm_add_epi16(row_sum(row), row_sum(row + 1))
            } else {
                row_sum(row)
            };
            let rounded = _mm_add_epi16(sum, bias);
            if VERTICAL {
                _mm_srli_epi16::<2>(rounded)
            } else {
                _mm_srli_epi16::<1>(rounded)
            }
        };
        let step = if VERTICAL { 2 } else { 1 };
        for (pair, rows) in block.as_chunks_mut::<16>().0.iter_mut().enumerate() {
            let first = pair * 2 * step;
            let packed = _mm_packus_epi16(downsample(first), downsample(first + step));
            _mm_storeu_si128(rows.as_mut_ptr().cast(), packed);
        }
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse2_downsampling_preserves_alternating_rounding() {
        const STRIDE: usize = 19;
        let source: [u8; STRIDE * 16 + 1] = std::array::from_fn(|i| (i * 97 + i / 61) as u8);
        let source = &source[1..];
        let expected = |vertical: usize| {
            std::array::from_fn::<_, 64, _>(|i| {
                let x = i % 8;
                let offset = i / 8 * vertical * STRIDE + 2 * x;
                let pair = |i| u16::from(source[i]) + u16::from(source[i + 1]);
                if vertical == 2 {
                    ((pair(offset) + pair(offset + STRIDE) + 1 + (x % 2) as u16) >> 2) as u8
                } else {
                    ((pair(offset) + (x % 2) as u16) >> 1) as u8
                }
            })
        };
        // Both 16-sample-wide input rectangles are contained in source.
        unsafe {
            assert_eq!(downsample_block_sse2::<false>(source, STRIDE), expected(1));
            assert_eq!(downsample_block_sse2::<true>(source, STRIDE), expected(2));
        }
    }
}
