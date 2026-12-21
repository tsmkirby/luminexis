// LL&M butterflies and reciprocal quantization as used by the x86 JPEG dispatch.
use std::arch::x86_64::*;

use crate::Block;

use super::Reciprocal;

pub(super) struct Divisors {
    pub(super) multiplier: [u16; 64],
    pub(super) correction: [u16; 64],
    pub(super) scale: [u16; 64],
}

impl Divisors {
    pub(super) fn new(values: &[Reciprocal; 64]) -> Option<Self> {
        if values.iter().any(|value| value.shift <= 16) {
            return None;
        }
        Some(Self {
            multiplier: values.map(|value| value.multiplier as u16),
            correction: values.map(|value| value.correction as u16),
            scale: values.map(|value| 1 << (32 - value.shift)),
        })
    }
}

pub(super) fn block<const FAST: bool>(samples: &[u8], stride: usize, divisors: &Divisors) -> Block {
    assert!(stride >= 8 && samples.len() >= 7 * stride + 8);
    // SSE2 is available on x86-64. Each unaligned load and store is contained
    // within a complete row of its array.
    unsafe {
        let center = _mm_set1_epi16(128);
        let zero = _mm_setzero_si128();
        let rows = std::array::from_fn(|i| {
            let bytes = _mm_loadl_epi64(samples.as_ptr().add(i * stride).cast());
            _mm_sub_epi16(_mm_unpacklo_epi8(bytes, zero), center)
        });
        let rows = if FAST {
            ifast_1d(transpose(ifast_1d(transpose(rows))))
        } else {
            butterfly::<false>(transpose(butterfly::<true>(transpose(rows))))
        };
        let mut output = [0; 64];
        for (i, values) in rows.into_iter().enumerate() {
            let index = i * 8;
            let sign = _mm_srai_epi16::<15>(values);
            let absolute = _mm_sub_epi16(_mm_xor_si128(values, sign), sign);
            let correction = _mm_loadu_si128(divisors.correction.as_ptr().add(index).cast());
            let multiplier = _mm_loadu_si128(divisors.multiplier.as_ptr().add(index).cast());
            let scale = _mm_loadu_si128(divisors.scale.as_ptr().add(index).cast());
            let rounded = _mm_mulhi_epu16(_mm_add_epi16(absolute, correction), multiplier);
            let magnitude = _mm_mulhi_epu16(rounded, scale);
            let result = _mm_sub_epi16(_mm_xor_si128(magnitude, sign), sign);
            _mm_storeu_si128(output.as_mut_ptr().add(index).cast(), result);
        }
        output
    }
}

#[inline]
fn transpose(x: [__m128i; 8]) -> [__m128i; 8] {
    // SSE2 is available on x86-64.
    unsafe {
        let a = [
            _mm_unpacklo_epi16(x[0], x[1]),
            _mm_unpacklo_epi16(x[2], x[3]),
            _mm_unpacklo_epi16(x[4], x[5]),
            _mm_unpacklo_epi16(x[6], x[7]),
            _mm_unpackhi_epi16(x[0], x[1]),
            _mm_unpackhi_epi16(x[2], x[3]),
            _mm_unpackhi_epi16(x[4], x[5]),
            _mm_unpackhi_epi16(x[6], x[7]),
        ];
        let b = [
            _mm_unpacklo_epi32(a[0], a[1]),
            _mm_unpacklo_epi32(a[2], a[3]),
            _mm_unpackhi_epi32(a[0], a[1]),
            _mm_unpackhi_epi32(a[2], a[3]),
            _mm_unpacklo_epi32(a[4], a[5]),
            _mm_unpacklo_epi32(a[6], a[7]),
            _mm_unpackhi_epi32(a[4], a[5]),
            _mm_unpackhi_epi32(a[6], a[7]),
        ];
        [
            _mm_unpacklo_epi64(b[0], b[1]),
            _mm_unpackhi_epi64(b[0], b[1]),
            _mm_unpacklo_epi64(b[2], b[3]),
            _mm_unpackhi_epi64(b[2], b[3]),
            _mm_unpacklo_epi64(b[4], b[5]),
            _mm_unpackhi_epi64(b[4], b[5]),
            _mm_unpacklo_epi64(b[6], b[7]),
            _mm_unpackhi_epi64(b[6], b[7]),
        ]
    }
}

#[inline]
fn butterfly<const ROW: bool>(x: [__m128i; 8]) -> [__m128i; 8] {
    // The sample range and first-pass shift keep packed butterfly intermediates
    // in signed 16-bit range. Rotators use paired products in signed 32-bit lanes.
    unsafe {
        let s0 = _mm_add_epi16(x[0], x[7]);
        let s1 = _mm_add_epi16(x[1], x[6]);
        let s2 = _mm_add_epi16(x[2], x[5]);
        let s3 = _mm_add_epi16(x[3], x[4]);
        let d0 = _mm_sub_epi16(x[0], x[7]);
        let d1 = _mm_sub_epi16(x[1], x[6]);
        let d2 = _mm_sub_epi16(x[2], x[5]);
        let d3 = _mm_sub_epi16(x[3], x[4]);

        let sum0 = _mm_add_epi16(s0, s3);
        let sum1 = _mm_add_epi16(s1, s2);
        let diff0 = _mm_sub_epi16(s0, s3);
        let diff1 = _mm_sub_epi16(s1, s2);
        let z3 = _mm_add_epi16(d3, d1);
        let z4 = _mm_add_epi16(d2, d0);
        let rotation3 = madd(z3, z4, 9633 - 16069, 9633);
        let rotation4 = madd(z4, z3, 9633 - 3196, 9633);
        let scale = |value| {
            if ROW {
                _mm_slli_epi16::<2>(value)
            } else {
                _mm_srai_epi16::<2>(_mm_add_epi16(value, _mm_set1_epi16(2)))
            }
        };
        [
            scale(_mm_add_epi16(sum0, sum1)),
            descale::<ROW>(madd(d0, d3, 12299 - 7373, -7373), rotation4),
            descale::<ROW>(
                madd(diff0, diff1, 4433 + 6270, 4433),
                [_mm_setzero_si128(); 2],
            ),
            descale::<ROW>(madd(d1, d2, 25172 - 20995, -20995), rotation3),
            scale(_mm_sub_epi16(sum0, sum1)),
            descale::<ROW>(madd(d2, d1, 16819 - 20995, -20995), rotation4),
            descale::<ROW>(
                madd(diff1, diff0, 4433 - 15137, 4433),
                [_mm_setzero_si128(); 2],
            ),
            descale::<ROW>(madd(d3, d0, 2446 - 7373, -7373), rotation3),
        ]
    }
}

#[inline]
fn madd(a: __m128i, b: __m128i, ca: i16, cb: i16) -> [__m128i; 2] {
    // SSE2 is available on x86-64.
    unsafe {
        let constants = _mm_set1_epi32(i32::from(ca as u16) | (i32::from(cb) << 16));
        [
            _mm_madd_epi16(_mm_unpacklo_epi16(a, b), constants),
            _mm_madd_epi16(_mm_unpackhi_epi16(a, b), constants),
        ]
    }
}

#[inline]
fn descale<const ROW: bool>(a: [__m128i; 2], b: [__m128i; 2]) -> __m128i {
    // SSE2 is available on x86-64.
    unsafe {
        let round = _mm_set1_epi32(if ROW { 1 << 10 } else { 1 << 14 });
        let sum = |i: usize| _mm_add_epi32(_mm_add_epi32(a[i], b[i]), round);
        if ROW {
            _mm_packs_epi32(_mm_srai_epi32::<11>(sum(0)), _mm_srai_epi32::<11>(sum(1)))
        } else {
            _mm_packs_epi32(_mm_srai_epi32::<15>(sum(0)), _mm_srai_epi32::<15>(sum(1)))
        }
    }
}

// From jfdctfst-sse2.asm. The two-bit pre-shift and signed high-word
// product reproduce its truncation for negative rotator terms.
#[inline]
fn ifast_1d([a, b, c, d, e, f, g, h]: [__m128i; 8]) -> [__m128i; 8] {
    // SAFETY: SSE2 is required by x86-64.
    unsafe {
        let add = |a, b| _mm_add_epi16(a, b);
        let sub = |a, b| _mm_sub_epi16(a, b);
        let mul =
            |a, factor: i16| _mm_mulhi_epi16(_mm_slli_epi16::<2>(a), _mm_set1_epi16(factor << 6));
        let s0 = add(a, h);
        let s1 = add(b, g);
        let s2 = add(c, f);
        let s3 = add(d, e);
        let d0 = sub(a, h);
        let d1 = sub(b, g);
        let d2 = sub(c, f);
        let d3 = sub(d, e);

        let sum0 = add(s0, s3);
        let sum1 = add(s1, s2);
        let diff0 = sub(s0, s3);
        let diff1 = sub(s1, s2);
        let z1 = mul(add(diff0, diff1), 181);
        let odd0 = add(d3, d2);
        let odd2 = add(d1, d0);
        let z5 = mul(sub(odd0, odd2), 98);
        let z2 = add(mul(odd0, 139), z5);
        let z4 = add(mul(odd2, 334), z5);
        let z3 = mul(add(d2, d1), 181);
        let z11 = add(d0, z3);
        let z13 = sub(d0, z3);

        [
            add(sum0, sum1),
            add(z11, z4),
            add(diff0, z1),
            sub(z13, z2),
            sub(sum0, sum1),
            add(z13, z2),
            sub(diff0, z1),
            sub(z11, z4),
        ]
    }
}
