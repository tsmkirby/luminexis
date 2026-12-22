// SPDX-License-Identifier: GPL-2.0-or-later
// Derived from Exiv2 0.28.9 tiffcomposite_int.cpp by the Exiv2 authors.

use super::{
    is_structural_tag, sub_ifd, ByteOrder, ExifKey, TiffDirectory, TiffEntry, TiffError,
    TiffParser, TypeId, Value, IMAGE3,
};

pub(super) fn rebuild(bytes: &[u8], key: ExifKey, value: &Value) -> Result<Vec<u8>, TiffError> {
    let tree = TiffParser::decode(bytes)?;
    if tree.magic != 42 || !value.data_area().is_empty() || !is_tiff_type(value.type_id()) {
        return Err(TiffError::RequiresRebuild);
    }
    let root = tree.root.ok_or(TiffError::MissingEntry)?;
    let mut writer = Writer {
        order: tree.order,
        key,
        value,
        replaced: false,
        bytes: bytes[..8].to_vec(),
    };
    writer.long(4, 8);
    writer.directory(&root)?;
    if !writer.replaced {
        return Err(TiffError::MissingEntry);
    }
    Ok(writer.bytes)
}

struct Writer<'a> {
    order: ByteOrder,
    key: ExifKey,
    value: &'a Value,
    replaced: bool,
    bytes: Vec<u8>,
}

impl Writer<'_> {
    fn directory(&mut self, directory: &TiffDirectory) -> Result<u32, TiffError> {
        let start = self.offset()?;
        let size = directory.entries.len();
        if size == 0 || size != usize::from(directory.declared_entries) {
            return Err(TiffError::RequiresRebuild);
        }
        let start_index = start as usize;
        let next_field = start_index + 2 + size * 12;
        self.bytes.resize(next_field + 4, 0);
        self.short(start_index, directory.declared_entries);
        let mut entries: Vec<_> = directory.entries.iter().collect();
        entries.sort_by_key(|entry| (entry.datum.key().tag(), entry.datum.key().index()));
        let mut children = Vec::new();
        for (index, entry) in entries.into_iter().enumerate() {
            let field = start_index + 2 + index * 12;
            let key = entry.datum.key();
            self.short(field, key.tag());
            if sub_ifd(directory.ifd, key.tag()).is_some() {
                let count = entry.subdirectories.len();
                if !matches!(entry.datum.type_id(), TypeId::LONG | TypeId::SLONG)
                    || count == 0
                    || count != entry.declared_count as usize
                {
                    return Err(TiffError::RequiresRebuild);
                }
                self.short(field + 2, entry.tiff_type);
                self.long(field + 4, entry.declared_count);
                let pointers = if count == 1 {
                    field + 8
                } else {
                    let offset = self.offset()?;
                    self.long(field + 8, offset);
                    self.bytes.resize(offset as usize + count * 4, 0);
                    offset as usize
                };
                children.extend(
                    entry
                        .subdirectories
                        .iter()
                        .enumerate()
                        .map(|(index, child)| (pointers + index * 4, child)),
                );
            } else {
                self.entry(entry, field)?;
            }
        }
        for (field, child) in children {
            let offset = self.directory(child)?;
            self.long(field, offset);
        }
        if let Some(next) = &directory.next {
            if directory.ifd >= IMAGE3 {
                return Err(TiffError::RequiresRebuild);
            }
            let offset = self.directory(next)?;
            self.long(next_field, offset);
        }
        self.offset()?;
        Ok(start)
    }

    fn entry(&mut self, entry: &TiffEntry, field: usize) -> Result<(), TiffError> {
        let key = entry.datum.key();
        if is_structural_tag(key.group().id, key.tag()) {
            return Err(TiffError::RequiresRebuild);
        }
        let value = if !self.replaced
            && key.group() == self.key.group()
            && key.tag() == self.key.tag()
            && (self.key.index() == 0 || key.index() == self.key.index())
        {
            self.replaced = true;
            self.value
        } else {
            let value = entry.datum.value().ok_or(TiffError::RequiresRebuild)?;
            if !is_tiff_type(value.type_id()) || value.count() != entry.declared_count as usize {
                return Err(TiffError::RequiresRebuild);
            }
            value
        };
        self.short(field + 2, value.type_id().0 as u16);
        let count = u32::try_from(value.count()).map_err(|_| TiffError::RequiresRebuild)?;
        if count >= 0x1000_0000 {
            return Err(TiffError::RequiresRebuild);
        }
        self.long(field + 4, count);
        let bytes = value.copy(self.order);
        if bytes.len() <= 4 {
            self.bytes[field + 8..field + 8 + bytes.len()].copy_from_slice(&bytes);
        } else {
            let offset = self.offset()?;
            self.long(field + 8, offset);
            self.bytes.extend_from_slice(&bytes);
            if bytes.len() % 2 != 0 {
                self.bytes.push(0);
            }
        }
        Ok(())
    }

    fn offset(&self) -> Result<u32, TiffError> {
        u32::try_from(self.bytes.len()).map_err(|_| TiffError::RequiresRebuild)
    }

    fn short(&mut self, offset: usize, value: u16) {
        let bytes = match self.order {
            ByteOrder::Little => value.to_le_bytes(),
            _ => value.to_be_bytes(),
        };
        self.bytes[offset..offset + 2].copy_from_slice(&bytes);
    }

    fn long(&mut self, offset: usize, value: u32) {
        let bytes = match self.order {
            ByteOrder::Little => value.to_le_bytes(),
            _ => value.to_be_bytes(),
        };
        self.bytes[offset..offset + 4].copy_from_slice(&bytes);
    }
}

fn is_tiff_type(kind: TypeId) -> bool {
    (1..=12).contains(&kind.0)
}
