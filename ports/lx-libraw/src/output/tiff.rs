// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/write/file_write.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{ExportMetadata, Raster};

// Byte offsets of the pinned UCRT LibRaw tiff_hdr fields.
const IFD: usize = 10;
const EXIF: usize = 294;
const GPS_IFD: usize = 346;
const BITS: usize = 468;
const RATIONALS: usize = 476;
const GPS: usize = 516;
const DESCRIPTION: usize = 620;
const MAKE: usize = 1132;
const MODEL: usize = 1196;
const SOFTWARE: usize = 1260;
const DATE: usize = 1292;
const ARTIST: usize = 1312;
pub(super) const HEADER_SIZE: usize = 1376;

const BYTE: u16 = 1;
const ASCII: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;
const UNDEFINED: u16 = 7;

pub(super) fn header(
    meta: &ExportMetadata<'_>,
    flip: u8,
    full: Option<(&Raster<'_>, u32)>,
) -> [u8; HEADER_SIZE] {
    let mut header = Header([0; HEADER_SIZE]);
    header.0[..4].copy_from_slice(b"II\x2a\0");
    header.word(4, IFD as u32);
    let exposure =
        [meta.shutter, meta.aperture, meta.focal_length].map(|f| (f * 1_000_000.) as i32 as u32);
    for (i, (num, denom)) in [
        (300, 1),
        (300, 1),
        (exposure[0], 1_000_000),
        (exposure[1], 1_000_000),
        (exposure[2], 1_000_000),
    ]
    .into_iter()
    .enumerate()
    {
        header.word(RATIONALS + 8 * i, num);
        header.word(RATIONALS + 8 * i + 4, denom);
    }
    for (offset, capacity, bytes) in [
        (DESCRIPTION, 512, meta.description.as_bytes()),
        (MAKE, 64, meta.make.as_bytes()),
        (MODEL, 64, meta.model.as_bytes()),
        (SOFTWARE, 32, b"dcraw v9.26"),
        (DATE, 20, meta.local_date),
        (ARTIST, 64, meta.artist.as_bytes()),
    ] {
        for (dest, &src) in header.0[offset..offset + capacity].iter_mut().zip(bytes) {
            if src == 0 {
                break;
            }
            *dest = src;
        }
    }

    if let Some((raster, _)) = full {
        let (colors, bits) = (
            u32::from(raster.options.colors),
            u32::from(raster.options.bits),
        );
        header.tag(IFD, 254, LONG, 1, 0);
        header.tag(IFD, 256, LONG, 1, raster.width as u32);
        header.tag(IFD, 257, LONG, 1, raster.height as u32);
        header.tag(
            IFD,
            258,
            SHORT,
            colors,
            if colors > 2 { BITS as u32 } else { bits },
        );
        for index in 0..4 {
            header.short(BITS + 2 * index, bits as u16);
        }
        header.tag(IFD, 259, SHORT, 1, 1);
        header.tag(IFD, 262, SHORT, 1, 1 + u32::from(colors > 1));
    }
    header.ascii(IFD, 270, DESCRIPTION, 512);
    header.ascii(IFD, 271, MAKE, 64);
    header.ascii(IFD, 272, MODEL, 64);
    if let Some((raster, profile_size)) = full {
        header.tag(IFD, 273, LONG, 1, HEADER_SIZE as u32 + profile_size);
        header.tag(IFD, 277, SHORT, 1, u32::from(raster.options.colors));
        header.tag(IFD, 278, LONG, 1, raster.height as u32);
        header.tag(IFD, 279, LONG, 1, raster.size as u32);
    } else {
        header.tag(
            IFD,
            274,
            SHORT,
            1,
            u32::from(b"12435867"[usize::from(flip)] - b'0'),
        );
    }
    header.tag(IFD, 282, RATIONAL, 1, RATIONALS as u32);
    header.tag(IFD, 283, RATIONAL, 1, (RATIONALS + 8) as u32);
    header.tag(IFD, 284, SHORT, 1, 1);
    header.tag(IFD, 296, SHORT, 1, 2);
    header.ascii(IFD, 305, SOFTWARE, 32);
    header.ascii(IFD, 306, DATE, 20);
    header.ascii(IFD, 315, ARTIST, 64);
    header.tag(IFD, 34665, LONG, 1, EXIF as u32);
    if let Some((_, size)) = full.filter(|&(_, size)| size != 0) {
        header.tag(IFD, 34675, UNDEFINED, size, HEADER_SIZE as u32);
    }
    header.tag(EXIF, 33434, RATIONAL, 1, (RATIONALS + 16) as u32);
    header.tag(EXIF, 33437, RATIONAL, 1, (RATIONALS + 24) as u32);
    header.tag(EXIF, 34855, SHORT, 1, meta.iso as i32 as u32);
    header.tag(EXIF, 37386, RATIONAL, 1, (RATIONALS + 32) as u32);
    if let Some(gps) = meta.gps.filter(|gps| gps[1] != 0) {
        header.tag(IFD, 34853, LONG, 1, GPS_IFD as u32);
        header.tag(GPS_IFD, 0, BYTE, 4, 0x202);
        header.gps_ref(1, gps[29] as u8);
        header.tag(GPS_IFD, 2, RATIONAL, 3, GPS as u32);
        header.gps_ref(3, gps[30] as u8);
        header.tag(GPS_IFD, 4, RATIONAL, 3, (GPS + 24) as u32);
        header.tag(GPS_IFD, 5, BYTE, 1, gps[31]);
        header.tag(GPS_IFD, 6, RATIONAL, 1, (GPS + 72) as u32);
        header.tag(GPS_IFD, 7, RATIONAL, 3, (GPS + 48) as u32);
        header.ascii(GPS_IFD, 18, GPS + 80, 12);
        header.ascii(GPS_IFD, 29, GPS + 92, 12);
        for (index, &value) in gps[..26].iter().enumerate() {
            header.word(GPS + 4 * index, value);
        }
    }
    header.0
}

struct Header([u8; HEADER_SIZE]);

impl Header {
    fn short(&mut self, offset: usize, value: u16) {
        self.0[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn word(&mut self, offset: usize, value: u32) {
        self.0[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn tag(&mut self, ifd: usize, id: u16, kind: u16, count: u32, value: u32) {
        let len = u16::from_le_bytes([self.0[ifd], self.0[ifd + 1]]);
        self.short(ifd, len + 1);
        let at = ifd + 2 + 12 * usize::from(len);
        self.short(at, id);
        self.short(at + 2, kind);
        self.word(at + 4, count);
        self.word(at + 8, value);
    }

    fn ascii(&mut self, ifd: usize, id: u16, offset: usize, capacity: usize) {
        let count = self.0[offset..offset + capacity - 1]
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(capacity - 1)
            + 1;
        let value = if count <= 4 {
            u32::from_le_bytes(self.0[offset..offset + 4].try_into().unwrap())
        } else {
            offset as u32
        };
        self.tag(ifd, id, ASCII, count as u32, value);
    }

    fn gps_ref(&mut self, id: u16, value: u8) {
        self.tag(
            GPS_IFD,
            id,
            ASCII,
            1 + u32::from(value != 0),
            u32::from(value),
        );
    }
}
