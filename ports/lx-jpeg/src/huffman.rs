// Derived from libjpeg-turbo 3.2.1 jdhuff.c and jdphuff.c.
// See LICENSE.md and README.ijg for copyrights and distribution terms.

use std::sync::{Arc, OnceLock};

use crate::encoder::huffman::standard::TABLES;
use crate::marker::{unstuff_six, Input, ZIGZAG};
use crate::{Block, ErrorKind, Result, WarningKind};

#[derive(Clone)]
pub(crate) struct Table {
    // The JPEG canonical code space reserves the all-ones code.
    ranges: [(i32, i32); 16],
    symbols: Vec<u8>,
    lookahead: [u16; 1 << HUFF_LOOKAHEAD],
    sequential_ac: Option<Arc<[u64]>>,
}

const AC_LOOKAHEAD: u8 = 13;
const HUFF_LOOKAHEAD: u8 = 8;

// jpeg_natural_order pads the last zigzag position for overrunning AC runs.
const NATURAL_ORDER: [usize; 80] = {
    let mut order = [63; 80];
    let mut i = 0;
    while i < 64 {
        order[i] = ZIGZAG[i];
        i += 1;
    }
    order
};

impl Table {
    pub(crate) fn new(counts: &[u8], symbols: &[u8], ac: bool) -> Option<Self> {
        static CHROMA: OnceLock<Table> = OnceLock::new();
        static LUMA: OnceLock<Table> = OnceLock::new();
        if ac {
            for (index, cache) in [(1, &LUMA), (3, &CHROMA)] {
                let (standard_counts, standard_symbols) = TABLES[index];
                if counts == standard_counts && symbols == standard_symbols {
                    return Some(cache.get_or_init(|| {
                        Self::derive(&standard_counts, standard_symbols, true)
                            .expect("valid standard Huffman table")
                    }).clone());
                }
            }
        }
        Self::derive(counts, symbols, ac)
    }

    fn derive(counts: &[u8], symbols: &[u8], ac: bool) -> Option<Self> {
        if symbols.len() > 256 {
            return None;
        }
        let mut table = Self {
            ranges: [(0, 0); 16],
            symbols: symbols.to_vec(),
            lookahead: [0; 1 << HUFF_LOOKAHEAD],
            sequential_ac: ac.then(|| Arc::from(vec![0; 1 << AC_LOOKAHEAD])),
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
            if width <= usize::from(HUFF_LOOKAHEAD) {
                for (delta, code) in (code..upper).enumerate() {
                    let value = u16::from(symbols[symbol as usize + delta]);
                    let replicated = ((width as u16) << 8) | value;
                    let start = (code as usize) << (usize::from(HUFF_LOOKAHEAD) - width);
                    table.lookahead[start..start + (1 << (usize::from(HUFF_LOOKAHEAD) - width))].fill(replicated);
                }
            }
            if let Some(lookup) = table.sequential_ac.as_mut().and_then(Arc::get_mut) {
                for (delta, code) in (code..upper).enumerate() {
                    let value = symbols[symbol as usize + delta];
                    let magnitude_bits = value & 15;
                    let bits = width + usize::from(magnitude_bits);
                    if bits <= usize::from(AC_LOOKAHEAD) {
                        let suffix = usize::from(AC_LOOKAHEAD) - bits;
                        for encoded in 0..(1 << magnitude_bits) {
                            let coefficient = extend(encoded, magnitude_bits);
                            let entry = ((bits as u32) << 24)
                                | (u32::from(value >> 4) << 16)
                                | u32::from(coefficient as u16);
                            let start =
                                (((code as usize) << magnitude_bits) | encoded as usize) << suffix;
                            lookup[start..start + (1 << suffix)].fill(u64::from(entry));
                        }
                    }
                }
            }
            code = upper << 1;
            symbol += i32::from(count);
        }
        if let Some(lookup) = table.sequential_ac.as_mut().and_then(Arc::get_mut) {
            for prefix in 0..lookup.len() {
                let first = lookup[prefix] as u32;
                let bits = (first >> 24) as u8;
                if first as i16 != 0 && bits < AC_LOOKAHEAD {
                    let suffix = (prefix << bits) & (lookup.len() - 1);
                    let second = lookup[suffix] as u32;
                    if second as i16 != 0 && bits + ((second >> 24) as u8) <= AC_LOOKAHEAD {
                        lookup[prefix] |= u64::from(second) << 32;
                    }
                }
            }
        }
        Some(table)
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct BitState {
    accumulator: u64,
    remaining: u8,
    insufficient_data: bool,
}

pub(crate) struct Bits<'a, 'data> {
    pub(crate) input: &'a mut Input<'data>,
    accumulator: u64,
    remaining: u8,
    insufficient_data: bool,
    fast_ac: bool,
}

impl<'a, 'data> Bits<'a, 'data> {
    pub(crate) fn new(input: &'a mut Input<'data>) -> Self {
        Self {
            input,
            accumulator: 0,
            remaining: 0,
            insufficient_data: false,
            fast_ac: false,
        }
    }

    pub(crate) fn resume(input: &'a mut Input<'data>, state: BitState) -> Self {
        Self {
            input,
            accumulator: state.accumulator,
            remaining: state.remaining,
            insufficient_data: state.insufficient_data,
            fast_ac: false,
        }
    }

    pub(crate) fn state(&self) -> BitState {
        BitState {
            accumulator: self.accumulator,
            remaining: self.remaining,
            insufficient_data: self.insufficient_data,
        }
    }

    pub(crate) fn enable_fast_ac(&mut self) {
        self.fast_ac = true;
    }

    pub(crate) fn fast_mcu(&self, blocks: usize) -> Option<FastMcu<'data>> {
        // jdhuff.c's decode_mcu uses BUFSIZE per block so refill can look
        // ahead past the end of the current block without suspending.
        let input = self.input.entropy_window(64 * 8 * blocks)?;
        Some(FastMcu {
            input,
            offset: 0,
            reservoir: self.accumulator,
            remaining: self.remaining,
        })
    }

    pub(crate) fn commit_mcu(&mut self, mcu: FastMcu<'_>) {
        self.input.cursor.offset += mcu.offset;
        self.accumulator = mcu.reservoir;
        self.remaining = mcu.remaining;
    }
    fn fill(&mut self, required: u8) -> Result<()> {
        const TARGET: u8 = 57;
        let bytes = (TARGET - self.remaining).div_ceil(8);
        if let Some(word) = self.input.plain_entropy(bytes) {
            self.accumulator |= word << (64 - self.remaining - bytes * 8);
            self.remaining += bytes * 8;
            return Ok(());
        }
        while self.remaining < TARGET {
            let Some(byte) = self.input.entropy_byte()? else {
                if self.remaining < required {
                    if !self.insufficient_data {
                        self.input.warn(WarningKind::PrematureEntropyMarker);
                        self.insufficient_data = true;
                    }
                    self.remaining = TARGET;
                }
                break;
            };
            self.accumulator |= u64::from(byte) << (56 - self.remaining);
            self.remaining += 8;
        }
        Ok(())
    }

    fn bit(&mut self) -> Result<u8> {
        Ok(self.value(1)? as u8)
    }

    pub(crate) fn restart(&mut self, expected: u8) -> Result<()> {
        if !self
            .input
            .restart(expected, usize::from(self.remaining / 8))?
        {
            self.insufficient_data = false;
        }
        self.accumulator = 0;
        self.remaining = 0;
        Ok(())
    }

    pub(crate) fn insufficient_data(&self) -> bool {
        self.insufficient_data
    }

    #[inline]
    fn value(&mut self, count: u8) -> Result<u16> {
        if self.remaining < count {
            self.fill(count)?;
        }
        let value = if count == 0 { 0 } else { self.accumulator >> (64 - count) };
        self.consume(count);
        Ok(value as u16)
    }

    // Unread bits occupy the high end of the word. Cleared low bits also
    // supply the zero padding used after a premature marker.
    #[inline]
    fn consume(&mut self, count: u8) {
        self.accumulator <<= count;
        self.remaining -= count;
    }

    #[inline]
    fn signed(&mut self, count: u8) -> Result<i16> {
        if count > 16 {
            return Err(self.input.error(ErrorKind::InvalidHuffmanCode));
        }
        Ok(extend(i32::from(self.value(count)?), count))
    }

    #[inline]
    fn symbol(&mut self, table: &Table) -> Result<u8> {
        if self.remaining < 8 {
            self.fill(0)?;
        }
        if self.remaining >= 8 {
            let prefix = (self.accumulator >> 56) as usize;
            let entry = table.lookahead[prefix];
            if entry != 0 {
                self.consume((entry >> 8) as u8);
                return Ok(entry as u8);
            }
        }
        // The lookahead miss guarantees a code of at least nine bits. Pull
        // those bits together, preserving the refill boundary used in IJG.
        let width = if self.remaining >= 8 { 9 } else { 1 };
        let mut code = i32::from(self.value(width)?);
        for &(upper, offset) in &table.ranges[usize::from(width - 1)..] {
            if code <= upper {
                return Ok(table.symbols[(code + offset) as usize]);
            }
            code = (code << 1) | i32::from(self.bit()?);
        }
        self.input.warn(WarningKind::InvalidHuffmanCode);
        Ok(0)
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

    #[inline]
    pub(crate) fn ac_sequential(&mut self, block: &mut Block, table: &Table) -> Result<()> {
        let lookup = table
            .sequential_ac
            .as_deref()
            .expect("sequential AC lookup");
        let mut position = 1;
        let mut reservoir = self.accumulator;
        let mut remaining = self.remaining;
        while position < 64 {
            if self.fast_ac && remaining <= 16 {
                if let Some(word) = self.input.fast_entropy() {
                    reservoir |= word << (16 - remaining);
                    remaining += 48;
                }
            }
            let entry = if remaining >= AC_LOOKAHEAD {
                lookup[(reservoir >> (64 - AC_LOOKAHEAD)) as usize]
            } else {
                0
            };
            let first = entry as u32;
            let second = (entry >> 32) as u32;
            let first_bits = (first >> 24) as u8;
            let first_run = usize::from((first >> 16) as u8);
            // A short second code still triggers the ordinary refill when
            // fewer than eight bits remain after consuming the first code.
            let first_position = position + first_run;
            if second != 0 && first_position < 63 && remaining - first_bits >= 8 {
                let second_position = first_position + 1 + usize::from((second >> 16) as u8);
                let consumed = first_bits + (second >> 24) as u8;
                reservoir <<= consumed;
                remaining -= consumed;
                write_ac(block, first_position, first as i16);
                write_ac(block, second_position, second as i16);
                position = second_position + 1;
                continue;
            }

            let (run, coefficient) = if first == 0 {
                // The generic symbol reader also owns the marker and warning state.
                self.accumulator = reservoir;
                self.remaining = remaining;
                let symbol = self.symbol(table)?;
                let coefficient = self.signed(symbol & 15)?;
                reservoir = self.accumulator;
                remaining = self.remaining;
                (usize::from(symbol >> 4), coefficient)
            } else {
                reservoir <<= first_bits;
                remaining -= first_bits;
                (first_run, first as i16)
            };
            if coefficient != 0 {
                position += run;
                write_ac(block, position, coefficient);
                position += 1;
            } else if run == 15 {
                position += 16;
            } else {
                break;
            }
        }
        self.accumulator = reservoir;
        self.remaining = remaining;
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
                let position = band.get(k).copied().unwrap_or(63);
                block[position] = self.signed(size)? << low;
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

/// Working bit state for decode_mcu_fast. A marker or invalid code rejects the
/// whole MCU so the ordinary decoder handles recovery and diagnostics.
pub(crate) struct FastMcu<'a> {
    input: &'a [u8],
    offset: usize,
    reservoir: u64,
    remaining: u8,
}

impl FastMcu<'_> {
    #[inline]
    fn refill(&mut self) -> Option<()> {
        if self.remaining <= 16 {
            let input = self.input.get(self.offset..)?.first_chunk::<12>()?;
            let head = u64::from_be_bytes(*input.first_chunk::<8>().unwrap());
            let inverted = !head;
            // Inspect only the six bytes that the 64-bit refill will consume.
            let (word, bytes) = if inverted.wrapping_sub(0x0101_0101_0101_0000)
                & head & 0x8080_8080_8080_0000 == 0
            {
                (head >> 16, 6)
            } else {
                unstuff_six(input)?
            };
            self.reservoir |= word << (16 - self.remaining);
            self.remaining += 48;
            self.offset += bytes;
        }
        Some(())
    }

    #[inline]
    fn consume(&mut self, bits: u8) {
        self.reservoir <<= bits;
        self.remaining -= bits;
    }

    #[inline]
    fn huffman(&mut self, table: &Table) -> Option<u8> {
        let entry = table.lookahead[(self.reservoir >> (64 - HUFF_LOOKAHEAD)) as usize];
        if entry != 0 {
            self.consume((entry >> 8) as u8);
            return Some(entry as u8);
        }
        // HUFF_DECODE_FAST starts at nine bits on an eight-bit lookahead miss.
        let head = (self.reservoir >> 48) as i32;
        for (i, &(upper, offset)) in table.ranges[8..].iter().enumerate() {
            let code = head >> (7 - i);
            if code <= upper {
                self.consume((9 + i) as u8);
                return table.symbols.get((code + offset) as usize).copied();
            }
        }
        None
    }

    #[inline]
    fn signed(&mut self, bits: u8) -> Option<i16> {
        if bits == 0 {
            return Some(0);
        }
        self.refill()?;
        let value = (self.reservoir >> (64 - bits)) as i32;
        self.consume(bits);
        Some(extend(value, bits))
    }

    #[inline]
    pub(crate) fn block(
        &mut self,
        block: &mut Block,
        dc: &Table,
        ac: &Table,
        predictor: &mut i16,
    ) -> Option<()> {
        self.refill()?;
        let category = self.huffman(dc)?;
        if category > 16 {
            return None;
        }
        *predictor = predictor.wrapping_add(self.signed(category)?);
        block[0] = *predictor;
        let lookup = ac.sequential_ac.as_deref()?;
        let mut position = 1;
        while position < 64 {
            self.refill()?;
            let entry = lookup[(self.reservoir >> (64 - AC_LOOKAHEAD)) as usize];
            let first = entry as u32;
            if first == 0 {
                let symbol = self.huffman(ac)?;
                let run = usize::from(symbol >> 4);
                let bits = symbol & 15;
                if bits == 0 {
                    if run != 15 {
                        break;
                    }
                    position += 16;
                } else {
                    position += run;
                    write_ac(block, position, self.signed(bits)?);
                    position += 1;
                }
                continue;
            }

            let run = usize::from((first >> 16) as u8);
            let bits = (first >> 24) as u8;
            let coefficient = first as i16;
            if coefficient == 0 {
                self.consume(bits);
                if run != 15 {
                    break;
                }
                position += 16;
                continue;
            }
            position += run;
            write_ac(block, position, coefficient);
            position += 1;
            let second = (entry >> 32) as u32;
            if second != 0 && position < 64 {
                position += usize::from((second >> 16) as u8);
                write_ac(block, position, second as i16);
                position += 1;
                self.consume(bits + (second >> 24) as u8);
            } else {
                self.consume(bits);
            }
        }
        Some(())
    }
}
#[inline]
fn write_ac(block: &mut Block, position: usize, coefficient: i16) {
    // The callers only add an AC run (at most 15) to a position below 64.
    // Every entry in the padded table indexes one of the block's 64 samples.
    unsafe { *block.get_unchecked_mut(*NATURAL_ORDER.get_unchecked(position)) = coefficient };
}

#[inline]
fn extend(value: i32, bits: u8) -> i16 {
    if bits == 0 {
        return 0;
    }
    if value < 1 << (bits - 1) {
        (value + 1 - (1 << bits)) as i16
    } else {
        value as i16
    }
}
