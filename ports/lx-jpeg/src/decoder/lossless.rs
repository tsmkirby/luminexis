// Derived from libjpeg-turbo 3.2.1 jdlhuff.c, jddiffct.c, jdlossls.c and
// jlossls.h. Lossless JPEG modifications copyright (C) 1999 Ken Murchison.
// See LICENSE.md and README.ijg.

use super::{huffman_table, Frame, Scan, Tables};
use crate::huffman::{Bits, Table};
use crate::marker::Input;
use crate::upsample::Plane;
use crate::{ErrorKind, Result};

#[derive(Clone)]
pub(super) struct Lossless {
    samples: Vec<Vec<u16>>,
    point_transforms: Vec<Option<u8>>,
}

impl Lossless {
    pub(super) fn new(input: &Input<'_>, frame: &Frame, max_samples: usize) -> Result<Self> {
        frame
            .image
            .components
            .iter()
            .try_fold(0usize, |count, plane| {
                count.checked_add(plane.blocks_wide.checked_mul(plane.blocks_high)?)
            })
            .filter(|&count| count <= max_samples)
            .ok_or_else(|| input.error(ErrorKind::ResourceLimit))?;

        let mut samples = Vec::with_capacity(frame.image.components.len());
        for plane in &frame.image.components {
            let size = plane.blocks_wide * plane.blocks_high;
            let mut component = Vec::new();
            component
                .try_reserve_exact(size)
                .map_err(|_| input.error(ErrorKind::ResourceLimit))?;
            component.resize(size, 0);
            samples.push(component);
        }
        Ok(Self {
            point_transforms: vec![None; samples.len()],
            samples,
        })
    }

    pub(super) fn read_scan(
        &mut self,
        input: &mut Input<'_>,
        frame: &Frame,
        scan: &Scan,
        dc: &Tables<Table>,
        restart_interval: usize,
    ) -> Result<()> {
        let precision = frame.image.precision;
        if !(1..=7).contains(&scan.start)
            || scan.end != 0
            || scan.high != 0
            || scan.low >= precision
        {
            return Err(input.error(ErrorKind::InvalidScanProgression {
                start: scan.start as u8,
                end: scan.end as u8,
                high: scan.high,
                low: scan.low,
            }));
        }
        let interleaved = scan.components.len() > 1;
        let (columns, rows) = if interleaved {
            (
                usize::from(frame.image.width).div_ceil(frame.max_h),
                usize::from(frame.image.height).div_ceil(frame.max_v),
            )
        } else {
            let plane = &frame.image.components[scan.components[0].index];
            (plane.blocks_wide, plane.blocks_high)
        };
        if !restart_interval.is_multiple_of(columns) {
            return Err(input.error(ErrorKind::InvalidRestartInterval {
                interval: restart_interval as u16,
                mcus_per_row: columns,
            }));
        }
        let mut components = Vec::with_capacity(scan.components.len());
        let mut mcu_samples = 0;
        for component in &scan.components {
            let index = component.index;
            if self.point_transforms[index].replace(scan.low).is_some() {
                return Err(input.error(ErrorKind::InvalidScan));
            }
            let table = huffman_table(input, dc, component.dc)?;
            let plane = &frame.image.components[index];
            let (h, v) = if interleaved {
                (
                    usize::from(plane.horizontal_sampling),
                    usize::from(plane.vertical_sampling),
                )
            } else {
                (1, 1)
            };
            mcu_samples += h * v;
            components.push((index, h, v, table));
        }
        if mcu_samples > 10 {
            return Err(input.error(ErrorKind::InterleavedMcuTooLarge));
        }

        let restart_rows = restart_interval / columns;
        let initial = 1 << (precision - scan.low - 1);
        let mut bits = Bits::new(input);
        let mut next_restart = 0;
        for my in 0..rows {
            let restart = restart_rows != 0 && my != 0 && my % restart_rows == 0;
            if restart {
                bits.restart(next_restart)?;
                next_restart = (next_restart + 1) % 8;
            }
            if bits.insufficient_data() {
                for &(index, _, v, _) in &components {
                    let stride = frame.image.components[index].blocks_wide;
                    let start = my * v * stride;
                    let end = ((my + 1) * v * stride).min(self.samples[index].len());
                    self.samples[index][start..end].fill(initial);
                }
                continue;
            }
            for mx in 0..columns {
                for &(index, h, v, table) in &components {
                    let plane = &frame.image.components[index];
                    let stride = plane.blocks_wide;
                    for y in my * v..(my + 1) * v {
                        for x in mx * h..(mx + 1) * h {
                            let difference = bits.difference(table)?;
                            if x < stride && y < plane.blocks_high {
                                self.samples[index][y * stride + x] = difference;
                            }
                        }
                    }
                }
            }
            for &(index, _, v, _) in &components {
                let plane = &frame.image.components[index];
                let stride = plane.blocks_wide;
                let start = my * v;
                let end = ((my + 1) * v).min(plane.blocks_high);
                let samples = &mut self.samples[index];
                for y in start..end {
                    for x in 0..stride {
                        let k = y * stride + x;
                        let prediction = if y == 0 || (restart && y == start) {
                            if x == 0 {
                                initial
                            } else {
                                samples[k - 1]
                            }
                        } else if x == 0 {
                            samples[k - stride]
                        } else {
                            predictor(
                                scan.start,
                                samples[k - 1],
                                samples[k - stride],
                                samples[k - stride - 1],
                            )
                        };
                        samples[k] = prediction.wrapping_add(samples[k]);
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn finish(self, frame: &Frame) -> Vec<Plane> {
        self.samples
            .into_iter()
            .zip(self.point_transforms)
            .zip(&frame.image.components)
            .map(|((mut samples, shift), plane)| {
                let mask = if frame.image.precision <= 8 {
                    255
                } else {
                    u16::MAX
                };
                for value in &mut samples {
                    *value = (*value << shift.unwrap_or(0)) & mask;
                }
                Plane {
                    width: plane.blocks_wide,
                    height: plane.blocks_high,
                    horizontal: frame.max_h / usize::from(plane.horizontal_sampling),
                    vertical: frame.max_v / usize::from(plane.vertical_sampling),
                    samples,
                    fancy: false,
                }
            })
            .collect()
    }
}

pub(crate) fn predictor(method: usize, left: u16, above: u16, diagonal: u16) -> u16 {
    let a = i32::from(left);
    let b = i32::from(above);
    let c = i32::from(diagonal);
    let value = match method {
        1 => a,
        2 => b,
        3 => c,
        4 => a + b - c,
        5 => a + ((b - c) >> 1),
        6 => b + ((a - c) >> 1),
        7 => (a + b) >> 1,
        _ => unreachable!("validated predictor"),
    };
    value as u16
}
