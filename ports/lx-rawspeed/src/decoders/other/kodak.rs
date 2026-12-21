// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decompressors/KodakDecompressor.cpp and tiff/TiffIFD.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014 Pedro Côrte-Real
// Copyright (C) 2017 Roman Lebedev

use crate::adt::NonOverlappingRanges;
use crate::common::RawImage;
use crate::decoders::decoder_error;
use crate::io::{Buffer, ByteStream, DataBuffer, Endianness};
use crate::lookup::TableLookup;
use crate::tiff::{tiff_error, trim_spaces, TiffEntry, TiffIfd, TiffTag, TiffType};
use crate::{ErrorKind, Result};

#[derive(Default)]
pub(super) struct PrivateIfd<'a> {
    entries: Vec<TiffEntry<'a>>,
    children: Vec<PrivateIfd<'a>>,
}

impl<'a> PrivateIfd<'a> {
    pub(super) fn entry(&self, tag: TiffTag) -> Option<&TiffEntry<'a>> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.tag == tag)
            .or_else(|| self.children.iter().find_map(|ifd| ifd.entry(tag)))
    }
}

pub(super) fn private_ifd<'a>(ifd: &TiffIfd<'a>, tag: TiffTag) -> Result<PrivateIfd<'a>> {
    let entry = ifd
        .entry_recursive(tag)
        .ok_or_else(|| decoder_error("Couldn't find the Kodak IFD offset"))?;
    let mut ranges = NonOverlappingRanges::default();
    let mut directories = 0;
    read_private_ifd(
        entry.root_data,
        entry.get_u32(0)?,
        &mut ranges,
        0,
        &mut directories,
        "",
    )
}

// Kodak pointers address a directory directly within the original TIFF base.
fn read_private_ifd<'a>(
    root: DataBuffer<'a>,
    offset: u32,
    ranges: &mut NonOverlappingRanges,
    depth: u8,
    directories: &mut u8,
    inherited_make: &str,
) -> Result<PrivateIfd<'a>> {
    if depth > 5 || *directories == 29 {
        return Err(tiff_error("TIFF IFD limit exceeded"));
    }
    *directories += 1;
    let mut ifd = PrivateIfd::default();
    if offset == u32::MAX {
        return Ok(ifd);
    }
    let mut input = ByteStream::new(root.buffer, root.order);
    input.set_position(offset)?;
    let count = u32::from(input.get::<u16>()?);
    let bytes = 6 + count * 12;
    let directory = root.buffer.subview(offset, bytes)?.bytes();
    let start = directory.as_ptr() as usize;
    if !ranges.insert(start..start + directory.len()) {
        return Err(tiff_error("Two IFD's overlap. Raw corrupt!"));
    }
    let mut children = 0;
    for _ in 0..count {
        let tag = TiffTag(input.get()?);
        let raw_kind = input.get::<u16>()?;
        let (kind, width) = match raw_kind {
            0 => (TiffType::None, 1),
            1 => (TiffType::Byte, 1),
            2 => (TiffType::Ascii, 1),
            3 => (TiffType::Short, 2),
            4 => (TiffType::Long, 4),
            5 => (TiffType::Rational, 8),
            6 => (TiffType::SByte, 1),
            7 => (TiffType::Undefined, 1),
            8 => (TiffType::SShort, 2),
            9 => (TiffType::SLong, 4),
            10 => (TiffType::SRational, 8),
            11 => (TiffType::Float, 4),
            12 => (TiffType::Double, 8),
            13 => (TiffType::Offset, 4),
            _ => {
                return Err(tiff_error(format!(
                    "Error reading TIFF structure. Unknown Type 0x{raw_kind:x} encountered."
                )))
            }
        };
        let count = input.get::<u32>()?;
        let size = count
            .checked_mul(width)
            .ok_or_else(|| tiff_error("integer overflow in size calculation."))?;
        let data_offset = if size <= 4 {
            let inline = input.position();
            input.skip(4)?;
            inline
        } else {
            input.get::<u32>()?
        };
        let data = match input.substream(data_offset, size) {
            Ok(data) => data,
            Err(e) if e.kind == ErrorKind::Io => continue,
            Err(e) => return Err(e),
        };
        let entry = TiffEntry::from_stream(tag, kind, count, data, root)?;
        if !matches!(
            tag,
            TiffTag::MAKERNOTE
                | TiffTag::MAKERNOTE_ALT
                | TiffTag::SUBIFDS
                | TiffTag::FUJI_RAW_IFD
                | TiffTag::EXIFIFDPOINTER
        ) {
            ifd.entries.push(entry);
            continue;
        }
        let nested = (|| {
            let local_make = ifd
                .entry(TiffTag::MAKE)
                .map(|make| make.get_string().map(trim_spaces))
                .transpose()?
                .map(|make| String::from_utf8_lossy(make).into_owned());
            let make = local_make.as_deref().unwrap_or(inherited_make);
            if matches!(tag, TiffTag::MAKERNOTE | TiffTag::MAKERNOTE_ALT) {
                let note = if size <= 4 {
                    data
                } else {
                    let mut note = input;
                    note.set_position(data_offset)?;
                    note
                };
                let note = maker_note(note, make)?;
                push_directory(
                    &mut ifd,
                    &mut children,
                    ranges,
                    depth,
                    directories,
                    make,
                    DataBuffer {
                        buffer: note.buffer(),
                        order: note.byte_order(),
                    },
                    note.position(),
                )?;
            } else {
                for i in 0..count {
                    push_directory(
                        &mut ifd,
                        &mut children,
                        ranges,
                        depth,
                        directories,
                        make,
                        root,
                        entry.get_u32(i)?,
                    )?;
                }
            }
            Ok::<_, crate::Error>(())
        })();
        if nested.is_err() {
            ifd.entries.push(entry);
        }
    }
    Ok(ifd)
}

fn push_directory<'a>(
    ifd: &mut PrivateIfd<'a>,
    children: &mut u8,
    ranges: &mut NonOverlappingRanges,
    depth: u8,
    directories: &mut u8,
    make: &str,
    root: DataBuffer<'a>,
    offset: u32,
) -> Result<()> {
    if *children == 10 {
        return Err(tiff_error("TIFF IFD has 11 SubIFDs"));
    }
    *children += 1;
    ifd.children.push(read_private_ifd(
        root,
        offset,
        ranges,
        depth + 1,
        directories,
        make,
    )?);
    Ok(())
}

// The shared TIFF entry point requires a file header, so the directly
// addressed Kodak directory also needs the maker-note rebasing rules here.
fn maker_note<'a>(mut data: ByteStream<'a>, make: &str) -> Result<ByteStream<'a>> {
    let (rebase, skip, order) = if data.has_pattern_at(b"AOC\0", 0) {
        (false, 6, Some(4))
    } else if data.has_pattern_at(b"PENTAX", 0) {
        (true, 10, Some(8))
    } else if data.has_pattern_at(b"FUJIFILM\x0c\0\0\0", 0) {
        data.set_byte_order(Endianness::Little);
        (true, 12, None)
    } else if data.has_pattern_at(b"Nikon\0\x02", 0) {
        data.skip(10)?;
        (true, 8, Some(0))
    } else if data.has_pattern_at(b"OLYMPUS", 0) {
        (true, 12, None)
    } else if data.has_pattern_at(b"OLYMP", 0) {
        (true, 8, None)
    } else if data.has_pattern_at(b"OM SYSTEM", 0) {
        (true, 16, None)
    } else if data.has_pattern_at(b"EPSON", 0) {
        (false, 8, None)
    } else if data.has_pattern_at(b"Apple iOS", 0) {
        (true, 14, Some(12))
    } else if data.has_pattern_at(b"Exif", 6) {
        (false, 20, Some(12))
    } else if make == "SAMSUNG" {
        (true, 0, None)
    } else {
        if data.skip_prefix(b"II") {
            data.set_byte_order(Endianness::Little);
        } else if data.skip_prefix(b"MM") {
            data.set_byte_order(Endianness::Big);
        }
        (false, 0, None)
    };
    if rebase {
        data = data.tail_stream(data.position())?;
    }
    if let Some(offset) = order {
        let order = if data.has_pattern_at(b"II", offset) {
            Endianness::Little
        } else if data.has_pattern_at(b"MM", offset) {
            Endianness::Big
        } else {
            return Err(tiff_error("Failed to parse TIFF maker-note endianness"));
        };
        data.set_byte_order(order);
    }
    data.skip(skip)?;
    Ok(data)
}

pub(super) fn decompress(
    data: Buffer<'_>,
    image: &mut RawImage,
    depth: u32,
    lookup: Option<&TableLookup>,
) -> Result<()> {
    let width = image.dimensions.x as usize;
    let height = image.dimensions.y as usize;
    let mut input = ByteStream::new(data, Endianness::Little);
    input.peek_bytes((width * height / 2) as u32)?;
    image.create_data()?;
    let mut random = 0;
    for y in 0..height {
        let row = image.u16_row_mut(y, false)?;
        for segment in row[..width].chunks_mut(256) {
            let mut lengths = [0; 256];
            for pair in lengths[..segment.len()].as_chunks_mut::<2>().0 {
                let lengths = input.get::<u8>()?;
                *pair = [lengths & 15, lengths >> 4];
            }
            let (mut cache, mut bits) = if segment.len() % 8 == 4 {
                let bytes = [input.get::<u8>()?, input.get::<u8>()?];
                (u64::from(u16::from_be_bytes(bytes)), 16)
            } else {
                (0, 0)
            };
            let mut predictors = [0i32; 2];
            for (i, (sample, len)) in segment.iter_mut().zip(lengths).enumerate() {
                if bits < len {
                    let [a, b, c, d]: [u8; 4] = input.get_bytes(4)?.try_into().unwrap();
                    cache |= u64::from(u32::from_le_bytes([b, a, d, c])) << bits;
                    bits += 32;
                }
                let mask = (1 << len) - 1;
                let value = (cache as i32) & mask;
                cache >>= len;
                bits -= len;
                let diff = if len != 0 && value < (1 << (len - 1)) {
                    value - mask
                } else {
                    value
                };
                let predictor = &mut predictors[i % 2];
                *predictor += diff;
                if !(0..1 << depth).contains(predictor) {
                    return Err(decoder_error(format!(
                        "Value out of bounds {} (bps = {depth})",
                        *predictor
                    )));
                }
                let value = *predictor as u16;
                *sample = lookup.map_or(value, |table| table.lookup(value, &mut random));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adt::Point;
    use crate::common::RawImageType;

    #[test]
    fn short_segment_swaps_refill_bytes_and_resets_both_predictors() {
        let row = [0xcc, 0x66, 0xe8, 0xfd, 0x84, 0x90, 0x00, 0x08];
        let bytes = [row, row].concat();
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(4, 2);
        decompress(Buffer::new(&bytes).unwrap(), &mut image, 12, None).unwrap();
        for y in 0..2 {
            assert_eq!(
                &image.u16_row(y, false).unwrap()[..4],
                &[2301, 2318, 2242, 2352]
            );
        }
    }
}
