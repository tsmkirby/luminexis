// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's SR2 private TIFF calibration reader.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::Sony;
use crate::tiff::TiffDirectory;
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

impl Sony<'_> {
    pub(super) fn sr2_black(&self) -> Result<[u16; 4], Error> {
        let at = self.private_ifd.ok_or(UnsupportedFormat)?;
        let (order, _) = TiffDirectory::header(self.data)?;
        let mut block = [None; 3];
        for tag in TiffDirectory::at(self.data, order, at)?.0.tags() {
            let tag = tag?;
            match tag.id {
                0x7200 => block[0] = tag.long(0),
                0x7201 => block[1] = tag.long(0),
                0x7221 => block[2] = tag.long(0),
                _ => {}
            }
        }
        let [Some(offset), Some(length), Some(key)] = block else {
            return Err(UnsupportedFormat);
        };
        let start = offset as usize;
        let length = length as usize;
        if !(2..10_240_000).contains(&length) {
            return Err(InvalidRawImage);
        }
        let mut bytes = self
            .data
            .get(start..)
            .and_then(|tail| tail.get(..length))
            .ok_or(InvalidRawImage)?
            .to_vec();
        decode_with_file_key(&mut bytes, key);
        let entries = usize::from(order.u16(&bytes));
        if entries > 1000 {
            return Err(InvalidRawImage);
        }
        let entries = bytes.get(2..2 + entries * 12).ok_or(InvalidRawImage)?;
        let mut black = None;
        for entry in entries.as_chunks::<12>().0 {
            let fields = match order.u16(entry) {
                0x7300 => [0, 1, 2, 3],
                0x7310 => [0, 1, 3, 2],
                _ => continue,
            };
            let size = match order.u16(&entry[2..]) {
                3 => 2,
                4 => 4,
                _ => continue,
            };
            if order.u32(&entry[4..]) != 4 {
                continue;
            }
            let offset = (order.u32(&entry[8..]) as usize)
                .checked_sub(start)
                .ok_or(InvalidRawImage)?;
            let value = bytes
                .get(offset..offset + 4 * size)
                .ok_or(InvalidRawImage)?;
            black = Some(fields.map(|index| order.u16(&value[index * size..])));
        }
        black.ok_or(UnsupportedFormat)
    }
}

/// Decode the SR2 block with the key carried by its TIFF directory.
fn decode_with_file_key(data: &mut [u8], mut key: u32) {
    let mut stream = [0u32; 128];
    for word in &mut stream[..4] {
        key = key.wrapping_mul(48_828_125).wrapping_add(1);
        *word = key;
    }
    stream[3] = stream[3] << 1 | (stream[0] ^ stream[2]) >> 31;
    for i in 4..127 {
        stream[i] = (stream[i - 4] ^ stream[i - 2]) << 1 | (stream[i - 3] ^ stream[i - 1]) >> 31;
    }
    for (i, bytes) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let i = (i + 127) & 127;
        let mask = stream[(i + 1) & 127] ^ stream[(i + 65) & 127];
        stream[i] = mask;
        *bytes = (u32::from_be_bytes(*bytes) ^ mask).to_be_bytes();
    }
}
