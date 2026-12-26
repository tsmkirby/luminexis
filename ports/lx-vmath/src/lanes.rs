//! An eight-lane `f32` for kernels that repeat their scalar code operation by
//! operation. Each lane gets the bits the scalar code gets.
//!
//! The operators are plain functions over AVX2 and FMA intrinsics. They belong
//! inside a function that enables both features and that is only called after
//! [`crate::available`] returned true. Everything is `inline(always)`, so the
//! intrinsics compile into that function.

use crate::avx2;
use std::arch::x86_64::*;
use std::ops::{Add, Div, Mul, Neg, Sub};

pub const LANES: usize = 8;

#[derive(Clone, Copy)]
pub struct F(pub __m256);

macro_rules! operator {
    ($($name:ident $method:ident $intrinsic:ident)*) => {$(
        impl $name for F {
            type Output = F;
            #[inline(always)]
            fn $method(self, other: F) -> F { F(unsafe { $intrinsic(self.0, other.0) }) }
        }
        impl $name<F> for f32 {
            type Output = F;
            #[inline(always)]
            fn $method(self, other: F) -> F { F(unsafe { $intrinsic(_mm256_set1_ps(self), other.0) }) }
        }
        impl $name<f32> for F {
            type Output = F;
            #[inline(always)]
            fn $method(self, other: f32) -> F { F(unsafe { $intrinsic(self.0, _mm256_set1_ps(other)) }) }
        }
    )*};
}
operator!(Add add _mm256_add_ps Sub sub _mm256_sub_ps Mul mul _mm256_mul_ps Div div _mm256_div_ps);

impl Neg for F {
    type Output = F;
    #[inline(always)]
    fn neg(self) -> F { F(unsafe { _mm256_xor_ps(self.0, _mm256_set1_ps(-0.0)) }) }
}

macro_rules! compare {
    ($($name:ident $predicate:ident)*) => {$(
        #[inline(always)]
        pub fn $name(self, other: F) -> F { F(unsafe { _mm256_cmp_ps::<$predicate>(self.0, other.0) }) }
    )*};
}

impl F {
    compare!(gt _CMP_GT_OQ ge _CMP_GE_OQ lt _CMP_LT_OQ le _CMP_LE_OQ eq _CMP_EQ_OQ ne _CMP_NEQ_UQ);

    #[inline(always)]

    pub fn abs(self) -> F { F(unsafe { _mm256_andnot_ps(_mm256_set1_ps(-0.0), self.0) }) }
    #[inline(always)]
    pub fn sqrt(self) -> F { F(unsafe { _mm256_sqrt_ps(self.0) }) }
    #[inline(always)]
    pub fn floor(self) -> F { F(unsafe { _mm256_floor_ps(self.0) }) }
    #[inline(always)]
    pub fn ceil(self) -> F { F(unsafe { _mm256_ceil_ps(self.0) }) }
    #[inline(always)]
    pub fn powf(self, y: f32) -> F { F(unsafe { avx2::powf(self.0, y) }) }
    #[inline(always)]
    pub fn exp(self) -> F { F(unsafe { avx2::exp(self.0) }) }
    #[inline(always)]
    pub fn cbrt(self) -> F { F(unsafe { avx2::cbrt(self.0) }) }
    #[inline(always)]
    pub fn trunc(self) -> F { F(unsafe { _mm256_round_ps::<{ _MM_FROUND_TO_ZERO | _MM_FROUND_NO_EXC }>(self.0) }) }
    /// Whether a mask holds on every lane.
    #[inline(always)]
    pub fn all(self) -> bool { unsafe { _mm256_movemask_ps(self.0) == 0xff } }
    /// Both masks.
    #[inline(always)]
    pub fn and(self, other: F) -> F { F(unsafe { _mm256_and_ps(self.0, other.0) }) }
    /// Either mask.
    #[inline(always)]
    pub fn or(self, other: F) -> F { F(unsafe { _mm256_or_ps(self.0, other.0) }) }
    /// The first mask without the second.
    #[inline(always)]
    pub fn without(self, other: F) -> F { F(unsafe { _mm256_andnot_ps(other.0, self.0) }) }
    /// Lanes through the C runtime one by one.
    #[inline(always)]
    pub fn each(self, f: impl Fn(f32) -> f32) -> F {
        F(unsafe {
            let mut lanes = [0.0_f32; LANES];
            _mm256_storeu_ps(lanes.as_mut_ptr(), self.0);
            for lane in &mut lanes { *lane = f(*lane); }
            _mm256_loadu_ps(lanes.as_ptr())
        })
    }
}

#[inline(always)]

pub fn f(v: f32) -> F { F(unsafe { _mm256_set1_ps(v) }) }
/// `if mask { a } else { b }`
#[inline(always)]
pub fn pick(mask: F, a: F, b: F) -> F { F(unsafe { _mm256_blendv_ps(b.0, a.0, mask.0) }) }
/// `maxf`: `a > b ? a : b` is the definition of `maxps`.
#[inline(always)]
pub fn max(a: F, b: F) -> F { F(unsafe { _mm256_max_ps(a.0, b.0) }) }
/// `minf`: `a < b ? a : b` is the definition of `minps`.
#[inline(always)]
pub fn min(a: F, b: F) -> F { F(unsafe { _mm256_min_ps(a.0, b.0) }) }
/// C `fmaxf` as the Windows runtime has it: the first of two equal values
/// (zeros of either sign), and the other value for a NaN.
#[inline(always)]
pub fn fmax(a: F, b: F) -> F { pick(a.eq(a), max(b, a), b) }
/// C `fminf`, with the same rules as [`fmax`].
#[inline(always)]
pub fn fmin(a: F, b: F) -> F { pick(a.eq(a), min(b, a), b) }
#[inline(always)]
pub fn hypot(x: F, y: F) -> F { F(unsafe { avx2::hypot(x.0, y.0) }) }
#[inline(always)]
pub fn atan2(y: F, x: F) -> F {
    F(unsafe {
        let (mut a, mut b) = ([0.0_f32; LANES], [0.0_f32; LANES]);
        _mm256_storeu_ps(a.as_mut_ptr(), y.0);
        _mm256_storeu_ps(b.as_mut_ptr(), x.0);
        for lane in 0..LANES { a[lane] = a[lane].atan2(b[lane]); }
        _mm256_loadu_ps(a.as_ptr())
    })
}
/// The table entries at `index` and after it. Lanes outside the table read
/// its ends, so no index leaves it.
#[inline(always)]
pub fn pairs<const N: usize>(table: &[f32; N], index: F) -> (F, F) {
    const { assert!(N >= 2 && N <= i32::MAX as usize) };
    unsafe {
        let last = _mm256_set1_epi32(N as i32 - 2);
        let i = _mm256_min_epi32(_mm256_max_epi32(_mm256_cvttps_epi32(index.0), _mm256_setzero_si256()), last);
        (F(_mm256_i32gather_ps::<4>(table.as_ptr(), i)), F(_mm256_i32gather_ps::<4>(table.as_ptr().add(1), i)))
    }
}

/// One value per channel, written out three times: `each3!(c => a[c] * b[c])` by
/// index, or `each3!(v in rgb => v * 2.0)` by value.
///
/// `array::map`, `array::from_fn` and closures used more than once can stay
/// functions of their own. Those are not AVX2 code, so each operator in them
/// becomes a call and the kernel runs several times slower.
#[macro_export]
macro_rules! each3 {
    ($v:ident in $values:expr => $body:expr) => {{
        let [a, b, c] = $values;
        [{ let $v = a; $body }, { let $v = b; $body }, { let $v = c; $body }]
    }};
    ($c:ident => $body:expr) => {
        [{ let $c = 0usize; $body }, { let $c = 1usize; $body }, { let $c = 2usize; $body }]
    };
}
pub use crate::each3;

/// Eight RGBA pixels as four planes.
#[inline(always)]
pub fn load(src: &[f32; LANES * 4]) -> [F; 4] {
    unsafe {
        let pair = |at: usize| _mm256_insertf128_ps::<1>(
            _mm256_castps128_ps256(_mm_loadu_ps(src.as_ptr().add(at))), _mm_loadu_ps(src.as_ptr().add(at + 16)));
        let (p0, p1, p2, p3) = (pair(0), pair(4), pair(8), pair(12));
        let (rg0, rg1) = (_mm256_unpacklo_ps(p0, p1), _mm256_unpacklo_ps(p2, p3));
        let (ba0, ba1) = (_mm256_unpackhi_ps(p0, p1), _mm256_unpackhi_ps(p2, p3));
        [F(_mm256_shuffle_ps::<0x44>(rg0, rg1)), F(_mm256_shuffle_ps::<0xee>(rg0, rg1)),
         F(_mm256_shuffle_ps::<0x44>(ba0, ba1)), F(_mm256_shuffle_ps::<0xee>(ba0, ba1))]
    }
}

/// The inverse of [`load`].
#[inline(always)]
pub fn store([r, g, b, a]: [F; 4], dst: &mut [f32; LANES * 4]) {
    unsafe {
        let (rg0, rg1) = (_mm256_unpacklo_ps(r.0, g.0), _mm256_unpackhi_ps(r.0, g.0));
        let (ba0, ba1) = (_mm256_unpacklo_ps(b.0, a.0), _mm256_unpackhi_ps(b.0, a.0));
        let pairs = [_mm256_shuffle_ps::<0x44>(rg0, ba0), _mm256_shuffle_ps::<0xee>(rg0, ba0),
                     _mm256_shuffle_ps::<0x44>(rg1, ba1), _mm256_shuffle_ps::<0xee>(rg1, ba1)];
        for (i, pair) in pairs.into_iter().enumerate() {
            _mm_storeu_ps(dst.as_mut_ptr().add(i * 4), _mm256_castps256_ps128(pair));
            _mm_storeu_ps(dst.as_mut_ptr().add(i * 4 + 16), _mm256_extractf128_ps::<1>(pair));
        }
    }
}

/// Run `kernel` over the leading whole groups of eight pixels, and return how
/// many floats they take.
#[inline(always)]
pub fn groups(src: &[f32], dst: &mut [f32], kernel: impl Fn([F; 4]) -> [F; 4]) -> usize {
    let mut done = 0;
    let (src, _) = src.as_chunks::<{ LANES * 4 }>();
    let (dst, _) = dst.as_chunks_mut::<{ LANES * 4 }>();
    for (src, dst) in src.iter().zip(dst) {
        store(kernel(load(src)), dst);
        done += LANES * 4;
    }
    done
}

/// Three-row product with a transposed matrix: `(m[1] v[1] + m[0] v[0]) + m[2] v[2]`.
#[inline(always)]
pub fn apply(m: &[[f32; 4]; 4], v: [F; 3]) -> [F; 3] {
    each3!(r => (m[1][r] * v[1] + m[0][r] * v[0]) + m[2][r] * v[2])
}
