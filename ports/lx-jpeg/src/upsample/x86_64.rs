use std::arch::x86_64::*;

// jdsample uses the same horizontal duplication for h2v1 and h2v2. Plane
// selection already reuses the same source row on the second h2v2 output row.
pub(super) fn box_2x(source: &[u16], output: &mut [u16]) {
    let end = source.len().min(output.len() / 2);
    let mut x = 0;
    if end >= 16 && is_x86_feature_detected!("avx2") {
        // The CPU supports AVX2 and end bounds all source and destination lanes.
        x = unsafe { box_2x_avx2(source, output, end) };
    }
    // SSE2 is baseline on x86-64. Each iteration reads eight words and writes 16.
    unsafe {
        while x + 8 <= end {
            let samples = _mm_loadu_si128(source.as_ptr().add(x).cast());
            let dest = output.as_mut_ptr().add(2 * x);
            _mm_storeu_si128(dest.cast(), _mm_unpacklo_epi16(samples, samples));
            _mm_storeu_si128(dest.add(8).cast(), _mm_unpackhi_epi16(samples, samples));
            x += 8;
        }
    }
    for (pair, &sample) in output[2 * x..].chunks_mut(2).zip(&source[x..]) {
        pair.fill(sample);
    }
}

#[target_feature(enable = "avx2")]
unsafe fn box_2x_avx2(source: &[u16], output: &mut [u16], end: usize) -> usize {
    let mut x = 0;
    // Each iteration reads 16 words and writes 32, both within end.
    unsafe {
        while x + 16 <= end {
            let samples = _mm256_loadu_si256(source.as_ptr().add(x).cast());
            let lo = _mm256_unpacklo_epi16(samples, samples);
            let hi = _mm256_unpackhi_epi16(samples, samples);
            let dest = output.as_mut_ptr().add(2 * x);
            _mm256_storeu_si256(dest.cast(), _mm256_permute2x128_si256::<0x20>(lo, hi));
            _mm256_storeu_si256(dest.add(16).cast(), _mm256_permute2x128_si256::<0x31>(lo, hi));
            x += 16;
        }
    }
    x
}

pub(super) fn fancy_2x2_interior(near: &[u16], far: &[u16], output: &mut [u16]) -> usize {
    let end = (near.len().min(far.len()) - 1).min(output.len() / 2);
    let mut x = 1;
    if end >= 17 && std::is_x86_feature_detected!("avx2") {
        // The CPU feature was detected and end bounds both input and output.
        x = unsafe { fancy_2x_avx2::<true>(near, far, output, end) };
    }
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

#[target_feature(enable = "avx2")]
unsafe fn fancy_2x_avx2<const VERTICAL: bool>(
    near: &[u16],
    far: &[u16],
    output: &mut [u16],
    end: usize,
) -> usize {
    let mut x = 1;
    // End leaves a right neighbor available and bounds every destination pair.
    unsafe {
        let times_three = |x| _mm256_add_epi16(x, _mm256_slli_epi16::<1>(x));
        let mix = |x| {
            let a = _mm256_loadu_si256(near.as_ptr().add(x).cast());
            if VERTICAL {
                let b = _mm256_loadu_si256(far.as_ptr().add(x).cast());
                _mm256_add_epi16(times_three(a), b)
            } else {
                a
            }
        };
        let even_bias = _mm256_set1_epi16(if VERTICAL { 8 } else { 1 });
        let odd_bias = _mm256_set1_epi16(if VERTICAL { 7 } else { 2 });
        let divide = |sum| {
            if VERTICAL {
                _mm256_srli_epi16::<4>(sum)
            } else {
                _mm256_srli_epi16::<2>(sum)
            }
        };
        while x + 16 <= end {
            let current = times_three(mix(x));
            let before = _mm256_add_epi16(mix(x - 1), even_bias);
            let after = _mm256_add_epi16(mix(x + 1), odd_bias);
            let even = divide(_mm256_add_epi16(current, before));
            let odd = divide(_mm256_add_epi16(current, after));
            let lo = _mm256_unpacklo_epi16(even, odd);
            let hi = _mm256_unpackhi_epi16(even, odd);
            _mm256_storeu_si256(
                output.as_mut_ptr().add(2 * x).cast(),
                _mm256_permute2x128_si256::<0x20>(lo, hi),
            );
            _mm256_storeu_si256(
                output.as_mut_ptr().add(2 * x + 16).cast(),
                _mm256_permute2x128_si256::<0x31>(lo, hi),
            );
            x += 16;
        }
    }
    x
}

pub(super) fn fancy_2x1_interior(near: &[u16], output: &mut [u16]) -> usize {
    let end = (near.len() - 1).min(output.len() / 2);
    let mut x = 1;
    if end >= 17 && std::is_x86_feature_detected!("avx2") {
        // The CPU feature was detected and end bounds both input and output.
        x = unsafe { fancy_2x_avx2::<false>(near, &[], output, end) };
    }
    // SSE2 is available on x86-64. The interior groups have complete
    // left and right neighbors and enough space for all output pairs.
    unsafe {
        let load = |x| _mm_loadu_si128(near.as_ptr().add(x).cast());
        while x + 8 <= end {
            let center = load(x);
            let center = _mm_add_epi16(center, _mm_slli_epi16::<1>(center));
            let before = _mm_add_epi16(load(x - 1), _mm_set1_epi16(1));
            let after = _mm_add_epi16(load(x + 1), _mm_set1_epi16(2));
            let even = _mm_srli_epi16::<2>(_mm_add_epi16(center, before));
            let odd = _mm_srli_epi16::<2>(_mm_add_epi16(center, after));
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

/// h2v1/h2v2 triangle interpolation for the 8-bit row-group buffer.
#[target_feature(enable = "avx2")]
pub(crate) unsafe fn fancy_byte_row<const VERTICAL: bool>(
    near: &[u8],
    far: &[u8],
    output: &mut [u8],
) {
    let width = near.len().min(far.len());
    assert!(output.len().div_ceil(2) <= width);
    let mix = |x| {
        let n = u16::from(near[x]);
        if VERTICAL { 3 * n + u16::from(far[x]) } else { n }
    };
    let (even_bias, odd_bias, shift) = if VERTICAL { (8, 7, 4) } else { (1, 2, 2) };
    let scalar = |x: usize, pair: &mut [u8]| {
        let center = 3 * mix(x);
        pair[0] = ((center + mix(x.saturating_sub(1)) + even_bias) >> shift) as u8;
        if pair.len() == 2 {
            pair[1] = ((center + mix((x + 1).min(width - 1)) + odd_bias) >> shift) as u8;
        }
    };
    if output.len() < 2 {
        if !output.is_empty() {
            scalar(0, output);
        }
        return;
    }
    scalar(0, &mut output[..2]);
    let mut x = 1;
    let end = (width - 1).min(output.len() / 2);
    // The interior has a left and right neighbor for every lane.
    unsafe {
        let triple = |v| _mm256_add_epi16(v, _mm256_slli_epi16::<1>(v));
        let load = |row: &[u8], index| {
            _mm256_cvtepu8_epi16(_mm_loadu_si128(row.as_ptr().add(index).cast()))
        };
        let mix = |x| {
            let n = load(near, x);
            if VERTICAL { _mm256_add_epi16(triple(n), load(far, x)) } else { n }
        };
        let divide = |sum| {
            if VERTICAL { _mm256_srli_epi16::<4>(sum) } else { _mm256_srli_epi16::<2>(sum) }
        };
        let even_bias = _mm256_set1_epi16(even_bias as i16);
        let odd_bias = _mm256_set1_epi16(odd_bias as i16);
        let mut store_group = |x| {
            let center = triple(mix(x));
            let even = divide(_mm256_add_epi16(center, _mm256_add_epi16(mix(x - 1), even_bias)));
            let odd = divide(_mm256_add_epi16(center, _mm256_add_epi16(mix(x + 1), odd_bias)));
            let pairs = _mm256_or_si256(even, _mm256_slli_epi16::<8>(odd));
            _mm256_storeu_si256(output.as_mut_ptr().add(2 * x).cast(), pairs);
        };
        while x + 16 <= end {
            store_group(x);
            x += 16;
        }
        if x < end && end >= 17 {
            // Overlap the last interior group so only the true edge is scalar.
            store_group(end - 16);
            x = end;
        }
    }
    for (i, pair) in output[2 * x..].chunks_mut(2).enumerate() {
        scalar(i + x, pair);
    }
}
