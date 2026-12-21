// Derived from libjpeg-turbo 3.2.1 jdlhuff.c, jddiffct.c, jdlossls.c and
// jlossls.h. Lossless JPEG modifications copyright (C) 1999 Ken Murchison.
// See LICENSE.md and README.ijg.

use super::{huffman_table, Frame, Scan, Tables};
use crate::huffman::{BitState, Bits, Table};
use crate::marker::Input;
use crate::upsample::Plane;
use crate::{ErrorKind, Result};

#[derive(Clone)]
pub(super) struct Lossless {
    samples: Vec<Vec<u16>>,
    point_transforms: Vec<Option<u8>>,
}

pub(super) struct ActiveScan {
    scan: Scan,
    columns: usize,
    rows: usize,
    per_imcu_row: usize,
    next_mcu: usize,
    restart_rows: usize,
    restart_number: u8,
    initial: u16,
    bits: BitState,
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
        scan: Scan,
        dc: &Tables<Table>,
        restart_interval: usize,
    ) -> Result<()> {
        let mut active = self.start_scan(input, frame, scan, dc, restart_interval)?;
        active.advance(input, frame, self, dc, true)?;
        Ok(())
    }

    pub(super) fn start_scan(
        &mut self,
        input: &Input<'_>,
        frame: &Frame,
        scan: Scan,
        dc: &Tables<Table>,
        restart_interval: usize,
    ) -> Result<ActiveScan> {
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
        let mut mcu_samples = 0;
        for component in &scan.components {
            let index = component.index;
            if self.point_transforms[index].replace(scan.low).is_some() {
                return Err(input.error(ErrorKind::InvalidScan));
            }
            huffman_table(input, dc, component.dc)?;
            let [h, v] = sampling(frame, index, interleaved);
            mcu_samples += h * v;
        }
        if mcu_samples > 10 {
            return Err(input.error(ErrorKind::InterleavedMcuTooLarge));
        }
        let per_imcu_row = if interleaved {
            1
        } else {
            usize::from(frame.image.components[scan.components[0].index].vertical_sampling)
        };
        Ok(ActiveScan {
            initial: 1 << (precision - scan.low - 1),
            scan,
            columns,
            rows,
            per_imcu_row,
            next_mcu: 0,
            restart_rows: restart_interval / columns,
            restart_number: 0,
            bits: BitState::default(),
        })
    }

    pub(super) fn finish(self, frame: &Frame) -> Vec<Plane> {
        self.into_planes(frame)
    }

    pub(super) fn prefix_planes(&self, frame: &Frame, rows: usize) -> Vec<Plane> {
        let samples = self
            .samples
            .iter()
            .zip(&frame.image.components)
            .map(|(samples, plane)| {
                let height = rows * usize::from(plane.vertical_sampling) / frame.max_v;
                samples[..height.min(plane.blocks_high) * plane.blocks_wide].to_vec()
            });
        Self {
            samples: samples.collect(),
            point_transforms: self.point_transforms.clone(),
        }
        .into_planes(frame)
    }

    fn into_planes(self, frame: &Frame) -> Vec<Plane> {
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
                    height: samples.len() / plane.blocks_wide,
                    horizontal: frame.max_h / usize::from(plane.horizontal_sampling),
                    vertical: frame.max_v / usize::from(plane.vertical_sampling),
                    samples,
                    fancy: false,
                }
            })
            .collect()
    }
}

impl ActiveScan {
    pub(super) fn rows_ready(&self, frame: &Frame) -> usize {
        self.next_mcu / self.columns / self.per_imcu_row * frame.max_v
    }

    pub(super) fn advance(
        &mut self,
        input: &mut Input<'_>,
        frame: &Frame,
        lossless: &mut Lossless,
        dc: &Tables<Table>,
        finished: bool,
    ) -> Result<bool> {
        let interleaved = self.scan.components.len() > 1;
        let components = self
            .scan
            .components
            .iter()
            .map(|component| {
                let index = component.index;
                let [h, v] = sampling(frame, index, interleaved);
                Ok((index, h, v, huffman_table(input, dc, component.dc)?))
            })
            .collect::<Result<Vec<_>>>()?;
        input.suspend_entropy = !finished;
        let mut bits = Bits::resume(input, self.bits);
        while self.next_mcu < self.columns * self.rows {
            let my = self.next_mcu / self.columns;
            let mx = self.next_mcu % self.columns;
            let restart = self.restart_rows != 0 && my != 0 && my.is_multiple_of(self.restart_rows);
            let checkpoint = (!finished).then(|| bits.input.entropy_checkpoint());
            let mut pending = [0; 10];
            let decoded: Result<bool> = (|| {
                if restart && mx == 0 {
                    bits.restart(self.restart_number)?;
                }
                if mx == 0 && bits.insufficient_data() {
                    return Ok(false);
                }
                let mut count = 0;
                for &(_, h, v, table) in &components {
                    for difference in &mut pending[count..count + h * v] {
                        *difference = bits.difference(table)?;
                    }
                    count += h * v;
                }
                Ok(true)
            })();
            let has_data = match decoded {
                Ok(has_data) => has_data,
                Err(error) => {
                    bits.input.suspend_entropy = false;
                    if let Some(checkpoint) =
                        checkpoint.filter(|_| error.kind == ErrorKind::Truncated)
                    {
                        bits.input.restore_entropy(checkpoint);
                        return Ok(false);
                    }
                    return Err(error);
                }
            };
            if restart && mx == 0 {
                self.restart_number = (self.restart_number + 1) & 7;
            }
            let mut differences = pending.into_iter();
            for &(index, h, v, _) in &components {
                let plane = &frame.image.components[index];
                let stride = plane.blocks_wide;
                let samples = &mut lossless.samples[index];
                let start = my * v;
                let end = ((my + 1) * v).min(plane.blocks_high);
                if !has_data {
                    samples[start * stride..end * stride].fill(self.initial);
                    continue;
                }
                for y in start..start + v {
                    for x in mx * h..(mx + 1) * h {
                        let difference = differences.next().expect("validated MCU size");
                        if x < stride && y < plane.blocks_high {
                            samples[y * stride + x] = difference;
                        }
                    }
                }
                if mx + 1 == self.columns {
                    for y in start..end {
                        for x in 0..stride {
                            let k = y * stride + x;
                            let prediction = if y == 0 || (restart && y == start) {
                                if x == 0 {
                                    self.initial
                                } else {
                                    samples[k - 1]
                                }
                            } else if x == 0 {
                                samples[k - stride]
                            } else {
                                predictor(
                                    self.scan.start,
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
            self.next_mcu += if has_data { 1 } else { self.columns };
            self.bits = bits.state();
        }
        bits.input.suspend_entropy = false;
        Ok(true)
    }
}

fn sampling(frame: &Frame, index: usize, interleaved: bool) -> [usize; 2] {
    let plane = &frame.image.components[index];
    if interleaved {
        [
            usize::from(plane.horizontal_sampling),
            usize::from(plane.vertical_sampling),
        ]
    } else {
        [1, 1]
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
