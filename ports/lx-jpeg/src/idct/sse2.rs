// Derived from libjpeg-turbo 3.2.1 simd/x86_64/jidctint-sse2.asm.
// See LICENSE.md and README.ijg.

use std::arch::x86_64::*;

use crate::{Block, QuantizationTable};

#[derive(Clone, Copy)]
struct Wide {
    lo: __m128i,
    hi: __m128i,
}

impl Wide {
    #[inline]
    fn multiply_add(a: __m128i, b: __m128i, a_factor: i16, b_factor: i16) -> Self {
        // SAFETY: SSE2 is required by the x86-64 target.
        unsafe {
            let pair = i32::from(a_factor as u16) | (i32::from(b_factor) << 16);
            let constants = _mm_set1_epi32(pair);
            Self {
                lo: _mm_madd_epi16(_mm_unpacklo_epi16(a, b), constants),
                hi: _mm_madd_epi16(_mm_unpackhi_epi16(a, b), constants),
            }
        }
    }

    #[inline]
    fn shift_word(value: __m128i) -> Self {
        // SAFETY: SSE2 is required by the x86-64 target.
        unsafe {
            let zero = _mm_setzero_si128();
            Self {
                lo: _mm_srai_epi32::<3>(_mm_unpacklo_epi16(zero, value)),
                hi: _mm_srai_epi32::<3>(_mm_unpackhi_epi16(zero, value)),
            }
        }
    }

    #[inline]
    fn add(self, rhs: Self) -> Self {
        // SAFETY: SSE2 is required by the x86-64 target.
        unsafe {
            Self {
                lo: _mm_add_epi32(self.lo, rhs.lo),
                hi: _mm_add_epi32(self.hi, rhs.hi),
            }
        }
    }

    #[inline]
    fn sub(self, rhs: Self) -> Self {
        // SAFETY: SSE2 is required by the x86-64 target.
        unsafe {
            Self {
                lo: _mm_sub_epi32(self.lo, rhs.lo),
                hi: _mm_sub_epi32(self.hi, rhs.hi),
            }
        }
    }

    #[inline]
    fn descale<const SHIFT: i32>(self) -> __m128i {
        // SAFETY: SSE2 is required by the x86-64 target.
        unsafe {
            let round = _mm_set1_epi32(1 << (SHIFT - 1));
            _mm_packs_epi32(
                _mm_srai_epi32::<SHIFT>(_mm_add_epi32(self.lo, round)),
                _mm_srai_epi32::<SHIFT>(_mm_add_epi32(self.hi, round)),
            )
        }
    }
}

#[inline]
fn inverse_1d<const SHIFT: i32>(input: [__m128i; 8]) -> [__m128i; 8] {
    let [a, b, c, d, e, f, g, h] = input;
    // SAFETY: SSE2 is required by the x86-64 target.
    let (sum, difference, z3, z4) = unsafe {
        (
            _mm_add_epi16(a, e),
            _mm_sub_epi16(a, e),
            _mm_add_epi16(h, d),
            _mm_add_epi16(f, b),
        )
    };
    let even0 = Wide::shift_word(sum);
    let even1 = Wide::shift_word(difference);
    let even2 = Wide::multiply_add(c, g, 4433, 4433 - 15137);
    let even3 = Wide::multiply_add(c, g, 4433 + 6270, 4433);

    let odd03 = Wide::multiply_add(z3, z4, 9633 - 16069, 9633);
    let odd12 = Wide::multiply_add(z3, z4, 9633, 9633 - 3196);
    let odd0 = Wide::multiply_add(h, b, 2446 - 7373, -7373).add(odd03);
    let odd1 = Wide::multiply_add(f, d, 16819 - 20995, -20995).add(odd12);
    let odd2 = Wide::multiply_add(f, d, -20995, 25172 - 20995).add(odd03);
    let odd3 = Wide::multiply_add(h, b, -7373, 12299 - 7373).add(odd12);

    let sum0 = even0.add(even3);
    let sum1 = even1.add(even2);
    let sum2 = even1.sub(even2);
    let sum3 = even0.sub(even3);
    [
        sum0.add(odd3).descale::<SHIFT>(),
        sum1.add(odd2).descale::<SHIFT>(),
        sum2.add(odd1).descale::<SHIFT>(),
        sum3.add(odd0).descale::<SHIFT>(),
        sum3.sub(odd0).descale::<SHIFT>(),
        sum2.sub(odd1).descale::<SHIFT>(),
        sum1.sub(odd2).descale::<SHIFT>(),
        sum0.sub(odd3).descale::<SHIFT>(),
    ]
}

#[inline]
fn transpose([a, b, c, d, e, f, g, h]: [__m128i; 8]) -> [__m128i; 8] {
    // SAFETY: SSE2 is required by the x86-64 target.
    unsafe {
        let ab0 = _mm_unpacklo_epi16(a, b);
        let ab1 = _mm_unpackhi_epi16(a, b);
        let cd0 = _mm_unpacklo_epi16(c, d);
        let cd1 = _mm_unpackhi_epi16(c, d);
        let ef0 = _mm_unpacklo_epi16(e, f);
        let ef1 = _mm_unpackhi_epi16(e, f);
        let gh0 = _mm_unpacklo_epi16(g, h);
        let gh1 = _mm_unpackhi_epi16(g, h);

        let top01 = _mm_unpacklo_epi32(ab0, cd0);
        let top23 = _mm_unpackhi_epi32(ab0, cd0);
        let top45 = _mm_unpacklo_epi32(ab1, cd1);
        let top67 = _mm_unpackhi_epi32(ab1, cd1);
        let bottom01 = _mm_unpacklo_epi32(ef0, gh0);
        let bottom23 = _mm_unpackhi_epi32(ef0, gh0);
        let bottom45 = _mm_unpacklo_epi32(ef1, gh1);
        let bottom67 = _mm_unpackhi_epi32(ef1, gh1);
        [
            _mm_unpacklo_epi64(top01, bottom01),
            _mm_unpackhi_epi64(top01, bottom01),
            _mm_unpacklo_epi64(top23, bottom23),
            _mm_unpackhi_epi64(top23, bottom23),
            _mm_unpacklo_epi64(top45, bottom45),
            _mm_unpackhi_epi64(top45, bottom45),
            _mm_unpacklo_epi64(top67, bottom67),
            _mm_unpackhi_epi64(top67, bottom67),
        ]
    }
}

pub(super) fn islow(block: &Block, quantization: &QuantizationTable) -> [[u16; 8]; 8] {
    let mut output = [[0u16; 8]; 8];
    // SAFETY: SSE2 is required by the x86-64 target. Each unaligned vector
    // load and store addresses exactly one eight-word row of its array.
    unsafe {
        let dequantize = |row: usize| {
            let first = row * 8;
            _mm_mullo_epi16(
                _mm_loadu_si128(block.as_ptr().add(first).cast()),
                _mm_loadu_si128(quantization.as_ptr().add(first).cast()),
            )
        };
        let first = if block[8..].iter().all(|&coefficient| coefficient == 0) {
            [_mm_slli_epi16::<2>(dequantize(0)); 8]
        } else {
            inverse_1d::<11>(std::array::from_fn(dequantize))
        };
        let second = transpose(inverse_1d::<18>(transpose(first)));
        let offset = _mm_set1_epi8(i8::MIN);
        let zero = _mm_setzero_si128();
        for (row, samples) in output.iter_mut().zip(second) {
            let bytes = _mm_add_epi8(_mm_packs_epi16(samples, samples), offset);
            let words = _mm_unpacklo_epi8(bytes, zero);
            _mm_storeu_si128(row.as_mut_ptr().cast(), words);
        }
    }
    output
}
