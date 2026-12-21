// Derived from libjpeg-turbo 3.2.1 jquant2.c.
// See LICENSE.md and README.ijg.

use crate::{ColorSpace, DitherMode, Error, ErrorKind, Result};

const CELL_COUNT: usize = 32 * 64 * 32;

struct InverseMap {
    table: Vec<u16>,
    previous: [u16; 4 * 8 * 4],
}

pub(crate) enum Palette<'a> {
    Generate(u16),
    External(&'a [[u16; 3]]),
}

pub(crate) struct TwoPass<'a> {
    palette: Palette<'a>,
    maximum: i32,
    shifts: [u8; 3],
    weights: [i32; 3],
    axis_order: [usize; 3],
}

#[derive(Clone, Copy)]
struct ColorBox {
    low: [usize; 3],
    high: [usize; 3],
    population: usize,
    span: [i32; 3],
}

impl<'a> TwoPass<'a> {
    pub(crate) fn new(output: ColorSpace, precision: u8, palette: Palette<'a>) -> Result<Self> {
        let maximum = (1 << precision) - 1;
        let error = |kind| Error { kind, offset: 0 };
        let (colors, minimum) = match palette {
            Palette::Generate(desired) => (usize::from(desired), 8),
            Palette::External(entries) => (entries.len(), 1),
        };
        if colors < usize::from(minimum) {
            return Err(error(ErrorKind::TooFewQuantizationColors { minimum }));
        }
        if colors > (maximum + 1) as usize {
            return Err(error(ErrorKind::TooManyQuantizationColors {
                maximum: (maximum + 1) as u16,
            }));
        }
        if let Palette::External(entries) = palette {
            if entries
                .iter()
                .flatten()
                .any(|&sample| i32::from(sample) > maximum)
            {
                return Err(error(ErrorKind::InvalidColormap));
            }
        }
        let (weights, axis_order) = match output {
            ColorSpace::Bgr => ([1, 3, 2], [1, 2, 0]),
            ColorSpace::Rgb | ColorSpace::ExtRgb => ([2, 3, 1], [1, 0, 2]),
            // The DLL indexes before its RGB weights for non-RGB layouts.
            // The preceding word differs between its 8- and 12-bit builds.
            _ if precision == 12 => ([63; 3], [1, 2, 0]),
            _ => ([0; 3], [1, 2, 0]),
        };
        Ok(Self {
            palette,
            maximum,
            shifts: [precision - 5, precision - 6, precision - 5],
            weights,
            axis_order,
        })
    }

    pub(crate) fn quantize(
        &self,
        samples: &mut Vec<u16>,
        width: usize,
        output_width: usize,
        dither: DitherMode,
    ) -> Vec<Vec<u16>> {
        let mut table = vec![0u16; CELL_COUNT];
        let generated;
        let palette = match self.palette {
            Palette::Generate(desired) => {
                for pixel in samples.as_chunks::<3>().0 {
                    let bucket = &mut table[cell_index(self.cell(pixel.map(i32::from)))];
                    *bucket = bucket.saturating_add(1);
                }
                generated = self.select_colors(&table, usize::from(desired));
                table.fill(0);
                &generated
            }
            Palette::External(entries) => entries,
        };
        if output_width != width {
            let stride = width * 3;
            let output_stride = output_width * 3;
            let height = samples.len() / stride;
            for y in 0..height {
                let start = y * stride;
                samples.copy_within(start..start + output_stride, y * output_stride);
            }
            samples.truncate(height * output_stride);
        }
        let mut inverse = InverseMap {
            table,
            previous: [1; 4 * 8 * 4],
        };
        if dither == DitherMode::None {
            for i in 0..samples.len() / 3 {
                let pixel = [samples[3 * i], samples[3 * i + 1], samples[3 * i + 2]];
                samples[i] = self.lookup(pixel.map(i32::from), palette, &mut inverse) as u16;
            }
        } else {
            self.diffuse(samples, output_width, palette, &mut inverse);
        }
        samples.truncate(samples.len() / 3);
        (0..3)
            .map(|c| palette.iter().map(|entry| entry[c]).collect())
            .collect()
    }

    fn cell(&self, pixel: [i32; 3]) -> [usize; 3] {
        std::array::from_fn(|c| (pixel[c] >> self.shifts[c]) as usize)
    }

    fn center(&self, cell: [usize; 3]) -> [i32; 3] {
        std::array::from_fn(|c| (((2 * cell[c] + 1) << self.shifts[c]) / 2) as i32)
    }

    fn select_colors(&self, histogram: &[u16], desired: usize) -> Vec<[u16; 3]> {
        let mut first = ColorBox {
            low: [0; 3],
            high: [31, 63, 31],
            population: 0,
            span: [0; 3],
        };
        first.measure(histogram, self.shifts, self.weights);
        let mut boxes = vec![first];
        while boxes.len() < desired {
            let by_population = boxes.len() * 2 <= desired;
            let Some((index, current)) = boxes
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, bounds)| bounds.volume() > 0)
                .max_by_key(|(_, bounds)| {
                    if by_population {
                        bounds.population
                    } else {
                        bounds.volume() as usize
                    }
                })
            else {
                break;
            };
            let mut lower = *current;
            let mut upper = *current;
            let axis = self
                .axis_order
                .into_iter()
                .rev()
                .max_by_key(|&axis| lower.span[axis])
                .unwrap();
            let midpoint = (lower.low[axis] + lower.high[axis]) / 2;
            lower.high[axis] = midpoint;
            upper.low[axis] = midpoint + 1;
            lower.measure(histogram, self.shifts, self.weights);
            upper.measure(histogram, self.shifts, self.weights);
            boxes[index] = lower;
            boxes.push(upper);
        }
        boxes
            .iter()
            .map(|bounds| {
                let mut sum = [0; 3];
                let mut total = 0;
                for (cell, count) in bounds.occupied(histogram) {
                    let center = self.center(cell);
                    let count = i64::from(count);
                    total += count;
                    for c in 0..3 {
                        sum[c] += i64::from(center[c]) * count;
                    }
                }
                sum.map(|value| ((value + total / 2) / total) as u16)
            })
            .collect()
    }

    fn lookup(&self, pixel: [i32; 3], palette: &[[u16; 3]], inverse: &mut InverseMap) -> usize {
        let cell = self.cell(pixel);
        let index = cell_index(cell);
        if inverse.table[index] == 0 {
            self.fill_inverse_box(cell, palette, inverse);
        }
        usize::from(inverse.table[index] - 1)
    }

    fn fill_inverse_box(&self, cell: [usize; 3], palette: &[[u16; 3]], inverse: &mut InverseMap) {
        let base = [cell[0] & !3, cell[1] & !7, cell[2] & !3];
        let end = [base[0] + 3, base[1] + 7, base[2] + 3];
        let lower = self.center(base);
        let upper = self.center(end);
        let mut minima = Vec::with_capacity(palette.len());
        let mut bound = i32::MAX;
        for color in palette {
            let mut minimum = 0i32;
            let mut maximum = 0i32;
            for c in 0..3 {
                let value = i32::from(color[c]);
                let near = value.clamp(lower[c], upper[c]);
                let far = if value <= (lower[c] + upper[c]) / 2 {
                    upper[c]
                } else {
                    lower[c]
                };
                minimum = minimum.wrapping_add(self.square(c, value - near));
                maximum = maximum.wrapping_add(self.square(c, value - far));
            }
            minima.push(minimum);
            bound = bound.min(maximum);
        }
        let candidates: Vec<_> = palette
            .iter()
            .enumerate()
            .zip(minima)
            .filter(|&(_, minimum)| minimum <= bound)
            .map(|(candidate, _)| candidate)
            .collect();
        let mut position = 0;
        for c0 in base[0]..=end[0] {
            for c1 in base[1]..=end[1] {
                for c2 in base[2]..=end[2] {
                    let cell = [c0, c1, c2];
                    let center = self.center(cell);
                    let best = candidates.iter().min_by_key(|(_, color)| {
                        (0..3)
                            .map(|c| self.square(c, center[c] - i32::from(color[c])))
                            .fold(0i32, i32::wrapping_add)
                    });
                    // With the DLL's 12-bit non-RGB weights, wrapped
                    // distances can leave a box with no eligible entries.
                    if let Some((index, _)) = best {
                        inverse.previous[position] = *index as u16 + 1;
                    }
                    inverse.table[cell_index(cell)] = inverse.previous[position];
                    position += 1;
                }
            }
        }
    }

    fn square(&self, component: usize, difference: i32) -> i32 {
        (difference * self.weights[component]).wrapping_pow(2)
    }

    fn diffuse(
        &self,
        samples: &mut [u16],
        width: usize,
        palette: &[[u16; 3]],
        inverse: &mut InverseMap,
    ) {
        let mut current = vec![[0; 3]; width + 2];
        let mut next = vec![[0; 3]; width + 2];
        let height = samples.len() / (3 * width);
        for y in 0..height {
            next.fill([0; 3]);
            let mut carry = [0; 3];
            let reverse = y % 2 == 1;
            for column in 0..width {
                let x = if reverse { width - 1 - column } else { column };
                let i = y * width + x;
                let slot = x + 1;
                let following = if reverse { slot - 1 } else { slot + 1 };
                let preceding = 2 * slot - following;
                let pixel = std::array::from_fn(|c| {
                    let error = (current[slot][c] + carry[c] + 8) >> 4;
                    (i32::from(samples[3 * i + c]) + self.limit_error(error)).clamp(0, self.maximum)
                });
                let code = self.lookup(pixel, palette, inverse);
                samples[i] = code as u16;
                for c in 0..3 {
                    let error = pixel[c] - i32::from(palette[code][c]);
                    next[preceding][c] += 3 * error;
                    next[slot][c] += 5 * error;
                    next[following][c] += error;
                    carry[c] = 7 * error;
                }
            }
            std::mem::swap(&mut current, &mut next);
        }
    }

    fn limit_error(&self, error: i32) -> i32 {
        let step = (self.maximum + 1) / 16;
        let magnitude = error.abs();
        let limited = if magnitude < step {
            magnitude
        } else {
            (step + (magnitude - step) / 2).min(2 * step)
        };
        limited * error.signum()
    }
}

impl ColorBox {
    fn occupied<'a>(&self, histogram: &'a [u16]) -> impl Iterator<Item = ([usize; 3], u16)> + 'a {
        let [r0, g0, b0] = self.low;
        let [r1, g1, b1] = self.high;
        (r0..=r1).flat_map(move |r| {
            (g0..=g1).flat_map(move |g| {
                (b0..=b1).filter_map(move |b| {
                    let cell = [r, g, b];
                    let count = histogram[cell_index(cell)];
                    (count != 0).then_some((cell, count))
                })
            })
        })
    }

    fn measure(&mut self, histogram: &[u16], shifts: [u8; 3], weights: [i32; 3]) {
        let mut low = self.high;
        let mut high = self.low;
        let mut population = 0;
        for (cell, _) in self.occupied(histogram) {
            for c in 0..3 {
                low[c] = low[c].min(cell[c]);
                high[c] = high[c].max(cell[c]);
            }
            population += 1;
        }
        self.low = low;
        self.high = high;
        self.population = population;
        self.span =
            std::array::from_fn(|c| (((high[c] - low[c]) as i32) << shifts[c]) * weights[c]);
    }

    fn volume(&self) -> i32 {
        self.span
            .iter()
            .map(|distance| distance.wrapping_pow(2))
            .fold(0i32, i32::wrapping_add)
    }
}

fn cell_index([r, g, b]: [usize; 3]) -> usize {
    (r * 64 + g) * 32 + b
}
