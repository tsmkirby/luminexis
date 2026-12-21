use std::arch::x86_64::*;

use super::ycc;

/// # Safety
/// Requires SSSE3. The source must contain three bytes per pixel, and each
/// destination plane must have one byte per pixel.
#[target_feature(enable = "ssse3")]
pub(super) unsafe fn convert(rgb: &[u8], y: &mut [u8], cb: &mut [u8], cr: &mut [u8]) {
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
        [y[pixel], cb[pixel], cr[pixel]] = converted;
    }
}

#[target_feature(enable = "ssse3")]
fn channel<const C: i8>(a: __m128i, b: __m128i) -> __m128i {
    let lo = _mm_setr_epi8(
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
    );
    let hi = _mm_setr_epi8(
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
    );
    _mm_or_si128(_mm_shuffle_epi8(a, lo), _mm_shuffle_epi8(b, hi))
}

#[target_feature(enable = "ssse3")]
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
