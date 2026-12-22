// SPDX-License-Identifier: GPL-2.0-or-later
// Classic TIFF/EXIF IFD decoding for scan metadata and embedded previews.
// Derived from Exiv2 0.28.9 TIFF parser structure (tiffimage, tiffvisitor).

use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteOrder {
    Little,
    Big,
}

impl ByteOrder {
    fn u16(self, bytes: &[u8]) -> Option<u16> {
        let b = bytes.get(..2)?;
        Some(match self {
            Self::Little => u16::from_le_bytes([b[0], b[1]]),
            Self::Big => u16::from_be_bytes([b[0], b[1]]),
        })
    }

    fn u32(self, bytes: &[u8]) -> Option<u32> {
        let b = bytes.get(..4)?;
        Some(match self {
            Self::Little => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            Self::Big => u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
        })
    }

    fn i32(self, bytes: &[u8]) -> Option<i32> {
        self.u32(bytes).map(|v| v as i32)
    }
}

#[derive(Clone, Debug)]
pub struct Entry<'a> {
    pub tag: u16,
    pub kind: u16,
    pub count: u32,
    pub data: &'a [u8],
}

impl<'a> Entry<'a> {
    pub fn ascii(&self) -> Option<String> {
        if self.kind != 2 {
            return None;
        }
        let text = String::from_utf8_lossy(self.data);
        Some(
            text.trim_end_matches('\0')
                .trim_end_matches(|c: char| c == '\0')
                .to_owned(),
        )
    }

    pub fn u32(&self, order: ByteOrder, index: u32) -> Option<u32> {
        match self.kind {
            1 | 7 => self.data.get(index as usize).copied().map(u32::from),
            3 => order.u16(self.data.get(index as usize * 2..)?).map(u32::from),
            4 | 9 => order.u32(self.data.get(index as usize * 4..)?),
            8 => order.u16(self.data.get(index as usize * 2..)?).map(u32::from),
            _ => None,
        }
    }

    pub fn rational(&self, order: ByteOrder, index: u32) -> Option<(i64, i64)> {
        let offset = index as usize * 8;
        let bytes = self.data.get(offset..offset + 8)?;
        match self.kind {
            5 => Some((
                i64::from(order.u32(bytes)?),
                i64::from(order.u32(&bytes[4..])?),
            )),
            10 => Some((
                i64::from(order.i32(bytes)?),
                i64::from(order.i32(&bytes[4..])?),
            )),
            _ => None,
        }
    }

    pub fn print(&self, order: ByteOrder) -> Option<String> {
        match self.kind {
            2 => self.ascii(),
            5 | 10 if self.count == 1 => {
                let (n, d) = self.rational(order, 0)?;
                Some(format!("{n}/{d}"))
            }
            5 | 10 => {
                let mut parts = Vec::new();
                for i in 0..self.count {
                    let (n, d) = self.rational(order, i)?;
                    parts.push(format!("{n}/{d}"));
                }
                Some(parts.join(" "))
            }
            1 | 3 | 4 | 6 | 8 | 9 if self.count == 1 => self.u32(order, 0).map(|v| v.to_string()),
            1 | 3 | 4 | 6 | 7 | 8 | 9 => {
                let mut parts = Vec::new();
                for i in 0..self.count.min(32) {
                    parts.push(self.u32(order, i)?.to_string());
                }
                Some(parts.join(" "))
            }
            _ => None,
        }
    }
}

fn type_width(kind: u16) -> Option<u32> {
    Some(match kind {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 => 4,
        5 | 10 | 12 => 8,
        _ => return None,
    })
}

pub fn byte_order(header: &[u8]) -> Option<(ByteOrder, u32)> {
    if header.len() < 8 {
        return None;
    }
    let order = match &header[..2] {
        b"II" => ByteOrder::Little,
        b"MM" => ByteOrder::Big,
        _ => return None,
    };
    let magic = order.u16(&header[2..])?;
    // Classic TIFF (42), Panasonic RW2 (0x55), Olympus ORF (0x4F52 / 0x5352).
    if !matches!(magic, 42 | 0x55 | 0x4F52 | 0x5352) {
        return None;
    }
    Some((order, order.u32(&header[4..])?))
}

pub fn parse_ifd<'a>(
    data: &'a [u8],
    order: ByteOrder,
    offset: u32,
) -> Option<(Vec<Entry<'a>>, u32)> {
    let offset = offset as usize;
    let count = order.u16(data.get(offset..)?)? as usize;
    if count > 4096 {
        return None;
    }
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let start = offset + 2 + i * 12;
        let raw = data.get(start..start + 12)?;
        let tag = order.u16(raw)?;
        let kind = order.u16(&raw[2..])?;
        let n = order.u32(&raw[4..])?;
        let width = type_width(kind).unwrap_or(1);
        let bytes = n.checked_mul(width)?;
        let data_bytes = if bytes <= 4 {
            raw.get(8..8 + bytes as usize)?
        } else {
            let value_off = order.u32(&raw[8..])? as usize;
            data.get(value_off..value_off.checked_add(bytes as usize)?)?
        };
        entries.push(Entry {
            tag,
            kind,
            count: n,
            data: data_bytes,
        });
    }
    let next_at = offset + 2 + count * 12;
    let next = order.u32(data.get(next_at..)?)?;
    Some((entries, next))
}

pub fn find<'a>(entries: &'a [Entry<'a>], tag: u16) -> Option<&'a Entry<'a>> {
    entries.iter().find(|entry| entry.tag == tag)
}

/// Walk IFD0, the next-IFD chain, Exif/GPS IFDs and SubIFDs.
pub fn walk_ifds<'a>(data: &'a [u8], order: ByteOrder, first: u32) -> Vec<(u32, Vec<Entry<'a>>)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut stack = vec![first];
    while let Some(offset) = stack.pop() {
        if offset == 0 || !seen.insert(offset) {
            continue;
        }
        let Some((entries, next)) = parse_ifd(data, order, offset) else {
            continue;
        };
        if let Some(exif) = find(&entries, 0x8769).and_then(|e| e.u32(order, 0)) {
            stack.push(exif);
        }
        if let Some(gps) = find(&entries, 0x8825).and_then(|e| e.u32(order, 0)) {
            stack.push(gps);
        }
        if let Some(sub) = find(&entries, 0x014A) {
            for i in 0..sub.count {
                if let Some(off) = sub.u32(order, i) {
                    stack.push(off);
                }
            }
        }
        if next != 0 {
            stack.push(next);
        }
        out.push((offset, entries));
    }
    out
}

pub fn nikon_preview_ifd(maker: &[u8]) -> Option<(ByteOrder, u32, usize)> {
    // Nikon type 3: "Nikon\0" version pad, then a TIFF header.
    if maker.len() < 18 || &maker[..6] != b"Nikon\0" {
        return None;
    }
    let tiff = 10usize;
    let (order, first) = byte_order(maker.get(tiff..)?)?;
    let (entries, _) = parse_ifd(maker.get(tiff..)?, order, first)?;
    let preview = find(&entries, 0x0011)?.u32(order, 0)?;
    Some((order, preview, tiff))
}
