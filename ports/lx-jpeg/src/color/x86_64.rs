use std::{arch::x86_64::*, mem::MaybeUninit};

// Three stores of eight words each consume the RGB triples of eight pixels.
const fn channel_mask(store: usize, channel: usize) -> [i8; 16] {
    let mut mask = [-1; 16];
    let mut i = 0;
    while i < 8 {
        let word = store * 8 + i;
        if word % 3 == channel {
            let lane = (word / 3 * 2) as i8;
            mask[2 * i] = lane;
            mask[2 * i + 1] = lane + 1;
        }
        i += 1;
    }
    mask
}

const MASKS: [[[i8; 16]; 3]; 3] = [
    [channel_mask(0, 0), channel_mask(0, 1), channel_mask(0, 2)],
    [channel_mask(1, 0), channel_mask(1, 1), channel_mask(1, 2)],
    [channel_mask(2, 0), channel_mask(2, 1), channel_mask(2, 2)],
];

#[target_feature(enable = "sse2")]
pub(super) unsafe fn rgb_row<const CHANNELS: usize>(
    input: &[&[u16]],
    output: &mut [MaybeUninit<u16>],
    order: [usize; 4],
) -> usize {
    let count = pixel_count::<CHANNELS>(input, output);
    let end = count / 8 * 8;
    // Every load is within eight samples and every store is within the
    // corresponding 24- or 32-word output group.
    unsafe {
        let zero = _mm_setzero_si128();
        let center = _mm_set1_epi16(128);
        let max = _mm_set1_epi16(255);
        let round = _mm_set1_epi32(32768);
        let green_factors = _mm_set1_epi32(i32::from(-22554i16 as u16) | (18734 << 16));
        let limit = |x| _mm_min_epi16(_mm_max_epi16(x, zero), max);
        for x in (0..end).step_by(8) {
            let y = _mm_loadu_si128(input[0].as_ptr().add(x).cast());
            let cb = _mm_sub_epi16(_mm_loadu_si128(input[1].as_ptr().add(x).cast()), center);
            let cr = _mm_sub_epi16(_mm_loadu_si128(input[2].as_ptr().add(x).cast()), center);
            // Split the coefficients into integer and fractional parts. The
            // fractional single-products round via the signed high half.
            let frac = |value, factor| {
                let doubled = _mm_slli_epi16::<1>(value);
                let high = _mm_mulhi_epi16(doubled, _mm_set1_epi16(factor));
                _mm_srai_epi16::<1>(_mm_add_epi16(high, _mm_set1_epi16(1)))
            };
            let green = |terms| {
                _mm_srai_epi32::<16>(_mm_add_epi32(_mm_madd_epi16(terms, green_factors), round))
            };
            let g_delta = _mm_sub_epi16(
                _mm_packs_epi32(
                    green(_mm_unpacklo_epi16(cb, cr)),
                    green(_mm_unpackhi_epi16(cb, cr)),
                ),
                cr,
            );
            let r_delta = _mm_add_epi16(cr, frac(cr, 26345));
            let b_delta = _mm_add_epi16(_mm_slli_epi16::<1>(cb), frac(cb, -14942));
            let r = limit(_mm_add_epi16(y, r_delta));
            let g = limit(_mm_add_epi16(y, g_delta));
            let b = limit(_mm_add_epi16(y, b_delta));
            let dest = output.as_mut_ptr().add(CHANNELS * x);
            if CHANNELS == 4 {
                let values = [r, g, b, max];
                let [a, b, c, d] = order.map(|channel| values[channel]);
                for (pair, (ab, cd)) in [
                    (_mm_unpacklo_epi16(a, b), _mm_unpacklo_epi16(c, d)),
                    (_mm_unpackhi_epi16(a, b), _mm_unpackhi_epi16(c, d)),
                ]
                .into_iter()
                .enumerate()
                {
                    _mm_storeu_si128(dest.add(16 * pair).cast(), _mm_unpacklo_epi32(ab, cd));
                    _mm_storeu_si128(dest.add(16 * pair + 8).cast(), _mm_unpackhi_epi32(ab, cd));
                }
            } else {
                let (first, last) = if order[0] == 2 { (b, r) } else { (r, b) };
                for (store, words) in pack_triples(first, g, last).into_iter().enumerate() {
                    _mm_storeu_si128(dest.add(8 * store).cast(), words);
                }
            }
        }
    }
    end
}

// The unpack network in jdcolext-sse2.asm, widened to output u16 samples.
// Each step assembles consecutive runs of eight words from the even and odd
// channel pairs. The three runs hold all eight packed RGB/BGR triples.
#[inline]
#[target_feature(enable = "sse2")]
fn pack_triples(a: __m128i, b: __m128i, c: __m128i) -> [__m128i; 3] {
    let mask = _mm_set1_epi32(0xffff);
    let zero = _mm_setzero_si128();
    let even = |v| _mm_packs_epi32(_mm_and_si128(v, mask), zero);
    let odd = |v| _mm_packs_epi32(_mm_srli_epi32::<16>(v), zero);

    let ab = _mm_unpacklo_epi16(even(a), even(b));
    let ca = _mm_unpacklo_epi16(even(c), odd(a));
    let bc = _mm_unpacklo_epi16(odd(b), odd(c));
    let early_abca = _mm_unpacklo_epi32(ab, ca);
    let late_abca = _mm_unpackhi_epi32(ab, ca);
    let early_bcab = _mm_unpacklo_epi32(bc, _mm_srli_si128::<4>(ab));
    let late_bcab = _mm_unpackhi_epi32(bc, _mm_srli_si128::<4>(ab));
    let ca = _mm_srli_si128::<4>(ca);
    let bc = _mm_srli_si128::<4>(bc);
    let early_cabc = _mm_unpacklo_epi32(ca, bc);
    let late_cabc = _mm_unpackhi_epi32(ca, bc);
    [
        _mm_unpacklo_epi64(early_abca, early_bcab),
        _mm_unpacklo_epi64(early_cabc, late_abca),
        _mm_unpacklo_epi64(late_bcab, late_cabc),
    ]
}

fn pixel_count<const CHANNELS: usize>(input: &[&[u16]], output: &[MaybeUninit<u16>]) -> usize {
    (output.len() / CHANNELS)
        .min(input[0].len())
        .min(input[1].len())
        .min(input[2].len())
}

#[target_feature(enable = "avx2")]
pub(super) unsafe fn rgb_row_avx2<const CHANNELS: usize, const MERGED: bool>(
    input: &[&[u16]],
    output: &mut [MaybeUninit<u16>],
    order: [usize; 4],
) -> usize {
    let group = if MERGED { 32 } else { 16 };
    let end = if MERGED {
        (output.len() / CHANNELS)
            .min(input[0].len())
            .min(2 * input[1].len())
            .min(2 * input[2].len())
    } else {
        pixel_count::<CHANNELS>(input, output)
    } / group
        * group;
    // Each load is within 16 samples. The stores cover the corresponding
    // 48 or 64 output words.
    unsafe {
        let zero = _mm256_setzero_si256();
        let center = _mm256_set1_epi16(128);
        let max = _mm256_set1_epi16(255);
        let round = _mm256_set1_epi32(32768);
        let green_factors = _mm256_set1_epi32(i32::from(-22554i16 as u16) | (18734 << 16));
        let limit = |x| _mm256_min_epi16(_mm256_max_epi16(x, zero), max);
        let masks = MASKS.map(|store| {
            store.map(|mask| _mm256_broadcastsi128_si256(_mm_loadu_si128(mask.as_ptr().cast())))
        });
        for x in (0..end).step_by(group) {
            let chroma = if MERGED { x / 2 } else { x };
            let cb = _mm256_sub_epi16(
                _mm256_loadu_si256(input[1].as_ptr().add(chroma).cast()),
                center,
            );
            let cr = _mm256_sub_epi16(
                _mm256_loadu_si256(input[2].as_ptr().add(chroma).cast()),
                center,
            );
            // Use the same rounded fixed-point products as the SSSE3 kernel.
            let frac = |value, factor| {
                let doubled = _mm256_slli_epi16::<1>(value);
                let high = _mm256_mulhi_epi16(doubled, _mm256_set1_epi16(factor));
                _mm256_srai_epi16::<1>(_mm256_add_epi16(high, _mm256_set1_epi16(1)))
            };
            let green = |terms| {
                _mm256_srai_epi32::<16>(_mm256_add_epi32(
                    _mm256_madd_epi16(terms, green_factors),
                    round,
                ))
            };
            let g_delta = _mm256_sub_epi16(
                _mm256_packs_epi32(
                    green(_mm256_unpacklo_epi16(cb, cr)),
                    green(_mm256_unpackhi_epi16(cb, cr)),
                ),
                cr,
            );
            let r_delta = _mm256_add_epi16(cr, frac(cr, 26345));
            let b_delta = _mm256_add_epi16(_mm256_slli_epi16::<1>(cb), frac(cb, -14942));
            let mut store = |x, [r_delta, g_delta, b_delta]: [__m256i; 3]| {
                let y = _mm256_loadu_si256(input[0].as_ptr().add(x).cast());
                let r = limit(_mm256_add_epi16(y, r_delta));
                let g = limit(_mm256_add_epi16(y, g_delta));
                let b = limit(_mm256_add_epi16(y, b_delta));
                let dest = output.as_mut_ptr().add(CHANNELS * x);
                if CHANNELS == 4 {
                    let values = [r, g, b, max];
                    let [a, b, c, d] = order.map(|channel| values[channel]);
                    for (pair, (ab, cd)) in [
                        (_mm256_unpacklo_epi16(a, b), _mm256_unpacklo_epi16(c, d)),
                        (_mm256_unpackhi_epi16(a, b), _mm256_unpackhi_epi16(c, d)),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let lo = _mm256_unpacklo_epi32(ab, cd);
                        let hi = _mm256_unpackhi_epi32(ab, cd);
                        _mm256_storeu_si256(
                            dest.add(16 * pair).cast(),
                            _mm256_permute2x128_si256::<0x20>(lo, hi),
                        );
                        _mm256_storeu_si256(
                            dest.add(32 + 16 * pair).cast(),
                            _mm256_permute2x128_si256::<0x31>(lo, hi),
                        );
                    }
                } else {
                    let (first, last) = if order[0] == 2 { (b, r) } else { (r, b) };
                    for (store, [a, b, c]) in masks.into_iter().enumerate() {
                        let words = _mm256_or_si256(
                            _mm256_or_si256(
                                _mm256_shuffle_epi8(first, a),
                                _mm256_shuffle_epi8(g, b),
                            ),
                            _mm256_shuffle_epi8(last, c),
                        );
                        let destination = dest.add(8 * store);
                        _mm_storeu_si128(destination.cast(), _mm256_castsi256_si128(words));
                        _mm_storeu_si128(
                            destination.add(24).cast(),
                            _mm256_extracti128_si256::<1>(words),
                        );
                    }
                }
            };
            let deltas = [r_delta, g_delta, b_delta];
            if MERGED {
                // jdmerge: compute the chroma terms once per pair, then add each
                // luma sample and apply clipping independently.
                for (half, group) in [x, x + 16].into_iter().enumerate() {
                    store(
                        group,
                        deltas.map(|delta| {
                            let lo = _mm256_unpacklo_epi16(delta, delta);
                            let hi = _mm256_unpackhi_epi16(delta, delta);
                            if half == 0 {
                                _mm256_permute2x128_si256::<0x20>(lo, hi)
                            } else {
                                _mm256_permute2x128_si256::<0x31>(lo, hi)
                            }
                        }),
                    );
                }
            } else {
                store(x, deltas);
            }
        }
    }
    end
}
