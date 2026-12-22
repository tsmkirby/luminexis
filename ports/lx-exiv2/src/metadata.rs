// SPDX-License-Identifier: GPL-2.0-or-later
// Derived from Exiv2 0.28.9 tags.cpp, exif.cpp, properties.cpp and xmp.cpp.
// Copyright (C) 2004-2022 Exiv2 authors.

//! EXIF and XMP keys, descriptor tables and metadata entries.

use crate::value::{ByteOrder, Rational, TypeId, Value, ValueError};
use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

mod exif_tables;
mod xmp_tables;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TagInfo {
    pub tag: u16,
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub preferred_ifd: u32,
    pub section: u32,
    pub kind: TypeId,
    pub count: i16,
    pub printer: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExifGroup {
    pub id: u32,
    pub ifd_name: &'static str,
    pub name: &'static str,
    tags: &'static [TagInfo],
}

impl ExifGroup {
    pub fn tags(&self) -> &'static [TagInfo] {
        &self.tags[..self.tags.len() - 1]
    }

    fn descriptor(&self, tag: u16) -> &'static TagInfo {
        self.tags()
            .iter()
            .find(|info| info.tag == tag)
            .unwrap_or_else(|| self.tags.last().unwrap())
    }
}

pub fn exif_groups() -> &'static [ExifGroup] {
    exif_tables::GROUPS
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExifKey {
    group: &'static ExifGroup,
    tag: u16,
    index: i32,
}

impl ExifKey {
    pub fn new(tag: u16, group: &str) -> Result<Self, KeyError> {
        let group = exif_group(group)?;
        Ok(Self {
            group,
            tag,
            index: 0,
        })
    }

    pub fn group(&self) -> &'static ExifGroup {
        self.group
    }

    pub fn tag(&self) -> u16 {
        self.tag
    }

    pub fn index(&self) -> i32 {
        self.index
    }

    pub fn set_index(&mut self, index: i32) {
        self.index = index;
    }

    pub fn descriptor(&self) -> &'static TagInfo {
        self.group.descriptor(self.tag)
    }

    pub fn tag_name(&self) -> Cow<'static, str> {
        match self.descriptor().tag {
            0xffff => Cow::Owned(format!("0x{:04x}", self.tag)),
            _ => Cow::Borrowed(self.descriptor().name),
        }
    }

    pub fn title(&self) -> &'static str {
        let info = self.descriptor();
        if info.tag == 0xffff {
            ""
        } else {
            info.title
        }
    }

    pub fn description(&self) -> &'static str {
        let info = self.descriptor();
        if info.tag == 0xffff {
            ""
        } else {
            info.description
        }
    }
}

fn exif_group(name: &str) -> Result<&'static ExifGroup, KeyError> {
    exif_groups()
        .iter()
        .find(|group| group.name == name)
        .ok_or(KeyError::UnknownGroup)
}

impl FromStr for ExifKey {
    type Err = KeyError;

    fn from_str(key: &str) -> Result<Self, Self::Err> {
        let (group, name) = split_key(key, "Exif.")?;
        let group = exif_group(group)?;
        let tag = match group.tags().iter().find(|tag| tag.name == name) {
            Some(tag) => tag.tag,
            None => {
                let digits = name
                    .strip_prefix("0x")
                    .filter(|hex| hex.len() == 4)
                    .ok_or(KeyError::UnknownTag)?;
                if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(KeyError::UnknownTag);
                }
                u16::from_str_radix(digits, 16).map_err(|_| KeyError::UnknownTag)?
            }
        };
        Ok(Self {
            group,
            tag,
            index: 0,
        })
    }
}

impl fmt::Display for ExifKey {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output, "Exif.{}.{}", self.group.name, self.tag_name())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropertyInfo {
    pub name: &'static str,
    pub title: &'static str,
    pub value_type: &'static str,
    pub kind: TypeId,
    pub external: bool,
    pub description: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Namespace {
    pub uri: &'static str,
    pub prefix: &'static str,
    pub description: &'static str,
    pub properties: &'static [PropertyInfo],
}

pub fn namespaces() -> &'static [Namespace] {
    xmp_tables::NAMESPACES
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmpKey {
    prefix: Cow<'static, str>,
    uri: Cow<'static, str>,
    properties: &'static [PropertyInfo],
    property: String,
}

impl XmpKey {
    pub fn new(prefix: &str, property: impl Into<String>) -> Result<Self, KeyError> {
        let namespace = namespace(prefix).ok_or(KeyError::UnknownGroup)?;
        Ok(Self {
            prefix: Cow::Borrowed(namespace.prefix),
            uri: Cow::Borrowed(namespace.uri),
            properties: namespace.properties,
            property: property.into(),
        })
    }

    /// Builds a key using the namespace binding supplied by the XML reader.
    pub fn with_namespace(key: &str, uri: &str) -> Result<Self, KeyError> {
        let (prefix, property) = split_key(key, "Xmp.")?;
        if uri.is_empty() {
            return Err(KeyError::UnknownGroup);
        }
        if namespace(prefix).is_some_and(|namespace| namespace.uri == uri) {
            return Self::new(prefix, property);
        }
        let uri = if uri.ends_with(['/', '#']) {
            uri.to_owned()
        } else {
            format!("{uri}/")
        };
        Ok(Self {
            prefix: Cow::Owned(prefix.to_owned()),
            uri: Cow::Owned(uri),
            properties: &[],
            property: property.to_owned(),
        })
    }

    pub fn namespace(&self) -> &str {
        &self.uri
    }

    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    pub fn property(&self) -> &str {
        &self.property
    }

    pub fn descriptor(&self) -> Option<&'static PropertyInfo> {
        let mut properties = self.properties;
        let mut property = self.property.as_str();
        if let Some((_, tail)) = property.rsplit_once('/') {
            property = tail.trim_start_matches(|ch: char| !ch.is_ascii_alphabetic());
            if let Some((prefix, name)) = property.split_once(':') {
                if prefix != self.prefix {
                    properties = namespace(prefix)?.properties;
                }
                property = name;
            }
        }
        properties.iter().find(|info| info.name == property)
    }

    pub fn title(&self) -> &str {
        self.descriptor().map_or(self.property(), |info| info.title)
    }

    pub fn description(&self) -> &'static str {
        self.descriptor().map_or("", |info| info.description)
    }
}

fn namespace(prefix: &str) -> Option<&'static Namespace> {
    namespaces().iter().find(|ns| ns.prefix == prefix)
}

impl FromStr for XmpKey {
    type Err = KeyError;

    fn from_str(key: &str) -> Result<Self, Self::Err> {
        let (group, name) = split_key(key, "Xmp.")?;
        Self::new(group, name)
    }
}

impl fmt::Display for XmpKey {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output, "Xmp.{}.{}", self.prefix, self.property)
    }
}

fn split_key<'a>(key: &'a str, family: &str) -> Result<(&'a str, &'a str), KeyError> {
    key.strip_prefix(family)
        .and_then(|key| key.split_once('.'))
        .filter(|(group, tag)| !group.is_empty() && !tag.is_empty())
        .ok_or(KeyError::InvalidKey)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyError {
    InvalidKey,
    UnknownGroup,
    UnknownTag,
}

impl fmt::Display for KeyError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::InvalidKey => "invalid metadata key",
            Self::UnknownGroup => "unknown metadata group",
            Self::UnknownTag => "unknown metadata tag",
        })
    }
}

impl std::error::Error for KeyError {}

pub trait MetadataKey: fmt::Display {
    fn default_type(&self) -> TypeId;
}

impl MetadataKey for ExifKey {
    fn default_type(&self) -> TypeId {
        self.descriptor().kind
    }
}

impl MetadataKey for XmpKey {
    fn default_type(&self) -> TypeId {
        self.descriptor().map_or(TypeId::XMP_TEXT, |info| info.kind)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Datum<K> {
    key: K,
    value: Option<Value>,
}

pub type ExifDatum = Datum<ExifKey>;
pub type XmpDatum = Datum<XmpKey>;

impl<K: MetadataKey> Datum<K> {
    pub fn new(key: K, value: Option<Value>) -> Self {
        Self { key, value }
    }

    pub fn key(&self) -> &K {
        &self.key
    }

    pub fn value(&self) -> Option<&Value> {
        self.value.as_ref()
    }

    pub fn set_value(&mut self, value: Option<Value>) {
        self.value = value;
    }

    pub fn set_text(&mut self, text: &[u8]) -> Result<(), ValueError> {
        self.value
            .get_or_insert_with(|| Value::new(self.key.default_type()))
            .read_text(text)
    }

    pub fn type_id(&self) -> TypeId {
        self.value.as_ref().map_or(TypeId::INVALID, Value::type_id)
    }

    pub fn count(&self) -> usize {
        self.value.as_ref().map_or(0, Value::count)
    }

    pub fn size(&self) -> usize {
        self.value.as_ref().map_or(0, Value::size)
    }

    pub fn to_string(&self) -> Result<Cow<'_, [u8]>, ValueError> {
        match &self.value {
            Some(value) => value.to_string(),
            None => Ok(Cow::Borrowed(b"")),
        }
    }

    pub fn to_string_at(&self, index: usize) -> Result<Cow<'_, [u8]>, ValueError> {
        match &self.value {
            Some(value) => Ok(value.to_string_at(index)?.value),
            None => Ok(Cow::Borrowed(b"")),
        }
    }

    pub fn to_int64(&self, index: usize) -> Result<i64, ValueError> {
        match &self.value {
            Some(value) => Ok(value.to_int64(index)?.value),
            None => Ok(-1),
        }
    }

    pub fn to_float(&self, index: usize) -> Result<f32, ValueError> {
        match &self.value {
            Some(value) => Ok(value.to_float(index)?.value),
            None => Ok(-1.0),
        }
    }

    pub fn to_rational(&self, index: usize) -> Result<Rational, ValueError> {
        match &self.value {
            Some(value) => Ok(value.to_rational(index)?.value),
            None => Ok((-1, 1)),
        }
    }
}

impl ExifDatum {
    pub fn copy(&self, order: ByteOrder) -> Cow<'_, [u8]> {
        self.value
            .as_ref()
            .map_or(Cow::Borrowed(b""), |value| value.copy(order))
    }

    /// Prints tags whose upstream printer is implemented.
    pub fn print(&self) -> Result<Cow<'_, [u8]>, PrintError> {
        let Some(value) = &self.value else {
            return Ok(Cow::Borrowed(b""));
        };
        let printer = self.key.descriptor().printer;
        if value.count() == 0 {
            return Ok(Cow::Borrowed(b""));
        }
        match print_common(printer, value) {
            Err(PrintError::Value(ValueError::OutOfBounds)) => Ok(Cow::Borrowed(b"Bad value")),
            other => other,
        }
    }
}

fn print_common<'a>(printer: &'static str, value: &'a Value) -> Result<Cow<'a, [u8]>, PrintError> {
    if let Some((operator, table)) = printer.strip_suffix(')').and_then(|s| s.split_once('(')) {
        match operator {
            "EXV_PRINT_COMBITAG" | "EXV_PRINT_COMBITAG_MULTI" => {
                return printers::print_combined_lookup(table, value).map(Cow::Owned);
            }
            "EXV_PRINT_TAG_NO_ERROR" | "EXV_PRINT_TAG_BITMASK" | "EXV_PRINT_TAG_BITLIST_ALL_LE" => {
                let labels = exif_tables::enum_labels(table)
                    .ok_or(PrintError::UnsupportedPrinter(printer))?;
                return printers::print_numeric_lookup(operator, labels, value).map(Cow::Owned);
            }
            "EXV_PRINT_STRING_TAG_1" | "EXV_PRINT_STRING_TAG_2" | "EXV_PRINT_STRING_TAG_4" => {
                let labels = exif_tables::string_labels(table)
                    .ok_or(PrintError::UnsupportedPrinter(printer))?;
                let count = usize::from(operator.as_bytes()[operator.len() - 1] - b'0');
                return printers::print_string_lookup(count, labels, value).map(Cow::Owned);
            }
            _ => {}
        }
    }
    let table = printer
        .strip_prefix("EXV_PRINT_TAG(")
        .and_then(|table| table.strip_suffix(')'))
        .or_else(|| exif_tables::enum_alias(printer));
    if let Some(table) = table {
        let labels =
            exif_tables::enum_labels(table).ok_or(PrintError::UnsupportedPrinter(printer))?;
        return print_enum(labels, value);
    }
    match printer {
        "printValue" => value.to_string().map_err(PrintError::Value),
        _ => printers::print(printer, value).map(Cow::Owned),
    }
}

fn print_enum(
    labels: &'static [(i64, &'static str)],
    value: &Value,
) -> Result<Cow<'static, [u8]>, PrintError> {
    let number = value.to_int64(0)?.value;
    Ok(labels.iter().find(|(code, _)| *code == number).map_or_else(
        || Cow::Owned(format!("({number})").into_bytes()),
        |(_, label)| Cow::Borrowed(label.as_bytes()),
    ))
}

enum XmpPrinter {
    Common(&'static str),
    Enum(&'static [(i64, &'static str)]),
    Vocabulary(&'static [(&'static str, &'static str)]),
    MultiVocabulary(&'static [(&'static str, &'static str)]),
}

impl XmpDatum {
    pub fn print(&self) -> Result<Cow<'_, [u8]>, PrintError> {
        let Some(value) = self.value() else {
            return Ok(Cow::Borrowed(b""));
        };
        if value.count() == 0 {
            return Ok(value.to_string()?);
        }
        match xmp_tables::printer(&self.key.to_string()) {
            Some(XmpPrinter::Common(printer)) => print_common(printer, value),
            Some(XmpPrinter::Enum(labels)) => print_enum(labels, value),
            Some(XmpPrinter::Vocabulary(labels)) => {
                Ok(print_vocabulary(labels, &value.to_string()?))
            }
            Some(XmpPrinter::MultiVocabulary(labels)) => {
                let mut printed = Vec::new();
                for index in 0..value.count() {
                    if index != 0 {
                        printed.extend_from_slice(b", ");
                    }
                    printed.extend_from_slice(&print_vocabulary(
                        labels,
                        &value.to_string_at(index)?.value,
                    ));
                }
                Ok(Cow::Owned(printed))
            }
            None => Ok(value.to_string()?),
        }
    }
}

fn print_vocabulary(
    labels: &'static [(&'static str, &'static str)],
    value: &[u8],
) -> Cow<'static, [u8]> {
    match labels
        .iter()
        .find(|(code, _)| value.ends_with(code.as_bytes()))
    {
        Some((_, label)) => Cow::Borrowed(label.as_bytes()),
        None => Cow::Owned([b"(".as_slice(), value, b")"].concat()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintError {
    Value(ValueError),
    UnsupportedPrinter(&'static str),
}

mod printers;
