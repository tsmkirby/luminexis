// From libjpeg-turbo 3.2.1 simd/x86_64/jfdctint-avx2.asm and jquanti-avx2.asm.
use std::arch::x86_64::*;

use super::sse2::Divisors;
use crate::Block;

#[target_feature(enable = "avx2")]
pub(super) unsafe fn block(samples: &[u8], stride: usize, divisors: &Divisors) -> Block {
    let rows = std::array::from_fn(|row| {
        let index = row * stride;
        // The caller guarantees all eight complete rows.
        let bytes = unsafe {
            let first = _mm_loadl_epi64(samples.as_ptr().add(index).cast());
            let second = _mm_loadl_epi64(samples.as_ptr().add(index + 4 * stride).cast());
            _mm_unpacklo_epi64(first, second)
        };
        _mm256_sub_epi16(_mm256_cvtepu8_epi16(bytes), _mm256_set1_epi16(128))
    });
    let [even04, odd31, even26, odd75] = butterfly::<true>(transpose(rows));
    let columns = [
        even04,
        _mm256_permute2x128_si256::<0x31>(odd31, odd75),
        even26,
        _mm256_permute2x128_si256::<0x20>(odd31, odd75),
    ];
    let [even04, odd31, even26, odd75] = butterfly::<false>(transpose(columns));
    let rows = [
        _mm256_permute2x128_si256::<0x30>(even04, odd31),
        _mm256_permute2x128_si256::<0x20>(even26, odd31),
        _mm256_permute2x128_si256::<0x31>(even04, odd75),
        _mm256_permute2x128_si256::<0x21>(even26, odd75),
    ];
    let mut output = [0; 64];
    for (pair, values) in rows.into_iter().enumerate() {
        let index = pair * 16;
        // Each load or store covers exactly two rows of a 64-element array.
        unsafe {
            let correction = _mm256_loadu_si256(divisors.correction.as_ptr().add(index).cast());
            let multiplier = _mm256_loadu_si256(divisors.multiplier.as_ptr().add(index).cast());
            let scale = _mm256_loadu_si256(divisors.scale.as_ptr().add(index).cast());
            let absolute = _mm256_add_epi16(_mm256_abs_epi16(values), correction);
            let magnitude = _mm256_mulhi_epu16(_mm256_mulhi_epu16(absolute, multiplier), scale);
            let result = _mm256_sign_epi16(magnitude, values);
            _mm256_storeu_si256(output.as_mut_ptr().add(index).cast(), result);
        }
    }
    output
}

#[inline]
#[target_feature(enable = "avx2")]
fn transpose([r0, r1, r2, r3]: [__m256i; 4]) -> [__m256i; 4] {
    let lo01 = _mm256_unpacklo_epi16(r0, r1);
    let hi01 = _mm256_unpackhi_epi16(r0, r1);
    let lo23 = _mm256_unpacklo_epi16(r2, r3);
    let hi23 = _mm256_unpackhi_epi16(r2, r3);
    // Pack columns in the lane order expected by the butterfly: 1/0, 3/2, 4/5, 6/7.
    [
        _mm256_permute4x64_epi64::<0x8d>(_mm256_unpacklo_epi32(lo01, lo23)),
        _mm256_permute4x64_epi64::<0x8d>(_mm256_unpackhi_epi32(lo01, lo23)),
        _mm256_permute4x64_epi64::<0xd8>(_mm256_unpacklo_epi32(hi01, hi23)),
        _mm256_permute4x64_epi64::<0xd8>(_mm256_unpackhi_epi32(hi01, hi23)),
    ]
}

#[inline]
#[target_feature(enable = "avx2")]
fn butterfly<const ROW: bool>([x10, x32, x45, x67]: [__m256i; 4]) -> [__m256i; 4] {
    let diff67 = _mm256_sub_epi16(x10, x67);
    let diff45 = _mm256_sub_epi16(x32, x45);
    let sum01 = swap_lanes(_mm256_add_epi16(x10, x67));
    let sum32 = _mm256_add_epi16(x32, x45);

    let even = _mm256_add_epi16(sum01, sum32);
    let sign = _mm256_set_epi64x(-1, -1, 0x0001_0001_0001_0001, 0x0001_0001_0001_0001);
    let even04 = _mm256_add_epi16(swap_lanes(even), _mm256_sign_epi16(even, sign));
    let even04 = if ROW {
        _mm256_slli_epi16::<2>(even04)
    } else {
        _mm256_srai_epi16::<2>(_mm256_add_epi16(even04, _mm256_set1_epi16(2)))
    };
    let even_diff = _mm256_sub_epi16(sum01, sum32);
    let even26 = descale::<ROW>(
        madd(
            even_diff,
            swap_lanes(even_diff),
            [(4433 + 6270, 4433), (4433 - 15137, 4433)],
        ),
        [_mm256_setzero_si256(); 2],
    );

    let odd = _mm256_add_epi16(diff45, diff67);
    let rotation = madd(
        odd,
        swap_lanes(odd),
        [(9633 - 16069, 9633), (9633 - 3196, 9633)],
    );
    let odd31 = descale::<ROW>(
        madd(
            diff67,
            swap_lanes(diff45),
            [(25172 - 20995, -20995), (12299 - 7373, -7373)],
        ),
        rotation,
    );
    let odd75 = descale::<ROW>(
        madd(
            diff45,
            swap_lanes(diff67),
            [(2446 - 7373, -7373), (16819 - 20995, -20995)],
        ),
        rotation,
    );
    [even04, odd31, even26, odd75]
}

#[inline]
#[target_feature(enable = "avx2")]
fn swap_lanes(x: __m256i) -> __m256i {
    _mm256_permute2x128_si256::<0x01>(x, x)
}

#[inline]
#[target_feature(enable = "avx2")]
fn madd(a: __m256i, b: __m256i, [(lo_a, lo_b), (hi_a, hi_b)]: [(i16, i16); 2]) -> [__m256i; 2] {
    let pair = |a: i16, b: i16| i32::from(a as u16) | (i32::from(b) << 16);
    let lo = pair(lo_a, lo_b);
    let hi = pair(hi_a, hi_b);
    let constants = _mm256_setr_epi32(lo, lo, lo, lo, hi, hi, hi, hi);
    [
        _mm256_madd_epi16(_mm256_unpacklo_epi16(a, b), constants),
        _mm256_madd_epi16(_mm256_unpackhi_epi16(a, b), constants),
    ]
}

#[inline]
#[target_feature(enable = "avx2")]
fn descale<const ROW: bool>(a: [__m256i; 2], b: [__m256i; 2]) -> __m256i {
    let round = _mm256_set1_epi32(if ROW { 1 << 10 } else { 1 << 14 });
    let lo = _mm256_add_epi32(_mm256_add_epi32(a[0], b[0]), round);
    let hi = _mm256_add_epi32(_mm256_add_epi32(a[1], b[1]), round);
    if ROW {
        _mm256_packs_epi32(_mm256_srai_epi32::<11>(lo), _mm256_srai_epi32::<11>(hi))
    } else {
        _mm256_packs_epi32(_mm256_srai_epi32::<15>(lo), _mm256_srai_epi32::<15>(hi))
    }
}
