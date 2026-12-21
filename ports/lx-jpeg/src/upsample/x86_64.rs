use std::arch::x86_64::*;

pub(super) fn fancy_2x2_interior(near: &[u16], far: &[u16], output: &mut [u16]) -> usize {
    let end = (near.len().min(far.len()) - 1).min(output.len() / 2);
    let mut x = 1;
    // SAFETY: x86-64 includes SSE2. Each load of eight source samples lies
    // within the common source length, and each store writes eight of the
    // 16 destination samples reserved for this group.
    unsafe {
        let times_three = |x| _mm_add_epi16(x, _mm_slli_epi16::<1>(x));
        let mix = |x| {
            let a = _mm_loadu_si128(near.as_ptr().add(x).cast());
            let b = _mm_loadu_si128(far.as_ptr().add(x).cast());
            _mm_add_epi16(times_three(a), b)
        };
        while x + 8 <= end {
            let current = times_three(mix(x));
            let before = _mm_add_epi16(mix(x - 1), _mm_set1_epi16(8));
            let after = _mm_add_epi16(mix(x + 1), _mm_set1_epi16(7));
            let even = _mm_srli_epi16::<4>(_mm_add_epi16(current, before));
            let odd = _mm_srli_epi16::<4>(_mm_add_epi16(current, after));
            _mm_storeu_si128(
                output.as_mut_ptr().add(2 * x).cast(),
                _mm_unpacklo_epi16(even, odd),
            );
            _mm_storeu_si128(
                output.as_mut_ptr().add(2 * x + 8).cast(),
                _mm_unpackhi_epi16(even, odd),
            );
            x += 8;
        }
    }
    x
}
