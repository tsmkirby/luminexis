// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported from the vendored RawSpeed decoders/ArwDecoder.cpp and
// decompressors/SonyArw{1,2}Decompressor.cpp.

use crate::adt::{NonOverlappingRanges, Point, Rectangle};
use crate::bitstreams::{BitOrder, BitPump};
use crate::common::RawImage;
use crate::decoders::{
    decoder_error, DecoderInput, DecoderState, Family, RawDecoder, Registration,
};
use crate::io::{Buffer, ByteStream, DataBuffer, Endianness};
use crate::ljpeg;
use crate::lookup::TableLookup;
use crate::metadata::{CameraMetadata, CfaColor};
use crate::tiff::{TiffIfd, TiffRoot, TiffTag};
use crate::uncompressed::Uncompressed;
use crate::{Error, Result};

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Arw,
    check_tiff: Some(check_tiff),
    construct,
};

fn check_tiff(root: &TiffRoot<'_>, _: Buffer<'_>) -> Result<bool> {
    Ok(root.camera_id()?.0 == "SONY")
}
fn construct(input: DecoderInput<'_>) -> Result<Box<dyn RawDecoder + '_>> {
    let DecoderInput::Tiff(root, file) = input else {
        return Err(decoder_error("Invalid ARW decoder input"));
    };
    Ok(Box::new(ArwDecoder {
        root,
        file,
        state: DecoderState::default(),
        shift: 0,
        exif_shift: 0,
    }))
}

struct ArwDecoder<'a> {
    root: TiffRoot<'a>,
    file: Buffer<'a>,
    state: DecoderState,
    shift: u8,
    exif_shift: u8,
}

fn check_dims(w: u32, h: u32, max_w: u32, max_h: u32) -> Result<()> {
    if w == 0 || h == 0 || w > max_w || h > max_h {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({w}; {h})"
        )));
    }
    Ok(())
}

fn sony_curve(raw: &TiffIfd<'_>) -> Result<Vec<u16>> {
    let mut curve: Vec<u16> = (0..=0x4000).map(|v| v as u16).collect();
    let entry = raw.entry(TiffTag::SONYCURVE)?;
    let mut points = [0u32, 0, 0, 0, 0, 4095];
    for (i, point) in points[1..5].iter_mut().enumerate() {
        *point = u32::from(entry.get_u16(i as u32)? >> 2 & 0xfff);
    }
    for (i, segment) in points.windows(2).enumerate() {
        for j in segment[0] + 1..=segment[1] {
            curve[j as usize] = curve[j as usize - 1].wrapping_add(1 << i);
        }
    }
    Ok(curve)
}

fn sony_decrypt(input: &[u8], key: u32) -> Result<Vec<u8>> {
    if input.len() % 4 != 0 {
        return Err(decoder_error("Sony encrypted data is not 4-byte aligned"));
    }
    let mut pad = [0u32; 128];
    let mut key = key;
    for slot in &mut pad[..4] {
        key = key.wrapping_mul(48_828_125).wrapping_add(1);
        *slot = key;
    }
    pad[3] = pad[3].wrapping_shl(1) | ((pad[0] ^ pad[2]) >> 31);
    for p in 4..127 {
        pad[p] = (pad[p - 4] ^ pad[p - 2]).wrapping_shl(1) | ((pad[p - 3] ^ pad[p - 1]) >> 31);
    }
    for value in &mut pad[..127] {
        *value = value.swap_bytes();
    }
    let mut out = vec![0; input.len()];
    let mut p = 127;
    for (chunk, dst) in input.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
        pad[p & 127] = pad[(p + 1) & 127] ^ pad[(p + 65) & 127];
        let value = u32::from_le_bytes(
            chunk
                .try_into()
                .map_err(|_| decoder_error("Bad Sony encrypted block"))?,
        ) ^ pad[p & 127];
        dst.copy_from_slice(&value.to_le_bytes());
        p += 1;
    }
    Ok(out)
}

fn sony_metadata(root: &TiffRoot<'_>, image: &mut RawImage, exif_shift: u8) -> Result<()> {
    let Some(private) = root.ifd.entry_recursive(TiffTag::DNGPRIVATEDATA) else {
        return Ok(());
    };
    let source = private.root_data;
    let (offset, len, key) = {
        let maker = TiffIfd::parse_at(source, private.get_u32(0)?)?;
        let find = |tag| maker.entry_recursive(tag);
        let (Some(off), Some(len), Some(key)) = (
            find(TiffTag::SONYOFFSET),
            find(TiffTag::SONYLENGTH),
            find(TiffTag::SONYKEY),
        ) else {
            return Err(decoder_error(
                "couldn't find the correct metadata for WB decoding",
            ));
        };
        if key.count != 4 {
            return Err(decoder_error(
                "couldn't find the correct metadata for WB decoding",
            ));
        }
        let mut key_bytes = key.data();
        key_bytes.set_byte_order(Endianness::Little);
        (
            off.get_u32(0)?,
            len.get_u32(0)? & !3,
            key_bytes.get::<u32>()?,
        )
    };
    if len == 0 {
        return Err(decoder_error("No buffer to decrypt?"));
    }
    let cipher = source.buffer.subview(offset, len)?;
    let mut plain = vec![0; offset as usize];
    plain.extend_from_slice(&sony_decrypt(cipher.bytes(), key)?);
    let maker = TiffIfd::parse_at(
        DataBuffer {
            buffer: Buffer::new(&plain)?,
            order: source.order,
        },
        offset,
    )?;
    for (tag, channels) in [
        (TiffTag::SONYGRBGLEVELS, [1, 0, 2]),
        (TiffTag::SONYRGGBLEVELS, [0, 1, 3]),
    ] {
        if let Ok(entry) = maker.entry(tag) {
            if entry.count != 4 {
                return Err(decoder_error(format!(
                    "WB has {} entries instead of 4",
                    entry.count
                )));
            }
            let [r, g, b] = channels;
            image.metadata.white_balance = Some([
                entry.get_float(r)?,
                entry.get_float(g)?,
                entry.get_float(b)?,
                0.0,
            ]);
            break;
        }
    }
    if let Ok(entry) = maker.entry(TiffTag::SONYBLACKLEVEL) {
        if entry.count != 4 {
            return Err(decoder_error(format!(
                "Black Level has {} entries instead of 4",
                entry.count
            )));
        }
        let mut black = [0; 4];
        for (index, level) in black.iter_mut().enumerate() {
            *level = i32::from(entry.get_u16(index as u32)?) >> exif_shift;
        }
        image.black_level_separate = Some(black);
    }
    if let Ok(entry) = maker.entry(TiffTag::SONYWHITELEVEL) {
        if !matches!(entry.count, 1 | 3) {
            return Err(decoder_error(format!(
                "White Level has {} entries instead of 1 or 3",
                entry.count
            )));
        }
        image.white_point = Some(i32::from(entry.get_u16(0)?) >> exif_shift);
    }
    Ok(())
}

fn arw1(image: &mut RawImage, input: &[u8]) -> Result<()> {
    let w = image.dimensions.x as usize;
    let h = image.dimensions.y as usize;
    if w == 0 || h == 0 || h % 2 != 0 || w > 4600 || h > 3072 {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({}; {})",
            w, h
        )));
    }
    let stride = image.pitch() / size_of::<u16>();
    let samples = image.u16_storage_mut()?;
    let mut bits = BitPump::new(input, BitOrder::Msb)?;
    let mut pred: i32 = 0;
    const COLUMNS: usize = 16;
    let mut columns = vec![0; COLUMNS * h];
    for start in (0..w).step_by(COLUMNS).rev() {
        let width = (w - start).min(COLUMNS);
        let scratch = &mut columns[..width * h];
        scratch.fill(0);
        let result = scratch.rchunks_exact_mut(h).try_for_each(|column| {
            for parity in 0..2 {
                for sample in column[parity..].iter_mut().step_by(2) {
                    bits.fill_32()?;
                    let (consumed, diff) = ARW1_SHORT[bits.peek_filled_msb(8) as usize];
                    if consumed == 0 {
                        pred += arw1_long_difference(&mut bits);
                    } else {
                        bits.skip_filled_msb(consumed);
                        pred += i32::from(diff);
                    }
                    if !(0..4096).contains(&pred) {
                        return Err(decoder_error("Error decompressing"));
                    }
                    *sample = pred as u16;
                }
            }
            Ok(())
        });
        // Publish the samples decoded before an error as on the direct path.
        for (y, row) in samples.chunks_exact_mut(stride).enumerate() {
            for (pixel, column) in row[start..start + width]
                .iter_mut()
                .zip(scratch.chunks_exact(h))
            {
                *pixel = column[y];
            }
        }
        result?;
    }
    Ok(())
}

// Resolve prefixes and residuals contained in the next eight stream bits.
const ARW1_SHORT: [(u8, i8); 256] = {
    let mut table = [(0, 0); 256];
    let mut prefix = 0;
    while prefix < table.len() {
        let (code, len) = match prefix >> 5 {
            1 => (3, 4),
            2 => (3, 3),
            3 => (3, 0),
            4 | 5 => (2, 2),
            6 | 7 => (2, 1),
            _ => (0, 0),
        };
        if code != 0 {
            let raw = (prefix >> (8 - code - len)) as i32 & ((1 << len) - 1);
            table[prefix] = (code + len, arw1_extend(raw, len) as i8);
        }
        prefix += 1;
    }
    table
};

#[inline]
fn arw1_long_difference(bits: &mut BitPump<'_>) -> i32 {
    bits.skip_filled_msb(2);
    let len = 4 + bits.read_filled_msb_unary(13);
    arw1_extend(bits.get_filled_msb(len) as i32, len)
}

const fn arw1_extend(raw: i32, len: u8) -> i32 {
    let limit = 1 << len;
    raw - if raw * 2 < limit { limit - 1 } else { 0 }
}

fn arw2(image: &mut RawImage, input: &[u8], lookup: Option<&TableLookup>) -> Result<()> {
    let w = image.dimensions.x as usize;
    let h = image.dimensions.y as usize;
    if w == 0 || h == 0 || w % 32 != 0 || w > 9600 || h > 6376 {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({w}; {h})"
        )));
    }
    let expected = w
        .checked_mul(h)
        .ok_or_else(|| decoder_error("Image size overflow"))?;
    if input.len() < expected {
        return Err(Error::io("Buffer overflow read in ByteStream"));
    }
    let stride = image.pitch() / size_of::<u16>();
    let rows_per_worker = h.div_ceil(super::worker_count(h));
    let samples = image.u16_storage_mut()?;
    let decode_rows = |source: &[u8], dest: &mut [u16]| -> Result<()> {
        for (row, out) in source.chunks_exact(w).zip(dest.chunks_exact_mut(stride)) {
            decode_arw2_row(row, &mut out[..w], lookup)?;
        }
        Ok(())
    };
    if rows_per_worker == h {
        return decode_rows(&input[..expected], samples);
    }
    std::thread::scope(|scope| {
        let workers: Vec<_> = input[..expected]
            .chunks(rows_per_worker * w)
            .zip(samples.chunks_mut(rows_per_worker * stride))
            .map(|(source, dest)| scope.spawn(move || decode_rows(source, dest)))
            .collect();
        for worker in workers {
            worker.join().expect("Sony ARW2 worker panicked")?;
        }
        Ok(())
    })
}

fn decode_arw2_row(row: &[u8], out: &mut [u16], lookup: Option<&TableLookup>) -> Result<()> {
    let mut packets = row.as_chunks::<16>().0.iter();
    let mut random = u32::from_le_bytes([row[0], row[1], row[2], 0]);
    for pairs in out.chunks_exact_mut(32) {
        let pairs = pairs.as_chunks_mut::<2>().0;
        for (lane, packet) in packets.by_ref().take(2).enumerate() {
            // The 30-bit header and fourteen 7-bit deltas fill this packet exactly.
            let word = u128::from_le_bytes(*packet);
            let max = (word & 0x7ff) as u16;
            let min = ((word >> 11) & 0x7ff) as u16;
            let imax = ((word >> 22) & 15) as usize;
            let imin = ((word >> 26) & 15) as usize;
            if imax == imin {
                return Err(decoder_error(
                    "ARW2 invariant failed, same pixel is both min and max",
                ));
            }
            let shift = (u16::BITS - max.saturating_sub(min).leading_zeros()).saturating_sub(7);
            let mut deltas = word >> 30;
            for (i, pair) in pairs.iter_mut().enumerate() {
                let p = if i == imax {
                    max
                } else if i == imin {
                    min
                } else {
                    let delta = (deltas & 127) as u16;
                    deltas >>= 7;
                    ((delta << shift) + min).min(0x7ff)
                };
                let value = p << 1;
                pair[lane] = lookup.map_or(value, |table| table.lookup(value, &mut random));
            }
        }
    }
    Ok(())
}

impl RawDecoder for ArwDecoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.state
    }
    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.root.camera_id()?;
        self.state
            .check_camera_supported(db, &make, &model, "", 1)?;
        Ok(())
    }
    fn decode_raw_internal(&mut self) -> Result<()> {
        let raws = self.root.ifd.ifds_with_tag(TiffTag::STRIPOFFSETS);
        let Some(raw) = raws.first().copied() else {
            let model = self
                .root
                .ifd
                .entry_recursive(TiffTag::MODEL)
                .map(|e| e.get_string())
                .transpose()?
                .map(String::from_utf8_lossy)
                .map(|s| s.into_owned())
                .unwrap_or_default();
            if model == "DSLR-A100" {
                let raw = self.root.ifd.ifd_with_tag(TiffTag::SUBIFDS, 0)?;
                let off = raw.entry(TiffTag::SUBIFDS)?.get_u32(0)?;
                let image = &mut self.state.image;
                image.dimensions = Point::new(3881, 2608);
                image.create_data()?;
                let data = self.file.tail(off)?;
                arw1(image, data.bytes())?;
                return Ok(());
            }
            if self.state.hints.get("srf_format").is_some() {
                return self.decode_srf();
            }
            return Err(decoder_error("No image data found"));
        };
        let compression = raw.entry(TiffTag::COMPRESSION)?.get_u32(0)?;
        match compression {
            1 => return decode_uncompressed(&mut self.state, self.file, raw),
            7 => {
                decode_ljpeg(&mut self.state, self.file, raw)?;
                self.state.options.apply_crop = false;
                return Ok(());
            }
            32767 => {}
            _ => {
                return Err(decoder_error(format!(
                    "Unsupported compression {compression}"
                )));
            }
        }
        let offsets = raw.entry(TiffTag::STRIPOFFSETS)?;
        let counts = raw.entry(TiffTag::STRIPBYTECOUNTS)?;
        if offsets.count != 1 {
            return Err(decoder_error(format!(
                "Multiple Strips found: {}",
                offsets.count
            )));
        }
        if counts.count != offsets.count {
            return Err(decoder_error(format!(
                "Byte count number does not match strip size: count:{}, strips:{} ",
                counts.count, offsets.count
            )));
        }
        let w = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
        let h = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
        let mut bpp = raw.entry(TiffTag::BITSPERSAMPLE)?.get_u32(0)?;
        if !matches!(bpp, 8 | 12 | 14) {
            return Err(decoder_error(format!("Unexpected bits per pixel: {bpp}")));
        }
        // Sony E-550 (and a few related files) marks compressed 8-bit ARW2
        // data as 12 bpp. RawSpeed disambiguates it through a secondary IFD
        // whose Make is the unspaced string "SONY".
        let makes = self.root.ifd.ifds_with_tag(TiffTag::MAKE);
        if makes.len() > 1 {
            for ifd in makes {
                if ifd.entry(TiffTag::MAKE)?.get_string()? == b"SONY" {
                    bpp = 8;
                }
            }
        }
        check_dims(w, h, 9600, 6376)?;
        if h % 2 != 0 {
            return Err(decoder_error(format!(
                "Unexpected image dimensions found: ({w}; {h})"
            )));
        }
        let count = counts.get_u32(0)?;
        let arw1_mode = u64::from(count) * 8 != u64::from(w) * u64::from(h) * u64::from(bpp);
        let real_h = h + if arw1_mode { 8 } else { 0 };
        let curve = sony_curve(raw)?;
        let off = offsets.get_u32(0)?;
        let data = if off >= self.file.len() {
            return Err(decoder_error(
                "Data offset after EOF, file probably truncated",
            ));
        } else if self.file.is_valid(off, count) {
            self.file.subview(off, count)?
        } else {
            self.file.tail(off)?
        };
        let image = &mut self.state.image;
        image.dimensions = Point::new(w as i32, real_h as i32);
        image.create_data()?;
        if arw1_mode {
            arw1(image, data.bytes())?;
            self.exif_shift = 2;
        } else if bpp == 8 {
            let lookup = (!self.state.options.uncorrected_raw_values)
                .then(|| TableLookup::new(&curve, true))
                .transpose()?;
            arw2(image, data.bytes(), lookup.as_ref())?;
        } else if bpp == 12 {
            let mut dec = Uncompressed::new(
                ByteStream::new(data, Endianness::Little),
                image,
                Rectangle::new(Point::default(), image.dimensions),
                (w * 12 / 8) as i32,
                12,
                BitOrder::Lsb,
            )?;
            dec.read()?;
            self.shift = 2;
            self.exif_shift = 2;
        } else {
            return Err(decoder_error("Unsupported bit depth"));
        }
        if bpp == 12 {
            self.exif_shift = 2;
        }
        if self.state.options.uncorrected_raw_values {
            image.lookup = Some(TableLookup::new(&curve, false)?);
        }
        Ok(())
    }
    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.root.camera_id()?;
        let iso = self
            .root
            .ifd
            .entry_recursive(TiffTag::ISOSPEEDRATINGS)
            .map_or(Ok(0), |e| e.get_u32(0).map(|v| v as i32))?;
        let dim = self.state.image.dimensions;
        self.state.image.cfa.set_size(Point::new(2, 2))?;
        self.state
            .image
            .cfa
            .set_color(Point::new(0, 0), CfaColor::Red)?;
        self.state
            .image
            .cfa
            .set_color(Point::new(1, 0), CfaColor::Green)?;
        self.state
            .image
            .cfa
            .set_color(Point::new(0, 1), CfaColor::Green)?;
        self.state
            .image
            .cfa
            .set_color(Point::new(1, 1), CfaColor::Blue)?;
        self.state.set_metadata(
            db,
            &make,
            &model,
            "",
            iso,
            Rectangle::new(Point::default(), dim),
        )?;
        self.state.image.black_level >>= self.shift;
        if let Some(wp) = self.state.image.white_point {
            self.state.image.white_point = Some(wp >> self.shift);
        }
        if model == "DSLR-A100" {
            match a100_white_balance(&self.root, self.file) {
                Ok(Some(wb)) => self.state.image.metadata.white_balance = Some(wb),
                Ok(None) => {}
                Err(error) => self.state.image.errors.push(error.message),
            }
            return Ok(());
        }
        if let Err(error) = sony_metadata(&self.root, &mut self.state.image, self.exif_shift) {
            self.state.image.errors.push(error.message);
        }
        Ok(())
    }
}

fn a100_white_balance(root: &TiffRoot<'_>, file: Buffer<'_>) -> Result<Option<[f32; 4]>> {
    let Some(private) = root.ifd.entry_recursive(TiffTag::DNGPRIVATEDATA) else {
        return Ok(None);
    };
    let mut offset = private.data();
    offset.set_byte_order(Endianness::Little);
    let mut data = ByteStream::new(file.tail(offset.get()?)?, Endianness::Big);
    let tag = data.get::<u32>()?;
    if tag != 0x4d5249 {
        return Err(decoder_error(format!(
            "Can not parse DNGPRIVATEDATA, invalid tag (0x{tag:x})."
        )));
    }
    data.set_byte_order(Endianness::Little);
    let len = data.get::<u32>()?;
    let mut data = data.get_stream(len)?;
    while data.remaining() != 0 {
        data.set_byte_order(Endianness::Big);
        let tag = data.get::<u32>()?;
        data.set_byte_order(Endianness::Little);
        let len = data.get::<u32>()?;
        data.peek_stream(len)?;
        if len == 0 {
            return Err(decoder_error("Found entry of zero length, corrupt."));
        }
        if tag == 0x574247 {
            data.skip(4)?;
            let red = data.get::<u16>()?;
            let green = data.get::<u16>()?;
            data.skip(2)?;
            let blue = data.get::<u16>()?;
            return Ok(Some([red.into(), green.into(), blue.into(), 0.0]));
        }
        data.skip(len)?;
    }
    Ok(None)
}

fn decode_uncompressed(
    state: &mut DecoderState,
    file: Buffer<'_>,
    raw: &TiffIfd<'_>,
) -> Result<()> {
    let w = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
    let h = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
    let off = raw.entry(TiffTag::STRIPOFFSETS)?.get_u32(0)?;
    let count = raw.entry(TiffTag::STRIPBYTECOUNTS)?.get_u32(0)?;
    check_dims(w, h, 9600, 6376)?;
    if count == 0 {
        return Err(decoder_error("Strip is empty, nothing to decode!"));
    }
    let data = file.subview(off, count)?;
    let order = if state.hints.get("sr2_format").is_some() {
        BitOrder::Msb
    } else {
        BitOrder::Lsb
    };
    let image = &mut state.image;
    image.dimensions = Point::new(w as i32, h as i32);
    let tile = Rectangle::new(Point::default(), image.dimensions);
    image.create_data()?;
    Uncompressed::new(
        ByteStream::new(data, Endianness::Little),
        image,
        tile,
        (2 * w) as i32,
        16,
        order,
    )?
    .read()
}

impl ArwDecoder<'_> {
    fn decode_srf(&mut self) -> Result<()> {
        let raw = self.root.ifd.ifd_with_tag(TiffTag::IMAGEWIDTH, 0)?;
        let width = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
        let height = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
        if width == 0 || height == 0 || width > 3360 || height > 2460 {
            return Err(decoder_error(format!(
                "Unexpected image dimensions found: ({width}; {height})"
            )));
        }
        let len = width
            .checked_mul(height)
            .and_then(|v| v.checked_mul(2))
            .ok_or_else(|| decoder_error("Image size overflow"))?;
        let key_off = 200_896u32;
        let head_off = 164_600u32;
        let image_off = 862_144u32;
        let index = *self
            .file
            .subview(key_off, 1)?
            .bytes()
            .first()
            .ok_or_else(|| decoder_error("Missing SRF key"))? as u32;
        let key_data = self.file.subview(
            key_off
                .checked_add(4 * index)
                .ok_or_else(|| decoder_error("SRF key offset overflow"))?,
            4,
        )?;
        let key = u32::from_be_bytes(
            key_data
                .bytes()
                .try_into()
                .map_err(|_| decoder_error("Invalid SRF key"))?,
        );
        let head = sony_decrypt(self.file.subview(head_off, 40)?.bytes(), key)?;
        let mut key = key;
        for i in (23..=26).rev() {
            key = key.wrapping_shl(8) | u32::from(head[i - 1]);
        }
        let cipher = self.file.subview(image_off, len)?;
        let decoded = sony_decrypt(cipher.bytes(), key)?;
        let image = &mut self.state.image;
        image.dimensions = Point::new(width as i32, height as i32);
        image.create_data()?;
        let mut unpack = Uncompressed::new(
            ByteStream::new(Buffer::new(&decoded)?, Endianness::Little),
            image,
            Rectangle::new(Point::default(), Point::new(width as i32, height as i32)),
            (2 * width) as i32,
            16,
            BitOrder::Msb,
        )?;
        unpack.read()
    }
}

fn decode_ljpeg(state: &mut DecoderState, file: Buffer<'_>, raw: &TiffIfd<'_>) -> Result<()> {
    let w = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
    let h = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
    let bpp = raw.entry(TiffTag::BITSPERSAMPLE)?.get_u32(0)?;
    let photo = raw.entry(TiffTag::PHOTOMETRICINTERPRETATION)?.get_u32(0)?;
    if photo != 32803 {
        return Err(decoder_error(format!(
            "Unsupported photometric interpretation: {photo}"
        )));
    }
    if !matches!(bpp, 8 | 12 | 14) {
        return Err(decoder_error(format!("Unexpected bits per pixel: {bpp}")));
    }
    if w == 0 || h == 0 || w % 2 != 0 || h % 2 != 0 || w > 10240 || h > 7168 {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({w}; {h})"
        )));
    }
    let tw = raw.entry(TiffTag::TILEWIDTH)?.get_u32(0)?;
    let th = raw.entry(TiffTag::TILELENGTH)?.get_u32(0)?;
    if tw == 0 || th == 0 || th % 2 != 0 {
        return Err(decoder_error(format!("Invalid tile size: ({tw}, {th})")));
    }
    let nx = w.div_ceil(tw);
    let ny = h.div_ceil(th);
    let offsets = raw.entry(TiffTag::TILEOFFSETS)?;
    let counts = raw.entry(TiffTag::TILEBYTECOUNTS)?;
    if offsets.count != counts.count {
        return Err(decoder_error(format!(
            "Tile count mismatch: offsets:{} count:{}",
            offsets.count, counts.count
        )));
    }
    if offsets.count != nx * ny {
        return Err(decoder_error(format!(
            "Tile X/Y count mismatch: total:{} X:{nx}, Y:{ny}",
            offsets.count
        )));
    }
    let mut ranges = NonOverlappingRanges::default();
    let mut tiles = Vec::with_capacity(offsets.count as usize);
    for tile in 0..offsets.count {
        let off = offsets.get_u32(tile)?;
        let data = file.subview(off, counts.get_u32(tile)?)?;
        if !ranges.insert(off as usize..(off + data.len()) as usize) {
            return Err(decoder_error("Two tiles overlap. Raw corrupt!"));
        }
        tiles.push(data);
    }
    let tile_error = |message: &str| {
        decoder_error(format!(
            "Too many errors encountered. Giving up. First Error:\n{message}"
        ))
    };
    // Sony passes the full declared tile size even for tiles on the image edge.
    if tw > w {
        return Err(tile_error("Tile wider than image"));
    }
    if th > h {
        return Err(tile_error("Tile taller than image"));
    }
    if w % tw != 0 {
        return Err(tile_error("Tile overflows image horizontally"));
    }
    if h % th != 0 {
        return Err(tile_error("Tile overflows image vertically"));
    }
    let image = &mut state.image;
    image.dimensions = Point::new(w as i32, h as i32);
    image.create_data()?;
    let tile_size = Point::new(tw as i32, th as i32);
    let tiles_per_row = nx as usize;
    let decode_tiles = |image: &mut RawImage, tiles: &[Buffer<'_>]| -> Result<()> {
        for (tile, &data) in tiles.iter().enumerate() {
            let x = (tile % tiles_per_row) as u32 * tw;
            let y = (tile / tiles_per_row) as u32 * th;
            ljpeg::decode(
                ByteStream::new(data, Endianness::Little),
                image,
                Rectangle::new(Point::new(x as i32, y as i32), tile_size),
                tile_size,
                false,
            )
            .map_err(|error| tile_error(&error.message))?;
        }
        Ok(())
    };
    let workers = super::worker_count(ny as usize);
    if workers == 1 {
        decode_tiles(image, &tiles)?;
    } else {
        let layout = ljpeg::JpegLayout::from(&*image);
        let cpp = image.cpp();
        let tile_rows_per_worker = (ny as usize).div_ceil(workers);
        let stride = image.pitch() / size_of::<u16>();
        let band_len = stride * th as usize;
        std::thread::scope(|scope| {
            let workers: Vec<_> = tiles
                .chunks(tile_rows_per_worker * tiles_per_row)
                .zip(
                    image
                        .u16_storage_mut()?
                        .chunks_mut(tile_rows_per_worker * band_len),
                )
                .map(|(tile_rows, dest)| {
                    scope.spawn(move || {
                        for (tiles, dest) in tile_rows
                            .chunks(tiles_per_row)
                            .zip(dest.chunks_mut(band_len))
                        {
                            for (column, &data) in tiles.iter().enumerate() {
                                let first = column * tw as usize * cpp;
                                let end = first + tw as usize * cpp;
                                let mut rows: Vec<_> = dest
                                    .chunks_exact_mut(stride)
                                    .map(|row| &mut row[first..end])
                                    .collect();
                                if let Err(error) = ljpeg::decode_tile_rows(
                                    ByteStream::new(data, Endianness::Little),
                                    layout,
                                    tile_size,
                                    tile_size,
                                    false,
                                    &mut rows,
                                ) {
                                    // A failed band was never copied into the image.
                                    dest.fill(0);
                                    return Err(tile_error(&error.message));
                                }
                            }
                        }
                        Ok(())
                    })
                })
                .collect();
            for worker in workers {
                worker.join().expect("Sony lossless JPEG worker panicked")?;
            }
            Ok(())
        })?;
    }
    let size = raw.entry(TiffTag::SONYRAWIMAGESIZE)?;
    image.sub_frame(Rectangle::new(
        Point::default(),
        Point::new(size.get_u32(0)? as i32, size.get_u32(1)? as i32),
    ))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitstreams::BitWriter;
    use crate::common::{RawImage, RawImageType};

    #[test]
    fn arw1_decodes_zero_differences_across_both_row_parities() {
        let mut writer = BitWriter::new(BitOrder::Msb);
        for _ in 0..4 {
            writer.put(0b011, 3).unwrap();
        }
        let data = writer.finish();
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(2, 2);
        image.create_data().unwrap();
        arw1(&mut image, &data).unwrap();
        assert_eq!(image.u16_row(0, false).unwrap(), [0, 0]);
        assert_eq!(image.u16_row(1, false).unwrap(), [0, 0]);
    }

    #[test]
    fn arw2_writes_alternating_even_and_odd_pixel_groups() {
        let mut writer = BitWriter::new(BitOrder::Lsb);
        for _ in 0..2 {
            writer.put(10, 11).unwrap();
            writer.put(5, 11).unwrap();
            writer.put(0, 4).unwrap();
            writer.put(1, 4).unwrap();
            for _ in 0..14 {
                writer.put(0, 7).unwrap();
            }
        }
        let data = writer.finish();
        let curve: Vec<_> = (0..=0x4000).map(|value| value as u16).collect();
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(32, 1);
        image.create_data().unwrap();
        let lookup = TableLookup::new(&curve, true).unwrap();
        arw2(&mut image, &data, Some(&lookup)).unwrap();
        let row = image.u16_row(0, false).unwrap();
        assert!((19..=20).contains(&row[0]));
        assert!((19..=20).contains(&row[1]));
        assert!(row
            .iter()
            .enumerate()
            .filter(|(index, _)| *index > 1)
            .all(|(_, &value)| (9..=10).contains(&value)));
    }
}
