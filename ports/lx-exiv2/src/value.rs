// SPDX-License-Identifier: GPL-2.0-or-later
// Derived from Exiv2 0.28.9 types.cpp, value.cpp and value.hpp.
// Copyright (C) 2004-2022 Exiv2 authors.

//! Shared Exiv2 value identifiers, representations and conversions.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::{self, Write};

pub(crate) mod text;

/// Exiv2 accepts unrecognized TIFF type numbers and preserves them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TypeId(pub u32);

macro_rules! types {
    ($($name:ident = $id:literal $(, $label:literal, $width:literal)?;)*) => {
        impl TypeId {
            $(pub const $name: Self = Self($id);)*

            pub fn name(self) -> Option<&'static str> {
                match self {
                    $($(Self::$name => Some($label),)?)*
                    _ => None,
                }
            }

            pub fn from_name(name: &str) -> Self {
                match name {
                    $($($label => Self::$name,)?)*
                    _ => Self::INVALID,
                }
            }

            pub fn size(self) -> usize {
                match self {
                    $($(Self::$name => $width,)?)*
                    _ => 0,
                }
            }
        }
    };
}

types! {
    BYTE = 1, "Byte", 1;
    ASCII = 2, "Ascii", 1;
    SHORT = 3, "Short", 2;
    LONG = 4, "Long", 4;
    RATIONAL = 5, "Rational", 8;
    SBYTE = 6, "SByte", 1;
    UNDEFINED = 7, "Undefined", 1;
    SSHORT = 8, "SShort", 2;
    SLONG = 9, "SLong", 4;
    SRATIONAL = 10, "SRational", 8;
    FLOAT = 11, "Float", 4;
    DOUBLE = 12, "Double", 8;
    IFD = 13, "Ifd", 4;
    LONG8 = 16;
    SLONG8 = 17;
    IFD8 = 18;
    STRING = 0x10000, "String", 1;
    DATE = 0x10001, "Date", 8;
    TIME = 0x10002, "Time", 11;
    COMMENT = 0x10003, "Comment", 1;
    DIRECTORY = 0x10004, "Directory", 1;
    XMP_TEXT = 0x10005, "XmpText", 1;
    XMP_ALT = 0x10006, "XmpAlt", 1;
    XMP_BAG = 0x10007, "XmpBag", 1;
    XMP_SEQ = 0x10008, "XmpSeq", 1;
    LANG_ALT = 0x10009, "LangAlt", 1;
    INVALID = 0x1fffe, "Invalid", 0;
    LAST = 0x1ffff;
}

impl TypeId {
    fn numeric(self) -> bool {
        matches!(
            self,
            Self::SHORT
                | Self::LONG
                | Self::RATIONAL
                | Self::SSHORT
                | Self::SLONG
                | Self::SRATIONAL
                | Self::FLOAT
                | Self::DOUBLE
                | Self::IFD
        )
    }

    fn array(self) -> bool {
        matches!(self, Self::XMP_ALT | Self::XMP_BAG | Self::XMP_SEQ)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteOrder {
    Invalid,
    Little,
    Big,
}

pub type Rational = (i32, i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueError {
    InvalidText,
    InvalidXmpText,
    InvalidLangAlt,
    InvalidCommentEncoding,
    OutOfBounds,
    UnsupportedDataArea,
}

impl fmt::Display for ValueError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::InvalidText => "invalid value text",
            Self::InvalidXmpText => "invalid XMP text type",
            Self::InvalidLangAlt => "invalid language alternative",
            Self::InvalidCommentEncoding => "invalid comment encoding",
            Self::OutOfBounds => "value index out of bounds",
            Self::UnsupportedDataArea => "value type has no separate data area",
        })
    }
}

impl std::error::Error for ValueError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XmpArrayType {
    Alt,
    Bag,
    Seq,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Data {
    Bytes(Vec<u8>),
    Comment(Vec<u8>, ByteOrder),
    XmpText {
        bytes: Vec<u8>,
        array: Option<XmpArrayType>,
        structure: bool,
    },
    XmpArray(Vec<Vec<u8>>),
    LangAlt(BTreeMap<Vec<u8>, Vec<u8>>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    kind: TypeId,
    data: Data,
    data_area: Vec<u8>,
}

/// The converted value and Exiv2's conversion-success flag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conversion<T> {
    pub value: T,
    pub ok: bool,
}

impl<T> Conversion<T> {
    fn new(value: T, ok: bool) -> Self {
        Self { value, ok }
    }
}

impl Value {
    pub fn new(kind: TypeId) -> Self {
        let data = match kind {
            TypeId::DATE => Data::Bytes(b"00000000".to_vec()),
            TypeId::TIME => Data::Bytes(b"000000+0000".to_vec()),
            TypeId::COMMENT => Data::Comment(Vec::new(), ByteOrder::Little),
            TypeId::XMP_TEXT => Data::XmpText {
                bytes: Vec::new(),
                array: None,
                structure: false,
            },
            TypeId::LANG_ALT => Data::LangAlt(BTreeMap::new()),
            kind if kind.array() => Data::XmpArray(Vec::new()),
            _ => Data::Bytes(Vec::new()),
        };
        Self {
            kind,
            data,
            data_area: Vec::new(),
        }
    }

    pub fn from_bytes(kind: TypeId, bytes: &[u8], order: ByteOrder) -> Result<Self, ValueError> {
        let mut value = Self::new(kind);
        value.read_bytes(bytes, order)?;
        Ok(value)
    }

    pub fn type_id(&self) -> TypeId {
        if self.kind == TypeId::COMMENT {
            TypeId::UNDEFINED
        } else {
            self.kind
        }
    }

    pub fn count(&self) -> usize {
        match &self.data {
            Data::Bytes(bytes) if self.kind.numeric() => bytes.len() / self.kind.size(),
            Data::Bytes(bytes) | Data::Comment(bytes, _) => bytes.len(),
            Data::XmpArray(items) => items.len(),
            Data::LangAlt(items) => items.len(),
            Data::XmpText { .. } => self.size(),
        }
    }

    pub fn size(&self) -> usize {
        match &self.data {
            Data::Bytes(bytes) | Data::Comment(bytes, _) => bytes.len(),
            _ => self.xmp_bytes().len(),
        }
    }

    pub fn data_area(&self) -> &[u8] {
        &self.data_area
    }

    pub(crate) fn stored_bytes(&self) -> Option<&[u8]> {
        match &self.data {
            Data::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }

    pub(crate) fn from_string_bytes(bytes: Vec<u8>) -> Self {
        Self {
            kind: TypeId::STRING,
            data: Data::Bytes(bytes),
            data_area: Vec::new(),
        }
    }

    pub fn set_data_area(&mut self, bytes: &[u8]) -> Result<(), ValueError> {
        if !self.kind.numeric() {
            return Err(ValueError::UnsupportedDataArea);
        }
        self.data_area.clear();
        self.data_area.extend_from_slice(bytes);
        Ok(())
    }

    pub fn read_bytes(&mut self, input: &[u8], order: ByteOrder) -> Result<(), ValueError> {
        match &mut self.data {
            Data::Bytes(bytes) if self.kind.numeric() => {
                let width = self.kind.size();
                let length = input.len() / width * width;
                bytes.clear();
                bytes.extend_from_slice(&input[..length]);
                if order == ByteOrder::Little {
                    reverse_components(self.kind, bytes);
                }
            }
            Data::Bytes(bytes) if !matches!(self.kind, TypeId::DATE | TypeId::TIME) => {
                bytes.clear();
                bytes.extend_from_slice(input);
            }
            Data::Comment(bytes, current_order) => {
                *current_order = order;
                bytes.clear();
                bytes.extend_from_slice(input);
            }
            _ => return self.read_text(input),
        }
        Ok(())
    }

    pub fn read_text(&mut self, input: &[u8]) -> Result<(), ValueError> {
        match &mut self.data {
            Data::Bytes(bytes) => {
                if self.kind == TypeId::DATE {
                    return crate::iptc::read_date(bytes, input).ok_or(ValueError::InvalidText);
                }
                let replacement = match self.kind {
                    TypeId::ASCII => {
                        let mut bytes = input.to_vec();
                        if bytes.last() != Some(&0) {
                            bytes.push(0);
                        }
                        Some(bytes)
                    }
                    TypeId::STRING => Some(input.to_vec()),
                    TypeId::TIME => crate::iptc::normalize_time(input),
                    kind => text::read_numbers(kind, input),
                };
                *bytes = replacement.ok_or(ValueError::InvalidText)?;
            }
            Data::Comment(bytes, order) => *bytes = text::read_comment(input, *order)?,
            Data::XmpArray(items) => {
                if !input.is_empty() {
                    items.push(input.to_vec());
                }
            }
            Data::LangAlt(items) => {
                let (lang, bytes) = text::read_lang_alt(input)?;
                // The upstream comparator ignores ASCII case and keeps the original key.
                if let Some(key) = items
                    .keys()
                    .find(|key| key.eq_ignore_ascii_case(lang))
                    .cloned()
                {
                    items.insert(key, bytes.to_vec());
                } else {
                    items.insert(lang.to_vec(), bytes.to_vec());
                }
            }
            Data::XmpText {
                bytes,
                array,
                structure,
            } => {
                let (kind, value) = text::directive(input, b"type=");
                match kind.map(text::strip_quotes) {
                    None | Some(b"") => {}
                    Some(b"Alt") => *array = Some(XmpArrayType::Alt),
                    Some(b"Bag") => *array = Some(XmpArrayType::Bag),
                    Some(b"Seq") => *array = Some(XmpArrayType::Seq),
                    Some(b"Struct") => *structure = true,
                    _ => return Err(ValueError::InvalidXmpText),
                }
                *bytes = value.to_vec();
            }
        }
        Ok(())
    }

    pub fn copy(&self, order: ByteOrder) -> Cow<'_, [u8]> {
        match &self.data {
            Data::Bytes(bytes) if self.kind.numeric() && order == ByteOrder::Little => {
                let mut encoded = bytes.clone();
                reverse_components(self.kind, &mut encoded);
                Cow::Owned(encoded)
            }
            Data::Bytes(bytes) => Cow::Borrowed(bytes),
            Data::Comment(bytes, original)
                if bytes.starts_with(b"UNICODE\0")
                    && matches!(
                        (*original, order),
                        (ByteOrder::Little, ByteOrder::Big) | (ByteOrder::Big, ByteOrder::Little)
                    )
                    && text::valid_ucs2(&bytes[8..], *original) =>
            {
                let mut encoded = bytes.clone();
                reverse_components(TypeId::SHORT, &mut encoded[8..]);
                Cow::Owned(encoded)
            }
            Data::Comment(bytes, _) => Cow::Borrowed(bytes),
            _ => self.xmp_bytes(),
        }
    }

    fn xmp_bytes(&self) -> Cow<'_, [u8]> {
        match &self.data {
            Data::XmpText {
                bytes,
                array,
                structure,
            } => {
                let prefix: &[u8] = match (array, structure) {
                    (Some(XmpArrayType::Alt), _) => b"type=\"Alt\"",
                    (Some(XmpArrayType::Bag), _) => b"type=\"Bag\"",
                    (Some(XmpArrayType::Seq), _) => b"type=\"Seq\"",
                    (None, true) => b"type=\"Struct\"",
                    (None, false) => return Cow::Borrowed(bytes),
                };
                let delimiter: &[u8] = if bytes.is_empty() { b"" } else { b" " };
                Cow::Owned([prefix, delimiter, bytes].concat())
            }
            Data::XmpArray(items) => Cow::Owned(items.join(b", ".as_slice())),
            Data::LangAlt(items) => {
                let mut entries: Vec<_> = items.iter().collect();
                entries.sort_by(|(a, _), (b, _)| {
                    b.len().cmp(&a.len()).then_with(|| {
                        b.iter()
                            .map(u8::to_ascii_lowercase)
                            .cmp(a.iter().map(u8::to_ascii_lowercase))
                    })
                });
                let mut output = Vec::new();
                let mut append = |lang: &[u8], bytes: &[u8]| {
                    if !output.is_empty() {
                        output.extend_from_slice(b", ");
                    }
                    output.extend_from_slice(b"lang=\"");
                    output.extend_from_slice(lang);
                    output.extend_from_slice(b"\" ");
                    output.extend_from_slice(bytes);
                };
                if let Some((lang, bytes)) = entries
                    .iter()
                    .find(|(lang, _)| lang.eq_ignore_ascii_case(b"x-default"))
                {
                    append(lang, bytes);
                }
                for (lang, bytes) in entries {
                    if lang != b"x-default" {
                        append(lang, bytes);
                    }
                }
                Cow::Owned(output)
            }
            _ => unreachable!("only XMP values have serialized display bytes"),
        }
    }

    /// Exiv2's unformatted Value::toString output, including non-UTF-8 bytes.
    pub fn to_string(&self) -> Result<Cow<'_, [u8]>, ValueError> {
        Ok(match &self.data {
            Data::Bytes(bytes) => match self.kind {
                TypeId::ASCII => Cow::Borrowed(bytes.split(|&b| b == 0).next().unwrap()),
                TypeId::STRING => Cow::Borrowed(bytes),
                TypeId::DATE => {
                    Cow::Owned([&bytes[..4], b"-", &bytes[4..6], b"-", &bytes[6..]].concat())
                }
                TypeId::TIME => Cow::Owned(
                    [
                        &bytes[..2],
                        b":",
                        &bytes[2..4],
                        b":",
                        &bytes[4..9],
                        b":",
                        &bytes[9..],
                    ]
                    .concat(),
                ),
                TypeId::RATIONAL | TypeId::SRATIONAL => {
                    Cow::Owned(print_rational_components(self.kind, bytes).into_bytes())
                }
                kind => {
                    let width = if kind.numeric() { kind.size() } else { 1 };
                    let mut printed = String::new();
                    for (index, word) in bytes.chunks_exact(width).enumerate() {
                        if index != 0 {
                            printed.push(' ');
                        }
                        Scalar::read(kind, word).write(&mut printed, 15).unwrap();
                    }
                    Cow::Owned(printed.into_bytes())
                }
            },
            Data::Comment(bytes, order) => Cow::Owned(text::print_comment(bytes, *order)?),
            _ => self.xmp_bytes(),
        })
    }

    pub fn to_string_at(&self, index: usize) -> Result<Conversion<Cow<'_, [u8]>>, ValueError> {
        match &self.data {
            Data::Bytes(_)
                if !matches!(
                    self.kind,
                    TypeId::ASCII | TypeId::STRING | TypeId::DATE | TypeId::TIME
                ) =>
            {
                Ok(Conversion::new(
                    Cow::Owned(self.scalar(index)?.display(6).into_bytes()),
                    true,
                ))
            }
            Data::XmpArray(items) => Ok(Conversion::new(
                Cow::Borrowed(items.get(index).ok_or(ValueError::OutOfBounds)?),
                true,
            )),
            Data::LangAlt(_) => Ok(self.language(b"x-default")),
            _ => Ok(Conversion::new(self.to_string()?, true)),
        }
    }

    pub fn language(&self, lang: &[u8]) -> Conversion<Cow<'_, [u8]>> {
        if let Data::LangAlt(items) = &self.data {
            if let Some((_, value)) = items.iter().find(|(key, _)| key.eq_ignore_ascii_case(lang)) {
                return Conversion::new(Cow::Borrowed(value), true);
            }
        }
        Conversion::new(Cow::Borrowed(b""), false)
    }

    fn scalar(&self, index: usize) -> Result<Scalar<'_>, ValueError> {
        let bounds = ValueError::OutOfBounds;
        Ok(match &self.data {
            Data::Bytes(bytes) if self.kind == TypeId::DATE => Scalar::Date(bytes),
            Data::Bytes(bytes) if self.kind == TypeId::TIME => Scalar::Time(bytes),
            Data::Bytes(bytes) | Data::Comment(bytes, _) => {
                if matches!(self.kind, TypeId::ASCII | TypeId::STRING | TypeId::COMMENT) {
                    Scalar::Character(*bytes.get(index).ok_or(bounds)?)
                } else {
                    let width = if self.kind.numeric() {
                        self.kind.size()
                    } else {
                        1
                    };
                    let start = index.checked_mul(width).ok_or(bounds)?;
                    Scalar::read(
                        self.kind,
                        bytes
                            .get(start..start.checked_add(width).ok_or(bounds)?)
                            .ok_or(bounds)?,
                    )
                }
            }
            Data::XmpText { bytes, .. } => Scalar::Text(bytes),
            Data::XmpArray(items) => Scalar::Text(items.get(index).ok_or(bounds)?),
            Data::LangAlt(_) => Scalar::Language,
        })
    }

    pub fn to_int64(&self, index: usize) -> Result<Conversion<i64>, ValueError> {
        Ok(self.scalar(index)?.to_int64())
    }

    pub fn to_uint32(&self, index: usize) -> Result<Conversion<u32>, ValueError> {
        Ok(self.scalar(index)?.to_uint32())
    }

    pub fn to_float(&self, index: usize) -> Result<Conversion<f32>, ValueError> {
        Ok(self.scalar(index)?.to_float())
    }

    pub fn to_rational(&self, index: usize) -> Result<Conversion<Rational>, ValueError> {
        Ok(self.scalar(index)?.to_rational())
    }
}

fn print_rational_components(kind: TypeId, bytes: &[u8]) -> String {
    let (words, _) = bytes.as_chunks::<4>();
    let mut output = String::with_capacity(bytes.len());
    let mut digits = [0; 10];
    for (index, &word) in words.iter().enumerate() {
        if index != 0 {
            output.push(if index % 2 == 0 { ' ' } else { '/' });
        }
        let mut number = u32::from_be_bytes(word);
        if kind == TypeId::SRATIONAL && (number as i32) < 0 {
            output.push('-');
            number = number.wrapping_neg();
        }
        let mut start = digits.len();
        loop {
            start -= 1;
            digits[start] = b'0' + (number % 10) as u8;
            number /= 10;
            if number == 0 {
                break;
            }
        }
        output.push_str(std::str::from_utf8(&digits[start..]).expect("decimal digits are ASCII"));
    }
    output
}

fn reverse_components(kind: TypeId, bytes: &mut [u8]) {
    let width = match kind {
        TypeId::RATIONAL | TypeId::SRATIONAL => 4,
        _ => kind.size(),
    };
    for word in bytes.chunks_exact_mut(width) {
        word.reverse();
    }
}

#[derive(Clone, Copy)]
enum Scalar<'a> {
    Integer(i64),
    Ratio(i64, i64),
    Float(f32),
    Double(f64),
    Character(u8),
    Text(&'a [u8]),
    Date(&'a [u8]),
    Time(&'a [u8]),
    Language,
}

impl Scalar<'_> {
    fn read(kind: TypeId, bytes: &[u8]) -> Self {
        let word = |bytes: &[u8]| u32::from_be_bytes(bytes.try_into().unwrap());
        match kind {
            TypeId::SHORT => Self::Integer(u16::from_be_bytes(bytes.try_into().unwrap()).into()),
            TypeId::SSHORT => Self::Integer(i16::from_be_bytes(bytes.try_into().unwrap()).into()),
            TypeId::LONG | TypeId::IFD => Self::Integer(word(bytes).into()),
            TypeId::SLONG => Self::Integer((word(bytes) as i32).into()),
            TypeId::RATIONAL => Self::Ratio(word(&bytes[..4]).into(), word(&bytes[4..]).into()),
            TypeId::SRATIONAL => Self::Ratio(
                (word(&bytes[..4]) as i32).into(),
                (word(&bytes[4..]) as i32).into(),
            ),
            TypeId::FLOAT => Self::Float(f32::from_bits(word(bytes))),
            TypeId::DOUBLE => Self::Double(f64::from_be_bytes(bytes.try_into().unwrap())),
            _ => Self::Integer(bytes[0].into()),
        }
    }

    fn display(self, precision: usize) -> String {
        let mut printed = String::new();
        self.write(&mut printed, precision).unwrap();
        printed
    }

    fn write(self, output: &mut String, precision: usize) -> fmt::Result {
        match self {
            Self::Integer(value) => write!(output, "{value}"),
            Self::Ratio(a, b) => write!(output, "{a}/{b}"),
            Self::Float(value) => output.write_str(&text::format_float(value.into(), precision)),
            Self::Double(value) => output.write_str(&text::format_float(value, precision)),
            _ => unreachable!("display for numeric components only"),
        }
    }

    fn to_int64(self) -> Conversion<i64> {
        Conversion::new(
            match self {
                Self::Integer(value) => value,
                Self::Character(value) => i64::from(value as i8),
                Self::Ratio(a, b) => {
                    if b > 0 {
                        a / b
                    } else {
                        0
                    }
                }
                Self::Float(value) => round_component(
                    value.into(),
                    i64::MIN as f32 as f64,
                    i64::MAX as f32 as f64,
                    true,
                )
                .unwrap_or(0),
                Self::Double(value) => {
                    round_component(value, i64::MIN as f64, i64::MAX as f64, false).unwrap_or(0)
                }
                Self::Time(bytes) => text::time_seconds(bytes),
                Self::Date(bytes) => {
                    let value = text::date_seconds(bytes);
                    return Conversion::new(value, value != -1);
                }
                Self::Text(bytes) => return text::parse_int64(bytes),
                Self::Language => return Conversion::new(0, false),
            },
            true,
        )
    }

    fn to_uint32(self) -> Conversion<u32> {
        Conversion::new(
            match self {
                Self::Integer(value) => value as u32,
                Self::Character(value) => value.into(),
                Self::Ratio(a, b) => {
                    if a >= 0 && b > 0 {
                        (a / b) as u32
                    } else {
                        0
                    }
                }
                Self::Float(value) => {
                    round_component(value.into(), 0.0, u32::MAX as f32 as f64, true).unwrap_or(0)
                        as u32
                }
                Self::Double(value) => {
                    round_component(value, 0.0, u32::MAX.into(), false).unwrap_or(0) as u32
                }
                Self::Time(bytes) => u32::try_from(text::time_seconds(bytes)).unwrap_or(0),
                Self::Date(_) | Self::Text(_) => {
                    let Conversion { value, ok } = self.to_int64();
                    return match u32::try_from(value) {
                        Ok(value) if ok => Conversion::new(value, true),
                        _ => Conversion::new(0, false),
                    };
                }
                Self::Language => return Conversion::new(0, false),
            },
            true,
        )
    }

    fn to_float(self) -> Conversion<f32> {
        match self {
            Self::Ratio(a, b) if b != 0 => Conversion::new(a as f32 / b as f32, true),
            Self::Ratio(_, _) | Self::Language => Conversion::new(0.0, false),
            Self::Float(value) => Conversion::new(value, true),
            Self::Double(value) => Conversion::new(value as f32, true),
            Self::Text(bytes) => text::parse_float(bytes),
            _ => {
                let Conversion { value, ok } = self.to_int64();
                Conversion::new(value as f32, ok)
            }
        }
    }

    fn to_rational(self) -> Conversion<Rational> {
        Conversion::new(
            match self {
                Self::Ratio(a, b) => (a as i32, b as i32),
                Self::Float(value) => float_to_rational(value),
                Self::Double(value) => float_to_rational(value as f32),
                Self::Text(bytes) => return text::parse_rational(bytes),
                Self::Language => return Conversion::new((0, 0), false),
                _ => {
                    let Conversion { value, ok } = self.to_int64();
                    return match self {
                        Self::Date(_) => match i32::try_from(value) {
                            Ok(value) => Conversion::new((value, 1), ok),
                            Err(_) => Conversion::new((0, 1), false),
                        },
                        _ => Conversion::new((value as i32, 1), ok),
                    };
                }
            },
            true,
        )
    }
}

fn round_component(value: f64, min: f64, max: f64, single: bool) -> Option<i64> {
    if value < min || value > max || value.is_nan() {
        return None;
    }
    let rounded = value.round();
    // The pinned MinGW runtime returns zero outside its long range, except
    // for the float comparison at the rounded positive endpoint.
    if cfg!(windows) {
        if single && value == 2147483648.0 {
            return Some(i64::from(i32::MIN));
        }
        if rounded < f64::from(i32::MIN) || rounded > f64::from(i32::MAX) {
            return Some(0);
        }
    } else if rounded >= -(i64::MIN as f64) {
        return Some(i64::MIN);
    }
    Some(rounded as i64)
}

pub fn float_to_rational(value: f32) -> Rational {
    let value = f64::from(value);
    let Some(denominator) = [1_000_000, 10_000, 100, 1]
        .into_iter()
        .find(|d| value.abs() <= f64::from(i32::MAX / d))
    else {
        return (if value > 0.0 { 1 } else { -1 }, 0);
    };
    let numerator = (value * f64::from(denominator)).round() as i32;
    let (mut a, mut b) = (numerator.abs(), denominator);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    (numerator / a, denominator / a)
}
