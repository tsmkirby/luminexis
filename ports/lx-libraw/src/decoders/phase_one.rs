// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/mediumformat.cpp and
// src/decoders/{load_mfbacks,decoders_libraw}.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::word_bits::WordBits;
use crate::lifecycle::CancelFlag;
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

mod process;
pub(crate) use process::IiqProcessing;

/// Phase One identification strings and sensor temperatures from the IIQ directory.
pub struct PhaseOneMetadata {
    pub software: [u8; 64],
    pub system_type: [u8; 64],
    pub firmware: [u8; 256],
    pub system_model: [u8; 64],
    pub sensor_temperature: f32,
    pub sensor_temperature_2: f32,
}

/// Phase One directory and default-shot sensor raster, including Leaf IIQ.
pub struct Iiq<'a> {
    pub width: usize,
    pub height: usize,
    order: Order,
    format: u32,
    data: &'a [u8],
    rows: Vec<(usize, usize)>,
    key: Option<(u16, u16)>,
    file: &'a [u8],
    entries: &'a [[u8; 16]],
}

impl<'a> Iiq<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let header = data.get(..32).ok_or(UnsupportedFormat)?;
        let base = header
            .windows(4)
            .position(|bytes| matches!(bytes, b"IIII" | b"MMMM"))
            .ok_or(UnsupportedFormat)?;
        let file = &data[base..];
        let order = if file[0] == b'I' {
            Order::Little
        } else {
            Order::Big
        };
        let header = file.get(..12).ok_or(InvalidRawImage)?;
        if order.u32(&header[4..]) >> 8 != 0x526177 {
            return Err(UnsupportedFormat);
        }
        let directory = order.u32(&header[8..]) as usize;
        let (head, entries) = file
            .get(directory..)
            .and_then(|tail| tail.split_first_chunk::<8>())
            .ok_or(InvalidRawImage)?;
        let count = order.u32(head) as usize;
        if count > 8192 {
            return Err(InvalidRawImage);
        }
        let entries = entries.get(..count * 16).ok_or(InvalidRawImage)?;
        let entries = entries.as_chunks::<16>().0;
        let (mut width, mut height, mut format) = (0, 0, 0);
        let (mut offset, mut size, mut strip) = (0, 0, 0);
        let mut key = None;
        for entry in entries {
            let len = order.u32(&entry[8..]) as usize;
            let value = order.u32(&entry[12..]) as usize;
            match order.u32(entry) {
                0x108 => width = value,
                0x109 => height = value,
                0x10e => format = value as u32,
                0x10f => (offset, size) = (value, len),
                0x112 => key = Some((order.u16(&entry[12..]), order.u16(&entry[14..]))),
                0x21c => strip = value,
                _ => {}
            }
        }
        if !(1..=65535).contains(&width) || !(1..=65535).contains(&height) || offset == 0 {
            return Err(InvalidRawImage);
        }
        let data = file.get(offset..).ok_or(InvalidRawImage)?;
        let mut rows = Vec::new();
        if format >= 3 {
            let offsets = file
                .get(strip..)
                .and_then(|tail| tail.get(..height * 4))
                .ok_or(InvalidRawImage)?;
            rows.extend(
                offsets
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|word| (order.u32(word) as usize, data.len())),
            );
            if format == 6 {
                // Some files store row payloads outside their raster order.
                let mut positions: Vec<_> = rows
                    .iter()
                    .enumerate()
                    .map(|(row, &(at, _))| (at, row))
                    .collect();
                positions.push((size, height));
                positions.sort_unstable();
                if positions.last() != Some(&(size, height)) || size > data.len() {
                    return Err(InvalidRawImage);
                }
                for pair in positions.windows(2) {
                    let [(start, row), (end, _)] = *pair else {
                        unreachable!()
                    };
                    // Every eight pixels take at least five bits after the row
                    // header, so a short row cannot claim a large raster.
                    let bits = (end - start) * 8;
                    if end - start > width * 3 + 2 || bits < 16 + width / 8 * 5 {
                        return Err(InvalidRawImage);
                    }
                    rows[row].1 = end;
                }
            }
        }
        Ok(Self {
            width,
            height,
            order,
            format,
            data,
            rows,
            key,
            file,
            entries,
        })
    }

    /// The row stream that Phase One calls IIQ Sv2.
    pub fn is_sv2(&self) -> bool {
        self.format == 6
    }

    pub fn decoder_name(&self) -> &'static str {
        match self.format {
            0..=2 => "phase_one_load_raw()",
            6 => "phase_one_load_raw_s()",
            _ => "phase_one_load_raw_c()",
        }
    }

    pub fn metadata(&self) -> PhaseOneMetadata {
        let mut metadata = PhaseOneMetadata {
            software: [0; 64],
            system_type: [0; 64],
            firmware: [0; 256],
            system_model: [0; 64],
            sensor_temperature: -1000.0,
            sensor_temperature_2: -1000.0,
        };
        for entry in self.entries {
            let tag = self.order.u32(entry);
            let len = self.order.u32(&entry[8..]) as usize;
            let value = self.order.u32(&entry[12..]);
            let bytes = self.file.get(value as usize..).unwrap_or_default();
            match tag {
                0x203 => {
                    let consumed = read_text_field(&mut metadata.software, bytes, len);
                    read_text_field(
                        &mut metadata.system_type,
                        bytes.get(consumed..).unwrap_or_default(),
                        len,
                    );
                }
                0x204 => {
                    read_text_field(&mut metadata.system_type, bytes, len);
                }
                0x211 => metadata.sensor_temperature_2 = f32::from_bits(value),
                0x301 => {
                    let len = bytes.len().min(255);
                    metadata.firmware[..len].copy_from_slice(&bytes[..len]);
                    let model = &metadata.firmware[..63];
                    let model = &model[..model.iter().position(|&byte| byte == 0).unwrap_or(63)];
                    let end = model
                        .windows(7)
                        .position(|text| text == b" camera")
                        .or_else(|| model.iter().position(|&byte| byte == b','))
                        .unwrap_or(model.len());
                    metadata.system_model[..end].copy_from_slice(&model[..end]);
                    metadata.system_model[end] = 0;
                }
                _ => {}
            }
        }
        if let Some(temperature) = self.sensor_temperature() {
            metadata.sensor_temperature = temperature;
        }
        metadata
    }

    fn sensor_temperature(&self) -> Option<f32> {
        // LibRaw falls through from software and system type to the temperature
        // assignment, using the current directory value.
        self.entries
            .iter()
            .rev()
            .find(|entry| matches!(self.order.u32(*entry), 0x203 | 0x204 | 0x210))
            .map(|entry| f32::from_bits(self.order.u32(&entry[12..])))
    }

    pub fn unpack_with_workers(&self, workers: usize) -> Result<Vec<u16>, Error> {
        self.unpack_inner(workers, None)
    }

    pub(crate) fn unpack_inner(
        &self,
        workers: usize,
        cancel: Option<&CancelFlag>,
    ) -> Result<Vec<u16>, Error> {
        if let Some(cancel) = cancel {
            cancel.check()?;
        }
        let count = self.width * self.height;
        if self.format <= 2 {
            let words = self
                .data
                .get(..count * 2)
                .ok_or(InvalidRawImage)?
                .as_chunks::<2>()
                .0;
            let mut pixels: Vec<_> = words.iter().map(|word| self.order.u16(word)).collect();
            if self.format != 0 {
                let (a, b) = self.key.ok_or(InvalidRawImage)?;
                let mask = if self.format == 1 { 0x5555 } else { 0x1354 };
                if !count.is_multiple_of(2) {
                    return Err(InvalidRawImage);
                }
                for pair in pixels.as_chunks_mut::<2>().0 {
                    let left = pair[0] ^ a;
                    let right = pair[1] ^ b;
                    *pair = [
                        (left & mask) | (right & !mask),
                        (right & mask) | (left & !mask),
                    ];
                }
            }
            return Ok(pixels);
        }
        let curve: [u16; 256] = std::array::from_fn(|i| ((i * i) as f32 / 3.969 + 0.5) as u16);
        let mut pixels = vec![0; count];
        let workers = workers.clamp(1, self.height);
        if workers == 1 {
            self.decode_rows(&self.rows, &mut pixels, &curve, cancel)?;
        } else {
            let band = self.height.div_ceil(workers);
            std::thread::scope(|scope| {
                let threads: Vec<_> = self
                    .rows
                    .chunks(band)
                    .zip(pixels.chunks_mut(band * self.width))
                    .map(|(rows, pixels)| {
                        scope.spawn(|| self.decode_rows(rows, pixels, &curve, cancel))
                    })
                    .collect();
                let mut result = Ok(());
                for thread in threads {
                    result = result.and(thread.join().map_err(|_| InvalidRawImage)?);
                }
                result
            })?;
        }
        Ok(pixels)
    }

    fn decode_rows(
        &self,
        rows: &[(usize, usize)],
        pixels: &mut [u16],
        curve: &[u16; 256],
        cancel: Option<&CancelFlag>,
    ) -> Result<(), Error> {
        for (&(start, end), pixels) in rows.iter().zip(pixels.chunks_exact_mut(self.width)) {
            if let Some(cancel) = cancel {
                cancel.check()?;
            }
            let row = self.data.get(start..end).ok_or(InvalidRawImage)?;
            if self.format == 6 {
                decode_s(row, pixels)?;
            } else {
                decode_c(WordBits::new(row, self.order), pixels, self.format, curve)?;
            }
        }
        Ok(())
    }
}

fn read_text_field(field: &mut [u8], bytes: &[u8], length: usize) -> usize {
    let length = length.min(field.len());
    let available = length.min(bytes.len());
    field[..available].copy_from_slice(&bytes[..available]);
    if length != 0 {
        field[length - 1] = 0;
    }
    available
}

fn decode_c(
    mut bits: WordBits<'_>,
    row: &mut [u16],
    format: u32,
    curve: &[u16; 256],
) -> Result<(), Error> {
    const LENGTHS: [u32; 10] = [8, 7, 6, 9, 11, 10, 5, 12, 14, 13];
    let mut lengths = [None; 2];
    let mut prediction = [0i32; 2];
    let tail = row.len() & !7;
    for (x, pixel) in row.iter_mut().enumerate() {
        if x >= tail {
            lengths = [Some(14); 2];
        } else if x % 8 == 0 {
            for length in &mut lengths {
                let mut zeros = 0;
                while zeros < 5 && bits.read(1)? == 0 {
                    zeros += 1;
                }
                if zeros != 0 {
                    *length = Some(LENGTHS[(zeros - 1) * 2 + bits.read(1)? as usize]);
                }
            }
        }
        let len = lengths[x % 2].ok_or(InvalidRawImage)?;
        let pred = &mut prediction[x % 2];
        if len == 14 {
            *pred = bits.read(16)? as i32;
        } else {
            *pred += bits.read(len)? as i32 + 1 - (1 << (len - 1));
        }
        let mut value = u16::try_from(*pred).map_err(|_| InvalidRawImage)?;
        if format == 5 && value < 256 {
            value = curve[usize::from(value)];
        }
        *pixel = if format == 8 { value } else { value << 2 };
    }
    Ok(())
}

fn decode_s(data: &[u8], row: &mut [u16]) -> Result<(), Error> {
    const INDICATOR: [u32; 32] = [
        9, 8, 0, 7, 6, 6, 5, 5, 1, 1, 1, 1, 4, 4, 4, 4, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2,
        2, 2,
    ];
    let mut bits = WordBits::new(data, Order::Little);
    let initial = bits.read(16)? & 7;
    let mut widths = [0u32; 2];
    let mut prediction = [0i32; 2];
    let (blocks, tail) = row.as_chunks_mut::<8>();
    for block in blocks {
        for width in &mut widths {
            let mode = bits.peek(7)?;
            bits.consume(2);
            *width = if mode >= 32 {
                (*width + (mode >> 5))
                    .checked_sub(2)
                    .ok_or(InvalidRawImage)?
            } else {
                let skip = match mode {
                    0..=3 => 5,
                    4..=7 => 4,
                    8..=15 => 3,
                    _ => 2,
                };
                bits.consume(skip);
                INDICATOR[mode as usize]
            };
            if *width > 9 {
                return Err(InvalidRawImage);
            }
        }
        let index = bits.peek(3)?;
        bits.consume(if index < 4 { 3 } else { 1 });
        let extra = if index < 4 { index + 1 } else { 0 };
        for (i, pixel) in block.iter_mut().enumerate() {
            let width = widths[i % 2];
            let pred = &mut prediction[i % 2];
            *pred = if width == 9 {
                bits.read(14)? as i32
            } else {
                // The shipped x86 decoder masks the shift count to five bits.
                let shift = width.wrapping_sub(extra);
                pred.wrapping_add((bits.read(initial + extra)? as i32).wrapping_shl(shift))
                    .wrapping_sub(0xffff >> (17 - initial - width))
            };
            *pixel = (*pred << 2).clamp(0, 65535) as u16;
        }
    }
    for pixel in tail {
        *pixel = (bits.read(14)? << 2) as u16;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Most significant bit first in little-endian words, as Sv2 stores rows.
    #[derive(Default)]
    struct Bits(Vec<bool>);

    impl Bits {
        fn put(&mut self, value: u32, count: u32) {
            self.0
                .extend((0..count).rev().map(|bit| value >> bit & 1 != 0));
        }

        fn finish(mut self) -> Vec<u8> {
            self.0.resize(self.0.len().next_multiple_of(32), false);
            self.0
                .chunks(32)
                .flat_map(|word| {
                    word.iter()
                        .fold(0u32, |word, &bit| word << 1 | u32::from(bit))
                        .to_le_bytes()
                })
                .collect()
        }
    }

    #[test]
    fn sv2_row_decodes_literals_predictions_and_the_tail() {
        let mut bits = Bits::default();
        bits.put(3, 16); // three base bits
        bits.put(0, 7); // even: 14-bit literals
        bits.put(0b00011, 5); // odd: width 4
        bits.put(1, 1); // no extra bits
        for (literal, step) in [(1000, 7), (2000, 7), (3000, 0), (16383, 0)] {
            bits.put(literal, 14);
            bits.put(step, 3);
        }
        bits.put(0b01, 2); // even: 9 + 1 - 2 = 8
        bits.put(0b11, 2); // odd: 4 + 3 - 2 = 5
        bits.put(0b001, 3); // two extra bits
        for step in [0, 31, 16, 16, 15, 0, 31, 31] {
            bits.put(step, 5);
        }
        bits.put(5, 14);
        bits.put(16383, 14);
        let bytes = bits.finish();
        let expected = [
            4000, 196, 8000, 392, 12000, 140, 65532, 0, 61440, 372, 61444, 376, 61192, 0, 65036,
            352, 20, 65532,
        ];
        let mut row = [0; 18];
        decode_s(&bytes, &mut row).unwrap();
        assert_eq!(row, expected);
        for end in 0..bytes.len() {
            assert!(decode_s(&bytes[..end], &mut [0; 18]).is_err());
        }
    }

    const SIDE: usize = 24;

    fn sample(row: usize, col: usize) -> u16 {
        (1000 + row * 10 + col) as u16
    }

    /// A small Sv2 file with its rows stored last to first, a black level, and
    /// a flat field that halves its first 16 x 16 pixels.
    fn sv2_file() -> Vec<u8> {
        let mut raw = Vec::new();
        let mut offsets = [0u32; SIDE];
        for row in (0..SIDE).rev() {
            offsets[row] = raw.len() as u32;
            let mut bits = Bits::default();
            bits.put(0, 16);
            for col in 0..SIDE {
                if col % 8 == 0 {
                    bits.put(0, 14);
                    bits.put(1, 1);
                }
                bits.put(u32::from(sample(row, col)), 14);
            }
            raw.extend(bits.finish());
        }
        let mut correction = b"IIII\x01\0\0\0".to_vec();
        for word in [12u32, 1, 0, 0x410, 16 + 9 * 2, 32] {
            correction.extend(word.to_le_bytes());
        }
        for word in [0u16, 0, 24, 24, 8, 8, 0, 0].into_iter().chain([16384; 9]) {
            correction.extend(word.to_le_bytes());
        }
        let raw_at = 12;
        let offsets_at = raw_at + raw.len();
        let wb_at = offsets_at + SIDE * 4;
        let correction_at = wb_at + 12;
        let directory_at = correction_at + correction.len();
        let side = SIDE as u32;
        let tags: [[u32; 3]; 12] = [
            [0x107, 12, wb_at as u32],
            [0x108, 4, side],
            [0x109, 4, side],
            [0x10a, 4, 0],
            [0x10b, 4, 0],
            [0x10c, 4, side],
            [0x10d, 4, side],
            [0x10e, 4, 6],
            [0x10f, raw.len() as u32, raw_at as u32],
            [0x110, correction.len() as u32, correction_at as u32],
            [0x21c, (SIDE * 4) as u32, offsets_at as u32],
            [0x21d, 4, 1024],
        ];
        let mut file = b"IIII".to_vec();
        file.extend((0x526177u32 << 8).to_le_bytes());
        file.extend((directory_at as u32).to_le_bytes());
        file.extend(raw);
        file.extend(offsets.iter().flat_map(|offset| offset.to_le_bytes()));
        file.extend([1.5f32, 1.0, 1.75].iter().flat_map(|gain| gain.to_le_bytes()));
        file.extend(correction);
        file.extend((tags.len() as u32).to_le_bytes());
        file.extend([0; 4]);
        for [tag, len, value] in tags {
            for word in [tag, 4, len, value] {
                file.extend(word.to_le_bytes());
            }
        }
        file
    }

    #[test]
    fn sv2_file_restores_row_order_and_applies_its_sensor_correction() {
        let file = sv2_file();
        let iiq = Iiq::open(&file).unwrap();
        assert!(iiq.is_sv2());
        assert_eq!(iiq.black(), 1024);
        assert_eq!(iiq.white_balance(), Some([1.5, 1.0, 1.75]));
        for workers in [1, 5] {
            let mut pixels = iiq.unpack_with_workers(workers).unwrap();
            for (at, &pixel) in pixels.iter().enumerate() {
                assert_eq!(pixel, sample(at / SIDE, at % SIDE) << 2);
            }
            iiq.correct_sensor(&mut pixels, workers).unwrap();
            for (at, &pixel) in pixels.iter().enumerate() {
                let (row, col) = (at / SIDE, at % SIDE);
                let level = (sample(row, col) << 2) - 1024;
                let expected = if row < 16 && col < 16 { level / 2 } else { level };
                assert_eq!(pixel, expected, "row {row}, col {col}, {workers} workers");
            }
        }
    }

    #[test]
    fn truncated_or_damaged_sv2_files_return_errors() {
        let file = sv2_file();
        for end in 0..file.len() {
            let result = Iiq::open(&file[..end]).and_then(|iiq| iiq.unpack_with_workers(2));
            assert!(result.is_err(), "accepted a file cut at {end}");
        }
        // Any outcome but a panic is allowed for one damaged byte.
        for at in 0..file.len() {
            let mut damaged = file.clone();
            damaged[at] ^= 0xff;
            if let Ok(iiq) = Iiq::open(&damaged) {
                if let Ok(mut pixels) = iiq.unpack_with_workers(1) {
                    let _ = iiq.correct_sensor(&mut pixels, 1);
                }
            }
        }
    }
}
