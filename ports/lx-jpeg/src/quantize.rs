// Derived from libjpeg-turbo 3.2.1 jquant1.c.
// See LICENSE.md and README.ijg.

mod two_pass;

pub(crate) use two_pass::{Palette, TwoPass};

use crate::color::Conversion;
use crate::{ColorSpace, DitherMode, Error, ErrorKind, Result};

pub(crate) struct OnePass {
    maximum: i32,
    dither: DitherMode,
    channels: Vec<Channel>,
    colormap: Vec<Vec<u16>>,
}

struct Channel {
    levels: i32,
    lookup: Vec<usize>,
    errors: [Vec<i32>; 2],
}

impl OnePass {
    pub(crate) fn new(
        conversion: &Conversion,
        precision: u8,
        width: usize,
        desired: u16,
        dither: DitherMode,
    ) -> Result<Self> {
        let error = |kind| Error { kind, offset: 0 };
        if conversion.output == ColorSpace::Rgb565 {
            return Err(error(ErrorKind::UnsupportedQuantization));
        }
        let components = conversion.components;
        if components > 4 {
            return Err(error(ErrorKind::TooManyQuantizationComponents));
        }
        let maximum = (1i32 << precision) - 1;
        if i32::from(desired) > maximum + 1 {
            return Err(error(ErrorKind::TooManyQuantizationColors {
                maximum: (maximum + 1) as u16,
            }));
        }
        let minimum = 1 << components;
        let desired = usize::from(desired);
        if desired < minimum {
            return Err(error(ErrorKind::TooFewQuantizationColors {
                minimum: minimum as u16,
            }));
        }
        let base = (2..=desired)
            .take_while(|&levels| levels.pow(components as u32) <= desired)
            .last()
            .unwrap();
        let mut levels = [base; 4];
        let mut colors = base.pow(components as u32);
        // IJG favors green first for JCS_RGB. The extended layouts use storage order.
        let order = if conversion.output == ColorSpace::Rgb {
            &[1, 0, 2][..]
        } else {
            &[0, 1, 2, 3][..components]
        };
        loop {
            let before = colors;
            for &index in order {
                let expanded = colors / levels[index] * (levels[index] + 1);
                if expanded > desired {
                    break;
                }
                levels[index] += 1;
                colors = expanded;
            }
            if colors == before {
                break;
            }
        }
        let mut stride = colors;
        let mut colormap = Vec::with_capacity(components);
        let mut channels = Vec::with_capacity(components);
        for &levels in &levels[..components] {
            stride /= levels;
            let last = (levels - 1) as i32;
            let representatives: Vec<_> = (0..=last)
                .map(|level| ((level * maximum + last / 2) / last) as u16)
                .collect();
            colormap.push(
                (0..colors)
                    .map(|index| representatives[index / stride % levels])
                    .collect(),
            );
            let mut level = 0;
            let lookup = (0..=maximum)
                .map(|sample| {
                    while sample > ((2 * level + 1) * maximum + last) / (2 * last) {
                        level += 1;
                    }
                    level as usize * stride
                })
                .collect();
            let errors = if dither == DitherMode::FloydSteinberg {
                [vec![0; width + 2], vec![0; width + 2]]
            } else {
                [Vec::new(), Vec::new()]
            };
            channels.push(Channel {
                levels: last,
                lookup,
                errors,
            });
        }
        Ok(Self {
            maximum,
            dither,
            channels,
            colormap,
        })
    }

    pub(crate) fn row(&mut self, input: &[u16], output: &mut [u16], y: usize) {
        let components = self.channels.len();
        output.fill(0);
        for (c, channel) in self.channels.iter_mut().enumerate() {
            if self.dither == DitherMode::FloydSteinberg {
                channel.diffuse(
                    input[c..].iter().step_by(components),
                    output,
                    &self.colormap[c],
                    self.maximum,
                    y,
                );
                continue;
            }
            for (x, (index, &sample)) in output
                .iter_mut()
                .zip(input[c..].iter().step_by(components))
                .enumerate()
            {
                let offset = if self.dither == DitherMode::Ordered {
                    (255 - 2 * bayer(x, y)) * self.maximum / (512 * channel.levels)
                } else {
                    0
                };
                let adjusted = (i32::from(sample) + offset).clamp(0, self.maximum) as usize;
                *index += channel.lookup[adjusted] as u16;
            }
        }
    }

    pub(crate) fn colormap(&self) -> &[Vec<u16>] {
        &self.colormap
    }

    pub(crate) fn into_colormap(self) -> Vec<Vec<u16>> {
        self.colormap
    }
}

impl Channel {
    fn diffuse<'a>(
        &mut self,
        input: impl DoubleEndedIterator<Item = &'a u16> + ExactSizeIterator,
        output: &mut [u16],
        palette: &[u16],
        maximum: i32,
        y: usize,
    ) {
        let [current, next] = &mut self.errors;
        next.fill(0);
        let mut carry = 0;
        let reverse = y % 2 == 1;
        let mut quantize = |(x, (index, sample)): (usize, (&mut u16, &u16))| {
            let slot = x + 1;
            let sample = i32::from(*sample);
            let value = (sample + ((current[slot] + carry + 8) >> 4)).clamp(0, maximum);
            let code = self.lookup[value as usize];
            *index += code as u16;
            let error = value - i32::from(palette[code]);
            let following = if reverse { slot - 1 } else { slot + 1 };
            let preceding = 2 * slot - following;
            next[preceding] += 3 * error;
            next[slot] += 5 * error;
            next[following] += error;
            carry = 7 * error;
        };
        let pixels = output.iter_mut().zip(input).enumerate();
        if reverse {
            pixels.rev().for_each(&mut quantize);
        } else {
            pixels.for_each(&mut quantize);
        }
        self.errors.swap(0, 1);
    }
}

fn bayer(x: usize, y: usize) -> i32 {
    const QUADRANT: [[i32; 2]; 2] = [[0, 3], [2, 1]];
    let mut rank = 0;
    for bit in 0..4 {
        rank = 4 * rank + QUADRANT[(y >> bit) & 1][(x >> bit) & 1];
    }
    rank
}
