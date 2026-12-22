// SPDX-License-Identifier: GPL-2.0-or-later
// Derived from Exiv2 0.28.9 makernote_int.cpp and tiffimage_int.cpp.
// Copyright (C) 2004-2022 Exiv2 authors.

use super::{exif_groups, BTreeMap, ExifDatum, ExifKey, TiffError, Value};
use crate::value::{ByteOrder, TypeId};

mod arrays;
pub(super) use arrays::array_layout;

pub(super) struct ArrayLayout {
    ifd: u32,
    order: ByteOrder,
    concat_gaps: bool,
    default: TypeId,
    fields: &'static [(usize, TypeId, usize)],
}

impl ArrayLayout {
    pub fn decode(
        &self,
        bytes: &[u8],
        parent_order: ByteOrder,
        indices: &mut BTreeMap<u32, i32>,
    ) -> Result<Vec<ExifDatum>, TiffError> {
        let group = exif_groups()
            .iter()
            .find(|group| group.id == self.ifd)
            .ok_or(TiffError::UnsupportedGroup(self.ifd))?;
        let order = if self.order == ByteOrder::Invalid {
            parent_order
        } else {
            self.order
        };
        let step = self.default.size();
        let mut offset = 0;
        let mut fields = self.fields.iter().peekable();
        let mut elements = Vec::new();
        while offset < bytes.len() {
            while fields.peek().is_some_and(|field| field.0 < offset) {
                fields.next();
            }
            let (kind, size) = match fields.peek() {
                Some(&&(at, kind, count)) if at == offset => {
                    fields.next();
                    (kind, kind.size() * count)
                }
                next if self.concat_gaps => {
                    let gap = next.map_or(bytes.len(), |field| field.0) - offset;
                    let kind = if gap.is_multiple_of(step) {
                        self.default
                    } else {
                        TypeId::UNDEFINED
                    };
                    (kind, gap)
                }
                _ => (self.default, step),
            };
            let size = size.min(bytes.len() - offset);
            let mut key = ExifKey::new((offset / step) as u16, group.name)
                .map_err(|_| TiffError::UnsupportedGroup(self.ifd))?;
            let value = Value::from_bytes(kind, &bytes[offset..offset + size], order)
                .map_err(TiffError::Value)?;
            let index = indices.entry(self.ifd).or_default();
            *index += 1;
            key.set_index(*index);
            elements.push(ExifDatum::new(key, Some(value)));
            offset += size;
        }
        Ok(elements)
    }
}

pub(super) struct Layout {
    pub ifd: u32,
    pub order: ByteOrder,
    pub offset: usize,
    pub base: usize,
}

impl Layout {
    pub fn metadata(&self, offset: usize) -> Result<[ExifDatum; 2], TiffError> {
        let offset = u32::try_from(offset).map_err(|_| TiffError::InvalidHeader)?;
        let key = |tag| ExifKey::new(tag, "MakerNote").expect("known MakerNote group");
        let location = Value::from_bytes(TypeId::LONG, &offset.to_le_bytes(), ByteOrder::Little)
            .map_err(TiffError::Value)?;
        let order = match self.order {
            ByteOrder::Little => b"II\0",
            _ => b"MM\0",
        };
        let order =
            Value::from_bytes(TypeId::ASCII, order, self.order).map_err(TiffError::Value)?;
        Ok([
            ExifDatum::new(key(1), Some(location)),
            ExifDatum::new(key(2), Some(order)),
        ])
    }
}

pub(super) fn layout(
    make: &[u8],
    tag: u16,
    bytes: &[u8],
    start: usize,
    order: ByteOrder,
) -> Option<Layout> {
    let has = |signature: &[u8], minimum| bytes.len() >= minimum && bytes.starts_with(signature);
    let mut order = order;
    let (group, relative, base) = if make.starts_with(b"Canon") && bytes.len() >= 14 {
        ("Canon", 0, 0)
    } else if make.starts_with(b"NIKON") {
        let header = bytes.get(10..18).and_then(nikon_header);
        if !bytes.starts_with(b"Nikon\0") && bytes.len() >= 18 {
            ("Nikon1", 0, 0)
        } else if has(b"Nikon\0", 36) && header.is_some() {
            let (embedded_order, relative) = header?;
            order = embedded_order;
            (
                "Nikon3",
                10usize.checked_add(relative)?,
                start.checked_add(10)?,
            )
        } else if has(b"Nikon\0", 26) && header.is_none() {
            ("Nikon2", 8, 0)
        } else {
            return None;
        }
    } else if make.starts_with(b"OLYMPUS") || make.starts_with(b"OM Digital") {
        if has(b"OM SYSTEM\0\0\0II", 34) {
            ("Olympus2", 16, start)
        } else if make.starts_with(b"OLYMPUS") && has(b"OLYMPUS\0II", 30) {
            ("Olympus2", 12, start)
        } else if make.starts_with(b"OLYMPUS") && has(b"OLYMP\0", 26) {
            ("Olympus", 8, 0)
        } else {
            return None;
        }
    } else if make.starts_with(b"Panasonic") && has(b"Panasonic", 26) {
        ("Panasonic", 12, 0)
    } else if make.starts_with(b"PENTAX") || make.starts_with(b"RICOH") {
        if has(b"PENTAX \0", 28) {
            let group = if tag == 0xc634 { "PentaxDng" } else { "Pentax" };
            (group, 10, start)
        } else if has(b"AOC\0", 24) {
            ("Pentax", 6, 0)
        } else {
            return None;
        }
    } else if make.starts_with(b"SONY") {
        if has(b"SONY DSC \0\0\0", 26) {
            ("Sony1", 12, 0)
        } else if !bytes.starts_with(b"SONY DSC \0\0\0") && bytes.len() >= 18 {
            ("Sony2", 0, 0)
        } else {
            return None;
        }
    } else if (make.starts_with(b"Minolta") || make.starts_with(b"KONICA MINOLTA"))
        && bytes.len() >= 14
    {
        ("Minolta", 0, 0)
    } else if make.starts_with(b"FUJI") && has(b"FUJIFILM", 30) {
        order = ByteOrder::Little;
        (
            "Fujifilm",
            u32::from_le_bytes(bytes[8..12].try_into().ok()?) as usize,
            start,
        )
    } else if make.starts_with(b"SAMSUNG") {
        if has(b"AOC\0", 24) {
            ("Pentax", 6, 0)
        } else if !bytes.starts_with(b"AOC\0") && bytes.len() >= 18 {
            ("Samsung2", 0, start)
        } else {
            return None;
        }
    } else if (make.starts_with(b"SIGMA") || make.starts_with(b"FOVEON"))
        && (has(b"SIGMA\0\0\0", 28) || has(b"FOVEON\0\0", 28))
    {
        ("Sigma", 10, 0)
    } else if make.starts_with(b"CASIO") {
        if has(b"QVC\0\0\0", 7) {
            order = ByteOrder::Big;
            ("Casio2", 6, 0)
        } else if bytes.len() >= 14 {
            ("Casio", 0, 0)
        } else {
            return None;
        }
    } else {
        return None;
    };
    Some(Layout {
        ifd: ifd_id(group),
        order,
        offset: start.checked_add(relative)?,
        base,
    })
}

fn nikon_header(bytes: &[u8]) -> Option<(ByteOrder, usize)> {
    let offset = bytes[4..8].try_into().ok()?;
    match &bytes[..4] {
        b"II*\0" => Some((ByteOrder::Little, u32::from_le_bytes(offset) as usize)),
        b"MM\0*" => Some((ByteOrder::Big, u32::from_be_bytes(offset) as usize)),
        _ => None,
    }
}

pub(super) fn sub_ifd(group: &str, tag: u16) -> Option<u32> {
    let child = match (group, tag) {
        ("Nikon3", 0x0011) => "NikonPreview",
        ("Olympus2", 0x2010) => "OlympusEq",
        ("Olympus2", 0x2020) => "OlympusCs",
        ("Olympus2", 0x2030) => "OlympusRd",
        ("Olympus2", 0x2031) => "OlympusRd2",
        ("Olympus2", 0x2040) => "OlympusIp",
        ("Olympus2", 0x2050) => "OlympusFi",
        ("Olympus2", 0x2100) => "OlympusFe1",
        ("Olympus2", 0x2200) => "OlympusFe2",
        ("Olympus2", 0x2300) => "OlympusFe3",
        ("Olympus2", 0x2400) => "OlympusFe4",
        ("Olympus2", 0x2500) => "OlympusFe5",
        ("Olympus2", 0x2600) => "OlympusFe6",
        ("Olympus2", 0x2700) => "OlympusFe7",
        ("Olympus2", 0x2800) => "OlympusFe8",
        ("Olympus2", 0x2900) => "OlympusFe9",
        ("Olympus2", 0x3000) => "OlympusRi",
        ("Samsung2", 0x0035) => "SamsungPreview",
        ("Sony1", 0xb028) => "SonyMinolta",
        _ => return None,
    };
    Some(ifd_id(child))
}

pub(super) fn ifd_id(group: &str) -> u32 {
    ExifKey::new(0, group)
        .expect("registered maker-note group")
        .group()
        .id
}

pub(super) fn canon_af_info(bytes: &[u8], order: ByteOrder) -> Result<Vec<ExifDatum>, TiffError> {
    let words = bytes.as_chunks::<2>().0;
    let read = |word: [u8; 2]| match order {
        ByteOrder::Little => u16::from_le_bytes(word),
        _ => u16::from_be_bytes(word),
    };
    if words.len() < 3 || usize::from(read(words[0])) != bytes.len() {
        return Ok(Vec::new());
    }
    let points = usize::from(read(words[2]));
    let masks = points.div_ceil(16);
    if words.len() < 8 + 4 * points + 3 * masks {
        return Ok(Vec::new());
    }
    let sizes = [
        1, 1, 1, 1, 1, 1, 1, 1, points, points, points, points, masks, masks, masks,
    ];
    let mut offset = 0;
    sizes
        .into_iter()
        .enumerate()
        .map(|(index, size)| {
            let bytes = &bytes[offset..offset + 2 * size];
            offset += 2 * size;
            let tag = 0x2600 + index as u16;
            let kind = if index < 12 {
                TypeId::SSHORT
            } else {
                TypeId::SHORT
            };
            let key = ExifKey::new(tag, "Canon").expect("registered Canon group");
            let value = Value::from_bytes(kind, bytes, order).map_err(TiffError::Value)?;
            Ok(ExifDatum::new(key, Some(value)))
        })
        .collect()
}
