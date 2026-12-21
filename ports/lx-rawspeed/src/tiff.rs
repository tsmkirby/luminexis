// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed tiff/{TiffEntry,TiffIFD} and parsers/TiffParser.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::adt::{NonOverlappingRanges, Rational};
use crate::io::{Buffer, ByteStream, DataBuffer, Endianness};
use crate::{Error, ErrorKind, Result};

pub use crate::tiff_tags::TiffTag;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum TiffType {
    None,
    Byte,
    Ascii,
    Short,
    Long,
    Rational,
    SByte,
    Undefined,
    SShort,
    SLong,
    SRational,
    Float,
    Double,
    Offset,
}

impl TiffType {
    const TYPES: [Self; 14] = [
        Self::None,
        Self::Byte,
        Self::Ascii,
        Self::Short,
        Self::Long,
        Self::Rational,
        Self::SByte,
        Self::Undefined,
        Self::SShort,
        Self::SLong,
        Self::SRational,
        Self::Float,
        Self::Double,
        Self::Offset,
    ];

    fn width(self) -> u32 {
        const SHIFTS: [u8; 14] = [0, 0, 0, 1, 2, 3, 0, 0, 1, 2, 3, 2, 3, 2];
        1 << SHIFTS[self as usize]
    }

    fn byte_size(self, count: u32) -> Result<u32> {
        count
            .checked_mul(self.width())
            .ok_or_else(|| tiff_error("integer overflow in size calculation."))
    }
}

#[derive(Debug)]
pub struct TiffEntry<'a> {
    pub tag: TiffTag,
    pub kind: TiffType,
    pub count: u32,
    data: EntryData<'a>,
    pub root_data: DataBuffer<'a>,
}

#[derive(Debug)]
enum EntryData<'a> {
    Borrowed(ByteStream<'a>),
    Synthetic(Vec<u8>),
}

impl<'a> TiffEntry<'a> {
    fn parse(stream: &mut ByteStream<'a>, root_data: DataBuffer<'a>) -> Result<Self> {
        let tag = TiffTag(stream.get()?);
        let raw_type = stream.get::<u16>()?;
        let kind = TiffType::TYPES
            .get(raw_type as usize)
            .copied()
            .ok_or_else(|| {
                tiff_error(format!(
                    "Error reading TIFF structure. Unknown Type 0x{raw_type:x} encountered."
                ))
            })?;
        let count = stream.get()?;
        let size = kind.byte_size(count)?;
        let data = if size <= 4 {
            let data = stream.peek_stream(size)?;
            stream.skip(4)?;
            data
        } else {
            let offset = stream.get::<u32>()?;
            if kind == TiffType::Offset
                || matches!(
                    tag,
                    TiffTag::DNGPRIVATEDATA
                        | TiffTag::MAKERNOTE
                        | TiffTag::MAKERNOTE_ALT
                        | TiffTag::FUJI_RAW_IFD
                        | TiffTag::SUBIFDS
                        | TiffTag::EXIFIFDPOINTER
                )
            {
                let mut data = *stream;
                data.set_position(offset)?;
                data.peek_bytes(size)?;
                data
            } else {
                stream.substream(offset, size)?
            }
        };
        Ok(Self {
            tag,
            kind,
            count,
            data: EntryData::Borrowed(data),
            root_data,
        })
    }

    pub fn from_stream(
        tag: TiffTag,
        kind: TiffType,
        count: u32,
        data: ByteStream<'a>,
        root_data: DataBuffer<'a>,
    ) -> Result<Self> {
        if data.buffer().len() != kind.byte_size(count)? {
            return Err(tiff_error("data set larger than entry size given"));
        }
        Ok(Self {
            tag,
            kind,
            count,
            data: EntryData::Borrowed(data),
            root_data,
        })
    }

    pub fn synthetic_u32(
        tag: TiffTag,
        kind: TiffType,
        value: u32,
        root_data: DataBuffer<'a>,
    ) -> Self {
        Self {
            tag,
            kind,
            count: 1,
            data: EntryData::Synthetic(value.to_le_bytes().to_vec()),
            root_data,
        }
    }

    pub fn data(&self) -> ByteStream<'_> {
        match &self.data {
            EntryData::Borrowed(data) => *data,
            EntryData::Synthetic(data) => ByteStream::new(
                Buffer::new(data).expect("synthetic entry fits u32"),
                Endianness::Little,
            ),
        }
    }

    pub fn is_int(&self) -> bool {
        matches!(self.kind, TiffType::Long | TiffType::Short | TiffType::Byte)
    }

    pub fn is_string(&self) -> bool {
        self.kind == TiffType::Ascii
    }

    pub fn is_float(&self) -> bool {
        matches!(
            self.kind,
            TiffType::Float
                | TiffType::Double
                | TiffType::Rational
                | TiffType::SRational
                | TiffType::Long
                | TiffType::SLong
                | TiffType::Short
                | TiffType::SShort
        )
    }

    pub fn is_rational(&self) -> bool {
        matches!(
            self.kind,
            TiffType::Short | TiffType::Long | TiffType::Rational
        )
    }

    pub fn is_signed_rational(&self) -> bool {
        matches!(
            self.kind,
            TiffType::SShort | TiffType::SLong | TiffType::SRational
        )
    }

    pub fn get_byte(&self, i: u32) -> Result<u8> {
        self.check_type(&[TiffType::Byte, TiffType::Undefined], "Byte")?;
        self.data().peek(i)
    }

    pub fn get_u16(&self, i: u32) -> Result<u16> {
        self.check_type(
            &[TiffType::Short, TiffType::Undefined],
            "Short or Undefined",
        )?;
        self.data().peek(i)
    }

    pub fn get_i16(&self, i: u32) -> Result<i16> {
        self.check_type(
            &[TiffType::SShort, TiffType::Undefined],
            "Short or Undefined",
        )?;
        self.data().peek(i)
    }

    pub fn get_u32(&self, i: u32) -> Result<u32> {
        if self.kind == TiffType::Short {
            return Ok(u32::from(self.get_u16(i)?));
        }
        self.check_type(
            &[
                TiffType::Long,
                TiffType::Offset,
                TiffType::Byte,
                TiffType::Undefined,
                TiffType::Rational,
            ],
            "Long, Offset, Rational or Undefined",
        )?;
        self.data().peek(i)
    }

    pub fn get_i32(&self, i: u32) -> Result<i32> {
        if self.kind == TiffType::SShort {
            return Ok(i32::from(self.get_i16(i)?));
        }
        self.check_type(
            &[TiffType::SLong, TiffType::SRational, TiffType::Undefined],
            "SLong or Undefined",
        )?;
        self.data().peek(i)
    }

    pub fn get_rational(&self, i: u32) -> Result<Rational<u32>> {
        self.check_type(
            &[TiffType::Short, TiffType::Long, TiffType::Rational],
            "Rational",
        )?;
        if self.kind != TiffType::Rational {
            return Ok(Rational::new(self.get_u32(i)?, 1));
        }
        let i = rational_index(i)?;
        Ok(Rational::new(self.get_u32(i)?, self.get_u32(i + 1)?))
    }

    pub fn get_signed_rational(&self, i: u32) -> Result<Rational<i32>> {
        self.check_type(
            &[TiffType::SShort, TiffType::SLong, TiffType::SRational],
            "SRational",
        )?;
        if self.kind != TiffType::SRational {
            return Ok(Rational::new(self.get_i32(i)?, 1));
        }
        let i = rational_index(i)?;
        Ok(Rational::new(self.get_i32(i)?, self.get_i32(i + 1)?))
    }

    pub fn get_float(&self, i: u32) -> Result<f32> {
        match self.kind {
            TiffType::Double => Ok(self.data().peek::<f64>(i)? as f32),
            TiffType::Float => self.data().peek(i),
            TiffType::Long | TiffType::Short => Ok(self.get_u32(i)? as f32),
            TiffType::SLong | TiffType::SShort => Ok(self.get_i32(i)? as f32),
            TiffType::Rational => {
                let r = self.get_rational(i)?;
                Ok(if r.denominator == 0 {
                    0.0
                } else {
                    r.numerator as f32 / r.denominator as f32
                })
            }
            TiffType::SRational => {
                let r = self.get_signed_rational(i)?;
                Ok(if r.denominator == 0 {
                    0.0
                } else {
                    r.numerator as f32 / r.denominator as f32
                })
            }
            _ => Err(tiff_error(format!(
                "Wrong type 0x{:x} encountered. Expected Float or something convertible on 0x{:x}",
                self.kind as u16, self.tag.0
            ))),
        }
    }

    pub fn get_string(&self) -> Result<&[u8]> {
        self.check_type(&[TiffType::Ascii, TiffType::Byte], "Ascii or Byte")?;
        let bytes = self.data().remaining_bytes();
        let end = bytes
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(bytes.len());
        Ok(&bytes[..end])
    }

    pub fn get_array<T>(
        &self,
        count: u32,
        get: impl Fn(&Self, u32) -> Result<T>,
    ) -> Result<Vec<T>> {
        (0..count).map(|i| get(self, i)).collect()
    }

    fn check_type(&self, allowed: &[TiffType], expected: &str) -> Result<()> {
        if !allowed.contains(&self.kind) {
            return Err(tiff_error(format!(
                "Wrong type {} encountered. Expected {expected} on 0x{:x}",
                self.kind as u16, self.tag.0
            )));
        }
        Ok(())
    }
}

fn rational_index(index: u32) -> Result<u32> {
    index
        .checked_mul(2)
        .ok_or_else(|| Error::io("Integer overflow when calculating stream offset"))
}

/// Namespaces identified by their private TIFF directory headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MakerNote {
    Pentax,
    Fujifilm,
}

#[derive(Debug, Default)]
pub struct TiffIfd<'a> {
    next_ifd: u32,
    entries: BTreeMap<TiffTag, TiffEntry<'a>>,
    sub_ifds: Vec<Self>,
    maker_note: Option<MakerNote>,
}

impl<'a> TiffIfd<'a> {
    /// Read an explicitly addressed directory with its original tag offsets.
    /// The caller uses the directory itself, without following its next-IFD link.
    pub(crate) fn parse_at(data: DataBuffer<'a>, offset: u32) -> Result<Self> {
        ParseState::new(data.buffer).parse_ifd(
            ByteStream::new(data.buffer, data.order),
            data,
            offset,
            "",
        )
    }

    pub fn next_ifd(&self) -> u32 {
        self.next_ifd
    }
    pub fn sub_ifds(&self) -> &[Self] {
        &self.sub_ifds
    }
    pub fn maker_note(&self) -> Option<MakerNote> {
        self.maker_note
    }
    pub fn entries(&self) -> impl Iterator<Item = &TiffEntry<'a>> {
        self.entries.values()
    }

    pub fn entry(&self, tag: TiffTag) -> Result<&TiffEntry<'a>> {
        self.entries
            .get(&tag)
            .ok_or_else(|| tiff_error(format!("Entry 0x{:x} not found.", tag.0)))
    }

    pub fn entry_recursive(&self, tag: TiffTag) -> Option<&TiffEntry<'a>> {
        self.entries.get(&tag).or_else(|| {
            self.sub_ifds
                .iter()
                .find_map(|ifd| ifd.entry_recursive(tag))
        })
    }

    pub fn ifds_with_tag(&self, tag: TiffTag) -> Vec<&Self> {
        let mut found = Vec::new();
        self.collect_ifds_with_tag(tag, &mut found);
        found
    }

    pub fn ifd_with_tag(&self, tag: TiffTag, index: usize) -> Result<&Self> {
        self.ifds_with_tag(tag).get(index).copied().ok_or_else(|| {
            tiff_error(format!(
                "failed to find {} ifd with tag 0x{:04x}",
                index.saturating_add(1),
                tag.0
            ))
        })
    }

    fn collect_ifds_with_tag<'s>(&'s self, tag: TiffTag, found: &mut Vec<&'s Self>) {
        if self.entries.contains_key(&tag) {
            found.push(self);
        }
        for ifd in &self.sub_ifds {
            ifd.collect_ifds_with_tag(tag, found);
        }
    }

    pub(crate) fn push_child(&mut self, child: Self) {
        self.sub_ifds.push(child);
    }

    pub(crate) fn add(&mut self, entry: TiffEntry<'a>) {
        self.entries.insert(entry.tag, entry);
    }
}

#[derive(Debug)]
pub struct TiffRoot<'a> {
    pub ifd: TiffIfd<'a>,
    pub data: DataBuffer<'a>,
}

impl<'a> TiffRoot<'a> {
    /// Read a tag from an EXIF IFD whose pointer was retained after the normal
    /// directory parse failed. Unrelated entries need only have a valid header.
    pub fn exif_entry_from_pointer(&self, tag: TiffTag) -> Option<TiffEntry<'a>> {
        self.ifd
            .ifds_with_tag(TiffTag::EXIFIFDPOINTER)
            .into_iter()
            .find_map(|ifd| {
                let pointer = ifd.entry(TiffTag::EXIFIFDPOINTER).ok()?;
                let data = pointer.root_data;
                let mut entries = ByteStream::new(data.buffer, data.order);
                entries.set_position(pointer.get_u32(0).ok()?).ok()?;
                let count = entries.get::<u16>().ok()?;
                for _ in 0..count {
                    if entries.peek::<u16>(0).ok()? == tag.0 {
                        return TiffEntry::parse(&mut entries, data).ok();
                    }
                    entries.skip(12).ok()?;
                }
                None
            })
    }

    pub fn parse(buffer: Buffer<'a>) -> Result<Self> {
        Self::parse_counted(buffer, &mut IfdCount::default(), None)
    }

    pub(crate) fn parse_counted(
        buffer: Buffer<'a>,
        count: &mut IfdCount,
        parent: Option<&mut IfdCount>,
    ) -> Result<Self> {
        let mut stream = ByteStream::new(buffer, Endianness::Unknown);
        stream.set_byte_order(byte_order(stream, 0, "TIFF header")?);
        stream.skip(2)?;
        if !matches!(stream.get::<u16>()?, 42 | 0x4f52 | 0x5352 | 0x55) {
            return Err(tiff_error("Not a TIFF file (magic 42)"));
        }
        let data = stream_data(stream);
        let mut root = TiffIfd::default();
        let mut state = ParseState::new(buffer);
        let mut parent = parent;
        if let Some(parent) = parent.as_deref_mut() {
            parent.reserve_child()?;
            state.ancestors.insert(0, *parent);
        }
        let parsed = Self::parse_root_ifds(stream, data, &mut root, &mut state);
        *count = *state.ancestors.last().expect("synthetic root");
        if let Some(parent) = parent {
            *parent = state.ancestors[0];
        }
        parsed?;
        Ok(Self { ifd: root, data })
    }

    fn parse_root_ifds(
        mut stream: ByteStream<'a>,
        data: DataBuffer<'a>,
        root: &mut TiffIfd<'a>,
        state: &mut ParseState<'a>,
    ) -> Result<()> {
        let mut offset = stream.get()?;
        while offset != 0 {
            let result = state.parse_ifd(stream, data, offset, "");
            let ifd = match result {
                Err(error) if error.kind == ErrorKind::TiffParser => break,
                other => other?,
            };
            offset = ifd.next_ifd;
            root.sub_ifds.push(ifd);
        }
        Ok(())
    }

    pub fn camera_id(&self) -> Result<(Cow<'_, str>, Cow<'_, str>)> {
        let make = self
            .ifd
            .entry_recursive(TiffTag::MAKE)
            .ok_or_else(|| tiff_error("Failed to find MAKE entry."))?;
        let model = self
            .ifd
            .entry_recursive(TiffTag::MODEL)
            .ok_or_else(|| tiff_error("Failed to find MODEL entry."))?;
        Ok((
            String::from_utf8_lossy(trim_spaces(make.get_string()?)),
            String::from_utf8_lossy(trim_spaces(model.get_string()?)),
        ))
    }
}

pub(crate) fn trim_spaces(mut bytes: &[u8]) -> &[u8] {
    while matches!(bytes.first(), Some(b' ' | b'\t')) {
        bytes = &bytes[1..];
    }
    while matches!(bytes.last(), Some(b' ' | b'\t')) {
        bytes = &bytes[..bytes.len() - 1];
    }
    bytes
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct IfdCount {
    direct: u8,
    recursive: u8,
}

impl IfdCount {
    pub(crate) fn reserve_child(&mut self) -> Result<()> {
        self.check_headroom()?;
        self.direct += 1;
        self.recursive += 1;
        Ok(())
    }

    fn check_headroom(self) -> Result<()> {
        if self.direct >= 10 {
            return Err(tiff_error("TIFF IFD has 11 SubIFDs"));
        }
        if self.recursive >= 28 {
            return Err(tiff_error("TIFF IFD file has 29 SubIFDs (recursively)"));
        }
        Ok(())
    }
}

struct ParseState<'a> {
    file: Buffer<'a>,
    ranges: NonOverlappingRanges,
    ancestors: Vec<IfdCount>,
}

impl<'a> ParseState<'a> {
    fn new(file: Buffer<'a>) -> Self {
        Self {
            file,
            ranges: NonOverlappingRanges::default(),
            ancestors: vec![IfdCount::default()],
        }
    }

    fn count_ifd(&mut self) -> Result<()> {
        // The synthetic root participates in all RawSpeed limits.
        if self.ancestors.len() > 5 {
            return Err(tiff_error(format!(
                "TiffIFD cascading overflow, found {} level IFD",
                self.ancestors.len()
            )));
        }
        for count in self.ancestors.iter().rev() {
            if count.direct >= 10 {
                return Err(tiff_error("TIFF IFD has 11 SubIFDs"));
            }
            if count.recursive >= 28 {
                return Err(tiff_error("TIFF IFD file has 29 SubIFDs (recursively)"));
            }
        }
        self.ancestors.last_mut().expect("synthetic root").direct += 1;
        for parent in &mut self.ancestors {
            parent.recursive += 1;
        }
        Ok(())
    }

    fn parse_ifd(
        &mut self,
        stream: ByteStream<'a>,
        root_data: DataBuffer<'a>,
        offset: u32,
        make: &str,
    ) -> Result<TiffIfd<'a>> {
        self.count_ifd()?;
        if offset == u32::MAX {
            return Ok(TiffIfd::default());
        }
        self.ancestors.push(IfdCount::default());
        let parsed = self.read_ifd(stream, root_data, offset, make);
        self.ancestors.pop();
        parsed
    }

    fn read_ifd(
        &mut self,
        mut stream: ByteStream<'a>,
        root_data: DataBuffer<'a>,
        offset: u32,
        inherited_make: &str,
    ) -> Result<TiffIfd<'a>> {
        stream.set_position(offset)?;
        let count = u32::from(stream.get::<u16>()?);
        let bytes = stream.buffer().subview(offset, 6 + 12 * count)?.bytes();
        // All directory windows are slices of the original file, even after a rebase.
        let start = bytes.as_ptr() as usize - self.file.bytes().as_ptr() as usize;
        if !self.ranges.insert(start..start + bytes.len()) {
            return Err(tiff_error("Two IFD's overlap. Raw corrupt!"));
        }
        let mut ifd = TiffIfd::default();
        for _ in 0..count {
            let position = stream.position();
            let entry = match TiffEntry::parse(&mut stream, root_data) {
                Err(error) if error.kind == ErrorKind::Io => {
                    stream.set_position(position + 12)?;
                    continue;
                }
                result => result?,
            };
            if !matches!(
                entry.tag,
                TiffTag::MAKERNOTE
                    | TiffTag::MAKERNOTE_ALT
                    | TiffTag::FUJI_RAW_IFD
                    | TiffTag::SUBIFDS
                    | TiffTag::EXIFIFDPOINTER
            ) {
                ifd.add(entry);
                continue;
            }
            // Retain the original tag on failed private-data parsing. Children
            // successfully attached before a later child failed are retained.
            let parsed = (|| {
                let make = match ifd.entry_recursive(TiffTag::MAKE) {
                    Some(entry) => String::from_utf8_lossy(trim_spaces(entry.get_string()?)),
                    None => Cow::Borrowed(inherited_make),
                };
                if matches!(entry.tag, TiffTag::MAKERNOTE | TiffTag::MAKERNOTE_ALT) {
                    let EntryData::Borrowed(maker) = entry.data else {
                        unreachable!("parsed entry")
                    };
                    let namespace = if maker.has_pattern_at(b"AOC\0", 0) {
                        Some(MakerNote::Pentax)
                    } else if maker.has_pattern_at(b"FUJIFILM\x0c\0\0\0", 0) {
                        Some(MakerNote::Fujifilm)
                    } else {
                        None
                    };
                    let maker = maker_stream(maker, &make)?;
                    let mut nested =
                        self.parse_ifd(maker, stream_data(maker), maker.position(), &make)?;
                    nested.maker_note = namespace;
                    ifd.sub_ifds.push(nested);
                } else {
                    let make = make.into_owned();
                    for i in 0..entry.count {
                        let nested = self.parse_ifd(stream, root_data, entry.get_u32(i)?, &make)?;
                        ifd.sub_ifds.push(nested);
                    }
                }
                Ok::<_, Error>(())
            })();
            if parsed.is_err() {
                ifd.add(entry);
            }
        }
        ifd.next_ifd = stream.get()?;
        Ok(ifd)
    }
}

fn stream_data(stream: ByteStream<'_>) -> DataBuffer<'_> {
    DataBuffer {
        buffer: stream.buffer(),
        order: stream.byte_order(),
    }
}

fn byte_order(stream: ByteStream<'_>, offset: u32, context: &str) -> Result<Endianness> {
    if stream.has_pattern_at(b"II", offset) {
        Ok(Endianness::Little)
    } else if stream.has_pattern_at(b"MM", offset) {
        Ok(Endianness::Big)
    } else {
        Err(tiff_error(format!(
            "Failed to parse TIFF endianness information in {context}."
        )))
    }
}

fn maker_stream<'a>(mut stream: ByteStream<'a>, make: &str) -> Result<ByteStream<'a>> {
    let (rebase, skip, order) = if stream.has_pattern_at(b"AOC\0", 0) {
        (false, 6, Some((4, "Pentax makernote")))
    } else if stream.has_pattern_at(b"PENTAX", 0) {
        (true, 10, Some((8, "Pentax makernote")))
    } else if stream.has_pattern_at(b"FUJIFILM\x0c\0\0\0", 0) {
        stream.set_byte_order(Endianness::Little);
        (true, 12, None)
    } else if stream.has_pattern_at(b"Nikon\0\x02", 0) {
        stream.skip(10)?;
        (true, 8, Some((0, "Nikon makernote")))
    } else if stream.has_pattern_at(b"OLYMPUS", 0) {
        (true, 12, None)
    } else if stream.has_pattern_at(b"OLYMP", 0) {
        (true, 8, None)
    } else if stream.has_pattern_at(b"OM SYSTEM", 0) {
        (true, 16, None)
    } else if stream.has_pattern_at(b"EPSON", 0) {
        (false, 8, None)
    } else if stream.has_pattern_at(b"Apple iOS", 0) {
        (true, 14, Some((12, "Apple makernote")))
    } else if stream.has_pattern_at(b"Exif", 6) {
        (false, 20, Some((12, "Panosonic makernote")))
    } else if make == "SAMSUNG" {
        (true, 0, None)
    } else {
        if stream.skip_prefix(b"II") {
            stream.set_byte_order(Endianness::Little);
        } else if stream.skip_prefix(b"MM") {
            stream.set_byte_order(Endianness::Big);
        }
        (false, 0, None)
    };
    if rebase {
        stream = stream.tail_stream(stream.position())?;
    }
    if let Some((offset, context)) = order {
        stream.set_byte_order(byte_order(stream, offset, context)?);
    }
    stream.skip(skip)?;
    Ok(stream)
}

pub(crate) fn tiff_error(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::TiffParser, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiff_short_values_are_inline_and_next_ifd_cycles_stop() {
        let bytes = [
            b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0, 1, 3, 0, 1, 0, 0, 0, 0x34, 0x12, 0, 0, 8, 0, 0,
            0,
        ];
        let root = TiffRoot::parse(Buffer::new(&bytes).unwrap()).unwrap();
        assert_eq!(root.ifd.sub_ifds().len(), 1);
        let width = root.ifd.entry_recursive(TiffTag::IMAGEWIDTH).unwrap();
        assert_eq!(width.get_u32(0).unwrap(), 0x1234);
        assert_eq!(width.get_rational(0).unwrap(), Rational::new(0x1234, 1));
    }

    #[test]
    fn reads_exposure_bias_from_an_exif_ifd_with_an_unknown_entry_type() {
        let mut bytes = vec![0; 64];
        bytes[..10].copy_from_slice(b"II\x55\0\x08\0\0\0\x01\0");
        bytes[10..22].copy_from_slice(&[0x69, 0x87, 4, 0, 1, 0, 0, 0, 26, 0, 0, 0]);
        bytes[26..28].copy_from_slice(&2u16.to_le_bytes());
        bytes[28..40].copy_from_slice(&[1, 0, 0xff, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        bytes[40..52].copy_from_slice(&[4, 0x92, 10, 0, 1, 0, 0, 0, 56, 0, 0, 0]);
        bytes[56..60].copy_from_slice(&(-66i32).to_le_bytes());
        bytes[60..64].copy_from_slice(&100i32.to_le_bytes());

        let root = TiffRoot::parse(Buffer::new(&bytes).unwrap()).unwrap();
        assert!(root.ifd.entry_recursive(TiffTag::EXPOSUREBIASVALUE).is_none());
        let bias = root.exif_entry_from_pointer(TiffTag::EXPOSUREBIASVALUE).unwrap();
        assert_eq!(bias.get_signed_rational(0).unwrap(), Rational::new(-66, 100));
    }

    #[test]
    fn nikon_maker_note_rebases_endianness_and_entry_offsets() {
        let mut bytes = vec![0; 80];
        bytes[..10].copy_from_slice(b"II\x2a\x00\x08\x00\x00\x00\x01\x00");
        bytes[10..22].copy_from_slice(&[0x7c, 0x92, 7, 0, 36, 0, 0, 0, 32, 0, 0, 0]);
        bytes[32..50].copy_from_slice(b"Nikon\0\x02\0\0\0MM\0*\0\0\0\x08");
        bytes[50..64].copy_from_slice(&[0, 1, 1, 0, 0, 3, 0, 0, 0, 1, 0x12, 0x34, 0, 0]);
        let root = TiffRoot::parse(Buffer::new(&bytes).unwrap()).unwrap();
        let width = root.ifd.entry_recursive(TiffTag::IMAGEWIDTH).unwrap();
        assert_eq!(width.root_data.order, Endianness::Big);
        assert_eq!(width.root_data.buffer.bytes(), &bytes[42..]);
        assert_eq!(width.get_u16(0).unwrap(), 0x1234);
        assert!(root.ifd.entry_recursive(TiffTag::MAKERNOTE).is_none());
    }
}
