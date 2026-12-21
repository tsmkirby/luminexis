// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/decoders/decoders_dcraw.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

struct Huffman<'a> {
    ranges: [(u32, u32); 16],
    symbols: &'a [u8],
    prefix: [[u8; 2]; 256],
}

impl<'a> Huffman<'a> {
    fn read(data: &mut &'a [u8]) -> Result<Self, Error> {
        let (counts, tail) = data.split_first_chunk::<16>().ok_or(InvalidRawImage)?;
        let total = counts.iter().map(|&count| usize::from(count)).sum();
        let (symbols, tail) = tail.split_at_checked(total).ok_or(InvalidRawImage)?;
        *data = tail;
        let mut code = 0;
        let mut ranges = [(0, 0); 16];
        let mut prefix = [[0; 2]; 256];
        let mut offset = 0;
        for (i, &count) in counts.iter().enumerate() {
            let end = code + u32::from(count);
            if end > (1 << (i + 1)) {
                return Err(InvalidRawImage);
            }
            ranges[i] = (code, end);
            if i < 8 {
                let remaining = 7 - i;
                for (entry, &symbol) in (code..end).zip(&symbols[offset..]) {
                    let start = (entry as usize) << remaining;
                    prefix[start..start + (1 << remaining)].fill([(i + 1) as u8, symbol]);
                }
            }
            offset += usize::from(count);
            code = end << 1;
        }
        Ok(Self {
            ranges,
            symbols,
            prefix,
        })
    }

    #[inline]
    fn symbol(&self, bits: &mut Bits<'_>) -> Result<u8, Error> {
        // The last symbol before a marker can have fewer than eight bits.
        if bits.fill(8).is_ok() {
            let [length, symbol] = self.prefix[bits.peek(8) as usize];
            if length != 0 {
                bits.available -= u32::from(length);
                return Ok(symbol);
            }
        }
        let mut code = 0;
        let mut offset = 0;
        for (start, end) in self.ranges {
            code = (code << 1) | bits.read(1)?;
            if (start..end).contains(&code) {
                return Ok(self.symbols[(offset + code - start) as usize]);
            }
            offset += end - start;
        }
        Err(InvalidRawImage)
    }
}

struct Bits<'a> {
    data: &'a [u8],
    buffer: u32,
    available: u32,
}

impl Bits<'_> {
    #[inline]
    fn fill(&mut self, count: u32) -> Result<(), Error> {
        while self.available < count {
            let (&byte, tail) = self.data.split_first().ok_or(InvalidRawImage)?;
            self.data = if byte == 0xff {
                tail.strip_prefix(&[0]).ok_or(InvalidRawImage)?
            } else {
                tail
            };
            self.buffer = (self.buffer << 8) | u32::from(byte);
            self.available += 8;
        }
        Ok(())
    }

    #[inline]
    fn peek(&self, count: u32) -> u32 {
        (self.buffer >> (self.available - count)) & ((1 << count) - 1)
    }

    #[inline]
    fn read(&mut self, count: u32) -> Result<u32, Error> {
        self.fill(count)?;
        let value = self.peek(count);
        self.available -= count;
        Ok(value)
    }

    fn restart(&mut self) -> Result<(), Error> {
        let marker = self
            .data
            .windows(2)
            .position(|bytes| bytes[0] == 0xff && bytes[1] & 0xf0 == 0xd0)
            .ok_or(InvalidRawImage)?;
        self.data = &self.data[marker + 2..];
        self.available = 0;
        Ok(())
    }
}

pub(super) struct Image<'a> {
    width: usize,
    height: usize,
    components: usize,
    precision: u8,
    predictor: u8,
    restart: Option<usize>,
    version: u32,
    scan: Bits<'a>,
    tables: [Option<Huffman<'a>>; 4],
    component_tables: [usize; 4],
    row: usize,
    vertical_predictor: [i32; 4],
    previous: Vec<u16>,
    current: Vec<u16>,
}

impl<'a> Image<'a> {
    pub(super) fn open(data: &'a [u8], version: u32) -> Result<Self, Error> {
        let mut data = data.strip_prefix(&[0xff, 0xd8]).ok_or(InvalidRawImage)?;
        let mut frame = None;
        let mut tables = [None, None, None, None];
        let mut restart = None;
        for _ in 0..1024 {
            let (&[prefix, marker, hi, lo], tail) =
                data.split_first_chunk::<4>().ok_or(InvalidRawImage)?;
            let length = usize::from(u16::from_be_bytes([hi, lo]))
                .checked_sub(2)
                .ok_or(InvalidRawImage)?;
            let (segment, tail) = tail.split_at_checked(length).ok_or(InvalidRawImage)?;
            data = tail;
            if prefix != 0xff {
                return Err(InvalidRawImage);
            }
            match marker {
                0xc3 => {
                    let [precision, h0, h1, w0, w1, components, ..] = *segment else {
                        return Err(InvalidRawImage);
                    };
                    let components = usize::from(components);
                    let height = usize::from(u16::from_be_bytes([h0, h1]));
                    let width = usize::from(u16::from_be_bytes([w0, w1]));
                    if !(1..=4).contains(&components)
                        || segment.len() != 6 + components * 3
                        || segment[6..]
                            .as_chunks::<3>()
                            .0
                            .iter()
                            .any(|component| component[1] != 0x11)
                    {
                        return Err(UnsupportedFormat);
                    }
                    frame = Some((width, height, components, precision));
                }
                0xc0 | 0xc1 => return Err(UnsupportedFormat),
                0xc4 => {
                    let mut segment = segment;
                    while let Some((&table, tail)) = segment.split_first() {
                        if table & !0x13 != 0 {
                            break;
                        }
                        segment = tail;
                        let huffman = Huffman::read(&mut segment)?;
                        if let Some(table) = tables.get_mut(usize::from(table)) {
                            *table = Some(huffman);
                        }
                    }
                }
                0xdd => {
                    let &bytes = segment.first_chunk::<2>().ok_or(InvalidRawImage)?;
                    let interval = usize::from(u16::from_be_bytes(bytes));
                    restart = (interval != 0).then_some(interval);
                }
                0xda => {
                    let (width, height, components, bits) = frame.ok_or(InvalidRawImage)?;
                    if width == 0
                        || height == 0
                        || segment.len() != 4 + 2 * components
                        || usize::from(segment[0]) != components
                        || tables[0].is_none()
                    {
                        return Err(InvalidRawImage);
                    }
                    let predictor = segment[1 + 2 * components];
                    let precision = bits
                        .checked_sub(segment[3 + 2 * components] & 15)
                        .filter(|bits| (1..=16).contains(bits))
                        .ok_or(InvalidRawImage)?;
                    let mut component_tables = [0; 4];
                    for index in 1..components {
                        component_tables[index] = if tables[index].is_some() {
                            index
                        } else {
                            component_tables[index - 1]
                        };
                    }
                    return Ok(Self {
                        width,
                        height,
                        components,
                        precision,
                        predictor,
                        restart,
                        version,
                        scan: Bits {
                            data,
                            buffer: 0,
                            available: 0,
                        },
                        tables,
                        component_tables,
                        row: 0,
                        vertical_predictor: [0; 4],
                        previous: vec![0; width * components],
                        current: vec![0; width * components],
                    });
                }
                _ => {}
            }
        }
        Err(InvalidRawImage)
    }

    pub(super) fn row_len(&self) -> usize {
        self.width * self.components
    }

    pub(super) fn components(&self) -> usize {
        self.components
    }

    pub(super) fn next_row(&mut self) -> Result<Option<&[u16]>, Error> {
        if self.row == self.height {
            return Ok(None);
        }
        if self.row == 0
            || self
                .restart
                .is_some_and(|interval| (self.row * self.width).is_multiple_of(interval))
        {
            self.vertical_predictor.fill(1 << (self.precision - 1));
            if self.row != 0 {
                self.scan.restart()?;
            }
        }
        for x in 0..self.width {
            for c in 0..self.components {
                let table = self.tables[self.component_tables[c]]
                    .as_ref()
                    .ok_or(InvalidRawImage)?;
                let category = table.symbol(&mut self.scan)?;
                let diff = match category {
                    0 => 0,
                    16 if self.version >= 0x0101_0000 => -32768,
                    1..=16 => {
                        let value = self.scan.read(u32::from(category))? as i32;
                        value - (((value >> (category - 1)) - 1) & ((1 << category) - 1))
                    }
                    _ => return Err(InvalidRawImage),
                };
                let i = x * self.components + c;
                let value = if x == 0 {
                    self.vertical_predictor[c] += diff;
                    self.vertical_predictor[c]
                } else {
                    let left = i32::from(self.current[i - self.components]);
                    let above = i32::from(self.previous[i]);
                    let diagonal = i32::from(self.previous[i - self.components]);
                    let pred = match (self.row, self.predictor) {
                        (0, _) | (_, 1) => left,
                        (_, 2) => above,
                        (_, 3) => diagonal,
                        (_, 4) => left + above - diagonal,
                        (_, 5) => left + ((above - diagonal) >> 1),
                        (_, 6) => above + ((left - diagonal) >> 1),
                        (_, 7) => (left + above) >> 1,
                        _ => 0,
                    };
                    pred + diff
                };
                let sample = value as u16;
                if u32::from(sample) >= 1 << self.precision {
                    return Err(InvalidRawImage);
                }
                self.current[i] = sample;
            }
        }
        self.row += 1;
        std::mem::swap(&mut self.previous, &mut self.current);
        Ok(Some(&self.previous))
    }
}
