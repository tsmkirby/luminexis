// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from darktable amaze.cc, Copyright (C) 2011-2024 darktable developers.

//! AMaZE tile initialization and cardinal gradients (amaze.cc:270–404).
//! The parity test feeds these planes in the shipped single-worker tile order.

const TILE: usize = 160;
const HALO: isize = 16;
const STEP: isize = TILE as isize - 2 * HALO;
const SAMPLES: usize = TILE * TILE;

struct TilePrefix {
    cfa: Vec<f32>,
    green: Vec<f32>,
    gradient_squared: Vec<f32>,
    vertical_weight: Vec<f32>,
    horizontal_weight: Vec<f32>,
}

impl TilePrefix {
    fn new() -> Self {
        Self {
            cfa: vec![0.0; SAMPLES],
            green: vec![0.0; SAMPLES],
            gradient_squared: vec![0.0; SAMPLES],
            vertical_weight: vec![0.0; SAMPLES],
            horizontal_weight: vec![0.0; SAMPLES],
        }
    }

    fn populate(&mut self, input: &[f32], [width, height]: [isize; 2], [left, top]: [isize; 2]) {
        // The corner loads in the shipped source reach coordinate 32.
        assert!(width > 32 && height > 32);
        let rows = (height + HALO - top).min(TILE as isize) as usize;
        let cols = (width + HALO - left).min(TILE as isize) as usize;
        for row in 0..rows {
            let y = top + row as isize;
            for col in 0..cols {
                let x = left + col as isize;
                let y_outside = !(0..height).contains(&y);
                let x_outside = !(0..width).contains(&x);
                // Top and left corners add another halo to the reflection
                // used along those sides. Bottom and right use the same
                // reflection with or without a corner.
                let source_y = if y < 0 {
                    -y + if x_outside { HALO } else { 0 }
                } else if y >= height {
                    height - 2 - (y - height)
                } else {
                    y
                };
                let source_x = if x < 0 {
                    -x + if y_outside { HALO } else { 0 }
                } else if x >= width {
                    width - 2 - (x - width)
                } else {
                    x
                };
                let i = row * TILE + col;
                let value = input[(source_y * width + source_x) as usize];
                self.cfa[i] = value;
                self.green[i] = value;
            }
        }

        for row in 2..rows - 2 {
            for col in 2..cols - 2 {
                let i = row * TILE + col;
                let cfa = &self.cfa;
                let gradient = |stride: usize| (cfa[i + stride] - cfa[i - stride]).abs();
                let weight = |stride: usize, first_difference: f32| {
                    let next = (cfa[i + 2 * stride] - cfa[i]).abs();
                    let previous = (cfa[i] - cfa[i - 2 * stride]).abs();
                    // Both packed and scalar paths of the shipped object use
                    // this grouping of the three absolute differences and eps.
                    (next + first_difference) + (previous + 1e-5)
                };
                let h = gradient(1);
                let v = gradient(TILE);
                self.horizontal_weight[i] = weight(1, h);
                self.vertical_weight[i] = weight(TILE, v);
                self.gradient_squared[i] = h * h + v * v;
            }
        }
    }

    fn planes(&self) -> [&[f32]; 5] {
        [
            &self.cfa,
            &self.green,
            &self.gradient_squared,
            &self.vertical_weight,
            &self.horizontal_weight,
        ]
    }
}

#[test]
fn tile_prefix_matches_single_worker_darktable() {
    let cases = [
        ([33, 35], 0xb27789814e08fb52),
        ([289, 257], 0xcf02110ba7b2f5f4),
    ];
    let mut total_lanes = 0;
    for (case, ([width, height], digest)) in cases.into_iter().enumerate() {
        let input: Vec<_> = (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| ((17 * x + 31 * y + 7 * x * y) % 173 - 42) as f32 / 128.0)
            })
            .collect();
        let bytes = std::env::var_os("LX_BAYER_ORACLE_BITS").map(|dir| {
            let path = std::path::Path::new(&dir)
                .join("advanced")
                .join(format!("amaze-prefix-{case}.f32"));
            std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
        });
        let mut scratch = TilePrefix::new();
        let mut hash = 0xcbf29ce484222325u64;
        let mut plane_start = 0;
        for top in (-HALO..height).step_by(STEP as usize) {
            for left in (-HALO..width).step_by(STEP as usize) {
                scratch.populate(&input, [width, height], [left, top]);
                let rows = (height + HALO - top).min(TILE as isize) as usize;
                let cols = (width + HALO - left).min(TILE as isize) as usize;
                for (plane, values) in scratch.planes().into_iter().enumerate() {
                    let edge = if plane < 2 { 0 } else { 2 };
                    for row in edge..rows - edge {
                        let start = row * TILE + edge;
                        let end = row * TILE + cols - edge;
                        for (local, actual) in (start..end).zip(&values[start..end]) {
                            let bits = actual.to_bits();
                            if let Some(bytes) = &bytes {
                                let offset = (plane_start + local) * 4;
                                let expected = u32::from_le_bytes(
                                    bytes[offset..offset + 4].try_into().unwrap(),
                                );
                                assert_eq!(bits, expected, "case {case}, tile ({left}, {top}), plane {plane}, lane {local}");
                            }
                            hash = (hash ^ u64::from(bits)).wrapping_mul(0x100000001b3);
                        }
                        total_lanes += end - start;
                    }
                    plane_start += SAMPLES;
                }
            }
        }
        if let Some(bytes) = &bytes {
            assert_eq!(plane_start * 4, bytes.len(), "case {case}");
        }
        assert_eq!(hash, digest, "case {case}");
    }
    println!("{total_lanes} AMaZE tile prefix lanes match");
}
