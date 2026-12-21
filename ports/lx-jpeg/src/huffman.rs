// Derived from libjpeg-turbo 3.2.1 jdhuff.c and jdphuff.c.
// See LICENSE.md and README.ijg for copyrights and distribution terms.

use crate::marker::{Input, ZIGZAG};
use crate::{Block, ErrorKind, Result};

pub(crate) struct Table {
    // The JPEG canonical code space reserves the all-ones code.
    ranges: [(i32, i32); 16],
    symbols: Vec<u8>,
    lookahead: [u16; 256],
}

impl Table {
    pub(crate) fn new(counts: &[u8], symbols: &[u8]) -> Option<Self> {
        if symbols.len() > 256 {
            return None;
        }
        let mut table = Self {
            ranges: [(0, 0); 16],
            symbols: symbols.to_vec(),
            lookahead: [0; 256],
        };
        let mut code = 0;
        let mut symbol = 0;
        for (index, &count) in counts.iter().enumerate() {
            let upper = code + i32::from(count);
            if upper >= 1 << (index + 1) {
                return None;
            }
            table.ranges[index] = (upper - 1, symbol - code);
            let width = index + 1;
            if width <= 8 {
                for (delta, code) in (code..upper).enumerate() {
                    let value = u16::from(symbols[symbol as usize + delta]);
                    let replicated = ((width as u16) << 8) | value;
                    let start = (code as usize) << (8 - width);
                    table.lookahead[start..start + (1 << (8 - width))].fill(replicated);
                }
            }
            code = upper << 1;
            symbol += i32::from(count);
        }
        Some(table)
    }
}

pub(crate) struct Bits<'a, 'data> {
    pub(crate) input: &'a mut Input<'data>,
    accumulator: u32,
    remaining: u8,
}

impl<'a, 'data> Bits<'a, 'data> {
    pub(crate) fn new(input: &'a mut Input<'data>) -> Self {
        Self {
            input,
            accumulator: 0,
            remaining: 0,
        }
    }

    fn fill(&mut self, count: u8) -> Result<()> {
        while self.remaining < count {
            let byte = self
                .input
                .entropy_byte()?
                .ok_or_else(|| self.input.error(ErrorKind::Truncated))?;
            self.accumulator = (self.accumulator << 8) | u32::from(byte);
            self.remaining += 8;
        }
        Ok(())
    }

    fn bit(&mut self) -> Result<u8> {
        Ok(self.value(1)? as u8)
    }

    pub(crate) fn restart(&mut self, expected: u8) -> Result<()> {
        self.remaining = 0;
        if self.input.marker()? != 0xd0 + expected {
            return Err(self.input.error(ErrorKind::BadRestart));
        }
        Ok(())
    }

    fn value(&mut self, count: u8) -> Result<u16> {
        self.fill(count)?;
        self.remaining -= count;
        let mask = (1u32 << count) - 1;
        Ok(((self.accumulator >> self.remaining) & mask) as u16)
    }

    fn signed(&mut self, count: u8) -> Result<i16> {
        if count == 0 {
            return Ok(0);
        }
        if count > 16 {
            return Err(self.input.error(ErrorKind::InvalidHuffmanCode));
        }
        let value = i32::from(self.value(count)?);
        Ok(if value < 1 << (count - 1) {
            (value + 1 - (1 << count)) as i16
        } else {
            value as i16
        })
    }

    fn symbol(&mut self, table: &Table) -> Result<u8> {
        if self.fill(8).is_ok() {
            let prefix = ((self.accumulator >> (self.remaining - 8)) & 255) as usize;
            let entry = table.lookahead[prefix];
            if entry != 0 {
                self.remaining -= (entry >> 8) as u8;
                return Ok(entry as u8);
            }
        }
        let mut code = 0;
        for &(upper, offset) in &table.ranges {
            code = (code << 1) | i32::from(self.bit()?);
            if code <= upper {
                return Ok(table.symbols[(code + offset) as usize]);
            }
        }
        Err(self.input.error(ErrorKind::InvalidHuffmanCode))
    }

    pub(crate) fn difference(&mut self, table: &Table) -> Result<u16> {
        let category = self.symbol(table)?;
        if category == 16 {
            Ok(32768)
        } else {
            Ok(self.signed(category)? as u16)
        }
    }

    pub(crate) fn dc_first(
        &mut self,
        block: &mut Block,
        table: &Table,
        predictor: &mut i16,
        low: u8,
    ) -> Result<()> {
        let category = self.symbol(table)?;
        *predictor = predictor.wrapping_add(self.signed(category)?);
        block[0] = *predictor << low;
        Ok(())
    }

    pub(crate) fn dc_refine(&mut self, block: &mut Block, low: u8) -> Result<()> {
        block[0] |= i16::from(self.bit()?) << low;
        Ok(())
    }

    pub(crate) fn ac_first(
        &mut self,
        block: &mut Block,
        table: &Table,
        band: &[usize],
        low: u8,
        progressive: bool,
        eob_run: &mut u16,
    ) -> Result<()> {
        if *eob_run != 0 {
            *eob_run -= 1;
            return Ok(());
        }
        let mut k = 0;
        while k < band.len() {
            let symbol = self.symbol(table)?;
            let run = symbol >> 4;
            let size = symbol & 15;
            if size != 0 {
                k += usize::from(run);
                let position = band
                    .get(k)
                    .ok_or_else(|| self.input.error(ErrorKind::InvalidHuffmanCode))?;
                block[*position] = self.signed(size)? << low;
                k += 1;
            } else if run == 15 {
                k += 16;
            } else {
                if progressive {
                    *eob_run = (1 << run) + self.value(run)? - 1;
                }
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn ac_refine(
        &mut self,
        block: &mut Block,
        table: &Table,
        band: &[usize],
        low: u8,
        eob_run: &mut u16,
    ) -> Result<()> {
        let step = 1 << low;
        let mut coefficients = band.iter().copied().peekable();
        if *eob_run == 0 {
            while coefficients.peek().is_some() {
                let symbol = self.symbol(table)?;
                let mut zeros = symbol >> 4;
                let new_value = match symbol & 15 {
                    0 if zeros == 15 => 0,
                    0 => {
                        *eob_run = (1 << zeros) + self.value(zeros)?;
                        break;
                    }
                    1 => {
                        if self.bit()? == 0 {
                            -step
                        } else {
                            step
                        }
                    }
                    _ => return Err(self.input.error(ErrorKind::InvalidHuffmanCode)),
                };
                let mut found = false;
                for position in coefficients.by_ref() {
                    let coefficient = &mut block[position];
                    if *coefficient != 0 {
                        self.refine(coefficient, step)?;
                    } else if zeros == 0 {
                        *coefficient = new_value;
                        found = true;
                        break;
                    } else {
                        zeros -= 1;
                    }
                }
                if !found {
                    return Err(self.input.error(ErrorKind::InvalidHuffmanCode));
                }
            }
        }
        if *eob_run != 0 {
            for position in coefficients {
                if block[position] != 0 {
                    self.refine(&mut block[position], step)?;
                }
            }
            *eob_run -= 1;
        }
        Ok(())
    }

    fn refine(&mut self, coefficient: &mut i16, step: i16) -> Result<()> {
        if self.bit()? != 0 && *coefficient & step == 0 {
            *coefficient = coefficient.wrapping_add(if *coefficient > 0 { step } else { -step });
        }
        Ok(())
    }
}

pub(crate) const SEQUENTIAL_AC: &[usize] = ZIGZAG.split_at(1).1;
