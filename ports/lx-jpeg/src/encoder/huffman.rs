// Canonical codes and optimal table construction from jchuff.c.
#[cfg(target_arch = "x86_64")]
mod sse2;
pub(crate) mod standard;

use crate::marker::ZIGZAG;
use crate::{Block, Error, ErrorKind};
use std::{ops::Range, sync::Mutex};

use super::{error, visit_mcu, Component, HuffmanTables, RunStrips, Scan, ScanGeometry, SentTables, Stream};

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
    /// Write the whole bytes and return the bits after them, fewer than eight.
    fn finish_part(mut self) -> (u8, u8) {
        let tail = self.count % 8;
        if self.count >= 8 {
            self.emit_word(self.buffer << (64 - self.count), usize::from(self.count / 8));
        }
        ((self.buffer & ((1 << tail) - 1)) as u8, tail)
    }

    pub(super) fn restart(&mut self, index: u8) {
        self.flush();
        self.output.extend_from_slice(&[0xff, 0xd0 | index]);
    }
}

/// Whole stuffed bytes of one piece of a scan, and the bits that follow them. The
/// first byte leaves room for the last bits of the previous piece.
struct Part {
    bytes: Vec<u8>,
    tail: (u8, u8),
}

/// Append consecutive pieces as if one writer had made them.
fn join(output: &mut Vec<u8>, parts: Vec<Part>) -> Result<(), Error> {
    output.reserve(parts.iter().map(|part| part.bytes.len() + 1).sum());
    let push = |output: &mut Vec<u8>, byte: u8| {
        output.push(byte);
        if byte == 0xff {
            output.push(0);
        }
    };
    let (mut bits, mut count) = (0, 0);
    for part in parts {
        let (&first, rest) = part.bytes.split_first().ok_or_else(|| error(ErrorKind::ResourceLimit))?;
        if count == 0 {
            output.extend_from_slice(&part.bytes);
        } else {
            // The leading bits of `first` are zero, so it was not stuffed.
            push(output, bits << (8 - count) | first);
            output.extend_from_slice(rest);
        }
        (bits, count) = part.tail;
    }
    if count != 0 {
        push(output, bits << (8 - count) | ((1 << (8 - count)) - 1));
    }
    Ok(())
}

/// MCUs in one piece of a scan that is coded on several threads.
const PART_MCUS: usize = 4096;

/// Run `job` for every index and collect the results in order.
fn collect<T: Send>(
    run: RunStrips<'_>, count: usize, job: impl Fn(usize) -> Result<T, Error> + Sync,
) -> Result<Vec<T>, Error> {
    let slots: Vec<Mutex<Option<Result<T, Error>>>> = (0..count).map(|_| Mutex::new(None)).collect();
    run(count, &|index| {
        let result = job(index);
        *slots[index].lock().unwrap() = Some(result);
    });
    slots.into_iter()
        .map(|slot| slot.into_inner().unwrap().unwrap_or_else(|| Err(error(ErrorKind::ResourceLimit))))
        .collect()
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

// jchuff.c's BUFSIZE covers 64 code/amplitude pairs, each of at most
// 32 bits, doubled for stuffing. Allow extra space for carry and stores.
const BLOCK_SPACE: usize = 64 * 8 + 16;

type Codes = [(u32, u32); 256];

#[derive(Clone, Copy)]
struct BlockWriter {
    cursor: *mut u8,
    buffer: u64,
    free: i32,
}

impl BlockWriter {
    #[inline(always)]
    fn put<const SIMD: bool>(&mut self, value: u32, size: u32) {
        self.free -= size as i32;
        if self.free < 0 {
            let word = (self.buffer << (size as i32 + self.free)) | u64::from(value >> -self.free);
            // The scan writer reserves BLOCK_SPACE before starting this block.
            unsafe {
                #[cfg(target_arch = "x86_64")]
                if SIMD {
                    self.cursor = sse2::emit_qword(self.cursor, word);
                } else {
                    self.cursor = emit_scalar_word(self.cursor, word);
                }
                #[cfg(not(target_arch = "x86_64"))]
                {
                    self.cursor = emit_scalar_word(self.cursor, word);
                }
            }
            self.free += 64;
            self.buffer = u64::from(value);
        } else {
            self.buffer = (self.buffer << size) | u64::from(value);
        }
    }
}

#[inline(always)]
unsafe fn emit_scalar_word(output: *mut u8, word: u64) -> *mut u8 {
    // jchuff.c FLUSH: detect any byte equal to 0xff before stuffing.
    if word & 0x8080808080808080 & !word.wrapping_add(0x0101010101010101) != 0 {
        unsafe { stuff_word(output, word) }
    } else {
        unsafe {
            output.cast::<u64>().write_unaligned(word.to_be());
            output.add(8)
        }
    }
}

#[inline(always)]
unsafe fn stuff_word(mut output: *mut u8, word: u64) -> *mut u8 {
    for byte in word.to_be_bytes() {
        // A following byte overwrites a speculative zero when byte != 0xff.
        unsafe {
            output.cast::<[u8; 2]>().write([byte, 0]);
            output = output.add(1 + usize::from(byte == 0xff));
        }
    }
    output
}

#[inline]
fn write_block<const MAX_AC_BITS: u8>(
    writer: &mut Bits<'_>,
    block: &Block,
    last_dc: &mut i16,
    [dc, ac]: [&Codes; 2],
    #[cfg(target_arch = "x86_64")] simd: Option<sse2::EncodeBlock>,
) -> Result<(), Error> {
    writer.output.reserve(BLOCK_SPACE);
    // The reservation above covers every store for this block.
    unsafe {
        write_block_in_space::<MAX_AC_BITS>(
            writer,
            block,
            last_dc,
            [dc, ac],
            #[cfg(target_arch = "x86_64")]
            simd,
        )
    }
}

/// The caller must reserve BLOCK_SPACE bytes after the current output length.
#[inline]
unsafe fn write_block_in_space<const MAX_AC_BITS: u8>(
    writer: &mut Bits<'_>,
    block: &Block,
    last_dc: &mut i16,
    [dc, ac]: [&Codes; 2],
    #[cfg(target_arch = "x86_64")] simd: Option<sse2::EncodeBlock>,
) -> Result<(), Error> {
    debug_assert!(writer.output.capacity() - writer.output.len() >= BLOCK_SPACE);
    let start = writer.output.spare_capacity_mut().as_mut_ptr().cast::<u8>();
    let mut bits = BlockWriter {
        cursor: start,
        buffer: writer.buffer,
        free: 64 - i32::from(writer.count),
    };
    #[cfg(target_arch = "x86_64")]
    let encoded = simd.is_some_and(|encode| {
        let diff = i32::from(block[0]) - i32::from(*last_dc);
        // The selected entry point's CPU features were checked during scan setup.
        unsafe { encode(&mut bits, block, diff, dc, ac) }
    });
    #[cfg(not(target_arch = "x86_64"))]
    let encoded = false;
    if !encoded {
        block_events::<MAX_AC_BITS>(block, last_dc, [0, 0], &mut |event| {
            let (code, size) = [dc, ac][event.table][usize::from(event.code)];
            bits.put::<false>(code | event.value, size);
            Ok(())
        })?;
    }
    *last_dc = block[0];

    // Both writers can leave a word exactly full. Normalize it before using
    // Bits::put/flush (which carry at most 63 bits after each insertion).
    if bits.free == 0 {
        unsafe { bits.cursor = emit_scalar_word(bits.cursor, bits.buffer) };
        bits.free = 64;
    }
    writer.buffer = bits.buffer;
    writer.count = (64 - bits.free) as u8;
    // Exactly the bytes before cursor have been initialized.
    unsafe {
        writer
            .output
            .set_len(writer.output.len() + bits.cursor.offset_from(start) as usize)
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
    run: Option<RunStrips<'_>>,
) -> Result<(), Error> {
    let mut codes = [[(0, 0); 256]; 8];
    let mut sent = [false; 8];
    let mut complete = [false; 8];
    #[cfg(target_arch = "x86_64")]
    let simd = (MAX_AC_BITS == 10).then(sse2::dispatch);
    let mut last_restart = 0;
    for scan in script {
        let selected = scan.components;
        let (grid, interval) = geometry.for_scan(components, selected);
        let mut frequencies = [[0u64; 257]; 8];
        // With gathered statistics the length of every piece is known before it
        // is coded, and so is the bit within a byte at which it starts.
        let pieces = (grid[0] * grid[1] / PART_MCUS).min(grid[1]);
        let split = run.filter(|_| optimize && interval == 0 && pieces > 1);
        let rows = |piece: usize| grid[1] * piece / pieces..grid[1] * (piece + 1) / pieces;
        let mut counted = Vec::new();
        if let Some(run) = split {
            sent.fill(false);
            counted = collect(run, pieces, |piece| {
                let mut frequencies = [[0u64; 257]; 8];
                sequential_events::<MAX_AC_BITS>(components, selected, grid[0], rows(piece), interval, |event| {
                    frequencies[event.table][usize::from(event.code)] += 1;
                    Ok(())
                })?;
                Ok(frequencies)
            })?;
            for piece in &counted {
                for (total, part) in frequencies.as_flattened_mut().iter_mut().zip(piece.as_flattened()) {
                    *total += part;
                }
            }
        } else if optimize {
            sent.fill(false);
            sequential_events::<MAX_AC_BITS>(components, selected, grid[0], 0..grid[1], interval, |event| {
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
                codes[i] = combined_codes(&table, i);
                // Count gathering already proved coverage for generated tables.
                // Otherwise check for every category the writer could produce.
                complete[i] = optimize
                    || if i % 2 == 0 {
                        codes[i][..=usize::from(MAX_AC_BITS + 1)]
                            .iter()
                            .all(|&(_, size)| size != 0)
                    } else {
                        codes[i][0].1 != 0
                            && codes[i][0xf0].1 != 0
                            && (0..16).all(|run| {
                                codes[i][run * 16 + 1..=run * 16 + usize::from(MAX_AC_BITS)]
                                    .iter()
                                    .all(|&(_, size)| size != 0)
                            })
                    };
                if optimize {
                    state.generated[i] = Some(table);
                }
            }
        }
        // A structurally valid custom table can omit a symbol. Verify sparse
        // tables against this scan once, before the unchecked writing pass.
        if selected.iter().any(|&ci| {
            let [dc, ac] = components[ci].huffman;
            !complete[dc * 2] || !complete[ac * 2 + 1]
        }) {
            sequential_events::<MAX_AC_BITS>(components, selected, grid[0], 0..grid[1], interval, |event| {
                if codes[event.table][usize::from(event.code)].1 == 0 {
                    return Err(error(ErrorKind::InvalidHuffmanCode));
                }
                Ok(())
            })?;
        }
        if interval != last_restart {
            output.segment(0xdd, &interval.to_be_bytes());
            last_restart = interval;
        }
        scan_header(output, components, selected);

        if let Some(run) = split {
            let mut starts = Vec::with_capacity(pieces);
            let mut end = 0u64;
            for piece in &counted {
                let bits: u64 = piece.iter().zip(&codes).flat_map(|(counts, codes)| counts.iter().zip(codes))
                    .map(|(&count, &(_, size))| count * u64::from(size)).sum();
                starts.push((end, bits));
                end += bits;
            }
            drop(counted);
            let parts = collect(run, pieces, |piece| {
                let (start, bits) = starts[piece];
                // Stuffing rarely adds more than one byte in 128.
                let mut part = Stream(Vec::with_capacity((bits / 8 + bits / 1024) as usize + 2 * BLOCK_SPACE));
                let mut writer = Bits::new(&mut part);
                writer.count = (start % 8) as u8;
                walk_sequential(components, selected, grid[0], rows(piece), interval, |item| match item {
                    McuItem::Restart(_) => Ok(()),
                    McuItem::Block(block, last_dc, [dc, ac]) => write_block::<MAX_AC_BITS>(
                        &mut writer,
                        block,
                        last_dc,
                        [&codes[dc * 2], &codes[ac * 2 + 1]],
                        #[cfg(target_arch = "x86_64")]
                        simd,
                    ),
                })?;
                let tail = writer.finish_part();
                debug_assert_eq!(u64::from(tail.1), (start + bits) % 8);
                Ok(Part { bytes: part.0, tail })
            })?;
            join(&mut output.0, parts)?;
            continue;
        }

        let mut writer = Bits::new(output);
        walk_sequential(components, selected, grid[0], 0..grid[1], interval, |item| match item {
            McuItem::Restart(number) => {
                writer.restart(number);
                Ok(())
            }
            McuItem::Block(block, last_dc, [dc, ac]) => {
                let dc = dc * 2;
                let ac = ac * 2 + 1;
                write_block::<MAX_AC_BITS>(
                    &mut writer,
                    block,
                    last_dc,
                    [&codes[dc], &codes[ac]],
                    #[cfg(target_arch = "x86_64")]
                    simd,
                )
            }
        })?;
        writer.flush();
    }
    Ok(())
}

fn combined_codes(table: &Table, index: usize) -> Codes {
    let mut codes = [(0, 0); 256];
    // Prepend the Huffman word to an empty amplitude field.
    for (symbol, (word, length)) in table.codes().into_iter().enumerate() {
        let category = if index.is_multiple_of(2) { symbol } else { symbol & 15 };
        if length != 0 {
            codes[symbol] = (u32::from(word) << category, u32::from(length) + category as u32);
        }
    }
    codes
}

fn scan_header(output: &mut Stream, components: &[Component], selected: &[usize]) {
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
}

// jccoefct's single-pass controller writes one iMCU row before reusing
// its coefficient storage. Standard tables cover the sequential 8-bit scan.
#[cfg(target_arch = "x86_64")]
pub(super) fn sequential_rgb420<'a>(
    output: &mut Stream,
    components: &mut [Component],
    state: &mut SentTables,
    rows: impl Iterator<Item = &'a [u8]>,
    strip: &mut super::samples::Rgb420Strip,
) -> Result<(), Error> {
    let selected = [0, 1, 2];
    let codes: [Codes; 4] = std::array::from_fn(|index| {
        let table = Table::standard(index);
        state.emit_huffman(output, &table, index);
        combined_codes(&table, index)
    });
    scan_header(output, components, &selected);

    let mut writer = Bits::new(output);
    let mut predictors = [0; 3];
    let simd = Some(sse2::dispatch());
    let columns = components[1].width;
    for pixels in rows {
        for component in &mut *components {
            component.blocks.clear();
        }
        strip.append_blocks(pixels, components);
        for component in &mut *components {
            component.height = component.blocks.len() / component.width;
        }
        #[cfg(feature = "stage-profile")]
        let _stage_timer = crate::profile::Timer::start(crate::profile::Stage::Entropy);
        let [y, cb, cr] = components else { unreachable!() };
        let mut first_edge = 0;
        if y.height == 2 {
            let (upper, lower) = y.blocks.split_at(y.width);
            let upper = upper.as_chunks::<2>().0;
            let lower = lower.as_chunks::<2>().0;
            let [y_dc, cb_dc, cr_dc] = &mut predictors;
            for (((upper, lower), cb), cr) in upper.iter().zip(lower).zip(&cb.blocks).zip(&cr.blocks) {
                writer.output.reserve(6 * BLOCK_SPACE);
                // The six blocks share one reservation and are written in scan order.
                unsafe {
                    for block in upper.iter().chain(lower) {
                        write_block_in_space::<10>(&mut writer, block, y_dc, [&codes[0], &codes[1]], simd)?;
                    }
                    write_block_in_space::<10>(&mut writer, cb, cb_dc, [&codes[2], &codes[3]], simd)?;
                    write_block_in_space::<10>(&mut writer, cr, cr_dc, [&codes[2], &codes[3]], simd)?;
                }
            }
            first_edge = upper.len();
        }
        for x in first_edge..columns {
            visit_mcu(components, &selected, x, 0, |ci, block| {
                let dc = components[ci].huffman[0] * 2;
                let ac = components[ci].huffman[1] * 2 + 1;
                write_block::<10>(&mut writer, block, &mut predictors[ci], [&codes[dc], &codes[ac]], simd)
            })?;
        }
    }
    writer.flush();
    Ok(())
}

fn sequential_events<const MAX_AC_BITS: u8>(
    components: &[Component],
    selected: &[usize],
    columns: usize,
    rows: Range<usize>,
    interval: u16,
    mut visit: impl FnMut(Event) -> Result<(), Error>,
) -> Result<(), Error> {
    walk_sequential(components, selected, columns, rows, interval, |item| match item {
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

/// Visit some MCU rows of a scan. Rows after the first take their DC predictors
/// from the MCU before them, which is only right without restart intervals.
fn walk_sequential(
    components: &[Component],
    selected: &[usize],
    columns: usize,
    rows: Range<usize>,
    interval: u16,
    mut visit: impl FnMut(McuItem<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut dc = [0i16; super::COMPONENT_INDICES.len()];
    if rows.start != 0 {
        visit_mcu(components, selected, columns - 1, rows.start - 1, |ci, block| {
            dc[ci] = block[0];
            Ok(())
        })?;
    }
    let mut remaining = interval;
    let mut number = 0;
    for my in rows {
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
    let mut run = 0;
    for &position in &ZIGZAG[1..] {
        let coefficient = block[position];
        if coefficient == 0 {
            run += 16;
            continue;
        }
        let (value, bits) = amplitude(i32::from(coefficient));
        while run >= 16 * 16 {
            visit(Event {
                table,
                code: 0xf0,
                value: 0,
            })?;
            run -= 16 * 16;
        }
        if bits > MAX_AC_BITS {
            return Err(error(ErrorKind::InvalidHuffmanCode));
        }
        visit(Event {
            table,
            code: (run as u8) | bits,
            value,
        })?;
        run = 0;
    }
    if run != 0 {
        visit(Event {
            table,
            code: 0,
            value: 0,
        })?;
    }
    Ok(())
}

#[test]
fn pieces_join_like_one_writer() {
    // Runs of ones make stuffed bytes on both sides of the seams.
    let codes: Vec<(u32, u8)> = (0u32..600).map(|i| {
        let size = (i * 7 % 16 + 1) as u8;
        let value = if i % 5 < 3 { u32::MAX } else { i.wrapping_mul(0x9e37_79b1) };
        (value & ((1 << size) - 1), size)
    }).collect();
    let mut whole = Stream(Vec::new());
    let mut writer = Bits::new(&mut whole);
    for &(value, size) in &codes { writer.put(value, size); }
    writer.flush();
    for step in [7, 40, 41, 97, 599] {
        let mut start = 0u64;
        let parts = codes.chunks(step).map(|codes| {
            let mut part = Stream(Vec::new());
            let mut writer = Bits::new(&mut part);
            writer.count = (start % 8) as u8;
            for &(value, size) in codes {
                writer.put(value, size);
                start += u64::from(size);
            }
            let tail = writer.finish_part();
            assert_eq!(u64::from(tail.1), start % 8);
            Part { bytes: part.0, tail }
        }).filter(|part| !part.bytes.is_empty()).collect::<Vec<_>>();
        let mut joined = Vec::new();
        join(&mut joined, parts).unwrap();
        assert!(joined == whole.0, "{step} codes in a piece");
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;

    #[test]
    fn block_writers_match_for_sparse_and_dense_coefficients() {
        let [dc, ac] = [0, 1].map(|slot| {
            let codes = Table::standard(slot).codes();
            std::array::from_fn(|symbol| {
                let (code, length) = codes[symbol];
                if length == 0 {
                    return (0, 0);
                }
                let size = if slot == 0 { symbol } else { symbol & 15 };
                (u32::from(code) << size, u32::from(length) + size as u32)
            })
        });
        let encode = |block_writer| {
            let mut output = Stream(Vec::new());
            let mut bits = Bits::new(&mut output);
            let mut predictor = 0;
            for index in 0usize..128 {
                let mut block = [0; 64];
                block[0] = if index.is_multiple_of(2) { -1024 } else { 1023 };
                block[ZIGZAG[1 + index % 63]] = if index.is_multiple_of(2) { -1023 } else { 1023 };
                if index.is_multiple_of(3) {
                    for (i, coefficient) in block[1..].iter_mut().enumerate() {
                        *coefficient = (index * 67 + i * 43) as i16 % 2047 - 1023;
                    }
                }
                write_block::<10>(&mut bits, &block, &mut predictor, [&dc, &ac], block_writer)
                    .unwrap();
                if index.is_multiple_of(7) {
                    bits.restart((index / 7) as u8 & 7);
                    predictor = 0;
                }
            }
            bits.flush();
            output.0
        };
        assert_eq!(encode(None), encode(Some(sse2::dispatch())));
    }
}
