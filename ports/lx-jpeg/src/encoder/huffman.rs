// Canonical codes and optimal table construction from jchuff.c.
#[cfg(target_arch = "x86_64")]
mod sse2;
mod standard;

#[cfg(not(target_arch = "x86_64"))]
use crate::marker::ZIGZAG;
use crate::{Block, Error, ErrorKind};

use super::{error, visit_mcu, Component, HuffmanTables, Scan, ScanGeometry, SentTables, Stream};

#[derive(Clone)]
pub(super) struct Table {
    counts: [u8; 16],
    symbols: Vec<u8>,
}

impl Table {
    pub(super) fn standard(index: usize) -> Self {
        let (counts, symbols) = standard::TABLES[index];
        Self {
            counts,
            symbols: symbols.to_vec(),
        }
    }

    pub(super) fn configured(tables: &HuffmanTables<'_>, index: usize) -> Result<Self, Error> {
        let ac = !index.is_multiple_of(2);
        let custom = if ac {
            tables.ac[index / 2]
        } else {
            tables.dc[index / 2]
        };
        let Some(custom) = custom else {
            if index < standard::TABLES.len() {
                return Ok(Self::standard(index));
            }
            return Err(error(ErrorKind::MissingHuffmanTable {
                index: (index / 2) as u8,
            }));
        };
        let invalid = || error(ErrorKind::InvalidHuffmanTable);
        let mut used = [false; 256];
        let mut total = 0;
        let mut codes = 0;
        for (length, &count) in custom.counts.iter().enumerate() {
            total += usize::from(count);
            codes += u32::from(count);
            if codes >= 1 << (length + 1) {
                return Err(invalid());
            }
            codes <<= 1;
        }
        if total != custom.symbols.len() || total > 256 {
            return Err(invalid());
        }
        for &symbol in custom.symbols {
            if (!ac && symbol > 15) || std::mem::replace(&mut used[usize::from(symbol)], true) {
                return Err(invalid());
            }
        }
        Ok(Self {
            counts: custom.counts,
            symbols: custom.symbols.to_vec(),
        })
    }

    pub(super) fn uses_standard(tables: &HuffmanTables<'_>) -> bool {
        tables
            .dc
            .iter()
            .zip(tables.ac)
            .enumerate()
            .all(|(index, (dc, ac))| {
                [*dc, ac].into_iter().enumerate().all(|(class, table)| {
                    table.is_none_or(|table| {
                        standard::TABLES
                            .get(index * 2 + class)
                            .is_some_and(|(counts, symbols)| {
                                table.counts == *counts && table.symbols == *symbols
                            })
                    })
                })
            })
    }

    pub(super) fn optimal(mut frequencies: [u64; 257]) -> Self {
        frequencies[256] = 1;
        let mut lengths = [0u8; 257];
        let mut next = [None; 257];
        loop {
            // For equal frequencies, merge the larger symbol number first.
            let mut smallest = None;
            let mut second = None;
            for (symbol, &frequency) in frequencies.iter().enumerate() {
                if frequency == 0 {
                    continue;
                }
                if smallest.is_none_or(|index| frequency <= frequencies[index]) {
                    second = smallest;
                    smallest = Some(symbol);
                } else if second.is_none_or(|index| frequency <= frequencies[index]) {
                    second = Some(symbol);
                }
            }
            let (Some(mut a), Some(mut b)) = (smallest, second) else {
                break;
            };
            frequencies[a] += frequencies[b];
            frequencies[b] = 0;
            lengths[a] += 1;
            while let Some(index) = next[a] {
                a = index;
                lengths[a] += 1;
            }
            next[a] = Some(b);
            lengths[b] += 1;
            while let Some(index) = next[b] {
                b = index;
                lengths[b] += 1;
            }
        }

        let mut counts = [0u16; 257];
        let mut symbols = Vec::with_capacity(256);
        for (symbol, &length) in lengths.iter().enumerate() {
            if length != 0 {
                counts[usize::from(length)] += 1;
                if symbol != 256 {
                    symbols.push(symbol as u8);
                }
            }
        }
        symbols.sort_by_key(|&symbol| lengths[usize::from(symbol)]);

        // Replace oversize codes with pairs of codes at shorter lengths.
        for length in (17..counts.len()).rev() {
            while counts[length] > 0 {
                let prefix = (1..length - 1).rfind(|&i| counts[i] > 0).unwrap();
                counts[length] -= 2;
                counts[length - 1] += 1;
                counts[prefix] -= 1;
                counts[prefix + 1] += 2;
            }
        }
        // Remove the count assigned to the pseudo-symbol.
        let last = (1..=16).rfind(|&i| counts[i] > 0).unwrap();
        counts[last] -= 1;
        Self {
            counts: std::array::from_fn(|i| counts[i + 1] as u8),
            symbols,
        }
    }

    pub(super) fn codes(&self) -> [(u16, u8); 256] {
        let mut result = [(0, 0); 256];
        let mut symbols = self.symbols.iter();
        let mut code = 0u32;
        for (i, &count) in self.counts.iter().enumerate() {
            for _ in 0..count {
                result[usize::from(*symbols.next().unwrap())] = (code as u16, (i + 1) as u8);
                code += 1;
            }
            code <<= 1;
        }
        result
    }

    pub(super) fn write(&self, output: &mut Stream, index: usize) {
        let mut header = [0; 17];
        header[0] = (((index & 1) << 4) | (index >> 1)) as u8;
        header[1..].copy_from_slice(&self.counts);
        output.segment_parts(0xc4, &header, &self.symbols);
    }
}

pub(super) struct Bits<'a> {
    output: &'a mut Vec<u8>,
    buffer: u64,
    count: u8,
}

impl<'a> Bits<'a> {
    pub(super) fn new(output: &'a mut Stream) -> Self {
        Self {
            output: &mut output.0,
            buffer: 0,
            count: 0,
        }
    }

    pub(super) fn put(&mut self, value: u32, count: u8) {
        if let Some(word) = put_word(&mut self.buffer, &mut self.count, value, count) {
            self.emit_word(word, 8);
        }
    }
    #[inline]
    fn emit_word(&mut self, word: u64, length: usize) {
        let bytes = word.to_be_bytes();
        #[cfg(target_arch = "x86_64")]
        let has_ff = sse2::has_ff(word);
        #[cfg(not(target_arch = "x86_64"))]
        let has_ff = bytes.contains(&0xff);
        let bytes = &bytes[..length];
        if has_ff {
            for &byte in bytes {
                self.output.push(byte);
                if byte == 0xff {
                    self.output.push(0);
                }
            }
        } else {
            self.output.extend_from_slice(bytes);
        }
    }

    pub(super) fn flush(&mut self) {
        let extra = self.count % 8;
        if extra != 0 {
            let pad = 8 - extra;
            self.put((1 << pad) - 1, pad);
        }
        if self.count != 0 {
            self.emit_word(
                self.buffer << (64 - self.count),
                usize::from(self.count / 8),
            );
            self.count = 0;
        }
    }
    pub(super) fn restart(&mut self, index: u8) {
        self.flush();
        self.output.extend_from_slice(&[0xff, 0xd0 | index]);
    }
}

#[inline(always)]
fn put_word(buffer: &mut u64, count: &mut u8, value: u32, size: u8) -> Option<u64> {
    let available = 64 - *count;
    if size < available {
        *buffer = (*buffer << size) | u64::from(value);
        *count += size;
        None
    } else {
        // jchuff-sse2 EMIT_QWORD: flush the leading bits and retain the suffix.
        *count = size - available;
        let word = (*buffer << available) | u64::from(value >> *count);
        *buffer = u64::from(value);
        Some(word)
    }
}

#[cfg(target_arch = "x86_64")]
fn write_block<const MAX_AC_BITS: u8>(
    writer: &mut Bits<'_>,
    block: &Block,
    last_dc: &mut i16,
    [dc, ac]: [usize; 2],
    codes: &[[(u32, u8); 256]; 8],
) -> Result<(), Error> {
    // jchuff.c's BUFSIZE covers up to 64 pairs of 16-bit codes/amplitudes
    // including worst-case byte stuffing. Allow one extra word for carried bits.
    const BLOCK_SPACE: usize = 64 * 8 + 16;
    writer.output.reserve(BLOCK_SPACE);
    let start = writer.output.spare_capacity_mut().as_mut_ptr().cast::<u8>();
    let mut cursor = start;
    let mut buffer = writer.buffer;
    let mut count = writer.count;
    let tables = [&codes[dc * 2], &codes[ac * 2 + 1]];
    block_events::<MAX_AC_BITS>(block, last_dc, [0, 0], &mut |event| {
        let Event { table, code, value } = event;
        let (word, size) = tables[table][usize::from(code)];
        if size == 0 {
            return Err(error(ErrorKind::InvalidHuffmanCode));
        }
        if let Some(word) = put_word(&mut buffer, &mut count, word | value, size) {
            // BLOCK_SPACE covers every write, including the speculative stores.
            unsafe { cursor = sse2::emit_qword(cursor, word) };
        }
        Ok(())
    })?;
    writer.buffer = buffer;
    writer.count = count;
    // All bytes before cursor have been initialized by emit_qword.
    unsafe {
        writer
            .output
            .set_len(writer.output.len() + cursor.offset_from(start) as usize)
    };
    Ok(())
}
struct Event {
    table: usize,
    code: u8,
    value: u32,
}

pub(super) fn sequential<const MAX_AC_BITS: u8>(
    output: &mut Stream,
    components: &[Component],
    geometry: ScanGeometry,
    script: &[Scan<'_>],
    optimize: bool,
    tables: &HuffmanTables<'_>,
    state: &mut SentTables,
) -> Result<(), Error> {
    let mut codes = [[(0, 0); 256]; 8];
    let mut sent = [false; 8];
    let mut last_restart = 0;
    for scan in script {
        let selected = scan.components;
        let (grid, interval) = geometry.for_scan(components, selected);
        let mut frequencies = [[0; 257]; 8];
        if optimize {
            sent.fill(false);
            sequential_events::<MAX_AC_BITS>(components, selected, grid, interval, |event| {
                let Event { table, code, .. } = event;
                frequencies[table][usize::from(code)] += 1;
                Ok(())
            })?;
        }
        for &ci in selected {
            let [dc, ac] = components[ci].huffman;
            for i in [dc * 2, ac * 2 + 1] {
                if sent[i] {
                    continue;
                }
                sent[i] = true;
                let table = if optimize {
                    Table::optimal(frequencies[i])
                } else {
                    state.huffman_table(tables, i)?
                };
                if optimize {
                    state.huffman[i / 2][i % 2] = false;
                }
                state.emit_huffman(output, &table, i);
                // Prepend the Huffman word to an empty amplitude field.
                for (symbol, (word, length)) in table.codes().into_iter().enumerate() {
                    let category = if i % 2 == 0 { symbol } else { symbol & 15 };
                    codes[i][symbol] = if length == 0 {
                        (0, 0)
                    } else {
                        (u32::from(word) << category, length + category as u8)
                    };
                }
                if optimize {
                    state.generated[i] = Some(table);
                }
            }
        }
        if interval != last_restart {
            output.segment(0xdd, &interval.to_be_bytes());
            last_restart = interval;
        }
        let mut data = vec![selected.len() as u8];
        for &ci in selected {
            let component = &components[ci];
            data.extend_from_slice(&[
                component.id,
                ((component.huffman[0] << 4) | component.huffman[1]) as u8,
            ]);
        }
        data.extend_from_slice(&[0, 63, 0]);
        output.segment(0xda, &data);

        let mut writer = Bits::new(output);
        walk_sequential(components, selected, grid, interval, |item| match item {
            McuItem::Restart(number) => {
                writer.restart(number);
                Ok(())
            }
            McuItem::Block(block, last_dc, tables) => {
                #[cfg(target_arch = "x86_64")]
                return write_block::<MAX_AC_BITS>(&mut writer, block, last_dc, tables, &codes);
                #[cfg(not(target_arch = "x86_64"))]
                block_events::<MAX_AC_BITS>(block, last_dc, tables, &mut |event| {
                    let Event { table, code, value } = event;
                    let (code, size) = codes[table][usize::from(code)];
                    if size == 0 {
                        return Err(error(ErrorKind::InvalidHuffmanCode));
                    }
                    writer.put(code | value, size);
                    Ok(())
                })
            }
        })?;
        writer.flush();
    }
    Ok(())
}

fn sequential_events<const MAX_AC_BITS: u8>(
    components: &[Component],
    selected: &[usize],
    grid: [usize; 2],
    interval: u16,
    mut visit: impl FnMut(Event) -> Result<(), Error>,
) -> Result<(), Error> {
    walk_sequential(components, selected, grid, interval, |item| match item {
        McuItem::Restart(_) => Ok(()),
        McuItem::Block(block, last_dc, tables) => {
            block_events::<MAX_AC_BITS>(block, last_dc, tables, &mut visit)
        }
    })
}

enum McuItem<'a> {
    Restart(u8),
    Block(&'a Block, &'a mut i16, [usize; 2]),
}

fn walk_sequential(
    components: &[Component],
    selected: &[usize],
    [columns, rows]: [usize; 2],
    interval: u16,
    mut visit: impl FnMut(McuItem<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut dc = [0i16; super::COMPONENT_INDICES.len()];
    let mut remaining = interval;
    let mut number = 0;
    for my in 0..rows {
        for mx in 0..columns {
            if interval != 0 && remaining == 0 {
                visit(McuItem::Restart(number))?;
                number = (number + 1) & 7;
                dc.fill(0);
                remaining = interval;
            }
            remaining = remaining.saturating_sub(1);
            visit_mcu(components, selected, mx, my, |ci, block| {
                visit(McuItem::Block(block, &mut dc[ci], components[ci].huffman))
            })?;
        }
    }
    Ok(())
}

pub(super) fn amplitude(value: i32) -> (u32, u8) {
    let size = (32 - value.unsigned_abs().leading_zeros()) as u8;
    let bits = (value - i32::from(value < 0)) as u32 & ((1 << size) - 1);
    (bits, size)
}

#[inline]
fn block_events<const MAX_AC_BITS: u8>(
    block: &Block,
    last_dc: &mut i16,
    [dc, ac]: [usize; 2],
    visit: &mut impl FnMut(Event) -> Result<(), Error>,
) -> Result<(), Error> {
    let (value, bits) = amplitude(i32::from(block[0]) - i32::from(*last_dc));
    if bits > MAX_AC_BITS + 1 {
        return Err(error(ErrorKind::InvalidHuffmanCode));
    }
    *last_dc = block[0];
    visit(Event {
        table: dc * 2,
        code: bits,
        value,
    })?;

    let table = ac * 2 + 1;
    let (coefficients, mut nonzero) = prepare_ac(block);
    let mut next = 0;
    while nonzero != 0 {
        let index = nonzero.trailing_zeros() as usize;
        nonzero &= nonzero - 1;
        let mut run = index - next;
        while run >= 16 {
            visit(Event {
                table,
                code: 0xf0,
                value: 0,
            })?;
            run -= 16;
        }
        let adjusted = i32::from(coefficients[index]);
        let magnitude = (adjusted ^ (adjusted >> 31)) as u32;
        let bits = (32 - magnitude.leading_zeros()) as u8;
        let value = adjusted as u32 & ((1 << bits) - 1);
        if bits > MAX_AC_BITS {
            return Err(error(ErrorKind::InvalidHuffmanCode));
        }
        visit(Event {
            table,
            code: ((run as u8) << 4) | bits,
            value,
        })?;
        next = index + 1;
    }
    if next != 63 {
        visit(Event {
            table,
            code: 0,
            value: 0,
        })?;
    }
    Ok(())
}

#[cfg(target_arch = "x86_64")]
use sse2::prepare_ac;

#[cfg(not(target_arch = "x86_64"))]
fn prepare_ac(block: &Block) -> ([i16; 64], u64) {
    let mut values = [0; 64];
    let mut mask = 0;
    for (index, &position) in ZIGZAG[1..].iter().enumerate() {
        let coefficient = block[position];
        values[index] = coefficient.wrapping_sub(i16::from(coefficient < 0));
        mask |= u64::from(coefficient != 0) << index;
    }
    (values, mask)
}
