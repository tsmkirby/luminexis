// SPDX-License-Identifier: GPL-2.0-or-later
// Derived from Exiv2 0.28.9 iptc.cpp, datasets.cpp and value.cpp.
// Copyright (C) 2004-2022 Exiv2 authors.

//! IPTC Information Interchange Model datasets and their binary encoding.

use crate::metadata::MetadataKey;
use crate::value::{ByteOrder, TypeId, Value, ValueError};
use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

mod datasets;

const MARKER: u8 = 0x1c;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum IptcType {
    Short = 3,
    Undefined = 7,
    String = 0x10000,
    Date = 0x10001,
    Time = 0x10002,
}

#[derive(Clone, Copy, Debug)]
pub struct Dataset {
    pub record: u16,
    pub tag: u16,
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub mandatory: bool,
    pub repeatable: bool,
    pub minimum: usize,
    pub maximum: usize,
    pub kind: IptcType,
    pub photoshop_name: &'static str,
}

pub fn datasets() -> &'static [Dataset] {
    datasets::DATASETS
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IptcKey {
    pub record: u16,
    pub tag: u16,
}

impl IptcKey {
    pub fn dataset(self) -> Option<&'static Dataset> {
        datasets()
            .iter()
            .find(|ds| ds.record == self.record && ds.tag == self.tag)
    }
}

impl MetadataKey for IptcKey {
    fn default_type(&self) -> TypeId {
        self.dataset()
            .map_or(TypeId::STRING, |dataset| TypeId(dataset.kind as u32))
    }
}

impl fmt::Display for IptcKey {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.record {
            1 => out.write_str("Iptc.Envelope.")?,
            2 => out.write_str("Iptc.Application2.")?,
            record => write!(out, "Iptc.0x{record:04x}.")?,
        }
        match self.dataset() {
            Some(dataset) => out.write_str(dataset.name),
            None => write!(out, "0x{:04x}", self.tag),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidIptcKey;

impl fmt::Display for InvalidIptcKey {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("invalid IPTC key")
    }
}

impl std::error::Error for InvalidIptcKey {}

impl FromStr for IptcKey {
    type Err = InvalidIptcKey;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        fn hex_id(text: &str) -> Option<u16> {
            let digits = text.strip_prefix("0x")?;
            if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            u16::from_str_radix(digits, 16).ok()
        }

        let (group, tag) = text
            .strip_prefix("Iptc.")
            .and_then(|key| key.split_once('.'))
            .ok_or(InvalidIptcKey)?;
        let record = match group {
            "Envelope" => 1,
            "Application2" => 2,
            hex => hex_id(hex).ok_or(InvalidIptcKey)?,
        };
        let tag = datasets()
            .iter()
            .find(|ds| ds.record == record && ds.name == tag)
            .map(|ds| ds.tag)
            .or_else(|| hex_id(tag))
            .ok_or(InvalidIptcKey)?;
        Ok(Self { record, tag })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IptcDatum {
    key: IptcKey,
    kind: IptcType,
    value: Value,
}

impl IptcDatum {
    pub fn from_bytes(key: IptcKey, bytes: &[u8]) -> Self {
        let kind = key
            .dataset()
            .map_or(IptcType::String, |dataset| dataset.kind);
        match Value::from_bytes(TypeId(kind as u32), bytes, ByteOrder::Big) {
            Ok(value) => Self { key, kind, value },
            Err(_) => Self::from_string(key, bytes.to_vec()),
        }
    }

    pub fn from_string(key: IptcKey, bytes: Vec<u8>) -> Self {
        Self {
            key,
            kind: IptcType::String,
            value: Value::from_string_bytes(bytes),
        }
    }

    pub fn key(&self) -> IptcKey {
        self.key
    }

    pub fn kind(&self) -> IptcType {
        self.kind
    }

    pub fn count(&self) -> usize {
        self.value.count()
    }

    /// The bytes emitted by Exiv2 value copying in big-endian order.
    pub fn as_bytes(&self) -> &[u8] {
        self.value
            .stored_bytes()
            .expect("IIM values use byte storage")
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn set_text(&mut self, bytes: &[u8]) -> Result<(), ValueError> {
        self.value.read_text(bytes)
    }

    /// Printed value as bytes, preserving non-UTF-8 IPTC text and embedded NULs.
    pub fn printed(&self) -> Cow<'_, [u8]> {
        self.value
            .to_string()
            .expect("IIM value formatting is infallible")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DecodeStatus {
    Complete = 0,
    InvalidLengthWidth = 5,
    TruncatedLength = 6,
    TruncatedValue = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    Ascii,
    Utf8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IptcData {
    entries: Vec<IptcDatum>,
}

impl IptcData {
    pub fn entries(&self) -> &[IptcDatum] {
        &self.entries
    }

    pub fn find(&self, key: IptcKey) -> Option<&IptcDatum> {
        self.entries.iter().find(|entry| entry.key == key)
    }

    /// Returns false when a nonrepeatable dataset already exists.
    pub fn add(&mut self, datum: IptcDatum) -> bool {
        if datum.key.dataset().is_some_and(|ds| !ds.repeatable) && self.find(datum.key).is_some() {
            return false;
        }
        self.entries.push(datum);
        true
    }

    pub fn remove(&mut self, position: usize) -> IptcDatum {
        self.entries.remove(position)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Replaces the collection, retaining the successfully parsed prefix on error.
    pub fn decode(&mut self, mut bytes: &[u8]) -> DecodeStatus {
        self.clear();
        while bytes.len() >= 6 {
            if bytes[0] != MARKER {
                bytes = &bytes[1..];
                continue;
            }
            let key = IptcKey {
                record: u16::from(bytes[1]),
                tag: u16::from(bytes[2]),
            };
            let field = u16::from_be_bytes([bytes[3], bytes[4]]);
            bytes = &bytes[5..];
            let size = if field & 0x8000 != 0 {
                let width = usize::from(field & 0x7fff);
                if width > 4 {
                    return DecodeStatus::InvalidLengthWidth;
                }
                let Some(length) = bytes.get(..width) else {
                    return DecodeStatus::TruncatedLength;
                };
                let size = length
                    .iter()
                    .fold(0u32, |size, octet| size << 8 | u32::from(*octet));
                bytes = &bytes[width..];
                size as usize
            } else {
                usize::from(field)
            };
            let Some(value) = bytes.get(..size) else {
                return DecodeStatus::TruncatedValue;
            };
            self.add(IptcDatum::from_bytes(key, value));
            bytes = &bytes[size..];
        }
        DecodeStatus::Complete
    }

    /// Emits the IIM data in stable record order with canonical length fields.
    pub fn encode(&self) -> Result<Vec<u8>, std::num::TryFromIntError> {
        let mut order: Vec<_> = self.entries.iter().collect();
        order.sort_by_key(|entry| entry.key.record);
        let mut bytes = Vec::new();
        for entry in order {
            let size = entry.as_bytes().len();
            bytes.extend_from_slice(&[MARKER, entry.key.record as u8, entry.key.tag as u8]);
            if size > 32767 {
                bytes.extend_from_slice(&0x8004u16.to_be_bytes());
                bytes.extend_from_slice(&u32::try_from(size)?.to_be_bytes());
            } else {
                bytes.extend_from_slice(&(size as u16).to_be_bytes());
            }
            bytes.extend_from_slice(entry.as_bytes());
        }
        Ok(bytes)
    }

    pub fn detect_charset(&self) -> Option<Charset> {
        if self
            .find(IptcKey { record: 1, tag: 90 })
            .is_some_and(|entry| entry.printed().as_ref() == b"\x1b%G")
        {
            return Some(Charset::Utf8);
        }
        let mut ascii = true;
        for entry in &self.entries {
            let mut continuation = 0;
            for &octet in entry.printed().iter() {
                if continuation > 0 {
                    if octet & 0xc0 != 0x80 {
                        return None;
                    }
                    continuation -= 1;
                } else if octet & 0x80 != 0 {
                    ascii = false;
                    continuation = match octet.leading_ones() {
                        leading @ 2..=6 => leading - 1,
                        _ => return None,
                    };
                }
            }
            if continuation != 0 {
                return None;
            }
        }
        Some(if ascii { Charset::Ascii } else { Charset::Utf8 })
    }
}

fn digits(bytes: &[u8]) -> Option<u8> {
    match bytes {
        [tens, units] if tens.is_ascii_digit() && units.is_ascii_digit() => {
            Some((tens - b'0') * 10 + units - b'0')
        }
        _ => None,
    }
}

pub(crate) fn read_date(date: &mut [u8], bytes: &[u8]) -> Option<()> {
    let (month, day) = match bytes {
        [_, _, _, _, b'-', _, _, b'-', _, _, ..] => (&bytes[5..7], &bytes[8..10]),
        [_, _, _, _, _, _, _, _] => (&bytes[4..6], &bytes[6..8]),
        _ => return None,
    };
    if !bytes[..4].iter().all(u8::is_ascii_digit) {
        return None;
    }
    date[..4].copy_from_slice(&bytes[..4]);
    let month_number = digits(month)?;
    date[4..6].copy_from_slice(month);
    let day_number = digits(day)?;
    date[6..].copy_from_slice(day);
    if month_number > 12 || day_number > 31 {
        date[4..].copy_from_slice(b"0000");
        return None;
    }
    Some(())
}

// The source uses std::stoi, which accepts a decimal prefix of each field.
fn stoi(bytes: &[u8]) -> Option<i32> {
    let (sign, digits) = match bytes {
        [b'-', rest @ ..] => (-1, rest),
        [b'+', rest @ ..] => (1, rest),
        _ => (1, bytes),
    };
    if !digits.first()?.is_ascii_digit() {
        return None;
    }
    digits
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .try_fold(0i32, |value, digit| {
            value
                .checked_mul(10)?
                .checked_add(sign * i32::from(*digit - b'0'))
        })
}

pub(crate) fn normalize_time(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 2
        || !bytes
            .iter()
            .all(|b| b.is_ascii_digit() || b":+-Z".contains(b))
    {
        return None;
    }
    let (minute_pos, second_pos) = if bytes.contains(&b':') {
        (3, 6)
    } else {
        (2, 4)
    };
    let component = |index, max| {
        let value = stoi(bytes.get(index..bytes.len().min(index + 2))?)?;
        (0..=max).contains(&value).then_some(value)
    };
    let hour = component(0, 23)?;
    let minute = if bytes.len() > 3 {
        component(minute_pos, 59)?
    } else {
        0
    };
    let second = if bytes.len() > 5 {
        component(second_pos, 60)?
    } else {
        0
    };
    let offset = bytes
        .iter()
        .position(|&byte| byte == b'+')
        .or_else(|| bytes.iter().position(|&byte| byte == b'-'));
    let (tz_hour, tz_minute) = if let Some(offset) = offset {
        let zone = &bytes[offset..];
        let (hours, minutes) = if let Some(colon) = zone.iter().position(|&byte| byte == b':') {
            (stoi(&zone[..colon])?, stoi(&zone[colon + 1..])?)
        } else {
            (
                stoi(&zone[..zone.len().min(3)])?,
                zone.get(3..)
                    .filter(|rest| !rest.is_empty())
                    .map_or(Some(0), stoi)?,
            )
        };
        if !(-23..=23).contains(&hours) || !(0..=59).contains(&minutes) {
            return None;
        }
        (hours, if zone[0] == b'-' { -minutes } else { minutes })
    } else {
        (0, 0)
    };
    let sign = if tz_hour < 0 || tz_minute < 0 {
        '-'
    } else {
        '+'
    };
    Some(
        format!(
            "{hour:02}{minute:02}{second:02}{sign}{:02}{:02}",
            tz_hour.abs(),
            tz_minute.abs()
        )
        .into_bytes(),
    )
}
