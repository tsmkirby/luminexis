//! Haze removal from darktable 5.6.2 (iop/hazeremoval.c,
//! common/guided_filter.c and common/box_filters.cc).
//! Copyright darktable developers. SPDX-License-Identifier: GPL-3.0-or-later

mod guided;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub strength: f32,
    pub distance: f32,
    pub compatibility_mode: bool,
    pub adaptive: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            strength: 0.2,
            distance: 0.2,
            compatibility_mode: false,
            adaptive: true,
        }
    }
}

impl Params {
    pub fn from_history(version: u32, bytes: &[u8]) -> Option<Self> {
        if !matches!((version, bytes.len()), (1, 8) | (2, 12) | (3, 16)) {
            return None;
        }
        let word = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        Some(Self {
            strength: f32::from_bits(word(0)),
            distance: f32::from_bits(word(4)),
            compatibility_mode: version == 1 || word(8) != 0,
            adaptive: version == 3 && word(12) != 0,
        })
    }

    pub fn radii(self, scale: f32, input_scale: f32) -> (usize, usize) {
        let scale = if self.adaptive {
            (scale / input_scale).clamp(0.0, 1.0)
        } else {
            1.0
        };
        (
            2 + (4.0 * scale).ceil() as usize,
            3 + (6.0 * scale).ceil() as usize,
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Ambient {
    pub light: [f32; 3],
    pub max_depth: f32,
}

fn extreme<const MAX: bool>(a: f32, b: f32) -> f32 {
    let choose_first = if MAX { a > b } else { a < b };
    if choose_first {
        a
    } else {
        b
    }
}

fn box_extreme<const MAX: bool>(
    input: &[f32],
    width: usize,
    height: usize,
    radius: usize,
) -> Vec<f32> {
    let mut horizontal = vec![0.0; input.len()];
    let initial = if MAX { -f32::MAX } else { f32::MAX };
    lx_par::par_bands_mut(&mut horizontal, width, 16, |start, rows| {
        for (y, row) in rows.chunks_exact_mut(width).enumerate() {
            let src = &input[(start + y) * width..][..width];
            let mut m = src[..(radius + 1).min(width)]
                .iter()
                .copied()
                .fold(initial, extreme::<MAX>);
            for (x, dst) in row.iter_mut().enumerate() {
                *dst = m;
                let right = x + radius + 1;
                if x >= radius && src[x - radius] == m {
                    m = src[x - radius + 1..(right + 1).min(width)]
                        .iter()
                        .copied()
                        .fold(initial, extreme::<MAX>);
                }
                if right < width {
                    m = extreme::<MAX>(src[right], m);
                }
            }
        }
    });
    let mut vertical = vec![0.0; input.len()];
    lx_par::par_bands_mut(&mut vertical, width, 16, |start, rows| {
        for (y, row) in rows.chunks_exact_mut(width).enumerate() {
            let y = start + y;
            row.fill(initial);
            for sy in y.saturating_sub(radius)..=(y + radius).min(height - 1) {
                for (dest, &value) in row.iter_mut().zip(&horizontal[sy * width..][..width]) {
                    *dest = if MAX {
                        dest.max(value)
                    } else {
                        dest.min(value)
                    };
                }
            }
        }
    });
    vertical
}

fn quick_select(data: &mut [f32], nth: usize, compatibility: bool) {
    let (mut first, mut last) = (0, data.len());
    while last > first + 1 {
        let middle = if compatibility {
            first + (last - first) / 2
        } else {
            nth
        };
        let end = last - 1;
        if !(data[first] < data[end]) {
            data.swap(first, end);
        }
        if !(data[first] < data[middle]) {
            data.swap(first, middle);
        }
        if !(data[end] < data[middle]) {
            data.swap(end, middle);
        }
        let pivot = data[end];
        let mut left = first;
        let mut right = end + 1;
        if compatibility {
            while left < end && data[left] < pivot {
                left += 1;
            }
            for i in left + 1..end {
                if data[i] < pivot {
                    data.swap(i, left);
                    left += 1;
                }
            }
            left = middle;
        } else {
            loop {
                left += 1;
                while left < right && data[left] < pivot {
                    left += 1;
                }
                right -= 1;
                while left < right && data[right] > pivot {
                    right -= 1;
                }
                if left >= right {
                    break;
                }
                data.swap(left, right);
                // The next scan starts one place beyond each swapped value.
                // The C loop stops at the right scan's current position.
            }
        }
        data.swap(end, left);
        if nth == left {
            break;
        }
        if nth < left {
            last = left;
        } else {
            first = left + 1;
        }
    }
}

/// The shipped estimate, bit for bit. Its partition can move the pivot off
/// the end of the range, so the two percentiles can miss their exact rank.
pub fn ambient_light(
    input: &[f32],
    width: usize,
    height: usize,
    radius: usize,
    compatibility: bool,
) -> Ambient {
    estimate(input, width, height, radius, compatibility, quick_select)
}

/// The same estimate from the exact percentiles. It does not depend on the
/// order of the pixels, and equals the radix selection on the graphics card.
/// Edits in compatibility mode keep the shipped selection.
pub fn ambient_light_exact(
    input: &[f32],
    width: usize,
    height: usize,
    radius: usize,
    compatibility: bool,
) -> Ambient {
    if compatibility {
        return ambient_light(input, width, height, radius, true);
    }
    estimate(input, width, height, radius, false, |data, nth, _| {
        data.select_nth_unstable_by(nth, f32::total_cmp);
    })
}

fn estimate(
    input: &[f32],
    width: usize,
    height: usize,
    radius: usize,
    compatibility: bool,
    select: impl Fn(&mut [f32], usize, bool),
) -> Ambient {
    assert!(width > 0 && height > 0);
    assert_eq!(input.len(), width * height * 4);
    let minimum: Vec<_> = input
        .chunks_exact(4)
        .map(|p| extreme::<false>(extreme::<false>(p[0], p[1]), p[2]))
        .collect();
    let dark = box_extreme::<false>(&minimum, width, height, radius);
    let mut candidates = dark.clone();
    let index = (candidates.len() as f32 * 0.95) as usize;
    select(&mut candidates, index, compatibility);
    let haze = candidates[index];
    let brightness = |p: &[f32]| p[0] + p[1] + p[2];
    candidates.clear();
    let (left, right) = dark.split_at(dark.len() / 2);
    let (rgb_left, rgb_right) = input.split_at(left.len() * 4);
    let collect = |(dark, pixel): (&f32, &[f32])| (*dark >= haze).then(|| brightness(pixel));
    candidates.extend(
        left.iter()
            .zip(rgb_left.chunks_exact(4))
            .filter_map(collect),
    );
    if !compatibility {
        candidates.reverse();
    }
    candidates.extend(
        right
            .iter()
            .zip(rgb_right.chunks_exact(4))
            .filter_map(collect),
    );
    let index = (candidates.len() as f32 * 0.95) as usize;
    let mut light = [0.0; 3];
    if !candidates.is_empty() {
        select(&mut candidates, index, compatibility);
        let cutoff = candidates[index];
        let mut count = 0;
        // Keep the shipped single-worker reduction order at every worker count.
        for (&dark, pixel) in dark.iter().zip(input.chunks_exact(4)) {
            if dark >= haze && brightness(pixel) >= cutoff {
                for c in 0..3 {
                    light[c] += pixel[c];
                }
                count += 1;
            }
        }
        if count > 0 {
            let inverse = 1.0 / count as f32;
            for channel in &mut light {
                *channel *= inverse;
            }
        }
    }
    let max_depth = if haze > 0.0 {
        -1.125 * haze.ln()
    } else {
        f32::MAX.ln() / 2.0
    };
    Ambient { light, max_depth }
}

pub fn process(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    params: Params,
    scale: f32,
    input_scale: f32,
) {
    let (radius, _) = params.radii(scale, input_scale);
    let ambient = ambient_light(input, width, height, radius, params.compatibility_mode);
    process_with_ambient(
        input,
        output,
        width,
        height,
        params,
        scale,
        input_scale,
        ambient,
    );
}

/// `process` with the light of `ambient_light_exact`.
pub fn process_exact(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    params: Params,
    scale: f32,
    input_scale: f32,
) {
    let (radius, _) = params.radii(scale, input_scale);
    let ambient = ambient_light_exact(input, width, height, radius, params.compatibility_mode);
    process_with_ambient(input, output, width, height, params, scale, input_scale, ambient);
}

/// Keep the original guided tile phase and enough source for every retained
/// tile. At unity, the guide overlap is 32 and both extrema add 12 pixels.
/// One previous tile keeps the original scan origin. The right edge needs
/// only the actual overlap plus extrema support.
pub fn tile_window([x, y, w, h]: [u32; 4], extent: [u32; 2]) -> [u32; 4] {
    const TILE: u32 = guided::TILE as u32;
    let axis = |start: u32, length: u32, bound: u32| {
        let first = (start / TILE * TILE).saturating_sub(TILE);
        let end = ((start + length).div_ceil(TILE) * TILE + 44).min(bound);
        (first, end - first)
    };
    let (left, width) = axis(x, w, extent[0]);
    let (top, height) = axis(y, h, extent[1]);
    [left, top, width, height]
}

pub fn process_with_ambient(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    params: Params,
    scale: f32,
    input_scale: f32,
    ambient: Ambient,
) {
    assert_eq!(input.len(), width * height * 4);
    assert_eq!(input.len(), output.len());
    let (radius, guided_radius) = params.radii(scale, input_scale);
    let inverse = ambient.light.map(|a| 1.0 / a);
    let mut transition = vec![0.0; width * height];
    lx_par::par_bands_mut(&mut transition, 1, 1024, |start, range| {
        for (t, pixel) in range.iter_mut().zip(input[start * 4..].chunks_exact(4)) {
            let a = pixel[0] * inverse[0];
            let b = pixel[1] * inverse[1];
            let c = pixel[2] * inverse[2];
            *t = 1.0 - extreme::<false>(extreme::<false>(a, b), c) * params.strength;
        }
    });
    let closed = box_extreme::<true>(&transition, width, height, radius);
    let transition = box_extreme::<false>(&closed, width, height, radius);
    let filtered = guided::filter(input, &transition, width, height, guided_radius);
    let floor = (-params.distance * ambient.max_depth)
        .exp()
        .clamp(1.0 / 1024.0, 1.0);
    let [r, g, b] = ambient.light;
    let light = [r, g, b, 0.0];
    lx_par::par_bands_mut(output, 4, 1024, |start, range| {
        for (j, dest) in range.chunks_exact_mut(4).enumerate() {
            let index = start + j;
            let inverse = 1.0 / extreme::<true>(filtered[index], floor);
            for c in 0..4 {
                dest[c] = (input[index * 4 + c] - light[c]) * inverse + light[c];
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Textbook percentiles by a full sort, and the same pixels in another order.
    #[test]
    fn exact_light_is_the_sorted_percentile() {
        let (w, h) = (211usize, 97usize);
        let mut seed = 1u32;
        let mut shipped_misses = 0;
        for levels in [7u32, 300, 1 << 20] {
            let mut input = Vec::new();
            for _ in 0..w * h {
                for _ in 0..3 {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    input.push(((seed >> 8) % levels) as f32 / levels as f32);
                }
                input.push(0.);
            }
            // Radius 0 keeps the dark channel of every pixel its own.
            let dark = |p: &[f32]| p[0].min(p[1]).min(p[2]);
            let bright = |p: &[f32]| p[0] + p[1] + p[2];
            let at = |mut v: Vec<f32>| {
                v.sort_by(f32::total_cmp);
                v[(v.len() as f32 * 0.95) as usize]
            };
            let haze = at(input.chunks_exact(4).map(dark).collect());
            let cutoff = at(input.chunks_exact(4).filter(|p| dark(p) >= haze).map(bright).collect());
            let (mut light, mut count) = ([0f32; 3], 0);
            for p in input.chunks_exact(4).filter(|p| dark(p) >= haze && bright(p) >= cutoff) {
                for c in 0..3 {
                    light[c] += p[c];
                }
                count += 1;
            }
            let light = light.map(|v| v * (1. / count as f32));
            let found = ambient_light_exact(&input, w, h, 0, false);
            assert_eq!(found.light, light);
            assert_eq!(found.max_depth, -1.125 * haze.ln());
            shipped_misses += usize::from(ambient_light(&input, w, h, 0, false).max_depth != found.max_depth);

            let reversed: Vec<f32> = input.chunks_exact(4).rev().flatten().copied().collect();
            let other = ambient_light_exact(&reversed, w, h, 0, false);
            assert_eq!(other.max_depth, found.max_depth);
            for c in 0..3 {
                assert!((other.light[c] - light[c]).abs() <= 1e-5);
            }
            let (a, b) = (ambient_light(&input, w, h, 0, true), ambient_light_exact(&input, w, h, 0, true));
            assert_eq!((a.light, a.max_depth), (b.light, b.max_depth));
        }
        eprintln!("shipped selection missed the rank in {shipped_misses} of 3 pictures");
    }
}
