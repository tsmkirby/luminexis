// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/demosaic/xtrans_demosaic.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{ahd::Lab, interpolate_border, validate_image, Image};
use crate::Error::{self, InvalidRawImage};

const TILE: usize = 512;
const AREA: usize = TILE * TILE;
const STRIDE: isize = TILE as isize;
const DIRECTIONS: usize = 8;

struct Stencils {
    cfa: [u8; 36],
    isolated: (isize, isize),
    frame_offsets: [[[isize; 8]; 3]; 3],
    tile_offsets: [[[isize; 8]; 3]; 3],
}

impl Stencils {
    fn new(cfa: [u8; 36], width: usize) -> Result<Self, Error> {
        const ORTHOGONAL: [isize; 12] = [1, 0, 0, 1, -1, 0, 0, -1, 1, 0, 0, 1];
        const PATTERN: [[(isize, isize); 8]; 2] = [
            [
                (0, 1),
                (0, -1),
                (2, 0),
                (-1, 0),
                (1, 1),
                (1, -1),
                (0, 0),
                (0, 0),
            ],
            [
                (0, 1),
                (0, -2),
                (1, 0),
                (-2, 0),
                (1, 1),
                (-2, -2),
                (1, -1),
                (-1, 1),
            ],
        ];
        let mut count = [0; 3];
        for channel in cfa {
            *count.get_mut(usize::from(channel)).ok_or(InvalidRawImage)? += 1;
        }
        if !(6..=10).contains(&count[0])
            || !(16..=24).contains(&count[1])
            || !(6..=10).contains(&count[2])
        {
            return Err(InvalidRawImage);
        }
        let mut result = Self {
            cfa,
            isolated: (0, 0),
            frame_offsets: [[[isize::MAX; 8]; 3]; 3],
            tile_offsets: [[[isize::MAX; 8]; 3]; 3],
        };
        for row in 0..3 {
            for col in 0..3 {
                let (r, c) = (row as isize, col as isize);
                let green = usize::from(result.channel(r, c) == 1);
                let mut adjacent_non_green = 0;
                for d in (0..10).step_by(2) {
                    let [a, b, c0, d0] = *ORTHOGONAL[d..].first_chunk::<4>().unwrap();
                    if result.channel(r + a, c + c0) == 1 {
                        adjacent_non_green = 0;
                    } else {
                        adjacent_non_green += 1;
                    }
                    if adjacent_non_green == 4 {
                        result.isolated = (r, c);
                    }
                    if adjacent_non_green == green + 1 {
                        for (index, (y, x)) in PATTERN[green].into_iter().enumerate() {
                            let vertical = a * y + b * x;
                            let horizontal = c0 * y + d0 * x;
                            let index = index ^ ((green * 2) & d);
                            result.frame_offsets[row][col][index] =
                                horizontal + vertical * width as isize;
                            result.tile_offsets[row][col][index] = horizontal + vertical * STRIDE;
                        }
                    }
                }
            }
        }
        if result
            .frame_offsets
            .iter()
            .flatten()
            .flatten()
            .any(|&delta| i16::try_from(delta).is_err())
        {
            return Err(InvalidRawImage);
        }
        Ok(result)
    }

    fn channel(&self, row: isize, col: isize) -> usize {
        usize::from(self.cfa[(row.rem_euclid(6) * 6 + col.rem_euclid(6)) as usize])
    }
}

pub(crate) fn interpolate(
    image: &mut Image,
    cfa: [u8; 36],
    matrix: [[f32; 4]; 3],
) -> Result<(), Error> {
    validate_image(image)?;
    if image.width < TILE || image.height < TILE {
        return Err(InvalidRawImage);
    }
    let stencils = Stencils::new(cfa, image.width)?;
    green_bounds(image, &stencils)?;
    let lab = Lab::new(matrix);
    let mut tile = Tile::new();
    for top in (3..image.height - 19).step_by(TILE - 16) {
        for left in (3..image.width - 19).step_by(TILE - 16) {
            let height = TILE.min(image.height - top - 3);
            let width = TILE.min(image.width - left - 3);
            let window = Window {
                top,
                left,
                height,
                width,
            };
            tile.seed(image, &stencils, window)?;
            for pass in 0..3 {
                if pass == 1 {
                    let (first, second) = tile.rgb.split_at_mut(4 * AREA);
                    second.copy_from_slice(first);
                }
                let pass_offset = usize::from(pass > 0) * 4 * AREA;
                let mut candidates = Candidates {
                    rgb: &mut tile.rgb[pass_offset..pass_offset + 4 * AREA],
                    window,
                    stencils: &stencils,
                };
                if pass > 0 {
                    candidates.refine_green(image);
                }
                candidates.fill_isolated_green();
                candidates.fill_opposite_chroma();
                candidates.fill_green_blocks();
            }
            tile.build_homogeneity(&lab, width, height);
            tile.publish(image, window);
        }
    }
    interpolate_border(image, |r, c| stencils.channel(r as isize, c as isize), 3, 8);
    Ok(())
}

fn green_bounds(image: &mut Image, stencils: &Stencils) -> Result<(), Error> {
    let height = image.height as isize;
    let width = image.width as isize;
    let mut retries = 0;
    let mut row = 2;
    while row < height - 2 {
        let (mut low, mut high) = (u16::MAX, 0);
        let mut col = 2;
        while col < width - 2 {
            if stencils.channel(row, col) == 1 {
                (low, high) = (u16::MAX, 0);
                col += 1;
                continue;
            }
            let index = (row * width + col) as usize;
            if high == 0 {
                for &delta in &stencils.frame_offsets[row as usize % 3][col as usize % 3][..6] {
                    let neighbour = index.wrapping_add_signed(delta);
                    let value = image.pixels.get(neighbour).ok_or(InvalidRawImage)?[1];
                    low = low.min(value);
                    high = high.max(value);
                }
            }
            image.pixels[index][1] = low;
            image.pixels[index][3] = high;
            match (row - stencils.isolated.0) % 3 {
                1 if row < height - 3 => {
                    row += 1;
                    col -= 1;
                }
                2 => {
                    (low, high) = (u16::MAX, 0);
                    col += 2;
                    if col < width - 3 && row > 2 {
                        row -= 1;
                        retries += 1;
                        if retries > image.pixels.len() {
                            return Err(InvalidRawImage);
                        }
                    }
                }
                _ => {}
            }
            col += 1;
        }
        row += 1;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Window {
    top: usize,
    left: usize,
    height: usize,
    width: usize,
}

struct Tile {
    rgb: Vec<[u16; 3]>,
    lab: Vec<[i16; 3]>,
    derivative: Vec<i32>,
    homogeneity: Vec<u8>,
}

impl Tile {
    fn new() -> Self {
        Self {
            rgb: vec![[0; 3]; DIRECTIONS * AREA],
            lab: vec![[0; 3]; AREA],
            derivative: vec![0; DIRECTIONS * AREA],
            homogeneity: vec![0; DIRECTIONS * AREA],
        }
    }

    fn seed(&mut self, image: &Image, stencils: &Stencils, w: Window) -> Result<(), Error> {
        for row in 0..w.height {
            let start = (w.top + row) * image.width + w.left;
            let target = &mut self.rgb[row * TILE..][..w.width];
            for (rgb, &[r, g, b, _]) in target.iter_mut().zip(&image.pixels[start..][..w.width]) {
                *rgb = [r, g, b];
            }
        }
        for plane in 1..4 {
            self.rgb.copy_within(..AREA, plane * AREA);
        }
        for row in w.top..w.top + w.height {
            for col in w.left..w.left + w.width {
                let channel = stencils.channel(row as isize, col as isize);
                if channel == 1 {
                    continue;
                }
                let index = row * image.width + col;
                let hex = stencils.frame_offsets[row % 3][col % 3];
                let at = |delta, channel: usize| {
                    let index = index.wrapping_add_signed(delta);
                    image
                        .pixels
                        .get(index)
                        .map(|pixel| i32::from(pixel[channel]))
                        .ok_or(InvalidRawImage)
                };
                let [a, b, c, d, e, f, _, _] = hex;
                let diagonal = |delta| -> Result<i32, Error> {
                    Ok(164 * at(delta, 1)?
                        + 92 * at(-2 * delta, 1)?
                        + 33 * (2 * at(0, channel)?
                            - at(3 * delta, channel)?
                            - at(-3 * delta, channel)?))
                };
                let green = [
                    174 * (at(a, 1)? + at(b, 1)?) - 46 * (at(2 * a, 1)? + at(2 * b, 1)?),
                    223 * at(d, 1)? + 33 * at(c, 1)? + 92 * (at(0, channel)? - at(-c, channel)?),
                    diagonal(e)?,
                    diagonal(f)?,
                ];
                let swap = usize::from((row as isize - stencils.isolated.0) % 3 == 0);
                let offset = (row - w.top) * TILE + col - w.left;
                for (direction, value) in green.into_iter().enumerate() {
                    self.rgb[(direction ^ swap) * AREA + offset][1] =
                        bound_green(value >> 8, image.pixels[index]);
                }
            }
        }
        Ok(())
    }

    fn build_homogeneity(&mut self, lab: &Lab, width: usize, height: usize) {
        for direction in 0..DIRECTIONS {
            let rgb = &self.rgb[direction * AREA..][..AREA];
            for row in 2..height - 2 {
                for col in 2..width - 2 {
                    let index = row * TILE + col;
                    self.lab[index] = lab.convert(rgb[index]);
                }
            }
            let delta = [1, TILE, TILE + 1, TILE - 1][direction % 4];
            let deriv = &mut self.derivative[direction * AREA..][..AREA];
            for row in 3..height - 3 {
                for col in 3..width - 3 {
                    let index = row * TILE + col;
                    let [l, a, b] = self.lab[index].map(i32::from);
                    let [l1, a1, b1] = self.lab[index - delta].map(i32::from);
                    let [l2, a2, b2] = self.lab[index + delta].map(i32::from);
                    let dl = 2 * l - l1 - l2;
                    let da = 2 * a - a1 - a2 + dl * 500 / 232;
                    let db = 2 * b - b1 - b2 - dl * 500 / 580;
                    deriv[index] = dl
                        .wrapping_mul(dl)
                        .wrapping_add(da.wrapping_mul(da))
                        .wrapping_add(db.wrapping_mul(db));
                }
            }
        }
        self.homogeneity.fill(0);
        for row in 4..height - 4 {
            for col in 4..width - 4 {
                let index = row * TILE + col;
                let threshold = (0..DIRECTIONS)
                    .map(|d| self.derivative[d * AREA + index])
                    .min()
                    .unwrap() as f32
                    * 8.0;
                for d in 0..DIRECTIONS {
                    let at = d * AREA + index;
                    let mut neighbours = 0;
                    for start in [at - TILE - 1, at - 1, at + TILE - 1] {
                        for value in &self.derivative[start..start + 3] {
                            neighbours += u8::from(*value as f32 <= threshold);
                        }
                    }
                    self.homogeneity[at] = neighbours;
                }
            }
        }
    }

    fn publish(&self, image: &mut Image, w: Window) {
        let limit = |size, start, tile| {
            if size - start < TILE + 4 {
                size - start + 2
            } else {
                tile
            }
        };
        let height = limit(image.height, w.top, w.height);
        let width = limit(image.width, w.left, w.width);
        for row in w.top.min(8)..height - 8 {
            for col in w.left.min(8)..width - 8 {
                let index = row * TILE + col;
                let mut votes = [0u16; DIRECTIONS];
                for (direction, count) in votes.iter_mut().enumerate() {
                    let at = direction * AREA + index;
                    for dy in -2..=2 {
                        let start = at.wrapping_add_signed(dy * STRIDE) - 2;
                        *count += self.homogeneity[start..start + 5]
                            .iter()
                            .map(|&n| u16::from(n))
                            .sum::<u16>();
                    }
                }
                for direction in 0..4 {
                    match votes[direction].cmp(&votes[direction + 4]) {
                        std::cmp::Ordering::Less => votes[direction] = 0,
                        std::cmp::Ordering::Greater => votes[direction + 4] = 0,
                        std::cmp::Ordering::Equal => {}
                    }
                }
                let maximum = votes.into_iter().max().unwrap();
                let minimum = maximum - (maximum >> 3);
                let mut sum = [0u32; 3];
                let mut count = 0;
                for (d, votes) in votes.into_iter().enumerate() {
                    if votes >= minimum {
                        for (total, value) in sum.iter_mut().zip(self.rgb[d * AREA + index]) {
                            *total += u32::from(value);
                        }
                        count += 1;
                    }
                }
                let target = (row + w.top) * image.width + w.left + col;
                image.pixels[target][..3].copy_from_slice(&sum.map(|sum| (sum / count) as u16));
            }
        }
    }
}

struct Candidates<'a> {
    rgb: &'a mut [[u16; 3]],
    window: Window,
    stencils: &'a Stencils,
}

impl Candidates<'_> {
    fn index(&self, row: usize, col: usize) -> usize {
        (row - self.window.top) * TILE + col - self.window.left
    }

    fn refine_green(&mut self, image: &Image) {
        let w = self.window;
        for row in w.top + 2..w.top + w.height - 2 {
            for col in w.left + 2..w.left + w.width - 2 {
                let f = self.stencils.channel(row as isize, col as isize);
                if f == 1 {
                    continue;
                }
                let swap = usize::from((row as isize - self.stencils.isolated.0) % 3 == 0);
                let base = self.index(row, col);
                let hex = self.stencils.tile_offsets[row % 3][col % 3];
                for (d, &offset) in hex.iter().enumerate().take(6).skip(3) {
                    let index = base + ((d - 2) ^ swap) * AREA;
                    let a = self.rgb[index.wrapping_add_signed(-2 * offset)].map(i32::from);
                    let b = self.rgb[index.wrapping_add_signed(offset)].map(i32::from);
                    let value =
                        (a[1] + 2 * b[1] - a[f] - 2 * b[f] + 3 * i32::from(self.rgb[index][f])) / 3;
                    self.rgb[index][1] = bound_green(value, image.pixels[row * image.width + col]);
                }
            }
        }
    }

    fn fill_isolated_green(&mut self) {
        let w = self.window;
        let (sy, sx) = self.stencils.isolated;
        let align = |start, phase| (((start as isize - phase + 4) / 3) * 3 + phase) as usize;
        for row in (align(w.top, sy)..w.top + w.height - 2).step_by(3) {
            for col in (align(w.left, sx)..w.left + w.width - 2).step_by(3) {
                let mut c = self.stencils.channel(row as isize, col as isize + 1);
                if c == 1 {
                    break;
                }
                let mut index = self.index(row, col);
                let mut axis = 1;
                let mut previous_color = [0; 3];
                let mut previous_diff = 0.0;
                for d in 0..6 {
                    let mut color = [0; 3];
                    let mut diff = 0.0;
                    for side in 0..2 {
                        let distance = axis << side;
                        let a = self.rgb[index - distance].map(i32::from);
                        let b = self.rgb[index + distance].map(i32::from);
                        let green = 2 * i32::from(self.rgb[index][1]) - a[1] - b[1];
                        color[c] = green + a[c] + b[c];
                        if d > 1 {
                            let edge = (a[1] - b[1] - a[c] + b[c]) as f32;
                            let green = green as f32;
                            diff += edge * edge + green * green;
                        }
                        c ^= 2;
                    }
                    if d < 2 || d % 2 == 1 {
                        if d > 1 && previous_diff < diff {
                            color = previous_color;
                        }
                        for channel in [0, 2] {
                            self.rgb[index][channel] = sat(color[channel] / 2);
                        }
                        index += AREA;
                    } else {
                        previous_diff = diff;
                        previous_color = color;
                    }
                    axis ^= TILE ^ 1;
                    c ^= 2;
                }
            }
        }
    }

    fn fill_opposite_chroma(&mut self) {
        let w = self.window;
        for row in w.top + 3..w.top + w.height - 3 {
            let axis = if (row as isize - self.stencils.isolated.0) % 3 != 0 {
                TILE
            } else {
                1
            };
            let cross = 3 * (axis ^ TILE ^ 1);
            for col in w.left + 3..w.left + w.width - 3 {
                let f = 2 - self.stencils.channel(row as isize, col as isize);
                if f == 1 {
                    continue;
                }
                for d in 0..4 {
                    let index = self.index(row, col) + d * AREA;
                    let g = i32::from(self.rgb[index][1]);
                    let difference = |delta: usize| {
                        (g - i32::from(self.rgb[index - delta][1])).abs()
                            + (g - i32::from(self.rgb[index + delta][1])).abs()
                    };
                    let delta =
                        if d > 1 || (d ^ axis) & 1 != 0 || difference(axis) < 2 * difference(cross)
                        {
                            axis
                        } else {
                            cross
                        };
                    let a = self.rgb[index - delta].map(i32::from);
                    let b = self.rgb[index + delta].map(i32::from);
                    self.rgb[index][f] = sat((a[f] + b[f] + 2 * g - a[1] - b[1]) / 2);
                }
            }
        }
    }

    fn fill_green_blocks(&mut self) {
        let w = self.window;
        let (sy, sx) = self.stencils.isolated;
        for row in w.top + 2..w.top + w.height - 2 {
            if (row as isize - sy) % 3 == 0 {
                continue;
            }
            for col in w.left + 2..w.left + w.width - 2 {
                if (col as isize - sx) % 3 == 0 {
                    continue;
                }
                let hex = self.stencils.tile_offsets[row % 3][col % 3];
                for (d, &[a, b]) in hex.as_chunks::<2>().0.iter().enumerate() {
                    let index = self.index(row, col) + d * AREA;
                    let first = self.rgb[index.wrapping_add_signed(a)].map(i32::from);
                    let second = self.rgb[index.wrapping_add_signed(b)].map(i32::from);
                    let g = i32::from(self.rgb[index][1]);
                    let weight = if a + b != 0 { 2 } else { 1 };
                    let divisor = weight + 1;
                    let green = divisor * g - weight * first[1] - second[1];
                    for c in [0, 2] {
                        self.rgb[index][c] = sat((green + weight * first[c] + second[c]) / divisor);
                    }
                }
            }
        }
    }
}

fn bound_green(value: i32, pixel: [u16; 4]) -> u16 {
    value.min(i32::from(pixel[3])).max(i32::from(pixel[1])) as u16
}

fn sat(value: i32) -> u16 {
    value.clamp(0, 65535) as u16
}
