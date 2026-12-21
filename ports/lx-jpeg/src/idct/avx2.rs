// Accurate integer inverse DCT from libjpeg-turbo 3.2.1 jidctint-avx2.asm.
use std::{arch::x86_64::*, mem::MaybeUninit};

use crate::{Block, QuantizationTable};

#[target_feature(enable = "avx2")]
pub(super) unsafe fn islow(
    block: &Block,
    quantization: &QuantizationTable,
    output: &mut [MaybeUninit<u16>],
    stride: usize,
) {
    assert!(stride >= 8 && output.len() >= 7 * stride + 8);
    // The caller supplied space for eight rows of eight words.
    unsafe { islow_store::<false>(block, quantization, output.as_mut_ptr().cast(), 2 * stride) };
}

#[target_feature(enable = "avx2")]
pub(crate) unsafe fn islow_bytes(
    block: &Block,
    quantization: &QuantizationTable,
    output: &mut [u8],
    stride: usize,
) {
    assert!(stride >= 8 && output.len() >= 7 * stride + 8);
    // The caller supplied space for eight rows of eight bytes.
    unsafe { islow_store::<true>(block, quantization, output.as_mut_ptr(), stride) };
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn islow_store<const BYTES: bool>(
    block: &Block,
    quantization: &QuantizationTable,
    output: *mut u8,
    stride: usize,
) {
    // Every input load covers two rows of a 64-word block. The asserted bounds
    // cover all eight output stores.
    unsafe {
        let [r01, r23, r45, r67]: [__m256i; 4] =
            std::array::from_fn(|i| _mm256_loadu_si256(block.as_ptr().add(i * 16).cast()));
        let vertical_ac = _mm256_or_si256(
            _mm256_permute2x128_si256::<0x81>(r01, r01),
            _mm256_or_si256(r23, _mm256_or_si256(r45, r67)),
        );
        let dequantize = |i: usize, coefficients| {
            let q = _mm256_loadu_si256(quantization.as_ptr().add(i * 16).cast());
            _mm256_mullo_epi16(coefficients, q)
        };
        let columns = if _mm256_testz_si256(vertical_ac, vertical_ac) != 0 {
            let dc = _mm_slli_epi16::<2>(_mm256_castsi256_si128(dequantize(0, r01)));
            let horizontal_ac = _mm_srli_si128::<2>(dc);
            if _mm_testz_si128(horizontal_ac, horizontal_ac) != 0 {
                let dc = i32::from(_mm_cvtsi128_si32(dc) as i16);
                let sample = (((dc + 16) >> 5) + 128).clamp(0, 255);
                for y in 0..8 {
                    let row = output.add(y * stride).cast();
                    if BYTES {
                        _mm_storel_epi64(row, _mm_set1_epi8(sample as i8));
                    } else {
                        _mm_storeu_si128(row, _mm_set1_epi16(sample as i16));
                    }
                }
                return;
            }
            let repeated = _mm256_set_m128i(_mm_unpackhi_epi16(dc, dc), _mm_unpacklo_epi16(dc, dc));
            [
                _mm256_shuffle_epi32::<0x00>(repeated),
                _mm256_shuffle_epi32::<0x55>(repeated),
                _mm256_shuffle_epi32::<0xaa>(repeated),
                _mm256_shuffle_epi32::<0xff>(repeated),
            ]
        } else {
            let r01 = dequantize(0, r01);
            let r23 = dequantize(1, r23);
            let r45 = dequantize(2, r45);
            let r67 = dequantize(3, r67);
            transpose(butterfly::<11>([
                _mm256_permute2x128_si256::<0x20>(r01, r45),
                _mm256_permute2x128_si256::<0x31>(r23, r01),
                _mm256_permute2x128_si256::<0x20>(r23, r67),
                _mm256_permute2x128_si256::<0x31>(r67, r45),
            ]))
        };
        let [c04, c15, c26, c37] = columns;
        let rows = transpose(butterfly::<18>([
            c04,
            _mm256_permute2x128_si256::<0x20>(c37, c15),
            c26,
            _mm256_permute2x128_si256::<0x31>(c37, c15),
        ]));
        let [r04, r15, r26, r37] = rows;
        let center = _mm256_set1_epi8(i8::MIN);
        let r0145 = _mm256_add_epi8(_mm256_packs_epi16(r04, r15), center);
        let r2367 = _mm256_add_epi8(_mm256_packs_epi16(r26, r37), center);
        let pairs = [
            _mm256_castsi256_si128(r0145),
            _mm256_castsi256_si128(r2367),
            _mm256_extracti128_si256::<1>(r0145),
            _mm256_extracti128_si256::<1>(r2367),
        ];
        for (y, bytes) in pairs.into_iter().enumerate() {
            let first = output.add(2 * y * stride).cast();
            let second = output.add((2 * y + 1) * stride).cast();
            let high = _mm_srli_si128::<8>(bytes);
            if BYTES {
                _mm_storel_epi64(first, bytes);
                _mm_storel_epi64(second, high);
            } else {
                _mm_storeu_si128(first, _mm_cvtepu8_epi16(bytes));
                _mm_storeu_si128(second, _mm_cvtepu8_epi16(high));
            }
        }
    }
}

// Invert the butterfly's (0/1, 3/2, 4/5, 7/6) lane order while transposing.
#[inline]
#[target_feature(enable = "avx2")]
fn transpose([a, b, c, d]: [__m256i; 4]) -> [__m256i; 4] {
    let a = _mm256_permute4x64_epi64::<0xd8>(a);
    let b = _mm256_permute4x64_epi64::<0x72>(b);
    let c = _mm256_permute4x64_epi64::<0xd8>(c);
    let d = _mm256_permute4x64_epi64::<0x72>(d);
    let lo_ab = _mm256_unpacklo_epi16(a, b);
    let hi_ab = _mm256_unpackhi_epi16(a, b);
    let lo_cd = _mm256_unpacklo_epi16(c, d);
    let hi_cd = _mm256_unpackhi_epi16(c, d);
    let a = _mm256_unpacklo_epi16(lo_ab, hi_ab);
    let b = _mm256_unpacklo_epi16(lo_cd, hi_cd);
    let c = _mm256_unpackhi_epi16(lo_ab, hi_ab);
    let d = _mm256_unpackhi_epi16(lo_cd, hi_cd);
    [
        _mm256_unpacklo_epi64(a, b),
        _mm256_unpackhi_epi64(a, b),
        _mm256_unpacklo_epi64(c, d),
        _mm256_unpackhi_epi64(c, d),
    ]
}

#[inline]
#[target_feature(enable = "avx2")]
fn butterfly<const SHIFT: i32>([r04, r31, r26, r75]: [__m256i; 4]) -> [__m256i; 4] {
    let even = madd(r26, swap(r26), [(4433 + 6270, 4433), (4433 - 15137, 4433)]);
    let sign = _mm256_set_epi64x(-1, -1, 0x0001_0001_0001_0001, 0x0001_0001_0001_0001);
    let sum = _mm256_add_epi16(swap(r04), _mm256_sign_epi16(r04, sign));
    let zero = _mm256_setzero_si256();
    let even_base = [
        _mm256_srai_epi32::<3>(_mm256_unpacklo_epi16(zero, sum)),
        _mm256_srai_epi32::<3>(_mm256_unpackhi_epi16(zero, sum)),
    ];
    let even_plus = add(even_base, even);
    let even_minus = sub(even_base, even);

    let z = _mm256_add_epi16(r75, r31);
    let rotation = madd(z, swap(z), [(9633 - 16069, 9633), (9633 - 3196, 9633)]);
    let r13 = swap(r31);
    let odd01 = add(
        madd(r75, r13, [(2446 - 7373, -7373), (16819 - 20995, -20995)]),
        rotation,
    );
    let odd32 = add(
        madd(r75, r13, [(-7373, 12299 - 7373), (-20995, 25172 - 20995)]),
        [swap(rotation[0]), swap(rotation[1])],
    );
    [
        descale::<SHIFT>(add(even_plus, odd32)),
        descale::<SHIFT>(add(even_minus, odd01)),
        descale::<SHIFT>(sub(even_minus, odd01)),
        descale::<SHIFT>(sub(even_plus, odd32)),
    ]
}

#[inline]
#[target_feature(enable = "avx2")]
fn swap(v: __m256i) -> __m256i {
    _mm256_permute2x128_si256::<0x01>(v, v)
}

#[inline]
#[target_feature(enable = "avx2")]
fn madd(a: __m256i, b: __m256i, [(lo_a, lo_b), (hi_a, hi_b)]: [(i16, i16); 2]) -> [__m256i; 2] {
    let pair = |x: i16, y: i16| i32::from(x as u16) | (i32::from(y) << 16);
    let lo = pair(lo_a, lo_b);
    let hi = pair(hi_a, hi_b);
    let factors = _mm256_setr_epi32(lo, lo, lo, lo, hi, hi, hi, hi);
    [
        _mm256_madd_epi16(_mm256_unpacklo_epi16(a, b), factors),
        _mm256_madd_epi16(_mm256_unpackhi_epi16(a, b), factors),
    ]
}

#[inline]
#[target_feature(enable = "avx2")]
fn add(a: [__m256i; 2], b: [__m256i; 2]) -> [__m256i; 2] {
    [_mm256_add_epi32(a[0], b[0]), _mm256_add_epi32(a[1], b[1])]
}

#[inline]
#[target_feature(enable = "avx2")]
fn sub(a: [__m256i; 2], b: [__m256i; 2]) -> [__m256i; 2] {
    [_mm256_sub_epi32(a[0], b[0]), _mm256_sub_epi32(a[1], b[1])]
}

#[inline]
#[target_feature(enable = "avx2")]
fn descale<const SHIFT: i32>([lo, hi]: [__m256i; 2]) -> __m256i {
    let bias = _mm256_set1_epi32(1 << (SHIFT - 1));
    _mm256_packs_epi32(
        _mm256_srai_epi32::<SHIFT>(_mm256_add_epi32(lo, bias)),
        _mm256_srai_epi32::<SHIFT>(_mm256_add_epi32(hi, bias)),
    )
}
