// Derived from libjpeg-turbo 3.2.1 jdarith.c.
// Developed 1997-2015 by Guido Vollbeding.
// Copyright (C) 2015-2020, 2022, D. R. Commander.
// See LICENSE.md and README.ijg.

use super::probability::STATES;
use super::{Scan, ScanComponent};
use crate::marker::{Input, ZIGZAG};
use crate::{Block, ErrorKind, Result, WarningKind};

#[derive(Clone)]
pub(super) struct Conditioning {
    dc: [(u8, u8); 16],
    ac: [u8; 16],
}

impl Default for Conditioning {
    fn default() -> Self {
        Self {
            dc: [(0, 1); 16],
            ac: [5; 16],
        }
    }
}

impl Conditioning {
    pub(super) fn read(&mut self, input: &mut Input<'_>) -> Result<()> {
        let bytes = input.segment()?;
        if bytes.len() % 2 != 0 {
            return Err(input.error(ErrorKind::InvalidMarker));
        }
        for entry in bytes.as_chunks::<2>().0 {
            let table = usize::from(entry[0] & 15);
            match entry[0] >> 4 {
                0 => {
                    let (low, high) = (entry[1] & 15, entry[1] >> 4);
                    if high < low {
                        return Err(input
                            .error(ErrorKind::InvalidArithmeticConditioning { value: entry[1] }));
                    }
                    self.dc[table] = (low, high);
                }
                1 => self.ac[table] = entry[1],
                _ => {
                    return Err(
                        input.error(ErrorKind::InvalidArithmeticTableIndex { index: entry[0] })
                    )
                }
            }
        }
        Ok(())
    }
}

struct Decoder<'a, 'data> {
    input: &'a mut Input<'data>,
    code: u32,
    interval: u32,
    count: i32,
    pending_marker: bool,
    fixed: u8,
}

impl Decoder<'_, '_> {
    fn decision(&mut self, state: &mut u8) -> Result<bool> {
        while self.interval < 0x8000 {
            self.count -= 1;
            if self.count < 0 {
                let mut data = 0;
                if !self.pending_marker {
                    if let Some(byte) = self.input.entropy_byte()? {
                        data = byte;
                    } else {
                        self.pending_marker = true;
                    }
                }
                self.code = (self.code << 8) | u32::from(data);
                self.count += 8;
                if self.count < 0 {
                    self.count += 1;
                    if self.count == 0 {
                        self.interval = 0x8000;
                    }
                }
            }
            self.interval <<= 1;
        }

        let (qe, next_lps, next_mps) = STATES[usize::from(*state & 0x7f)];
        let mps = *state & 0x80;
        self.interval -= qe;
        let split = self.interval << self.count;
        let mut exchange = false;
        if self.code >= split {
            self.code -= split;
            exchange = self.interval >= qe;
            self.interval = qe;
            *state = mps ^ if exchange { next_lps } else { next_mps };
        } else if self.interval < 0x8000 {
            exchange = self.interval < qe;
            *state = mps ^ if exchange { next_lps } else { next_mps };
        }
        Ok((mps != 0) ^ exchange)
    }

    fn fixed(&mut self) -> Result<bool> {
        let mut state = self.fixed;
        let result = self.decision(&mut state)?;
        self.fixed = state;
        Ok(result)
    }

    fn size(&mut self, stats: &mut [u8], bin: &mut usize, mut magnitude: i32) -> Result<i32> {
        while self.decision(&mut stats[*bin])? {
            magnitude <<= 1;
            if magnitude == 0x8000 {
                return Err(self.input.error(ErrorKind::InvalidArithmeticCode));
            }
            *bin += 1;
        }
        Ok(magnitude)
    }

    fn coefficient(
        &mut self,
        stats: &mut [u8],
        bin: usize,
        magnitude: i32,
        sign: bool,
    ) -> Result<i16> {
        let mut value = magnitude;
        let mut mask = magnitude >> 1;
        while mask != 0 {
            if self.decision(&mut stats[bin + 14])? {
                value |= mask;
            }
            mask >>= 1;
        }
        let value = value + 1;
        Ok(if sign { -value } else { value } as i16)
    }
}

pub(super) struct Arithmetic<'a, 'data> {
    coder: Decoder<'a, 'data>,
    conditioning: &'a Conditioning,
    dc: [[u8; 64]; 16],
    ac: [[u8; 256]; 16],
    contexts: [usize; 10],
    predictors: [i16; 10],
    insufficient_data: bool,
}

impl<'a, 'data> Arithmetic<'a, 'data> {
    pub(super) fn new(input: &'a mut Input<'data>, conditioning: &'a Conditioning) -> Self {
        Self {
            coder: Decoder {
                input,
                code: 0,
                interval: 0,
                count: -16,
                pending_marker: false,
                fixed: 113,
            },
            conditioning,
            dc: [[0; 64]; 16],
            ac: [[0; 256]; 16],
            contexts: [0; 10],
            predictors: [0; 10],
            insufficient_data: false,
        }
    }

    pub(super) fn restart(&mut self, expected: u8) -> Result<()> {
        self.finish()?;
        self.coder.input.restart(expected, 0)?;
        self.insufficient_data = false;
        self.coder.code = 0;
        self.coder.interval = 0;
        self.coder.count = -16;
        self.coder.pending_marker = false;
        self.coder.fixed = 113;
        self.dc.fill([0; 64]);
        self.ac.fill([0; 256]);
        self.contexts.fill(0);
        self.predictors.fill(0);
        Ok(())
    }

    pub(super) fn finish(&mut self) -> Result<()> {
        while !self.coder.pending_marker && !self.insufficient_data {
            if self.coder.input.entropy_byte()?.is_none() {
                self.coder.pending_marker = true;
            }
        }
        Ok(())
    }

    pub(super) fn block(
        &mut self,
        block: &mut Block,
        selector: &ScanComponent,
        scan: &Scan,
        progressive: bool,
    ) -> Result<()> {
        if self.insufficient_data {
            return Ok(());
        }
        match self.decode_block(block, selector, scan, progressive) {
            Err(error) if error.kind == ErrorKind::InvalidArithmeticCode => {
                self.coder.input.warn(WarningKind::InvalidArithmeticCode);
                self.insufficient_data = true;
                Ok(())
            }
            result => result,
        }
    }

    fn decode_block(
        &mut self,
        block: &mut Block,
        selector: &ScanComponent,
        scan: &Scan,
        progressive: bool,
    ) -> Result<()> {
        if !progressive {
            block.fill(0);
            self.dc_first(block, selector, 0)?;
            self.ac_first(block, selector.ac, 1, 63, 0)
        } else if scan.start == 0 {
            if scan.high == 0 {
                self.dc_first(block, selector, scan.low)
            } else {
                block[0] |= i16::from(self.coder.fixed()?) << scan.low;
                Ok(())
            }
        } else if scan.high == 0 {
            self.ac_first(block, selector.ac, scan.start, scan.end, scan.low)
        } else {
            self.ac_refine(block, selector.ac, scan)
        }
    }

    fn dc_first(&mut self, block: &mut Block, selector: &ScanComponent, low: u8) -> Result<()> {
        let index = selector.index;
        let stats = &mut self.dc[selector.dc];
        let mut bin = self.contexts[index];
        if self.coder.decision(&mut stats[bin])? {
            let sign = self.coder.decision(&mut stats[bin + 1])?;
            bin += 2 + usize::from(sign);
            let mut magnitude = i32::from(self.coder.decision(&mut stats[bin])?);
            if magnitude != 0 {
                bin = 20;
                magnitude = self.coder.size(stats, &mut bin, magnitude)?;
            }
            let (lower, upper) = self.conditioning.dc[selector.dc];
            self.contexts[index] = if magnitude < (1 << lower) >> 1 {
                0
            } else if magnitude > (1 << upper) >> 1 {
                12 + 4 * usize::from(sign)
            } else {
                4 + 4 * usize::from(sign)
            };
            let difference = self.coder.coefficient(stats, bin, magnitude, sign)?;
            self.predictors[index] = self.predictors[index].wrapping_add(difference);
        } else {
            self.contexts[index] = 0;
        }
        block[0] = self.predictors[index] << low;
        Ok(())
    }

    fn ac_first(
        &mut self,
        block: &mut Block,
        table: usize,
        start: usize,
        end: usize,
        low: u8,
    ) -> Result<()> {
        let stats = &mut self.ac[table];
        let mut k = start;
        while k <= end {
            let mut bin = 3 * (k - 1);
            if self.coder.decision(&mut stats[bin])? {
                break;
            }
            while !self.coder.decision(&mut stats[bin + 1])? {
                k += 1;
                if k > end {
                    return Err(self.coder.input.error(ErrorKind::InvalidArithmeticCode));
                }
                bin += 3;
            }
            let sign = self.coder.fixed()?;
            bin += 2;
            let mut magnitude = i32::from(self.coder.decision(&mut stats[bin])?);
            if magnitude != 0 && self.coder.decision(&mut stats[bin])? {
                bin = if k <= usize::from(self.conditioning.ac[table]) {
                    189
                } else {
                    217
                };
                magnitude = self.coder.size(stats, &mut bin, 2)?;
            }
            block[ZIGZAG[k]] = self.coder.coefficient(stats, bin, magnitude, sign)? << low;
            k += 1;
        }
        Ok(())
    }

    fn ac_refine(&mut self, block: &mut Block, table: usize, scan: &Scan) -> Result<()> {
        let stats = &mut self.ac[table];
        let mut k = scan.start;
        let last = (1..=scan.end)
            .rfind(|&k| block[ZIGZAG[k]] != 0)
            .unwrap_or(0);
        let step = 1 << scan.low;
        while k <= scan.end {
            let mut bin = 3 * (k - 1);
            if k > last && self.coder.decision(&mut stats[bin])? {
                break;
            }
            loop {
                let coefficient = &mut block[ZIGZAG[k]];
                if *coefficient != 0 {
                    if self.coder.decision(&mut stats[bin + 2])? {
                        *coefficient =
                            coefficient.wrapping_add(if *coefficient < 0 { -step } else { step });
                    }
                    break;
                }
                if self.coder.decision(&mut stats[bin + 1])? {
                    *coefficient = if self.coder.fixed()? { -step } else { step };
                    break;
                }
                k += 1;
                if k > scan.end {
                    return Err(self.coder.input.error(ErrorKind::InvalidArithmeticCode));
                }
                bin += 3;
            }
            k += 1;
        }
        Ok(())
    }
}
