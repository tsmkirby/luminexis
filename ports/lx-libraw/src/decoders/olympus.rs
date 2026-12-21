// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw TIFF dispatch, Olympus maker notes and olympus14.cpp.
// Copyright 2024-2025 Alex Tutubalin, LibRaw LLC.

use crate::tiff::{image_directories, Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

mod process;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoder {
    Packed,
    Unpacked,
    Predictive,
}

impl Decoder {
    pub fn libraw_name(self) -> &'static str {
        match self {
            Self::Packed => "packed_load_raw()",
            Self::Unpacked => "unpacked_load_raw()",
            Self::Predictive => "olympus_load_raw()",
        }
    }
}

/// Default-shot Olympus and OM System sensor decoding.
pub struct Orf<'a> {
    pub width: usize,
    pub height: usize,
    pub decoder: Decoder,
    payload: &'a [u8],
    order: Order,
    packing: usize,
    coding: Coding,
    data: &'a [u8],
    root: Vec<TiffTag<'a>>,
    raw_tags: Vec<TiffTag<'a>>,
}

#[derive(Default)]
struct Coding {
    valid_bits: u16,
    fields: [i32; 14],
}

fn tag<'a>(tags: &[TiffTag<'a>], id: u16) -> Option<TiffTag<'a>> {
    tags.iter().rev().find(|entry| entry.id == id).copied()
}

pub(crate) fn header(data: &[u8]) -> Result<(Order, usize), Error> {
    match data.get(..4) {
        Some(b"IIRO" | b"MMOR") => TiffDirectory::header_with_magic(data, 0x4f52),
        Some(b"IIRS" | b"MMSR") => TiffDirectory::header_with_magic(data, 0x5352),
        _ => Err(UnsupportedFormat),
    }
}

/// Lens fields supplied by the Olympus and OM System Equipment maker-note IFD.
#[derive(Debug)]
pub struct EquipmentLens {
    pub id: u64,
    pub mount: u16,
    pub format: u16,
    pub serial: Vec<u8>,
    pub name: Vec<u8>,
    pub minimum_focal_length: f32,
    pub maximum_focal_length: f32,
    pub maximum_aperture_at_minimum_focal_length: f32,
    pub maximum_aperture_at_maximum_focal_length: f32,
    pub maximum_aperture_at_current_focal_length: f32,
    pub teleconverter_id: u64,
    pub teleconverter: Vec<u8>,
    pub attachment: Vec<u8>,
}

impl EquipmentLens {
    pub fn read(data: &[u8]) -> Result<Self, Error> {
        let (order, first) = header(data)?;
        let root = TiffDirectory::at(data, order, first)?
            .0
            .tags()
            .collect::<Result<Vec<_>, _>>()?;
        let mut lens = Self {
            id: u64::MAX,
            mount: 0,
            format: 0,
            serial: Vec::new(),
            name: Vec::new(),
            minimum_focal_length: 0.,
            maximum_focal_length: 0.,
            maximum_aperture_at_minimum_focal_length: 0.,
            maximum_aperture_at_maximum_focal_length: 0.,
            maximum_aperture_at_current_focal_length: 0.,
            teleconverter_id: 0,
            teleconverter: Vec::new(),
            attachment: Vec::new(),
        };
        let mut body = None;
        if let Some((base, order, maker)) = maker_directory(data, order, &root)? {
            for field in maker.tags() {
                let field = field?;
                match field.id {
                    0x0207 if body.is_none() => body = lens.read_body(field),
                    0x2010 => {
                        for entry in maker_subdirectory(base, order, field)?.tags() {
                            let entry = entry?;
                            if entry.id == 0x0100 && body.is_none() {
                                body = lens.read_body(entry);
                            } else {
                                lens.read_field(entry)?;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some((mount, format)) = body {
            if mount == 43 && format != 0 {
                lens.format = format;
            }
            if lens.mount == 0 {
                lens.mount = if mount != 43 && lens.id == u64::MAX {
                    44
                } else {
                    mount
                };
            }
        }
        Ok(lens)
    }

    fn read_body(&mut self, entry: TiffTag<'_>) -> Option<(u16, u16)> {
        let bytes = entry.bytes.get(..entry.bytes.len().min(5))?;
        let id = bytes
            .split(|byte| *byte == 0 || byte.is_ascii_whitespace())
            .next()?;
        if id.is_empty() {
            return None;
        }
        if matches!(id, b"D4040" | b"D4041" | b"K0055") || id.starts_with(b"S0") {
            let original = matches!(
                id,
                b"D4040" | b"D4041" | b"S0023" | b"S0029" | b"S0030" | b"S0033"
            ) || (b"S0003".as_slice()..=b"S0018".as_slice()).contains(&id);
            Some((if original { 9 } else { 10 }, 8))
        } else {
            self.mount = 43; // LIBRAW_MOUNT_FixedLens
            let format = match id {
                b"D4546" | b"D4585" | b"D4586" | b"D4593" | b"D4603" | b"D4605" => 6,
                b"D4531" | b"D4572" => 7,
                _ => 0,
            };
            Some((43, format))
        }
    }

    fn read_field(&mut self, entry: TiffTag<'_>) -> Result<(), Error> {
        let number = || entry.word(0).map(f32::from).ok_or(InvalidRawImage);
        let aperture = || {
            let exponent = number()? / 256.;
            Ok(if exponent > 64. {
                0.
            } else {
                // The pinned object lowers powf(sqrtf(2), x) to expf(x * logf(sqrtf(2))).
                (exponent * 0.346_573_56).exp()
            })
        };
        let text = || {
            let length = entry.bytes.len().min(128).saturating_sub(1);
            entry.bytes[..length]
                .split(|&byte| byte == 0)
                .next()
                .unwrap_or_default()
                .to_vec()
        };
        match entry.id {
            0x0201 => {
                let &[maker, _, model, submodel] =
                    entry.bytes.first_chunk::<4>().ok_or(InvalidRawImage)?;
                self.id = u64::from(u32::from_be_bytes([0, maker, model, submodel]));
                self.format = 8; // LIBRAW_FORMAT_FT
                self.mount = if !(0x20000..=0x4ffff).contains(&self.id) && self.id & 0x10 != 0 {
                    10 // LIBRAW_MOUNT_mFT
                } else {
                    9 // LIBRAW_MOUNT_FT
                };
            }
            0x0202 if self.serial.is_empty() => self.serial = text(),
            0x0203 => self.name = text(),
            0x0205 => self.maximum_aperture_at_minimum_focal_length = aperture()?,
            0x0206 => self.maximum_aperture_at_maximum_focal_length = aperture()?,
            0x0207 => self.minimum_focal_length = number()?,
            0x0208 => {
                let value = number()?;
                self.maximum_focal_length = if value > 1000. {
                    self.minimum_focal_length
                } else {
                    value
                };
            }
            0x020a => self.maximum_aperture_at_current_focal_length = aperture()?,
            0x0301 => {
                let &[maker, _, model] = entry.bytes.first_chunk::<3>().ok_or(InvalidRawImage)?;
                self.teleconverter_id = u64::from(u16::from_be_bytes([maker, model]));
            }
            0x0303 => {
                self.teleconverter = text();
                if self.teleconverter.is_empty() && self.name.contains(&b'+') {
                    if let Some(label) = [b"MC-20", b"MC-14", b"EC-20", b"EC-14"]
                        .into_iter()
                        .find(|label| self.name.windows(label.len()).any(|part| part == *label))
                    {
                        self.teleconverter = label.to_vec();
                    }
                }
            }
            0x0403 => self.attachment = text(),
            _ => {}
        }
        Ok(())
    }
}

impl<'a> Orf<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let (order, first) = header(data)?;
        let dirs = image_directories(data, order, first)?;
        let mut root = None;
        let mut raw = None;
        let mut rank = 0u32;
        let mut best_precision = 0;
        for directory in &dirs {
            let tags = directory.tags().collect::<Result<Vec<_>, _>>()?;
            let number = |id| tag(&tags, id)?.unsigned(0);
            if root.is_none() {
                let make = tag(&tags, 271).ok_or(UnsupportedFormat)?.bytes;
                if !make
                    .get(..7)
                    .is_some_and(|name| name.eq_ignore_ascii_case(b"Olympus") || name == b"OM Digi")
                    && !make.starts_with(b"CLAUSS")
                {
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
                raw = Some((width, height, precision, compression, samples, tags));
            }
        }
        let (width, height, precision, compression, samples, raw) = raw.ok_or(UnsupportedFormat)?;
        if !matches!(compression, 0 | 1) || samples != 1 {
            return Err(UnsupportedFormat);
        }
        let number = |id| tag(&raw, id)?.unsigned(0);
        let offset = number(273).ok_or(InvalidRawImage)?;
        let bytes = number(279).ok_or(InvalidRawImage)? as u64;
        let area = width as u64 * height as u64;
        let (decoder, packing) = if bytes * 5 == area * 8 {
            (Decoder::Packed, 81)
        } else if precision == 12 {
            (
                Decoder::Packed,
                if number(262) == Some(2) {
                    6
                } else if bytes * 2 == area * 3 {
                    24
                } else {
                    0
                },
            )
        } else if matches!(precision, 14 | 16) {
            (
                if bytes * 7 > area {
                    Decoder::Predictive
                } else {
                    Decoder::Unpacked
                },
                0,
            )
        } else {
            return Err(UnsupportedFormat);
        };
        let height = height.next_multiple_of(2);
        if !(22..=64000).contains(&width)
            || !(22..=64000).contains(&height)
            || (width as u64 * height as u64 * 2) > 2048 * 1024 * 1024
        {
            return Err(InvalidRawImage);
        }
        let root = root.ok_or(UnsupportedFormat)?;
        let coding = Coding::read(data, order, &root)?;
        let payload = data.get(offset..).ok_or(InvalidRawImage)?;
        Ok(Self {
            width,
            height,
            decoder,
            payload,
            order,
            packing,
            coding,
            data,
            root,
            raw_tags: raw,
        })
    }

    pub fn unpack(&self) -> Result<Vec<u16>, Error> {
        let count = self.width * self.height;
        match self.decoder {
            Decoder::Unpacked => {
                let shift = if self.coding.valid_bits == 10 { 6 } else { 4 };
                Ok(self
                    .payload
                    .get(..count * 2)
                    .ok_or(InvalidRawImage)?
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|word| self.order.u16(word) >> shift)
                    .collect())
            }
            Decoder::Packed => self.unpack_packed(),
            Decoder::Predictive => self.coding.unpack(self.payload, self.width, self.height),
        }
    }

    fn unpack_packed(&self) -> Result<Vec<u16>, Error> {
        let count = self.width * self.height;
        if !self.width.is_multiple_of(2) {
            return Err(UnsupportedFormat);
        }
        match self.packing {
            0 => super::packed_msb12(self.payload, count),
            6 => {
                let half = self.height.div_ceil(2);
                let bytes = self.width * half * 3 / 2;
                let even = super::packed_msb12(self.payload, self.width * half)?;
                let odd = super::packed_msb12(
                    self.payload
                        .get(bytes.next_multiple_of(2048)..)
                        .ok_or(InvalidRawImage)?,
                    self.width * (self.height - half),
                )?;
                let mut output = Vec::with_capacity(count);
                for (even, odd) in even
                    .chunks_exact(self.width)
                    .zip(odd.chunks_exact(self.width))
                {
                    output.extend_from_slice(even);
                    output.extend_from_slice(odd);
                }
                Ok(output)
            }
            24 => {
                let packed = self.payload.get(..count * 3 / 2).ok_or(InvalidRawImage)?;
                let mut bits = Bits::new(packed, true);
                (0..count).map(|_| Ok(bits.take(12)? as u16)).collect()
            }
            81 if self.width.is_multiple_of(10) => {
                let data = self.payload.get(..count / 10 * 16).ok_or(InvalidRawImage)?;
                let mut output = Vec::with_capacity(count);
                for block in data.as_chunks::<16>().0 {
                    for &[a, b, c] in block[..15].as_chunks::<3>().0 {
                        output.extend([
                            u16::from(a) | u16::from(b & 15) << 8,
                            u16::from(c) << 4 | u16::from(b >> 4),
                        ]);
                    }
                }
                Ok(output)
            }
            _ => Err(UnsupportedFormat),
        }
    }
}

type MakerDirectory<'a> = (&'a [u8], Order, TiffDirectory<'a>);

fn maker_directory<'a>(
    data: &'a [u8],
    order: Order,
    root: &[TiffTag<'_>],
) -> Result<Option<MakerDirectory<'a>>, Error> {
    let Some(exif) = tag(root, 34665).and_then(|entry| entry.unsigned(0)) else {
        return Ok(None);
    };
    let directory = TiffDirectory::at(data, order, exif)?.0;
    for field in directory.tags() {
        let field = field?;
        if field.id != 37500 {
            continue;
        }
        let offset = field.offset.ok_or(InvalidRawImage)?;
        let (base, first, order) =
            if field.bytes.starts_with(b"OM SYS") || field.bytes.starts_with(b"OLYMPUS\0") {
                let first = if field.bytes.starts_with(b"OM SYS") {
                    16
                } else {
                    12
                };
                let bytes = field
                    .bytes
                    .get(first - 4..first - 2)
                    .ok_or(InvalidRawImage)?;
                let order = match bytes {
                    b"II" => Order::Little,
                    b"MM" => Order::Big,
                    _ => return Err(InvalidRawImage),
                };
                (&data[offset..], first, order)
            } else if field.bytes.starts_with(b"OLYMP\0") {
                (data, offset + 8, order)
            } else {
                (data, offset, order)
            };
        let maker = TiffDirectory::at(base, order, first)?.0;
        return Ok(Some((base, order, maker)));
    }
    Ok(None)
}
fn maker_subdirectory<'a>(
    base: &'a [u8],
    order: Order,
    entry: TiffTag<'_>,
) -> Result<TiffDirectory<'a>, Error> {
    let offset = if matches!(entry.kind, 4 | 13) {
        entry.long(0).map(|value| value as usize)
    } else {
        entry.offset
    }
    .ok_or(InvalidRawImage)?;
    Ok(TiffDirectory::at(base, order, offset)?.0)
}

impl Coding {
    fn read(data: &[u8], order: Order, root: &[TiffTag<'_>]) -> Result<Self, Error> {
        let mut result = Self::default();
        if let Some((base, order, maker)) = maker_directory(data, order, root)? {
            for entry in maker.tags() {
                let entry = entry?;
                if entry.id == 0x102c {
                    result.valid_bits = entry.word(0).ok_or(InvalidRawImage)?;
                }
                if entry.id == 0x2040 {
                    for item in maker_subdirectory(base, order, entry)?.tags() {
                        let item = item?;
                        match item.id {
                            0x611 => result.valid_bits = item.word(0).ok_or(InvalidRawImage)?,
                            0x640..=0x649 => {
                                result.fields[usize::from(item.id - 0x640)] =
                                    i32::from(item.word(0).ok_or(InvalidRawImage)?)
                            }
                            0x650..=0x653 => {
                                result.fields[usize::from(item.id - 0x650) + 10] =
                                    i32::from(item.word(0).ok_or(InvalidRawImage)?)
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        Ok(result)
    }

    fn unpack(&self, input: &[u8], width: usize, height: usize) -> Result<Vec<u16>, Error> {
        let [sample_shift, gradient_shift, initial, extra_bits, bias_shift, context_shift, threshold, small_width, small_adjustment, large_width, large_adjustment, max_width, escape, header] =
            self.fields;
        if !(1..=8).contains(&header)
            || sample_shift > 16
            || gradient_shift > 30
            || extra_bits > 16
            || bias_shift > 15
            || context_shift > 30
            || max_width > 15
        {
            return Err(InvalidRawImage);
        }
        let header = header as usize;
        let mut signature = [0; 10];
        signature[header - 1] = 1;
        let input = input
            .strip_prefix(&signature[..header + 2])
            .ok_or(InvalidRawImage)?;
        let mut bits = Bits::new(input, false);
        let mut output = vec![0u16; width * height];
        let mut context = [0i32; 4];
        let (mut lpred, mut prior_bias, mut glc, mut prior_code) = (0, 0, 0u32, 0u32);
        let gradient_limit = 1 << gradient_shift;
        for row in 0..height {
            for col in 0..width {
                let p = prior_code;
                prior_code = glc;
                let psel = if col > 1 && 1 << context_shift >= p {
                    context[3] + 1
                } else {
                    0
                };
                context[3] = context[2];
                context[2] = psel;
                let length = if col < 2 {
                    large_width
                } else {
                    let high = (u32::BITS - (p & 0xffff).leading_zeros()) as i32;
                    let (base, adjust) = if psel >= threshold {
                        (small_width, small_adjustment)
                    } else {
                        (large_width, large_adjustment)
                    };
                    base + (high - adjust).max(-1) + 1
                }
                .min(max_width) as u32;
                let negative = bits.take(1)?;
                let extra = bits.take(extra_bits as u32)? as i32;
                let suffix = bits.take(sample_shift as u32)?;
                let high = match bits.unary(escape.max(1) as u32)? {
                    Some(high) => high,
                    None => {
                        let high = bits.take(15 - length)?;
                        bits.take(1)?;
                        high
                    }
                };
                glc = bits.take(length)? | (high << length);
                let mut diff = glc as i32 ^ -(negative as i32);
                let bias = if col < 2 { 0 } else { prior_bias };
                let mut correction = 0;
                if extra_bits == 1 {
                    diff = extra + 2 * (bias + diff);
                    correction = bias + (diff >> 1);
                } else if extra_bits != 0 {
                    diff = extra + 4 * (bias + diff);
                    correction = ((diff >> 1) & !1) + bias + (diff >> 2);
                }
                prior_bias = context[0];
                context[0] = if bias_shift == 15 {
                    0
                } else {
                    correction >> bias_shift
                };
                let at = row * width + col;
                let w = if col < 2 { initial } else { context[1] };
                let n = if row < 2 {
                    initial
                } else {
                    i32::from(output[at - 2 * width]) >> sample_shift
                };
                let nw = if row < 2 || col < 2 {
                    initial
                } else {
                    i32::from(output[at - 2 * width - 2]) >> sample_shift
                };
                context[1] = lpred;
                let mut prediction = n;
                if w < n || nw < w {
                    if (nw <= n && w >= n) || (nw >= n && w < n) {
                        prediction = w;
                    } else if nw > w || w >= n {
                        prediction = if (n - nw).abs() <= gradient_limit
                            && (w - nw).abs() <= gradient_limit
                        {
                            (n + w) >> 1
                        } else {
                            n + w - nw
                        };
                    }
                }
                lpred = prediction + diff;
                output[at] = (suffix + ((lpred as u32) << sample_shift)) as u16;
            }
        }
        Ok(output)
    }
}

struct Bits<'a> {
    input: &'a [u8],
    buffer: u64,
    available: u32,
    little_words: bool,
}

impl<'a> Bits<'a> {
    fn new(input: &'a [u8], little_words: bool) -> Self {
        Self {
            input,
            buffer: 0,
            available: 0,
            little_words,
        }
    }

    #[inline]
    fn fill(&mut self, count: u32) -> Result<(), Error> {
        if self.available < count {
            if let Some((word, next)) = self.input.split_first_chunk::<4>() {
                let word = if self.little_words {
                    u32::from_le_bytes(*word)
                } else {
                    u32::from_be_bytes(*word)
                };
                self.buffer = (self.buffer << 32) | u64::from(word);
                self.available += 32;
                self.input = next;
            } else if !self.little_words && self.available + self.input.len() as u32 * 8 >= count {
                for &byte in self.input {
                    self.buffer = (self.buffer << 8) | u64::from(byte);
                    self.available += 8;
                }
                self.input = &[];
            } else {
                return Err(InvalidRawImage);
            }
        }
        Ok(())
    }

    #[inline]
    fn take(&mut self, count: u32) -> Result<u32, Error> {
        self.fill(count)?;
        self.available -= count;
        Ok((self.buffer >> self.available) as u32 & ((1 << count) - 1))
    }

    #[inline]
    fn unary(&mut self, limit: u32) -> Result<Option<u32>, Error> {
        let mut consumed = 0;
        loop {
            self.fill(1)?;
            let visible = self.available.min(limit - consumed);
            let zeros = (self.buffer << (64 - self.available))
                .leading_zeros()
                .min(visible);
            self.available -= zeros;
            consumed += zeros;
            if consumed == limit {
                return Ok(None);
            }
            if zeros < visible {
                self.available -= 1;
                return Ok(Some(consumed));
            }
        }
    }
}
