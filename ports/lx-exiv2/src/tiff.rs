// SPDX-License-Identifier: GPL-2.0-or-later
// Derived from Exiv2 0.28.9 tiffimage_int.cpp, tiffvisitor_int.cpp and tiffcomposite_int.cpp.
// Copyright (C) 2004-2022 Exiv2 authors.

//! The standard TIFF directory graph and its ordinary EXIF entries.

use crate::metadata::{exif_groups, ExifDatum, ExifKey, MetadataKey};
use crate::value::{ByteOrder, TypeId, Value, ValueError};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

mod maker;
mod writer;

pub mod image;

// Numeric IFD identifiers from include/exiv2/tags.hpp.
const IMAGE: u32 = 1;
const THUMBNAIL: u32 = 2;
const IMAGE3: u32 = 4;
const PHOTO: u32 = 5;
const GPS: u32 = 6;
const INTEROP: u32 = 7;
const SUB_IMAGE: u32 = 9;
const SUB_THUMB: u32 = 18;
const PANASONIC_RAW: u32 = 19;

#[derive(Debug)]
pub struct TiffEntry {
    pub entry_offset: usize,
    pub value_offset: usize,
    pub declared_count: u32,
    pub tiff_type: u16,
    pub datum: ExifDatum,
    pub subdirectories: Vec<TiffDirectory>,
    has_maker_directory: bool,
    array_elements: Vec<ExifDatum>,
    derived: Vec<ExifDatum>,
}

#[derive(Debug)]
pub struct TiffDirectory {
    pub ifd: u32,
    pub offset: usize,
    pub declared_entries: u16,
    pub entries: Vec<TiffEntry>,
    pub next: Option<Box<TiffDirectory>>,
}

impl TiffDirectory {
    fn visit<'a>(
        &'a self,
        maker_metadata: &mut Option<&'a [ExifDatum; 2]>,
        visit: &mut impl FnMut(&'a ExifDatum),
    ) {
        for entry in &self.entries {
            if entry.array_elements.is_empty() {
                visit(&entry.datum);
            } else {
                for datum in &entry.array_elements {
                    visit(datum);
                }
            }
            if let Some(metadata) = maker_metadata.take_if(|_| entry.has_maker_directory) {
                for datum in metadata {
                    visit(datum);
                }
            }
            for datum in &entry.derived {
                visit(datum);
            }
            for child in &entry.subdirectories {
                child.visit(maker_metadata, visit);
            }
        }
        if let Some(next) = &self.next {
            next.visit(maker_metadata, visit);
        }
    }

    fn visit_directories<'a>(&'a self, visit: &mut impl FnMut(&'a TiffDirectory)) {
        visit(self);
        for entry in &self.entries {
            for child in &entry.subdirectories {
                child.visit_directories(visit);
            }
        }
        if let Some(next) = &self.next {
            next.visit_directories(visit);
        }
    }
}

#[derive(Debug)]
pub struct TiffTree {
    pub order: ByteOrder,
    pub magic: u16,
    pub root: Option<TiffDirectory>,
    maker_metadata: Option<[ExifDatum; 2]>,
}

impl TiffTree {
    pub fn visit_exif<'a>(&'a self, mut visit: impl FnMut(&'a ExifDatum)) {
        if let Some(root) = &self.root {
            root.visit(&mut self.maker_metadata.as_ref(), &mut visit);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TiffError {
    InvalidHeader,
    UnsupportedGroup(u32),
    Value(ValueError),
    MissingEntry,
    RequiresRebuild,
}

impl fmt::Display for TiffError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader => output.write_str("invalid TIFF header or root offset"),
            Self::UnsupportedGroup(group) => write!(output, "unsupported TIFF IFD group {group}"),
            Self::Value(error) => error.fmt(output),
            Self::MissingEntry => output.write_str("TIFF entry does not exist"),
            Self::RequiresRebuild => output.write_str("TIFF update requires the full encoder"),
        }
    }
}

impl std::error::Error for TiffError {}

pub struct TiffParser;

impl TiffParser {
    /// Rebuilds a classic metadata-only TIFF tree to replace an existing value.
    /// Image data and other external structures require their own relocation rules.
    pub fn rebuild_value(bytes: &[u8], key: ExifKey, value: &Value) -> Result<Vec<u8>, TiffError> {
        writer::rebuild(bytes, key, value)
    }

    /// Reads a classic TIFF tree rooted in IFD0. Special entries retain the
    /// original value bytes and structural pointers in the resulting graph.
    pub fn decode(bytes: &[u8]) -> Result<TiffTree, TiffError> {
        Self::decode_root(bytes, IMAGE)
    }

    fn decode_root(bytes: &[u8], group: u32) -> Result<TiffTree, TiffError> {
        if bytes.is_empty() {
            return Ok(TiffTree {
                order: ByteOrder::Little,
                magic: 42,
                root: None,
                maker_metadata: None,
            });
        }
        let header = bytes.get(..8).ok_or(TiffError::InvalidHeader)?;
        let order = match &header[..2] {
            b"II" => ByteOrder::Little,
            b"MM" => ByteOrder::Big,
            _ => return Err(TiffError::InvalidHeader),
        };
        let mut reader = Reader {
            bytes,
            order,
            base: 0,
            make: None,
            arrays_seen: BTreeSet::new(),
            maker_metadata: None,
            visited: BTreeSet::new(),
            indices: BTreeMap::new(),
        };
        let magic = reader.short(&header[2..4]);
        let offset = reader.long(&header[4..8]) as usize;
        if !(matches!(magic, 42 | 444 | 0x4352 | 0x4f52 | 0x5352)
            || (group == PANASONIC_RAW && magic == 85))
            || offset >= bytes.len()
        {
            return Err(TiffError::InvalidHeader);
        }
        let root = reader.directory(group, offset)?;
        Ok(TiffTree {
            order,
            magic,
            root,
            maker_metadata: reader.maker_metadata,
        })
    }

    /// Replaces one existing ordinary EXIF value using the non-intrusive
    /// storage rules. Validation finishes before any bytes are changed.
    pub fn replace_value(
        bytes: &mut [u8],
        key: ExifKey,
        replacement: &Value,
    ) -> Result<(), TiffError> {
        let tree = Self::decode(bytes)?;
        let root = tree.root.ok_or(TiffError::MissingEntry)?;
        let mut target = None;
        let mut directories = Vec::new();
        root.visit_directories(&mut |directory| {
            directories.push(directory);
            for entry in &directory.entries {
                let current = entry.datum.key();
                if target.is_none()
                    && current.group() == key.group()
                    && current.tag() == key.tag()
                    && (key.index() == 0 || current.index() == key.index())
                {
                    target = Some(entry);
                }
            }
        });
        let target = target.ok_or(TiffError::MissingEntry)?;
        let old_size = target.datum.size();
        let new_data = replacement.copy(tree.order);
        let new_count =
            u32::try_from(replacement.count()).map_err(|_| TiffError::RequiresRebuild)?;
        let inline = target.entry_offset + 8;
        let value_range = target.value_offset..target.value_offset.saturating_add(old_size);
        let changed = |range: std::ops::Range<usize>| {
            let overlaps =
                |left: &std::ops::Range<usize>| left.start < range.end && range.start < left.end;
            overlaps(&value_range) || overlaps(&(target.entry_offset + 4..inline + 4))
        };
        if old_size == 0
            || new_data.len() > old_size
            || replacement.type_id() != target.datum.type_id()
            || replacement.type_id().0 > u32::from(u16::MAX)
            || !replacement.data_area().is_empty()
            || key.group().ifd_name == "Makernote"
            || is_structural_tag(key.group().id, key.tag())
            || bytes.get(value_range.clone()).is_none()
        {
            return Err(TiffError::RequiresRebuild);
        }
        for directory in directories {
            let table = directory.offset
                ..directory.offset + 6 + 12 * usize::from(directory.declared_entries);
            if target.value_offset != inline
                && table.start < value_range.end
                && value_range.start < table.end
            {
                return Err(TiffError::RequiresRebuild);
            }
            let marked_primary = directory.entries.iter().any(|entry| {
                entry.datum.key().tag() == 0x00fe
                    && entry.datum.type_id() == TypeId::LONG
                    && entry.datum.count() == 1
                    && entry.datum.to_int64(0).is_ok_and(|flags| flags & 1 == 0)
            });
            if marked_primary
                && directory.ifd == key.group().id
                && ((THUMBNAIL..=IMAGE3).contains(&directory.ifd)
                    || (SUB_IMAGE..SUB_THUMB).contains(&directory.ifd))
            {
                return Err(TiffError::RequiresRebuild);
            }
            if directory.entries.iter().any(|entry| {
                entry.entry_offset != target.entry_offset
                    && entry.datum.size() != 0
                    && changed(
                        entry.value_offset..entry.value_offset.saturating_add(entry.datum.size()),
                    )
            }) {
                return Err(TiffError::RequiresRebuild);
            }
        }
        bytes[value_range].fill(0);
        let new_offset = if new_data.len() <= 4 && target.value_offset != inline {
            bytes[inline..inline + 4].fill(0);
            inline
        } else {
            target.value_offset
        };
        bytes[new_offset..new_offset + new_data.len()].copy_from_slice(&new_data);
        let count = match tree.order {
            ByteOrder::Little => new_count.to_le_bytes(),
            _ => new_count.to_be_bytes(),
        };
        bytes[target.entry_offset + 4..inline].copy_from_slice(&count);
        Ok(())
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    order: ByteOrder,
    base: usize,
    make: Option<Vec<u8>>,
    arrays_seen: BTreeSet<(u32, u16)>,
    maker_metadata: Option<[ExifDatum; 2]>,
    visited: BTreeSet<usize>,
    indices: BTreeMap<u32, i32>,
}

impl Reader<'_> {
    fn short(&self, bytes: &[u8]) -> u16 {
        let bytes = bytes.try_into().unwrap();
        match self.order {
            ByteOrder::Little => u16::from_le_bytes(bytes),
            _ => u16::from_be_bytes(bytes),
        }
    }

    fn long(&self, bytes: &[u8]) -> u32 {
        let bytes = bytes.try_into().unwrap();
        match self.order {
            ByteOrder::Little => u32::from_le_bytes(bytes),
            _ => u32::from_be_bytes(bytes),
        }
    }

    fn directory(&mut self, ifd: u32, offset: usize) -> Result<Option<TiffDirectory>, TiffError> {
        if !self.visited.insert(offset) {
            return Ok(None);
        }
        let Some(tail) = self.bytes.get(offset..) else {
            return Ok(None);
        };
        let Some((header, remaining)) = tail.split_at_checked(2) else {
            return Ok(None);
        };
        let count = usize::from(self.short(header));
        if count > 256 {
            return Ok(None);
        }
        let mut directory = TiffDirectory {
            ifd,
            offset,
            declared_entries: count as u16,
            entries: Vec::new(),
            next: None,
        };
        for (index, record) in remaining.as_chunks::<12>().0.iter().take(count).enumerate() {
            if let Some(entry) = self.entry(ifd, offset + 2 + index * 12, record)? {
                directory.entries.push(entry);
            }
        }
        if (IMAGE..IMAGE3).contains(&ifd) {
            if let Some(pointer) = remaining.get(count * 12..count * 12 + 4) {
                let target = self.long(pointer) as usize;
                if target != 0 && target <= self.bytes.len() {
                    directory.next = self.directory(ifd + 1, target)?.map(Box::new);
                }
            }
        }
        Ok(Some(directory))
    }

    fn entry(
        &mut self,
        ifd: u32,
        offset: usize,
        record: &[u8],
    ) -> Result<Option<TiffEntry>, TiffError> {
        let group = exif_groups()
            .iter()
            .find(|group| group.id == ifd)
            .ok_or(TiffError::UnsupportedGroup(ifd))?;
        let tag = self.short(&record[..2]);
        let mut key =
            ExifKey::new(tag, group.name).map_err(|_| TiffError::UnsupportedGroup(ifd))?;
        let tiff_type = self.short(&record[2..4]);
        let mut kind = TypeId(u32::from(tiff_type));
        if kind == TypeId::UNDEFINED
            && matches!(ifd, PHOTO | GPS)
            && key.default_type() == TypeId::COMMENT
        {
            kind = TypeId::COMMENT;
        }
        let declared_count = self.long(&record[4..8]);
        if declared_count >= 0x1000_0000 {
            return Ok(None);
        }
        let Some(length) = (declared_count as usize).checked_mul(kind.size().max(1)) else {
            return Ok(None);
        };
        let value_offset = if length <= 4 {
            offset + 8
        } else {
            self.base.saturating_add(self.long(&record[8..12]) as usize)
        };
        let input = value_offset
            .checked_add(length)
            .and_then(|end| self.bytes.get(value_offset..end))
            .unwrap_or_default();
        let value = Value::from_bytes(kind, input, self.order).map_err(TiffError::Value)?;
        if matches!(ifd, IMAGE | PANASONIC_RAW) && tag == 0x010f && self.make.is_none() {
            self.make = Some(value.to_string().map_err(TiffError::Value)?.into_owned());
        }

        let index = self.indices.entry(ifd).or_default();
        *index += 1;
        key.set_index(*index);

        let mut subdirectories = Vec::new();
        if let Some(first) = sub_ifd(ifd, tag).or_else(|| maker::sub_ifd(group.name, tag)) {
            if matches!(kind, TypeId::LONG | TypeId::SLONG | TypeId::IFD) {
                let limit = if ifd == THUMBNAIL { 1 } else { 9 };
                for (index, pointer) in input.as_chunks::<4>().0.iter().enumerate() {
                    let target = self.base.saturating_add(self.long(pointer) as usize);
                    if index == limit || target > self.bytes.len() {
                        break;
                    }
                    if let Some(child) = self.directory(first + index as u32, target)? {
                        subdirectories.push(child);
                    }
                }
            }
        }
        let mut has_maker_directory = false;
        if matches!((ifd, tag), (IMAGE, 0xc634) | (PHOTO, 0x927c)) {
            if let Some(layout) = self
                .make
                .as_deref()
                .and_then(|make| maker::layout(make, tag, input, value_offset, self.order))
            {
                if layout.offset > self.bytes.len() {
                    return Err(TiffError::InvalidHeader);
                }
                has_maker_directory = true;
                self.maker_metadata = Some(layout.metadata(value_offset)?);
                let parent_order = std::mem::replace(&mut self.order, layout.order);
                let parent_base = std::mem::replace(&mut self.base, layout.base);
                let child = self.directory(layout.ifd, layout.offset);
                self.order = parent_order;
                self.base = parent_base;
                subdirectories.extend(child?);
            }
        }
        let array_elements = if let Some(layout) =
            maker::array_layout(ifd, tag).filter(|_| self.arrays_seen.insert((ifd, tag)))
        {
            layout.decode(input, self.order, &mut self.indices)?
        } else {
            Vec::new()
        };
        let derived = if group.name == "Canon" && tag == 0x0026 && kind == TypeId::SHORT {
            maker::canon_af_info(input, self.order)?
        } else {
            Vec::new()
        };
        Ok(Some(TiffEntry {
            entry_offset: offset,
            value_offset,
            declared_count,
            tiff_type,
            datum: ExifDatum::new(key, Some(value)),
            subdirectories,
            has_maker_directory,
            array_elements,
            derived,
        }))
    }
}

fn sub_ifd(ifd: u32, tag: u16) -> Option<u32> {
    match (ifd, tag) {
        (IMAGE, 0x014a) => Some(SUB_IMAGE),
        (IMAGE | PANASONIC_RAW, 0x8769) => Some(PHOTO),
        (IMAGE | PANASONIC_RAW, 0x8825) => Some(GPS),
        (THUMBNAIL, 0x014a) => Some(SUB_THUMB),
        (PHOTO, 0xa005) => Some(INTEROP),
        _ => None,
    }
}

fn is_structural_tag(ifd: u32, tag: u16) -> bool {
    if sub_ifd(ifd, tag).is_some()
        || matches!(tag, 0x0111 | 0x0117 | 0x0144 | 0x0145 | 0x0201 | 0x0202)
        || matches!(
            (ifd, tag),
            (IMAGE, 0x02bc | 0x83bb | 0x8649 | 0xc634) | (PHOTO, 0x927c)
        )
    {
        return true;
    }
    ifd == IMAGE
        && matches!(
            tag,
            0x00fe
                | 0x00ff
                | 0x0100
                | 0x0101
                | 0x0102
                | 0x0103
                | 0x0106
                | 0x010a
                | 0x0115
                | 0x0116
                | 0x011a
                | 0x011b
                | 0x011c
                | 0x0122
                | 0x0123
                | 0x0124
                | 0x0125
                | 0x0128
                | 0x0129
                | 0x012d
                | 0x013d
                | 0x013e
                | 0x013f
                | 0x0140
                | 0x0141
                | 0x0142
                | 0x0143
                | 0x014c
                | 0x014d
                | 0x014e
                | 0x0150
                | 0x0151
                | 0x0152
                | 0x0153
                | 0x0154
                | 0x0155
                | 0x0156
                | 0x0157
                | 0x0158
                | 0x0159
                | 0x015a
                | 0x015b
                | 0x0200
                | 0x0203
                | 0x0205
                | 0x0206
                | 0x0207
                | 0x0208
                | 0x0209
                | 0x0211
                | 0x0212
                | 0x0213
                | 0x0214
                | 0x828d
                | 0x828e
                | 0x8824
                | 0x8828
                | 0x9102
                | 0x9217
        )
}
