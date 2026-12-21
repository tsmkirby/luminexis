// Derived from libjpeg-turbo 3.2.1 simd/x86_64/jidctint-sse2.asm.
// See LICENSE.md and README.ijg.

use std::{arch::x86_64::*, mem::MaybeUninit};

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

pub(super) fn islow(
    block: &Block,
    quantization: &QuantizationTable,
    output: &mut [MaybeUninit<u16>],
    stride: usize,
) {
    assert!(stride >= 8 && output.len() >= 7 * stride + 8);
    // SSE2 is required by x86-64. Each load reads one row of an input
    // array. The asserted bounds cover all eight output stores.
    unsafe {
        let coefficients: [__m128i; 8] =
            std::array::from_fn(|row| _mm_loadu_si128(block.as_ptr().add(row * 8).cast()));
        let even = _mm_or_si128(
            _mm_or_si128(coefficients[2], coefficients[4]),
            _mm_or_si128(coefficients[6], coefficients[7]),
        );
        let odd = _mm_or_si128(
            _mm_or_si128(coefficients[1], coefficients[3]),
            coefficients[5],
        );
        let zero = _mm_setzero_si128();
        let dequantize = |row: usize| {
            _mm_mullo_epi16(
                coefficients[row],
                _mm_loadu_si128(quantization.as_ptr().add(row * 8).cast()),
            )
        };
        let vertical_ac = _mm_or_si128(even, odd);
        let first = if _mm_movemask_epi8(_mm_cmpeq_epi8(vertical_ac, zero)) == 0xffff {
            let dc_row = _mm_slli_epi16::<2>(dequantize(0));
            if _mm_movemask_epi8(_mm_cmpeq_epi8(_mm_srli_si128::<2>(dc_row), zero)) == 0xffff {
                // Apply the same signed word dequantization, then the final
                // rounded shift and saturation of the two-pass kernel.
                let dc = i32::from(_mm_cvtsi128_si32(dc_row) as i16);
                let sample = (((dc + 16) >> 5) + 128).clamp(0, 255) as i16;
                let words = _mm_set1_epi16(sample);
                for row in 0..8 {
                    _mm_storeu_si128(output.as_mut_ptr().add(row * stride).cast(), words);
                }
                return;
            }
            [dc_row; 8]
        } else {
            inverse_1d::<11>(std::array::from_fn(dequantize))
        };
        let second = transpose(inverse_1d::<18>(transpose(first)));
        let offset = _mm_set1_epi8(i8::MIN);
        for (row, samples) in second.into_iter().enumerate() {
            let bytes = _mm_add_epi8(_mm_packs_epi16(samples, samples), offset);
            let words = _mm_unpacklo_epi8(bytes, zero);
            _mm_storeu_si128(output.as_mut_ptr().add(row * stride).cast(), words);
        }
    }
}

// SSE2 IFAST uses wrapping word butterflies and signed high-word products.
#[inline]
fn ifast_1d([a, b, c, d, e, f, g, h]: [__m128i; 8]) -> [__m128i; 8] {
    // SAFETY: SSE2 is required by the x86-64 target.
    unsafe {
        let add = |a, b| _mm_add_epi16(a, b);
        let sub = |a, b| _mm_sub_epi16(a, b);
        let mul =
            |a, factor: i16| _mm_mulhi_epi16(_mm_slli_epi16::<2>(a), _mm_set1_epi16(factor << 6));
        let even_sum = add(a, e);
        let even_diff = sub(a, e);
        let even_ac = add(c, g);
        let even_rot = sub(mul(sub(c, g), 362), even_ac);
        let even0 = add(even_sum, even_ac);
        let even1 = add(even_diff, even_rot);
        let even2 = sub(even_diff, even_rot);
        let even3 = sub(even_sum, even_ac);

        let z13 = add(f, d);
        let z10 = sub(f, d);
        let z11 = add(b, h);
        let z12 = sub(b, h);
        let odd7 = add(z11, z13);
        let odd11 = mul(sub(z11, z13), 362);
        let z5 = mul(add(z10, z12), 473);
        let odd10 = sub(mul(z12, 277), z5);
        let odd12 = add(sub(mul(z10, -413), z10), z5);
        let odd6 = sub(odd12, odd7);
        let odd5 = sub(odd11, odd6);
        let odd4 = add(odd10, odd5);

        [
            add(even0, odd7),
            add(even1, odd6),
            add(even2, odd5),
            sub(even3, odd4),
            add(even3, odd4),
            sub(even2, odd5),
            sub(even1, odd6),
            sub(even0, odd7),
        ]
    }
}

pub(super) fn ifast(
    block: &Block,
    table: &[i32; 64],
    scale: i32,
    output: &mut [MaybeUninit<u16>],
    stride: usize,
) {
    assert!(stride >= 8 && output.len() >= 7 * stride + 8);
    // SAFETY: SSE2 is required by x86-64. Each load reads within a row of its
    // array and the asserted bounds cover all output stores.
    unsafe {
        let rows = std::array::from_fn(|row| {
            let offset = row * 8;
            let coefficients = _mm_loadu_si128(block.as_ptr().add(offset).cast());
            let table = table.as_ptr().add(offset);
            let multipliers = _mm_packs_epi32(
                _mm_loadu_si128(table.cast()),
                _mm_loadu_si128(table.add(4).cast()),
            );
            let input = _mm_mullo_epi16(coefficients, multipliers);
            if scale == 1 {
                input
            } else {
                _mm_mullo_epi16(input, _mm_set1_epi16(scale as i16))
            }
        });
        let rows = transpose(ifast_1d(transpose(ifast_1d(rows))));
        let center = _mm_set1_epi16(128);
        for (row, vector) in rows.into_iter().enumerate() {
            let samples = _mm_add_epi16(_mm_srai_epi16::<5>(vector), center);
            let samples = _mm_max_epi16(
                _mm_setzero_si128(),
                _mm_min_epi16(samples, _mm_set1_epi16(255)),
            );
            _mm_storeu_si128(output.as_mut_ptr().add(row * stride).cast(), samples);
        }
    }
}
