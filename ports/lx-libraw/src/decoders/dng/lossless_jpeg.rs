// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/decoders/decoders_dcraw.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::decoders::word_bits::WordBits;
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

pub(in crate::decoders) struct Huffman<'a> {
    ranges: [(u32, u32); 16],
    symbols: &'a [u8],
    prefix: [[u8; 2]; 256],
}

impl<'a> Huffman<'a> {
    pub(in crate::decoders) fn read(data: &mut &'a [u8]) -> Result<Self, Error> {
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
    pub(in crate::decoders) fn symbol(&self, bits: &mut Bits<'_>) -> Result<u8, Error> {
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

    fn with_word_lookup(self) -> WordHuffman<'a> {
        let max = self
            .ranges
            .iter()
            .rposition(|(start, end)| start < end)
            .unwrap_or(0)
            + 1;
        let mut lookup = vec![[0; 2]; 1 << max];
        let mut offset = 0;
        for (i, &(start, end)) in self.ranges[..max].iter().enumerate() {
            let remaining = max - i - 1;
            for (code, &symbol) in (start..end).zip(&self.symbols[offset..]) {
                let index = (code as usize) << remaining;
                lookup[index..index + (1 << remaining)].fill([(i + 1) as u8, symbol]);
            }
            offset += (end - start) as usize;
        }
        WordHuffman {
            huffman: self,
            lookup,
            max: max as u32,
        }
    }
}

pub(in crate::decoders) struct WordHuffman<'a> {
    huffman: Huffman<'a>,
    lookup: Vec<[u8; 2]>,
    max: u32,
}

impl WordHuffman<'_> {
    #[inline]
    pub(in crate::decoders) fn symbol(&self, bits: &mut WordBits<'_>) -> Result<u8, Error> {
        if let Ok(prefix) = bits.peek(self.max) {
            let [length, symbol] = self.lookup[prefix as usize];
            if length != 0 {
                bits.consume(u32::from(length));
                return Ok(symbol);
            }
        }
        let mut code = 0;
        let mut offset = 0;
        for (start, end) in self.huffman.ranges {
            code = (code << 1) | bits.read(1)?;
            if (start..end).contains(&code) {
                return Ok(self.huffman.symbols[(offset + code - start) as usize]);
            }
            offset += end - start;
        }
        Err(InvalidRawImage)
    }
}

pub(in crate::decoders) struct Bits<'a> {
    data: &'a [u8],
    buffer: u32,
    available: u32,
    stuffed: bool,
}

impl<'a> Bits<'a> {
    pub(in crate::decoders) fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            buffer: 0,
            available: 0,
            stuffed: true,
        }
    }

    pub(in crate::decoders) fn new_unstuffed(data: &'a [u8]) -> Self {
        Self {
            stuffed: false,
            ..Self::new(data)
        }
    }

    pub(in crate::decoders) fn peek_padded(&mut self, count: u32) -> u32 {
        if self.fill(count).is_ok() {
            self.peek(count)
        } else {
            self.peek(self.available) << (count - self.available)
        }
    }

    #[inline]
    fn fill(&mut self, count: u32) -> Result<(), Error> {
        while self.available < count {
            let (&byte, tail) = self.data.split_first().ok_or(InvalidRawImage)?;
            self.data = if byte == 0xff && self.stuffed {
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
    pub(in crate::decoders) fn read(&mut self, count: u32) -> Result<u32, Error> {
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

pub(in crate::decoders) struct Image<'a> {
    width: usize,
    height: usize,
    components: usize,
    precision: u8,
    predictor: u8,
    restart: Option<usize>,
    version: u32,
    scan: Bits<'a>,
    tables: [Option<Huffman<'a>>; 4],
    component_tables: [usize; 6],
    sampling: u8,
    canon_luma: usize,
    row: usize,
    vertical_predictor: [i32; 6],
    previous: Vec<u16>,
    current: Vec<u16>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Planar,
    SonyYcc,
    CanonSraw,
}

impl<'a> Image<'a> {
    pub(in crate::decoders) fn open(data: &'a [u8], version: u32) -> Result<Self, Error> {
        Self::parse(data, version, Layout::Planar)
    }

    pub(in crate::decoders) fn open_canon_sraw(data: &'a [u8]) -> Result<Self, Error> {
        Self::parse(data, 0, Layout::CanonSraw)
    }

    fn parse(data: &'a [u8], version: u32, layout: Layout) -> Result<Self, Error> {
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
                    if !(1..=4).contains(&components) || segment.len() != 6 + components * 3 {
                        return Err(UnsupportedFormat);
                    }
                    let sampling = segment[7];
                    if (layout != Layout::Planar
                        && (components != 3 || !matches!(sampling, 0x21 | 0x22)))
                        || (layout == Layout::Planar && sampling != 0x11)
                        || segment[9..].as_chunks::<3>().0.iter().any(|c| c[1] != 0x11)
                    {
                        return Err(UnsupportedFormat);
                    }
                    frame = Some((width, height, components, precision, sampling));
                    if segment.len() == 9 && version == 0 && layout != Layout::SonyYcc {
                        data = data.get(1..).ok_or(InvalidRawImage)?;
                    }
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
                    let (width, height, components, bits, sampling) =
                        frame.ok_or(InvalidRawImage)?;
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
                    let mut component_tables = [0; 6];
                    let (width, components, canon_luma) = if layout == Layout::CanonSraw {
                        let luma = 2 * usize::from(sampling & 15);
                        component_tables[luma..].fill(usize::from(tables[1].is_some()));
                        (width / 2, luma + 2, luma)
                    } else {
                        (width, components, 0)
                    };
                    if layout == Layout::SonyYcc {
                        for (index, selectors) in segment[1..1 + 2 * components]
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .enumerate()
                        {
                            let table = usize::from(selectors[1] >> 4);
                            if tables.get(table).is_none_or(Option::is_none) {
                                return Err(InvalidRawImage);
                            }
                            component_tables[index] = table;
                        }
                    } else if layout == Layout::Planar {
                        for index in 1..components {
                            component_tables[index] = if tables[index].is_some() {
                                index
                            } else {
                                component_tables[index - 1]
                            };
                        }
                    }
                    return Ok(Self {
                        width,
                        height,
                        components,
                        precision,
                        predictor,
                        restart,
                        version,
                        scan: Bits::new(data),
                        tables,
                        component_tables,
                        sampling,
                        canon_luma,
                        row: 0,
                        vertical_predictor: [0; 6],
                        previous: vec![0; width * components],
                        current: vec![0; width * components],
                    });
                }
                _ => {}
            }
        }
        Err(InvalidRawImage)
    }

    pub(in crate::decoders) fn row_len(&self) -> usize {
        self.width * self.components
    }

    pub(in crate::decoders) fn dimensions(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    pub(in crate::decoders) fn precision(&self) -> u8 {
        self.precision
    }

    pub(in crate::decoders) fn into_word_scan(self) -> (WordBits<'a>, WordHuffman<'a>, u8) {
        (
            WordBits::new(self.scan.data, Order::Little),
            self.tables
                .into_iter()
                .next()
                .flatten()
                .unwrap()
                .with_word_lookup(),
            self.predictor,
        )
    }

    pub(in crate::decoders) fn components(&self) -> usize {
        self.components
    }

    fn difference(&mut self, component: usize) -> Result<i32, Error> {
        let table = self.tables[self.component_tables[component]]
            .as_ref()
            .ok_or(InvalidRawImage)?;
        difference(table, &mut self.scan, self.version)
    }

    pub(in crate::decoders) fn sony_ycc(
        data: &'a [u8],
        width: usize,
        height: usize,
    ) -> Result<Vec<[u16; 3]>, Error> {
        let mut scan = Self::parse(data, 0, Layout::SonyYcc)?;
        if (scan.width, scan.height) != (width, height)
            || !width.is_multiple_of(2)
            || !height.is_multiple_of(2)
        {
            return Err(InvalidRawImage);
        }
        let step = usize::from(scan.sampling & 15);
        let base = 1 << (scan.precision - 1);
        let mut pixels = vec![[0u16; 3]; width * height];
        for y in (0..height).step_by(step) {
            for x in (0..width).step_by(2) {
                let pos = y * width + x;
                let [py, pcb, pcr] = if pos == 0 {
                    [base; 3]
                } else {
                    pixels[if x == 0 { pos - step * width } else { pos - 1 }].map(i32::from)
                };
                let y1 = py + scan.difference(0)?;
                let y2 = y1 + scan.difference(0)?;
                let mut below = [0; 2];
                if step == 2 {
                    let pred = if x == 0 {
                        y1
                    } else {
                        i32::from(pixels[pos + width - 1][0])
                    };
                    below[0] = pred + scan.difference(0)?;
                    below[1] = below[0] + scan.difference(0)?;
                }
                let cb = (pcb + scan.difference(1)?) as u16;
                let cr = (pcr + scan.difference(2)?) as u16;
                pixels[pos] = [y1 as u16, cb, cr];
                pixels[pos + 1] = [y2 as u16, cb, cr];
                if step == 2 {
                    pixels[pos + width] = [below[0] as u16, cb, cr];
                    pixels[pos + width + 1] = [below[1] as u16, cb, cr];
                }
            }
        }
        Ok(pixels)
    }

    pub(in crate::decoders) fn next_row(&mut self) -> Result<Option<&[u16]>, Error> {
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
        if self.predictor == 1 && self.canon_luma == 0 {
            self.decode_left_row()?;
        } else {
            self.decode_predictive_row()?;
        }
        self.row += 1;
        std::mem::swap(&mut self.previous, &mut self.current);
        Ok(Some(&self.previous))
    }

    fn decode_left_row(&mut self) -> Result<(), Error> {
        let tables = self
            .component_tables
            .map(|index| self.tables[index].as_ref().unwrap());
        let tables = &tables[..self.components];
        let mut left = self.vertical_predictor;
        let limit = 1u32 << self.precision;
        let (first, rest) = self.current.split_at_mut(self.components);
        for (c, (sample, table)) in first.iter_mut().zip(tables).enumerate() {
            left[c] += difference(table, &mut self.scan, self.version)?;
            self.vertical_predictor[c] = left[c];
            *sample = left[c] as u16;
            if u32::from(*sample) >= limit {
                return Err(InvalidRawImage);
            }
        }
        for group in rest.chunks_exact_mut(self.components) {
            for ((sample, pred), table) in group.iter_mut().zip(&mut left).zip(tables) {
                *pred += difference(table, &mut self.scan, self.version)?;
                *sample = *pred as u16;
                if u32::from(*sample) >= limit {
                    return Err(InvalidRawImage);
                }
                *pred = i32::from(*sample);
            }
        }
        Ok(())
    }

    fn decode_predictive_row(&mut self) -> Result<(), Error> {
        let mut luma_predictor = 0;
        for x in 0..self.width {
            for c in 0..self.components {
                let diff = self.difference(c)?;
                let i = x * self.components + c;
                let value = if self.canon_luma != 0 && c < self.canon_luma && (x | c) != 0 {
                    let pred = if x != 0 && self.row != 0 {
                        predict(
                            self.predictor,
                            luma_predictor,
                            i32::from(self.previous[i]),
                            i32::from(self.previous[i - self.components]),
                        )
                    } else {
                        luma_predictor
                    };
                    pred + diff
                } else if x == 0 {
                    self.vertical_predictor[c] += diff;
                    self.vertical_predictor[c]
                } else {
                    let left = i32::from(self.current[i - self.components]);
                    let above = i32::from(self.previous[i]);
                    let diagonal = i32::from(self.previous[i - self.components]);
                    let pred = if self.row == 0 {
                        left
                    } else {
                        predict(self.predictor, left, above, diagonal)
                    };
                    pred + diff
                };
                let sample = value as u16;
                if u32::from(sample) >= 1 << self.precision {
                    return Err(InvalidRawImage);
                }
                self.current[i] = sample;
                if c < self.canon_luma {
                    luma_predictor = i32::from(sample);
                }
            }
        }
        Ok(())
    }
}

#[inline]
pub(in crate::decoders) fn difference(
    table: &Huffman<'_>,
    bits: &mut Bits<'_>,
    version: u32,
) -> Result<i32, Error> {
    let category = table.symbol(bits)?;
    Ok(match category {
        0 => 0,
        16 if version == 0 || version >= 0x0101_0000 => -32768,
        1..=16 => {
            let value = bits.read(u32::from(category))? as i32;
            value - (((value >> (category - 1)) - 1) & ((1 << category) - 1))
        }
        _ => return Err(InvalidRawImage),
    })
}

fn predict(mode: u8, left: i32, above: i32, diagonal: i32) -> i32 {
    match mode {
        1 => left,
        2 => above,
        3 => diagonal,
        4 => left + above - diagonal,
        5 => left + ((above - diagonal) >> 1),
        6 => above + ((left - diagonal) >> 1),
        7 => (left + above) >> 1,
        _ => 0,
    }
}
