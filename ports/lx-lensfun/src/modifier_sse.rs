// Port of Lensfun mod-coord-sse.cpp.
// Copyright (C) 2007 by Andrew Zabolotny
// Copyright (C) 2014 by Roman Lebedev
// SPDX-License-Identifier: LGPL-3.0-only

use crate::{Coord, DistortionModel};

pub(crate) fn distort(
    row: &mut [Coord],
    model: DistortionModel,
    terms: [f32; 3],
    reverse: bool,
) -> usize {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        let accelerated =
            model == DistortionModel::PtLens || (model == DistortionModel::Poly3 && !reverse);
        if accelerated && row.as_ptr().addr() & 15 == 0 && std::is_x86_feature_detected!("sse") {
            // The feature and 16-byte alignment were checked above. Each
            // complete chunk supplies exactly eight contiguous f32 elements.
            return unsafe { x86::distort(row, model, terms, reverse) };
        }
    }
    0
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod x86 {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    use super::*;

    #[target_feature(enable = "sse")]
    pub(super) unsafe fn distort(
        row: &mut [Coord],
        model: DistortionModel,
        [a, b, c]: [f32; 3],
        reverse: bool,
    ) -> usize {
        let a = _mm_set1_ps(a);
        let b = _mm_set1_ps(b);
        let c = _mm_set1_ps(c);
        let one = _mm_set1_ps(1.0);
        let d = if model == DistortionModel::Poly3 {
            _mm_sub_ps(one, a)
        } else {
            _mm_sub_ps(one, _mm_add_ps(a, _mm_add_ps(b, c)))
        };

        let units = row.len() / 4;
        for group in row.as_chunks_mut::<4>().0 {
            let ptr = group.as_flattened_mut().as_mut_ptr();
            // Each group starts at a 16-byte boundary and contains two vectors.
            let (first, second) = unsafe { (_mm_load_ps(ptr), _mm_load_ps(ptr.add(4))) };
            let x = _mm_shuffle_ps::<0x88>(first, second);
            let y = _mm_shuffle_ps::<0xdd>(first, second);
            let radius_squared = _mm_add_ps(_mm_mul_ps(x, x), _mm_mul_ps(y, y));
            let multiplier = if model == DistortionModel::Poly3 {
                _mm_add_ps(_mm_mul_ps(radius_squared, a), d)
            } else if reverse {
                inverse(radius_squared, a, b, c, d)
            } else {
                let radius = _mm_rcp_ps(_mm_rsqrt_ps(radius_squared));
                let lower = _mm_add_ps(_mm_mul_ps(radius_squared, b), _mm_mul_ps(radius, c));
                let higher = _mm_mul_ps(_mm_mul_ps(a, radius_squared), radius);
                _mm_add_ps(lower, _mm_add_ps(higher, d))
            };
            // Lensfun applies the same four lanes to both packed XY vectors.
            unsafe {
                _mm_store_ps(ptr, _mm_mul_ps(multiplier, first));
                _mm_store_ps(ptr.add(4), _mm_mul_ps(multiplier, second));
            }
        }
        units * 4
    }

    #[target_feature(enable = "sse")]
    pub(super) fn reciprocals(mut values: [f32; 4]) -> [f32; 4] {
        // The unaligned loads and stores cover exactly the local four-element array.
        unsafe {
            let vector = _mm_loadu_ps(values.as_ptr());
            _mm_storeu_ps(values.as_mut_ptr(), _mm_rcp_ps(vector));
        }
        values
    }

    #[target_feature(enable = "sse")]
    fn inverse(r2: __m128, a: __m128, b: __m128, c: __m128, d: __m128) -> __m128 {
        let minimum = _mm_set1_ps(1e-15);
        let radius = _mm_rcp_ps(_mm_rsqrt_ps(_mm_max_ps(r2, minimum)));
        let mut solution = radius;
        for _ in 0..4 {
            let square = _mm_mul_ps(solution, solution);
            let cubic = _mm_mul_ps(_mm_mul_ps(a, solution), square);
            let rest = _mm_add_ps(
                _mm_mul_ps(b, square),
                _mm_add_ps(d, _mm_mul_ps(c, solution)),
            );
            let residual = _mm_sub_ps(_mm_mul_ps(_mm_add_ps(rest, cubic), solution), radius);
            let linear = _mm_mul_ps(c, solution);
            let constant_and_linear = _mm_add_ps(d, _mm_add_ps(linear, linear));
            let quadratic = _mm_mul_ps(square, _mm_mul_ps(_mm_set1_ps(3.0), b));
            let derivative_cubic = _mm_mul_ps(
                _mm_mul_ps(solution, square),
                _mm_mul_ps(_mm_set1_ps(4.0), a),
            );
            let reciprocal = _mm_rcp_ps(_mm_add_ps(
                _mm_add_ps(constant_and_linear, derivative_cubic),
                quadratic,
            ));
            solution = _mm_sub_ps(solution, _mm_mul_ps(residual, reciprocal));
        }
        _mm_mul_ps(_mm_max_ps(solution, minimum), _mm_rcp_ps(radius))
    }
}

pub(crate) fn has_sse() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::is_x86_feature_detected!("sse")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        false
    }
}

pub(crate) fn has_sse2() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::is_x86_feature_detected!("sse2")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        false
    }
}

pub(crate) fn reciprocals(values: [f32; 4]) -> [f32; 4] {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if has_sse() {
        // The runtime feature check guarantees SSE support.
        return unsafe { x86::reciprocals(values) };
    }
    values.map(|value| 1.0 / value)
}
