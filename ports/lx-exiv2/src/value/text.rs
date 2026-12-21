// SPDX-License-Identifier: GPL-2.0-or-later
// Derived from Exiv2 0.28.9 types.cpp and value.cpp.
// Copyright (C) 2004-2022 Exiv2 authors.

use super::{float_to_rational, ByteOrder, Conversion, Rational, TypeId, ValueError};

// The numeric extraction operators consume a prefix. ValueType::read requires
// EOF after the final extraction, whereas stringTo allows trailing whitespace.
struct Stream<'a>(&'a [u8]);

impl<'a> Stream<'a> {
    fn skip_space(&mut self) {
        self.0 = self.0.trim_ascii_start();
    }

    fn take(&mut self, count: usize) -> &'a [u8] {
        let (prefix, rest) = self.0.split_at(count);
        self.0 = rest;
        prefix
    }

    fn one_of(&mut self, characters: &[u8]) -> bool {
        if self.0.first().is_some_and(|byte| characters.contains(byte)) {
            self.take(1);
            return true;
        }
        false
    }

    fn digits(&mut self) -> usize {
        let count = self.0.iter().take_while(|b| b.is_ascii_digit()).count();
        self.take(count);
        count
    }

    fn integer(&mut self) -> Option<(bool, u64)> {
        self.skip_space();
        let negative = self.0.starts_with(b"-");
        self.one_of(b"+-");
        let start = self.0;
        let digits = self.digits();
        if digits == 0 {
            return None;
        }
        let digits = std::str::from_utf8(&start[..digits]).unwrap();
        Some((negative, digits.parse().unwrap_or(u64::MAX)))
    }

    fn signed(&mut self, min: i64, max: i64) -> Conversion<i64> {
        match self.integer() {
            Some((true, magnitude)) if magnitude <= min.unsigned_abs() => {
                Conversion::new((magnitude as i64).wrapping_neg(), true)
            }
            Some((true, _)) => Conversion::new(min, false),
            Some((false, magnitude)) if magnitude <= max as u64 => {
                Conversion::new(magnitude as i64, true)
            }
            Some((false, _)) => Conversion::new(max, false),
            None => Conversion::new(0, false),
        }
    }

    fn unsigned(&mut self, max: u64) -> Option<u64> {
        let (negative, magnitude) = self.integer()?;
        if magnitude > max {
            return None;
        }
        Some(if negative {
            magnitude.wrapping_neg() & max
        } else {
            magnitude
        })
    }

    fn float<T: std::str::FromStr>(&mut self) -> Option<T> {
        self.skip_space();
        let start = self.0;
        self.one_of(b"+-");
        let before = self.digits();
        let after = if self.one_of(b".") { self.digits() } else { 0 };
        if before + after == 0 {
            return None;
        }
        if self.one_of(b"eE") {
            self.one_of(b"+-");
            if self.digits() == 0 {
                return None;
            }
        }
        std::str::from_utf8(&start[..start.len() - self.0.len()])
            .ok()?
            .parse()
            .ok()
    }

    fn rational(&mut self) -> Option<Rational> {
        if self.one_of(b"fF") {
            let value = self.float::<f32>()?;
            if !value.is_finite() {
                return None;
            }
            return Some(float_to_rational(
                2.0f32 * value.ln() / std::f32::consts::LN_2,
            ));
        }
        let a = self.signed(i32::MIN.into(), i32::MAX.into());
        self.skip_space();
        let slash = self.one_of(b"/");
        let b = self.signed(i32::MIN.into(), i32::MAX.into());
        (a.ok && slash && b.ok).then_some((a.value as i32, b.value as i32))
    }
}

pub(super) fn read_numbers(kind: TypeId, bytes: &[u8]) -> Option<Vec<u8>> {
    let mut stream = Stream(bytes);
    let mut output = Vec::new();
    loop {
        match kind {
            TypeId::SHORT => {
                output.extend_from_slice(&(stream.unsigned(u16::MAX.into())? as u16).to_be_bytes())
            }
            TypeId::LONG | TypeId::IFD => {
                output.extend_from_slice(&(stream.unsigned(u32::MAX.into())? as u32).to_be_bytes())
            }
            TypeId::SSHORT => {
                let value = stream.signed(i16::MIN.into(), i16::MAX.into());
                if !value.ok {
                    return None;
                }
                output.extend_from_slice(&(value.value as i16).to_be_bytes());
            }
            TypeId::RATIONAL | TypeId::SRATIONAL => {
                let (a, b) = stream.rational()?;
                output.extend_from_slice(&a.to_be_bytes());
                output.extend_from_slice(&b.to_be_bytes());
            }
            TypeId::FLOAT => {
                let value = stream.float::<f32>()?;
                if !value.is_finite() {
                    return None;
                }
                output.extend_from_slice(&value.to_be_bytes());
            }
            TypeId::DOUBLE => {
                let value = stream.float::<f64>()?;
                if !value.is_finite() {
                    return None;
                }
                output.extend_from_slice(&value.to_be_bytes());
            }
            _ => {
                let value = stream.signed(i32::MIN.into(), i32::MAX.into());
                if !value.ok {
                    return None;
                }
                if kind == TypeId::SLONG {
                    output.extend_from_slice(&(value.value as i32).to_be_bytes());
                } else {
                    output.push(value.value as u8);
                }
            }
        }
        if stream.0.is_empty() {
            return Some(output);
        }
    }
}

fn boolean(bytes: &[u8]) -> Option<bool> {
    [b"true".as_slice(), b"t", b"1"]
        .iter()
        .any(|text| bytes.eq_ignore_ascii_case(text))
        .then_some(true)
        .or_else(|| {
            [b"false".as_slice(), b"f", b"0"]
                .iter()
                .any(|text| bytes.eq_ignore_ascii_case(text))
                .then_some(false)
        })
}

pub(super) fn parse_int64(bytes: &[u8]) -> Conversion<i64> {
    let mut stream = Stream(bytes);
    let value = stream.signed(i64::MIN, i64::MAX);
    if value.ok && stream.0.trim_ascii().is_empty() {
        return value;
    }
    let mut stream = Stream(bytes);
    if let Some(number) = stream.float::<f64>() {
        let rounded = number.round();
        if rounded >= i64::MIN as f64
            && rounded < -(i64::MIN as f64)
            && stream.0.trim_ascii().is_empty()
        {
            return Conversion::new(rounded as i64, true);
        }
    }
    if let Some((a, b)) = ration(bytes) {
        return if b > 0 {
            Conversion::new((a as f32 / b as f32) as i64, true)
        } else {
            Conversion::new(0, false)
        };
    }
    match boolean(bytes) {
        Some(value) => Conversion::new(i64::from(value), true),
        None => Conversion::new(value.value, false),
    }
}

pub(super) fn parse_float(bytes: &[u8]) -> Conversion<f32> {
    let mut stream = Stream(bytes);
    let parsed = stream.float::<f32>();
    if let Some(value) = parsed {
        if value.is_finite() && stream.0.trim_ascii().is_empty() {
            return Conversion::new(value, true);
        }
    }
    if let Some((a, b)) = ration(bytes) {
        return if b != 0 {
            Conversion::new(a as f32 / b as f32, true)
        } else {
            Conversion::new(0.0, false)
        };
    }
    match boolean(bytes) {
        Some(value) => Conversion::new(if value { 1.0 } else { 0.0 }, true),
        None => Conversion::new(parsed.unwrap_or(0.0).clamp(-f32::MAX, f32::MAX), false),
    }
}

fn ration(bytes: &[u8]) -> Option<Rational> {
    let mut stream = Stream(bytes);
    let result = stream.rational()?;
    stream.0.trim_ascii().is_empty().then_some(result)
}

pub(super) fn parse_rational(bytes: &[u8]) -> Conversion<Rational> {
    let mut stream = Stream(bytes);
    let parsed = stream.rational();
    if let Some(value) = parsed {
        if stream.0.trim_ascii().is_empty() {
            return Conversion::new(value, true);
        }
    }
    let mut stream = Stream(bytes);
    let (min, max) = if cfg!(windows) {
        (i32::MIN.into(), i32::MAX.into())
    } else {
        (i64::MIN, i64::MAX)
    };
    let value = stream.signed(min, max);
    if value.ok && stream.0.trim_ascii().is_empty() {
        return Conversion::new((value.value as i32, 1), true);
    }
    let mut stream = Stream(bytes);
    if let Some(value) = stream.float::<f32>() {
        if value.is_finite() && stream.0.trim_ascii().is_empty() {
            return Conversion::new(float_to_rational(value), true);
        }
    }
    match boolean(bytes) {
        Some(value) => Conversion::new((i32::from(value), 1), true),
        None => Conversion::new(parsed.unwrap_or_default(), false),
    }
}

pub(crate) fn format_float(value: f64, precision: usize) -> String {
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if value.is_nan() {
        return if cfg!(windows) {
            "nan".to_owned()
        } else {
            format!("{sign}nan")
        };
    }
    if value.is_infinite() {
        return format!("{sign}inf");
    }
    let scientific = format!("{:.*e}", precision - 1, value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    if exponent >= precision as i32 || exponent < -4 {
        return format!("{sign}{mantissa}e{exponent:+03}");
    }
    let digits = mantissa.replace('.', "");
    let point = exponent + 1;
    if point <= 0 {
        return format!("{sign}0.{}{digits}", "0".repeat((-point) as usize));
    }
    let point = point as usize;
    if point >= digits.len() {
        return format!("{sign}{digits}{}", "0".repeat(point - digits.len()));
    }
    format!("{sign}{}.{}", &digits[..point], &digits[point..])
}

pub(super) fn directive<'a>(bytes: &'a [u8], prefix: &[u8]) -> (Option<&'a [u8]>, &'a [u8]) {
    match bytes.strip_prefix(prefix).filter(|tail| !tail.is_empty()) {
        Some(tail) => {
            let mut parts = tail.splitn(2, |&b| b == b' ');
            (parts.next(), parts.next().unwrap_or_default())
        }
        None => (None, bytes),
    }
}

pub(super) fn strip_quotes(bytes: &[u8]) -> &[u8] {
    let bytes = bytes.strip_prefix(b"\"").unwrap_or(bytes);
    bytes.strip_suffix(b"\"").unwrap_or(bytes)
}

pub(super) fn read_lang_alt(bytes: &[u8]) -> Result<(&[u8], &[u8]), ValueError> {
    let (lang, bytes) = directive(bytes, b"lang=");
    let mut lang = lang.unwrap_or(b"x-default");
    if let Some(quoted) = lang.strip_prefix(b"\"") {
        lang = quoted
            .strip_suffix(b"\"")
            .ok_or(ValueError::InvalidLangAlt)?;
    }
    let mut parts = lang.splitn(2, |&b| b == b'-');
    if lang.is_empty()
        || !parts.next().unwrap().iter().all(u8::is_ascii_alphabetic)
        || parts
            .next()
            .is_some_and(|part| !part.iter().all(u8::is_ascii_alphanumeric))
    {
        return Err(ValueError::InvalidLangAlt);
    }
    Ok((lang, bytes))
}

fn ucs2_words(bytes: &[u8], order: ByteOrder) -> impl Iterator<Item = u16> + '_ {
    bytes.as_chunks::<2>().0.iter().map(move |&pair| {
        if order == ByteOrder::Little {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        }
    })
}

pub(crate) fn valid_ucs2(bytes: &[u8], order: ByteOrder) -> bool {
    bytes.len().is_multiple_of(2)
        && ucs2_words(bytes, order).all(|c| !(0xd800..=0xdfff).contains(&c))
}

pub(super) fn read_comment(bytes: &[u8], order: ByteOrder) -> Result<Vec<u8>, ValueError> {
    let (charset, bytes) = directive(bytes, b"charset=");
    let prefix: &[u8] = match charset.map(strip_quotes) {
        None | Some(b"Undefined") => &[0; 8],
        Some(b"Ascii") => b"ASCII\0\0\0",
        Some(b"Jis") => b"JIS\0\0\0\0\0",
        Some(b"Unicode") => b"UNICODE\0",
        _ => return Err(ValueError::InvalidText),
    };
    let mut result = prefix.to_vec();
    if prefix == b"UNICODE\0" {
        if let Ok(text) = std::str::from_utf8(bytes) {
            if text.chars().all(|c| u32::from(c) <= u32::from(u16::MAX)) {
                for word in text.encode_utf16() {
                    let word = if order == ByteOrder::Little {
                        word.to_le_bytes()
                    } else {
                        word.to_be_bytes()
                    };
                    result.extend_from_slice(&word);
                }
                return Ok(result);
            }
        }
    }
    result.extend_from_slice(bytes);
    Ok(result)
}

pub(super) fn print_comment(bytes: &[u8], order: ByteOrder) -> Result<Vec<u8>, ValueError> {
    let Some((prefix, content)) = bytes.split_at_checked(8) else {
        return Ok(Vec::new());
    };
    match prefix {
        b"UNICODE\0" => {
            let text = if let Some(utf8) = content.strip_prefix(b"\xef\xbb\xbf") {
                std::str::from_utf8(utf8)
                    .map_err(|_| ValueError::InvalidCommentEncoding)?
                    .to_owned()
            } else {
                let (content, order) = match content {
                    [0xff, 0xfe, tail @ ..] => (tail, ByteOrder::Little),
                    [0xfe, 0xff, tail @ ..] => (tail, ByteOrder::Big),
                    _ => (content, order),
                };
                if !valid_ucs2(content, order) {
                    return Err(ValueError::InvalidCommentEncoding);
                }
                ucs2_words(content, order)
                    .map(|c| char::from_u32(u32::from(c)).unwrap())
                    .collect()
            };
            Ok([b"charset=Unicode ".as_slice(), text.as_bytes()].concat())
        }
        b"JIS\0\0\0\0\0" => Ok([b"charset=Jis ".as_slice(), content].concat()),
        b"ASCII\0\0\0" => Ok([b"charset=Ascii ".as_slice(), nul_prefix(content)].concat()),
        [0, 0, 0, 0, 0, 0, 0, 0] => Ok(nul_prefix(content).to_vec()),
        _ => Ok([b"charset=InvalidCharsetId ".as_slice(), content].concat()),
    }
}

fn nul_prefix(bytes: &[u8]) -> &[u8] {
    bytes.split(|&b| b == 0).next().unwrap()
}

fn decimal(bytes: &[u8]) -> i32 {
    bytes
        .iter()
        .fold(0, |number, b| number * 10 + i32::from(b - b'0'))
}

pub(super) fn time_seconds(bytes: &[u8]) -> i64 {
    let seconds = decimal(&bytes[..2]) * 3600 + decimal(&bytes[2..4]) * 60 + decimal(&bytes[4..6]);
    let offset = decimal(&bytes[7..9]) * 3600 + decimal(&bytes[9..]) * 60;
    let utc = if bytes[6] == b'-' {
        seconds + offset
    } else {
        seconds - offset
    };
    i64::from(if utc < 0 { utc + 86400 } else { utc })
}

#[cfg(any(windows, all(unix, target_pointer_width = "64")))]
pub(super) fn date_seconds(bytes: &[u8]) -> i64 {
    #[repr(C)]
    struct Tm {
        second: i32,
        minute: i32,
        hour: i32,
        day: i32,
        month: i32,
        years: i32,
        weekday: i32,
        yearday: i32,
        daylight_saving: i32,
        #[cfg(unix)]
        utc_offset: std::ffi::c_long,
        #[cfg(unix)]
        zone: *const std::ffi::c_char,
    }

    #[cfg_attr(windows, link(name = "ucrt"))]
    extern "C" {
        #[cfg_attr(windows, link_name = "_mktime64")]
        fn mktime(time: *mut Tm) -> i64;
    }

    let mut time = Tm {
        second: 0,
        minute: 0,
        hour: 0,
        day: decimal(&bytes[6..]),
        month: decimal(&bytes[4..6]) - 1,
        years: decimal(&bytes[..4]) - 1900,
        weekday: 0,
        yearday: 0,
        daylight_saving: 0,
        #[cfg(unix)]
        utc_offset: 0,
        #[cfg(unix)]
        zone: std::ptr::null(),
    };
    // This struct matches the target runtime's tm and remains live for the call.
    unsafe { mktime(&mut time) }
}

#[cfg(not(any(windows, all(unix, target_pointer_width = "64"))))]
pub(super) fn date_seconds(_bytes: &[u8]) -> i64 {
    -1
}
