// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed tiff/Ciff{Entry,IFD,Tag} and parsers/CiffParser.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014 Pedro Corte-Real
// Copyright (C) 2017-2018 Roman Lebedev

use std::collections::BTreeMap;

use crate::adt::NonOverlappingRanges;
use crate::io::{Buffer, ByteStream, Endianness};
use crate::tiff::trim_spaces;
use crate::{Error, ErrorKind, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CiffTag(pub u16);

impl CiffTag {
    pub const NULL_TAG: Self = Self(0x0000);
    pub const MAKEMODEL: Self = Self(0x080a);
    pub const SHOTINFO: Self = Self(0x102a);
    pub const WHITEBALANCE: Self = Self(0x10a9);
    pub const SENSORINFO: Self = Self(0x1031);
    pub const IMAGEINFO: Self = Self(0x1810);
    pub const DECODERTABLE: Self = Self(0x1835);
    pub const RAWDATA: Self = Self(0x2005);
    pub const SUBIFD: Self = Self(0x300a);
    pub const EXIF: Self = Self(0x300b);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum CiffType {
    Byte = 0x0000,
    Ascii = 0x0800,
    Short = 0x1000,
    Long = 0x1800,
    Mix = 0x2000,
    Sub1 = 0x2800,
    Sub2 = 0x3000,
    Unknown = 0x3800,
}

#[derive(Debug, Clone, Copy)]
pub struct CiffEntry<'a> {
    pub tag: CiffTag,
    pub kind: CiffType,
    pub count: u32,
    pub data: ByteStream<'a>,
}

impl<'a> CiffEntry<'a> {
    fn parse(
        values: ByteStream<'a>,
        ranges: &mut NonOverlappingRanges,
        mut entry: ByteStream<'a>,
    ) -> Result<Self> {
        let bits = entry.get::<u16>()?;
        let tag = CiffTag(bits & 0x3fff);
        let kind = match bits & 0x3800 {
            0x0000 => CiffType::Byte,
            0x0800 => CiffType::Ascii,
            0x1000 => CiffType::Short,
            0x1800 => CiffType::Long,
            0x2000 => CiffType::Mix,
            0x2800 => CiffType::Sub1,
            0x3000 => CiffType::Sub2,
            _ => CiffType::Unknown,
        };
        let data = match bits & 0xc000 {
            0 => {
                let size = entry.get::<u32>()?;
                let offset = entry.get::<u32>()?;
                let data = values.substream(offset, size)?;
                if !ranges.insert(offset as usize..(offset + size) as usize) {
                    return Err(ciff_error("Two valueData's overlap. Raw corrupt!"));
                }
                data
            }
            0x4000 => entry.get_stream(8)?,
            location => {
                return Err(ciff_error(format!(
                    "Don't understand data location 0x{location:x}"
                )))
            }
        };
        let mut result = Self {
            tag,
            kind,
            count: 0,
            data,
        };
        result.count = data.remaining() / result.element_size();
        Ok(result)
    }

    pub fn element_size(self) -> u32 {
        match self.kind {
            CiffType::Byte | CiffType::Ascii | CiffType::Unknown => 1,
            CiffType::Short => 2,
            _ => 4,
        }
    }

    pub fn is_int(self) -> bool {
        matches!(self.kind, CiffType::Byte | CiffType::Short | CiffType::Long)
    }

    pub fn is_string(self) -> bool {
        self.kind == CiffType::Ascii
    }

    pub fn get_byte(self, index: u32) -> Result<u8> {
        if self.kind != CiffType::Byte {
            return Err(self.wrong_type("Byte"));
        }
        self.data.peek(index)
    }

    pub fn get_u16(self, index: u32) -> Result<u16> {
        if !matches!(self.kind, CiffType::Short | CiffType::Byte) {
            return Err(self.wrong_type("Short"));
        }
        self.data.peek(index)
    }

    pub fn get_u32(self, index: u32) -> Result<u32> {
        match self.kind {
            CiffType::Byte => Ok(u32::from(self.get_byte(index)?)),
            CiffType::Short => Ok(u32::from(self.get_u16(index)?)),
            CiffType::Long => self.data.peek(index),
            _ => Err(self.wrong_type("Long, Short or Byte")),
        }
    }

    pub fn get_string(self) -> Result<&'a [u8]> {
        if !self.is_string() {
            return Err(self.wrong_type("Ascii"));
        }
        if self.count == 0 {
            return Ok(&[]);
        }
        self.data.peek_c_string()
    }

    pub fn get_strings(self) -> Result<Vec<&'a [u8]>> {
        if !self.is_string() {
            return Err(self.wrong_type("Ascii"));
        }
        let bytes = self.data.peek_bytes(self.count)?;
        let mut strings = Vec::new();
        let mut start = 0;
        for (i, &byte) in bytes.iter().enumerate() {
            if byte == 0 {
                strings.push(&bytes[start..i]);
                start = i + 1;
            }
        }
        Ok(strings)
    }

    fn wrong_type(self, expected: &str) -> Error {
        ciff_error(format!(
            "Wrong type 0x{:x} encountered. Expected {expected} at 0x{:x}",
            self.kind as u16, self.tag.0
        ))
    }
}

#[derive(Debug, Default)]
pub struct CiffIfd<'a> {
    entries: BTreeMap<CiffTag, CiffEntry<'a>>,
    sub_ifds: Vec<Self>,
}

impl<'a> CiffIfd<'a> {
    pub fn parse(file: Buffer<'a>) -> Result<Self> {
        let mut stream = ByteStream::new(file, Endianness::Little);
        if stream.get::<u16>()? != 0x4949 {
            return Err(ciff_error("Not a CIFF file (endianness)"));
        }
        let header = stream.get::<u32>()?;
        if stream.peek_bytes(8)? != b"HEAPCCDR" {
            return Err(ciff_error("Not a CIFF file (ID)"));
        }
        Self::read_directory(stream.tail_stream(header)?, &mut Vec::new())
    }

    fn read_directory(mut directory: ByteStream<'a>, counts: &mut Vec<(u8, u8)>) -> Result<Self> {
        if counts.len() > 4 {
            return Err(ciff_error(format!(
                "CiffIFD cascading overflow, found {} level IFD",
                counts.len()
            )));
        }
        for &(direct, recursive) in counts.iter().rev() {
            if direct >= 8 {
                return Err(ciff_error("TIFF IFD has 9 SubIFDs"));
            }
            if recursive >= 12 {
                return Err(ciff_error("TIFF IFD file has 13 SubIFDs (recursively)"));
            }
        }
        if let Some(parent) = counts.last_mut() {
            parent.0 += 1;
        }
        for parent in &mut *counts {
            parent.1 += 1;
        }
        let len = directory.buffer().len();
        if len < 4 {
            return Err(ciff_error("CIFF directory is too short."));
        }
        directory.set_position(len - 4)?;
        let value_size = directory.get()?;
        directory.set_position(0)?;
        let values = directory.get_stream(value_size)?;
        let count = u32::from(directory.get::<u16>()?);
        let mut entries = directory.get_stream(count * 10)?;
        let mut ranges = NonOverlappingRanges::default();
        let mut result = Self::default();
        counts.push((0, 0));
        for _ in 0..count {
            let entry = CiffEntry::parse(values, &mut ranges, entries.get_stream(10)?)?;
            if matches!(entry.kind, CiffType::Sub1 | CiffType::Sub2) {
                result
                    .sub_ifds
                    .push(Self::read_directory(entry.data, counts)?);
            } else if matches!(
                entry.tag,
                CiffTag::DECODERTABLE
                    | CiffTag::MAKEMODEL
                    | CiffTag::RAWDATA
                    | CiffTag::SENSORINFO
                    | CiffTag::SHOTINFO
                    | CiffTag::WHITEBALANCE
                    | CiffTag(0x0032)
                    | CiffTag(0x102c)
            ) {
                result.entries.insert(entry.tag, entry);
            }
        }
        counts.pop();
        Ok(result)
    }

    pub fn sub_ifds(&self) -> &[Self] {
        &self.sub_ifds
    }

    pub fn entry(&self, tag: CiffTag) -> Result<CiffEntry<'a>> {
        self.entries
            .get(&tag)
            .copied()
            .ok_or_else(|| ciff_error(format!("Entry 0x{:x} not found.", tag.0)))
    }

    pub fn entry_recursive(&self, tag: CiffTag) -> Option<CiffEntry<'a>> {
        self.entry_recursive_if(tag, |_| Ok(true)).ok().flatten()
    }

    pub fn entry_recursive_if(
        &self,
        tag: CiffTag,
        predicate: impl Fn(CiffEntry<'a>) -> Result<bool>,
    ) -> Result<Option<CiffEntry<'a>>> {
        for ifd in self.walk() {
            if let Some(&entry) = ifd.entries.get(&tag) {
                if predicate(entry)? {
                    return Ok(Some(entry));
                }
            }
        }
        Ok(None)
    }

    pub fn ifds_with_tag(&self, tag: CiffTag) -> Vec<&Self> {
        self.walk()
            .into_iter()
            .filter(|ifd| ifd.entries.contains_key(&tag))
            .collect()
    }

    pub fn ifds_with_tag_if(
        &self,
        tag: CiffTag,
        predicate: impl Fn(CiffEntry<'a>) -> Result<bool>,
    ) -> Result<Vec<&Self>> {
        let mut found = Vec::new();
        for ifd in self.ifds_with_tag(tag) {
            if predicate(ifd.entry(tag)?)? {
                found.push(ifd);
            }
        }
        Ok(found)
    }

    fn walk(&self) -> Vec<&Self> {
        fn collect<'a, 'b>(ifd: &'b CiffIfd<'a>, all: &mut Vec<&'b CiffIfd<'a>>) {
            all.push(ifd);
            for child in &ifd.sub_ifds {
                collect(child, all);
            }
        }
        let mut all = Vec::new();
        collect(self, &mut all);
        all
    }

    pub fn is_canon(&self) -> Result<bool> {
        Ok(self
            .entry_recursive_if(CiffTag::MAKEMODEL, |entry| {
                Ok(trim_spaces(entry.get_string()?) == b"Canon")
            })?
            .is_some())
    }
}

pub(crate) fn ciff_error(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::CiffParser, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ciff_make_model_uses_nul_delimited_strings() {
        let mut bytes = b"II\x0e\0\0\0HEAPCCDR".to_vec();
        bytes.extend(b"Canon\0EOS D30\0");
        bytes.extend([1, 0, 0x0a, 8, 14, 0, 0, 0, 0, 0, 0, 0, 14, 0, 0, 0]);
        let root = CiffIfd::parse(Buffer::new(&bytes).unwrap()).unwrap();
        assert!(root.is_canon().unwrap());
        assert_eq!(
            root.entry(CiffTag::MAKEMODEL)
                .unwrap()
                .get_strings()
                .unwrap(),
            [b"Canon".as_slice(), b"EOS D30".as_slice()]
        );
    }
}
