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

#[derive(Clone, Copy)]
struct Registers {
    code: u32,
    interval: u32,
    count: i32,
    pending_marker: bool,
    fixed: u8,
}

impl Default for Registers {
    fn default() -> Self {
        Self {
            code: 0,
            interval: 0,
            count: -16,
            pending_marker: false,
            fixed: 113,
        }
    }
}

struct Decoder<'a, 'data> {
    input: &'a mut Input<'data>,
    registers: Registers,
}

impl Decoder<'_, '_> {
    fn decision(&mut self, state: &mut u8) -> Result<bool> {
        while self.registers.interval < 0x8000 {
            self.registers.count -= 1;
            if self.registers.count < 0 {
                let mut data = 0;
                if !self.registers.pending_marker {
                    if let Some(byte) = self.input.entropy_byte()? {
                        data = byte;
                    } else {
                        self.registers.pending_marker = true;
                    }
                }
                self.registers.code = (self.registers.code << 8) | u32::from(data);
                self.registers.count += 8;
                if self.registers.count < 0 {
                    self.registers.count += 1;
                    if self.registers.count == 0 {
                        self.registers.interval = 0x8000;
                    }
                }
            }
            self.registers.interval <<= 1;
        }

        let (qe, next_lps, next_mps) = STATES[usize::from(*state & 0x7f)];
        let mps = *state & 0x80;
        self.registers.interval -= qe;
        let split = self.registers.interval << self.registers.count;
        let mut exchange = false;
        if self.registers.code >= split {
            self.registers.code -= split;
            exchange = self.registers.interval >= qe;
            self.registers.interval = qe;
            *state = mps ^ if exchange { next_lps } else { next_mps };
        } else if self.registers.interval < 0x8000 {
            exchange = self.registers.interval < qe;
            *state = mps ^ if exchange { next_lps } else { next_mps };
        }
        Ok((mps != 0) ^ exchange)
    }

    fn fixed(&mut self) -> Result<bool> {
        let mut state = self.registers.fixed;
        let result = self.decision(&mut state)?;
        self.registers.fixed = state;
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

#[derive(Clone)]
pub(super) struct ArithmeticState {
    registers: Registers,
    dc: [[u8; 64]; 16],
    ac: [[u8; 256]; 16],
    contexts: [usize; 10],
    predictors: [i16; 10],
    insufficient_data: bool,
}

impl Default for ArithmeticState {
    fn default() -> Self {
        Self {
            registers: Registers::default(),
            dc: [[0; 64]; 16],
            ac: [[0; 256]; 16],
            contexts: [0; 10],
            predictors: [0; 10],
            insufficient_data: false,
        }
    }
}

pub(super) struct Arithmetic<'a, 'data> {
    coder: Decoder<'a, 'data>,
    conditioning: &'a Conditioning,
    state: ArithmeticState,
}

impl<'a, 'data> Arithmetic<'a, 'data> {
    pub(super) fn new(input: &'a mut Input<'data>, conditioning: &'a Conditioning) -> Self {
        Self::resume(input, conditioning, ArithmeticState::default())
    }

    pub(super) fn resume(
        input: &'a mut Input<'data>,
        conditioning: &'a Conditioning,
        state: ArithmeticState,
    ) -> Self {
        Self {
            coder: Decoder {
                input,
                registers: state.registers,
            },
            conditioning,
            state,
        }
    }

    pub(super) fn into_state(mut self) -> ArithmeticState {
        self.state.registers = self.coder.registers;
        self.state
    }

    pub(super) fn restart(&mut self, expected: u8) -> Result<()> {
        self.finish()?;
        self.coder.input.restart(expected, 0)?;
        self.state = ArithmeticState::default();
        self.coder.registers = self.state.registers;
        Ok(())
    }

    pub(super) fn finish(&mut self) -> Result<()> {
        while !self.coder.registers.pending_marker && !self.state.insufficient_data {
            if self.coder.input.entropy_byte()?.is_none() {
                self.coder.registers.pending_marker = true;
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
        if self.state.insufficient_data {
            return Ok(());
        }
        match self.decode_block(block, selector, scan, progressive) {
            Err(error) if error.kind == ErrorKind::InvalidArithmeticCode => {
                self.coder.input.warn(WarningKind::InvalidArithmeticCode);
                self.state.insufficient_data = true;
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
        let stats = &mut self.state.dc[selector.dc];
        let mut bin = self.state.contexts[index];
        if self.coder.decision(&mut stats[bin])? {
            let sign = self.coder.decision(&mut stats[bin + 1])?;
            bin += 2 + usize::from(sign);
            let mut magnitude = i32::from(self.coder.decision(&mut stats[bin])?);
            if magnitude != 0 {
                bin = 20;
                magnitude = self.coder.size(stats, &mut bin, magnitude)?;
            }
            let (lower, upper) = self.conditioning.dc[selector.dc];
            self.state.contexts[index] = if magnitude < (1 << lower) >> 1 {
                0
            } else if magnitude > (1 << upper) >> 1 {
                12 + 4 * usize::from(sign)
            } else {
                4 + 4 * usize::from(sign)
            };
            let difference = self.coder.coefficient(stats, bin, magnitude, sign)?;
            self.state.predictors[index] = self.state.predictors[index].wrapping_add(difference);
        } else {
            self.state.contexts[index] = 0;
        }
        block[0] = self.state.predictors[index] << low;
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
        let stats = &mut self.state.ac[table];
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
        let stats = &mut self.state.ac[table];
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
