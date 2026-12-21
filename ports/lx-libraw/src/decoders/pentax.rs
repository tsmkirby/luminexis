// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw TIFF dispatch, Pentax maker notes and decoders_dcraw.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::tiff::{image_directories, Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

mod process;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoder {
    Packed,
    Unpacked,
    Compressed,
}

impl Decoder {
    pub fn libraw_name(self) -> &'static str {
        match self {
            Self::Packed => "packed_load_raw()",
            Self::Unpacked => "unpacked_load_raw()",
            Self::Compressed => "pentax_load_raw()",
        }
    }
}

/// Default-shot Pentax PEF sensor decoding.
pub struct Pef<'a> {
    pub width: usize,
    pub height: usize,
    pub decoder: Decoder,
    payload: &'a [u8],
    order: Order,
    precision: usize,
    table: Option<[u16; 4096]>,
    data: &'a [u8],
    root: Vec<TiffTag<'a>>,
    raw_tags: Vec<TiffTag<'a>>,
}

fn tag<'a>(tags: &[TiffTag<'a>], id: u16) -> Option<TiffTag<'a>> {
    tags.iter().rev().find(|entry| entry.id == id).copied()
}

impl<'a> Pef<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let (order, first) = TiffDirectory::header(data)?;
        let directories = image_directories(data, order, first)?;
        let mut root = None;
        let mut best_precision = 0;
        let mut rank = 0u32;
        let mut selected = None;
        for directory in &directories {
            let tags = directory.tags().collect::<Result<Vec<_>, _>>()?;
            let number = |id| tag(&tags, id)?.unsigned(0);
            if root.is_none() {
                let make = tag(&tags, 271).ok_or(UnsupportedFormat)?.bytes;
                let model = tag(&tags, 272).ok_or(UnsupportedFormat)?.bytes;
                let pentax = make
                    .get(..6)
                    .is_some_and(|s| s.eq_ignore_ascii_case(b"PENTAX"));
                let samsung = make
                    .get(..7)
                    .is_some_and(|s| s.eq_ignore_ascii_case(b"SAMSUNG"))
                    && (model.starts_with(b"GX-1L") || model.starts_with(b"GX-1S"));
                if !pentax && !samsung {
                    return Err(UnsupportedFormat);
                }
                root = Some(tags.clone());
            }
            if tag(&tags, 50706).is_some() {
                return Err(UnsupportedFormat);
            }
            let width = number(256).unwrap_or(0);
            let height = number(257).unwrap_or(0);
            let precision = number(258).unwrap_or(0);
            let compression = number(259).unwrap_or(0);
            let samples = number(277)
                .or_else(|| tag(&tags, 258).map(|entry| entry.count & 7))
                .unwrap_or(0);
            if !(1..=65535).contains(&width)
                || !(1..=65535).contains(&height)
                || precision > 32
                || samples > 12
                || (compression == 6 && samples == 3)
            {
                continue;
            }
            let pixels = (width * height) as u32;
            let candidate = if best_precision == 0 {
                pixels
            } else {
                pixels.wrapping_mul(precision as u32)
            };
            if candidate > rank {
                best_precision = precision;
                rank = pixels.wrapping_mul((precision as u32).max(1));
                selected = Some((width, height, precision, compression, samples, tags));
            }
        }
        let (width, height, precision, compression, samples, tags) =
            selected.ok_or(UnsupportedFormat)?;
        if samples != 1
            || !(22..=64000).contains(&width)
            || !(22..=64000).contains(&height)
            || (width as u64 * height as u64 * 2) > 2048 * 1024 * 1024
        {
            return Err(UnsupportedFormat);
        }
        let root = root.ok_or(UnsupportedFormat)?;
        let ist_d = tag(&root, 272).is_some_and(|entry| {
            let model = entry
                .bytes
                .split(|&byte| byte == 0)
                .next()
                .unwrap_or_default()
                .trim_ascii_end();
            matches!(model, b"PENTAX *ist D" | b"*ist D")
        });
        let decoder = match (compression, precision) {
            (65535, 12 | 14) => Decoder::Compressed,
            (0 | 1 | 32773, 12) if ist_d => Decoder::Unpacked,
            (0 | 1 | 32773, 12) if width.is_multiple_of(2) => Decoder::Packed,
            (0 | 1 | 32773, 14 | 16) => Decoder::Unpacked,
            _ => return Err(UnsupportedFormat),
        };
        let offset = tag(&tags, 273)
            .and_then(|entry| entry.unsigned(0))
            .ok_or(InvalidRawImage)?;
        let payload = data.get(offset..).ok_or(InvalidRawImage)?;
        let table = if decoder == Decoder::Compressed {
            Some(read_table(data, order, &root)?)
        } else {
            None
        };
        Ok(Self {
            width,
            height,
            decoder,
            payload,
            order,
            precision,
            table,
            data,
            root,
            raw_tags: tags,
        })
    }

    pub fn unpack(&self) -> Result<Vec<u16>, Error> {
        let count = self.width * self.height;
        match self.decoder {
            Decoder::Packed => super::packed_msb12(self.payload, count),
            Decoder::Unpacked => Ok(self
                .payload
                .get(..count * 2)
                .ok_or(InvalidRawImage)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|word| self.order.u16(word))
                .collect()),
            Decoder::Compressed => self.unpack_compressed(),
        }
    }

    fn unpack_compressed(&self) -> Result<Vec<u16>, Error> {
        let table = self.table.as_ref().ok_or(InvalidRawImage)?;
        let mut scan = Bits {
            data: self.payload,
            buffer: 0,
            available: 0,
        };
        let mut out = Vec::with_capacity(self.width * self.height);
        let mut vertical = [[0u16; 2]; 2];
        for row in 0..self.height {
            let mut horizontal = vertical[row & 1];
            for col in 0..self.width {
                let key = scan.peek(12);
                let len = u32::from(table[key] >> 8);
                let category = u32::from(table[key] & 255);
                if len == 0 || len > scan.available {
                    return Err(InvalidRawImage);
                }
                scan.available -= len;
                let diff = if category == 0 {
                    0
                } else {
                    let value = scan.peek(category) as i32;
                    if scan.available < category {
                        return Err(InvalidRawImage);
                    }
                    scan.available -= category;
                    if value < (1 << (category - 1)) {
                        value + 1 - (1 << category)
                    } else {
                        value
                    }
                };
                let value = horizontal[col & 1].wrapping_add(diff as u16);
                if value >> self.precision != 0 {
                    return Err(InvalidRawImage);
                }
                horizontal[col & 1] = value;
                if col < 2 {
                    vertical[row & 1][col] = value;
                }
                out.push(value);
            }
        }
        Ok(out)
    }
}

fn read_table(data: &[u8], order: Order, root: &[TiffTag<'_>]) -> Result<[u16; 4096], Error> {
    let dirs = maker_note(data, order, root)?
        .tags()
        .collect::<Result<Vec<_>, _>>()?;
    let lut = tag(&dirs, 0x220).ok_or(InvalidRawImage)?.bytes;
    let depth = (usize::from(order.u16(lut.get(..2).ok_or(InvalidRawImage)?)) + 12) & 15;
    let codes = lut
        .get(14..14 + 2 * depth)
        .ok_or(InvalidRawImage)?
        .as_chunks::<2>()
        .0;
    let lengths = lut
        .get(14 + 2 * depth..14 + 3 * depth)
        .ok_or(InvalidRawImage)?;
    let mut table = [0; 4096];
    for (category, (&length, code)) in lengths.iter().zip(codes).enumerate() {
        if !(1..=12).contains(&length) {
            return Err(InvalidRawImage);
        }
        let start = usize::from(order.u16(code));
        let end = (start + (4096 >> length) - 1) & 4095;
        if start <= end {
            table[start..=end].fill(u16::from(length) << 8 | category as u16);
        }
    }
    Ok(table)
}

fn maker_note<'a>(
    data: &'a [u8],
    order: Order,
    root: &[TiffTag<'a>],
) -> Result<TiffDirectory<'a>, Error> {
    if let Some(note) = tag(root, 50740) {
        let start = if note.bytes.starts_with(b"PENTAX \0") {
            Some(8)
        } else if note.bytes.starts_with(b"RICOH\0") {
            Some(6)
        } else {
            None
        };
        if let Some(start) = start {
            let order = match note.bytes.get(start..start + 2) {
                Some(b"II") => Order::Little,
                Some(b"MM") => Order::Big,
                _ => return Err(InvalidRawImage),
            };
            return Ok(TiffDirectory::at(note.bytes, order, start + 2)?.0);
        }
    }
    let exif = tag(root, 34665)
        .and_then(|entry| entry.unsigned(0))
        .ok_or(InvalidRawImage)?;
    let exif = TiffDirectory::at(data, order, exif)?
        .0
        .tags()
        .collect::<Result<Vec<_>, _>>()?;
    let note = tag(&exif, 37500).ok_or(InvalidRawImage)?;
    let offset = note.offset.ok_or(InvalidRawImage)?;
    let (base, first) = if note.bytes.starts_with(b"PENTAX \0") {
        (&data[offset..], 10)
    } else if note.bytes.starts_with(b"AOC\0") {
        (data, offset + 6)
    } else {
        return Err(UnsupportedFormat);
    };
    let note_order = match base.get(first - 2..first) {
        Some(b"II") => Order::Little,
        Some(b"MM") => Order::Big,
        _ => order,
    };
    Ok(TiffDirectory::at(base, note_order, first)?.0)
}

/// Selected Pentax maker-note fields as reported at open.
#[derive(Debug)]
pub struct PentaxMakerNotes {
    pub quality: u16,
    pub focus_mode: u16,
    pub focus_position: u16,
    pub af_point: u16,
    pub af_area: u16,
    pub af_mask: u32,
    pub af_mask_version: u8,
    pub af_adjustment: i16,
    pub drive: [u8; 4],
    pub dynamic_range_expansion: [u8; 4],
    pub metering_mode: u16,
    pub image_stabilization: u8,
    pub color_space: u8,
    pub camera_temperature: f32,
    pub current_aperture: f32,
    pub current_focal_length: f32,
    pub lens: PentaxLens,
    pub secondary_focus_mode: u16,
    pub secondary_af_point: u16,
    pub af_point_mode: u8,
    pub multi_exposure: u8,
    pub af_info: Vec<PentaxAfInfo>,
    pub white_balance: [[i32; 4]; 256],
    pub white_balance_temperatures: [[f32; 5]; 64],
}

#[derive(Debug)]
pub struct PentaxLens {
    pub id: u64,
    pub maximum_aperture_at_current_focal_length: f32,
    pub minimum_aperture_at_current_focal_length: f32,
    pub minimum_aperture_at_minimum_focal_length: f32,
    pub f_stops: f32,
    pub minimum_focus_distance: f32,
    pub focus_range_index: f32,
}

impl Default for PentaxLens {
    fn default() -> Self {
        Self {
            id: u64::MAX,
            maximum_aperture_at_current_focal_length: 0.,
            minimum_aperture_at_current_focal_length: 0.,
            minimum_aperture_at_minimum_focal_length: 0.,
            f_stops: 0.,
            minimum_focus_distance: 0.,
            focus_range_index: 0.,
        }
    }
}

#[derive(Debug)]
pub struct PentaxAfInfo {
    pub tag: u16,
    pub little_endian: bool,
    pub bytes: Vec<u8>,
}

const WB_PRESETS: [usize; 9] = [1, 11, 10, 3, 12, 13, 14, 4, 16];

pub(super) fn camera_id(data: &[u8], order: Order, root: &[TiffTag<'_>]) -> Option<u32> {
    maker_note(data, order, root)
        .ok()?
        .tags()
        .filter_map(Result::ok)
        .find(|tag| tag.id == 5)?
        .long(0)
}

impl PentaxMakerNotes {
    pub fn read(data: &[u8]) -> Result<Self, Error> {
        let (order, first) = TiffDirectory::header(data)?;
        let root = TiffDirectory::at(data, order, first)?
            .0
            .tags()
            .collect::<Result<Vec<_>, _>>()?;
        let make = tag(&root, 271).ok_or(UnsupportedFormat)?.bytes;
        let mut note = Self {
            quality: 0,
            focus_mode: u16::MAX,
            focus_position: 0,
            af_point: 0,
            af_area: u16::MAX,
            af_mask: u32::MAX,
            af_mask_version: 0,
            af_adjustment: 0,
            drive: [0; 4],
            dynamic_range_expansion: [0; 4],
            metering_mode: u16::MAX,
            image_stabilization: u8::MAX,
            color_space: 0,
            camera_temperature: -1000.,
            current_aperture: 0.,
            current_focal_length: 0.,
            lens: PentaxLens::default(),
            secondary_focus_mode: u16::MAX,
            secondary_af_point: u16::MAX,
            af_point_mode: u8::MAX,
            multi_exposure: 0,
            af_info: Vec::new(),
            white_balance: [[0; 4]; 256],
            white_balance_temperatures: [[0.; 5]; 64],
        };
        if make.starts_with(b"SAMSUNG") && tag(&root, 50706).is_none() {
            // Samsung's non-DNG dispatch populates its own maker-note record.
            return Ok(note);
        }
        if !make.starts_with(b"PENTAX") && !make.starts_with(b"RICOH") {
            return Err(UnsupportedFormat);
        }
        let mut camera_id = 0;
        for entry in maker_note(data, order, &root)?.tags() {
            let entry = entry?;
            let word = || entry.word(0).ok_or(InvalidRawImage);
            let long = || entry.long(0).ok_or(InvalidRawImage);
            let bytes = || {
                entry
                    .bytes
                    .first_chunk::<4>()
                    .copied()
                    .ok_or(InvalidRawImage)
            };
            match entry.id {
                0x0005 => camera_id = long()?,
                0x0008 => note.quality = word()?,
                0x000d => note.focus_mode = word()?,
                0x000e => {
                    note.af_point = word()?;
                    if entry.count == 2 {
                        note.af_area = entry.word(1).ok_or(InvalidRawImage)?;
                    }
                }
                0x000f if entry.kind == 3 => {
                    note.set_af_mask(u32::from(word()?), u32::from(u16::MAX), 2);
                }
                0x000f if entry.kind == 4 => note.set_af_mask(long()?, 0, 3),
                0x0010 => note.focus_position = word()?,
                0x0013 => note.current_aperture = f32::from(word()?) / 10.,
                0x0017 => note.metering_mode = word()?,
                0x001d => note.current_focal_length = long()? as f32 / 100.,
                0x0034 => note.drive = bytes()?,
                0x0037 => {
                    note.color_space = match word()? {
                        0 => 1,
                        1 => 2,
                        _ => 255,
                    }
                }
                0x003c if entry.kind == 7 && entry.count == 4 => {
                    note.set_af_mask(long()? & 0x7ff, 0, 1);
                }
                0x003f => {
                    note.lens.id = u64::from(u16::from_be_bytes(
                        *entry.bytes.first_chunk::<2>().ok_or(InvalidRawImage)?,
                    ));
                }
                0x0047 => {
                    note.camera_temperature =
                        f32::from(*entry.bytes.first().ok_or(InvalidRawImage)?)
                }
                0x005c => note.image_stabilization = *entry.bytes.get(1).ok_or(InvalidRawImage)?,
                0x0069 => note.dynamic_range_expansion = bytes()?,
                0x0072 => note.af_adjustment = word()? as i16,
                0x0205 | 0x0245 if note.af_info.len() < 4 => {
                    let payload = entry.bytes.get(..entry.count).ok_or(InvalidRawImage)?;
                    if entry.id == 0x0205 && (11..25).contains(&payload.len()) {
                        note.af_point_mode = payload[3] >> 4;
                        note.secondary_focus_mode = u16::from(payload[3] & 15);
                        note.secondary_af_point = entry.order().u16(&payload[4..]);
                        note.multi_exposure = payload[10] & 15;
                    }
                    note.af_info.push(PentaxAfInfo {
                        tag: entry.id,
                        little_endian: matches!(entry.order(), Order::Little),
                        bytes: payload.to_vec(),
                    });
                }
                0x0207 if entry.count < 65535 => {
                    note.read_lens_info(
                        camera_id,
                        entry.bytes.get(..entry.count).ok_or(InvalidRawImage)?,
                    );
                }
                0x020d..=0x0214 => {
                    note.white_balance[WB_PRESETS[usize::from(entry.id - 0x020d)]] =
                        white_balance(entry.bytes, entry.order())?;
                }
                // K-3, K-1, K-3 II and K-1 Mark II use a different AF record.
                0x021f if !matches!(camera_id, 0x12fc0 | 0x13092 | 0x1309c | 0x13240) => {
                    if let Some(&mask) = entry.bytes.get(11) {
                        note.set_af_mask(u32::from(mask), 0, 4);
                    }
                }
                0x0221 => {
                    let count = usize::from(word()?);
                    if let Some(rows) = note.white_balance_temperatures.get_mut(..count) {
                        let records = entry.bytes.get(2..2 + 8 * count).ok_or(InvalidRawImage)?;
                        for (row, record) in rows.iter_mut().zip(records.as_chunks::<8>().0) {
                            let order = entry.order();
                            *row = [
                                0xcfc6u32.wrapping_sub(u32::from(order.u16(record))) as f32,
                                f32::from(order.u16(&record[4..])),
                                8192.,
                                f32::from(order.u16(&record[6..])),
                                8192.,
                            ];
                        }
                    }
                }
                0x022d => {
                    let mut bytes = entry.bytes.get(1..).ok_or(InvalidRawImage)?;
                    for _ in WB_PRESETS {
                        let Some((&preset, rest)) = bytes.split_first() else {
                            break;
                        };
                        bytes = rest;
                        if let Some(&index) = WB_PRESETS.get(usize::from(preset)) {
                            let (record, rest) =
                                bytes.split_at_checked(8).ok_or(InvalidRawImage)?;
                            note.white_balance[index] = white_balance(record, entry.order())?;
                            bytes = rest;
                        }
                    }
                }
                _ => {}
            }
        }
        // SetStandardIlluminants supplies the missing rows before the open-time
        // GX20 adjustment in LibRaw::open.
        note.white_balance[17] = note.white_balance[3];
        note.white_balance[21] = note.white_balance[13];
        if camera_id == 0x12cd4 {
            for coefficients in &mut note.white_balance[..=24] {
                if coefficients[1] != 0 {
                    coefficients[0] = (coefficients[0] as f32 * 1.0503) as i32;
                    coefficients[2] = (coefficients[2] as f32 * 2.2867) as i32;
                }
            }
            for row in &mut note.white_balance_temperatures {
                if row[0] > 0. {
                    row[1] *= 1.0503;
                    row[3] *= 2.2867;
                }
            }
        }
        Ok(note)
    }

    fn set_af_mask(&mut self, mask: u32, unset: u32, version: u8) {
        self.af_mask = if mask == unset { u32::MAX } else { mask };
        if mask != unset {
            self.af_mask_version = version;
        }
    }

    fn read_lens_info(&mut self, camera_id: u32, bytes: &[u8]) {
        let byte = |index| u16::from(bytes.get(index).copied().unwrap_or(0));
        let (layout, id_high, id_low) = if camera_id < 0x12b9c
            || (matches!(camera_id, 0x12b9c | 0x12b9d | 0x12ba2) && matches!(byte(20), 0 | 255))
        {
            (3, byte(0), byte(1))
        } else {
            match bytes.len() {
                90 => (13, (byte(1) & 15) + byte(3), byte(4)),
                91 => (12, (byte(1) & 15) + byte(3), byte(4)),
                80 | 128 => (15, (byte(1) & 15) + byte(4), byte(5)),
                168 => return,
                _ => (4, (byte(0) & 15) + byte(2), byte(3)),
            }
        };
        let lens = &mut self.lens;
        if lens.id == u64::MAX {
            lens.id = (u64::from(id_high) << 8) + u64::from(id_low);
        }
        let focal = byte(layout + 9);
        if focal != 0 && self.current_focal_length.abs() < 0.1 {
            self.current_focal_length =
                10. * f32::from(focal >> 2) * 4f32.powi(i32::from(focal & 3) - 2);
        }
        let aperture = byte(layout + 10);
        if aperture >> 4 != 0 {
            lens.maximum_aperture_at_current_focal_length =
                2f32.powf(f32::from(aperture >> 4) / 4.);
        }
        if aperture & 15 != 0 {
            lens.minimum_aperture_at_current_focal_length =
                2f32.powf(f32::from((aperture & 15) + 10) / 4.);
        }
        if layout != 12 {
            let properties = byte(layout);
            lens.minimum_aperture_at_minimum_focal_length =
                [22., 32., 45., 16.][usize::from((properties >> 1) & 3)];
            if properties & 0x70 != 0 {
                lens.f_stops = f32::from(((properties >> 4) & 7) ^ 7) / 2. + 5.;
            }
            let focus = byte(layout + 3);
            lens.minimum_focus_distance = f32::from(focus & 0xf8);
            lens.focus_range_index = f32::from(focus & 7);
        }
        let fallback = byte(layout + if layout == 12 { 15 } else { 14 });
        if (layout != 12 || camera_id != 0x12e76)
            && fallback > 1
            && lens.maximum_aperture_at_current_focal_length.abs() < 0.7
        {
            lens.maximum_aperture_at_current_focal_length =
                2f32.powf((f32::from(fallback & 0x7f) - 1.) / 32.);
        }
    }
}

fn white_balance(bytes: &[u8], order: Order) -> Result<[i32; 4], Error> {
    let values = bytes.first_chunk::<8>().ok_or(InvalidRawImage)?;
    Ok([0, 2, 6, 4].map(|offset| i32::from(order.u16(&values[offset..]))))
}

struct Bits<'a> {
    data: &'a [u8],
    buffer: u64,
    available: u32,
}

impl Bits<'_> {
    #[inline]
    fn peek(&mut self, count: u32) -> usize {
        if self.available < count {
            if let Some((word, rest)) = self.data.split_first_chunk::<4>() {
                self.buffer = (self.buffer << 32) | u64::from(u32::from_be_bytes(*word));
                self.available += 32;
                self.data = rest;
            } else {
                for &byte in self.data {
                    self.buffer = (self.buffer << 8) | u64::from(byte);
                    self.available += 8;
                }
                self.data = &[];
            }
        }
        if self.available == 0 {
            return 0;
        }
        ((self.buffer << (64 - self.available)) >> (64 - count)) as usize
    }
}
