// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed parsers/FiffParser.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use crate::io::{Buffer, ByteStream, Endianness};
use crate::tiff::{IfdCount, TiffEntry, TiffIfd, TiffRoot, TiffTag, TiffType};
use crate::{Error, ErrorKind, Result};

/// Parse the ordinary TIFF and the additional Fuji directories in a RAF file.
pub fn parse_fiff(file: Buffer<'_>) -> Result<TiffRoot<'_>> {
    let mut stream = ByteStream::new(file, Endianness::Big);
    stream.skip(0x54)?;
    let first = stream.get::<u32>()?;
    if first >= u32::MAX - 12 {
        return Err(fiff_error("Not Fiff. First IFD too far away"));
    }
    let first = first + 12;
    stream.skip(4)?;
    let third = stream.get::<u32>()?;
    stream.skip(4)?;
    let second = stream.get::<u32>()?;
    let mut count = IfdCount::default();
    let mut root = TiffRoot::parse_counted(file.tail(first)?, &mut count, None)?;
    count.reserve_child()?;
    let mut extra = TiffIfd::default();
    if file.is_valid(second, 1) {
        match TiffRoot::parse_counted(
            file.tail(second)?,
            &mut IfdCount::default(),
            Some(&mut count),
        ) {
            Ok(raw) => root.ifd.push_child(raw.ifd),
            Err(error) if error.kind == ErrorKind::TiffParser => {
                if second <= first {
                    return Err(fiff_error(
                        "Fiff is corrupted: second IFD is not after the first IFD",
                    ));
                }
                extra.add(TiffEntry::synthetic_u32(
                    TiffTag::FUJI_STRIPOFFSETS,
                    TiffType::Offset,
                    second - first,
                    root.data,
                ));
                extra.add(TiffEntry::synthetic_u32(
                    TiffTag::FUJI_STRIPBYTECOUNTS,
                    TiffType::Long,
                    file.len() - second,
                    root.data,
                ));
            }
            Err(error) => return Err(error),
        }
    }
    if file.is_valid(third, 1) {
        let mut entries = ByteStream::new(file.tail(third)?, Endianness::Big);
        let count = entries.get::<u32>()?;
        if count > 255 {
            return Err(fiff_error("Too many entries"));
        }
        for _ in 0..count {
            let tag = TiffTag(entries.get()?);
            let length = u32::from(entries.get::<u16>()?);
            let (kind, count) = match tag {
                TiffTag::FUJI_RAWIMAGEFULLSIZE
                | TiffTag::FUJI_RAWIMAGECROPTOPLEFT
                | TiffTag::FUJI_RAWIMAGECROPPEDSIZE
                | TiffTag::FUJIOLDWB => (TiffType::Short, length / 2),
                _ => (TiffType::Undefined, length),
            };
            extra.add(TiffEntry::from_stream(
                tag,
                kind,
                count,
                entries.get_stream(length)?,
                root.data,
            )?);
        }
    }
    root.ifd.push_child(extra);
    Ok(root)
}

pub(crate) fn fiff_error(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::FiffParser, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fiff_wraps_an_older_raw_strip_and_inline_directory() {
        let mut bytes = vec![0; 192];
        bytes[..16].copy_from_slice(b"FUJIFILMCCD-RAW ");
        bytes[0x54..0x58].copy_from_slice(&108u32.to_be_bytes());
        bytes[0x5c..0x60].copy_from_slice(&136u32.to_be_bytes());
        bytes[0x64..0x68].copy_from_slice(&160u32.to_be_bytes());
        bytes[120..128].copy_from_slice(b"II\x2a\0\0\0\0\0");
        bytes[136..148].copy_from_slice(&[0, 0, 0, 1, 1, 0, 0, 4, 0, 50, 0, 80]);
        let root = parse_fiff(Buffer::new(&bytes).unwrap()).unwrap();
        assert_eq!(
            root.ifd
                .entry_recursive(TiffTag::FUJI_STRIPOFFSETS)
                .unwrap()
                .get_u32(0)
                .unwrap(),
            40
        );
        let size = root
            .ifd
            .entry_recursive(TiffTag::FUJI_RAWIMAGEFULLSIZE)
            .unwrap();
        assert_eq!(size.get_u16(1).unwrap(), 80);
    }
}
