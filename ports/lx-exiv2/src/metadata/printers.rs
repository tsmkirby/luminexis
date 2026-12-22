// SPDX-License-Identifier: GPL-2.0-or-later
// Derived from Exiv2 0.28.9 tags_int.cpp.
// Copyright (C) 2004-2022 Exiv2 authors.

use super::{ByteOrder, PrintError, TypeId, Value, ValueError};
use crate::value::text::{format_float, valid_ucs2};

mod pentax;

pub(super) fn print_combined_lookup(args: &str, value: &Value) -> Result<Vec<u8>, PrintError> {
    let mut args = args.split(',');
    let table = args.next().expect("generated lookup table name");
    let mut counts = args.map(|arg| arg.parse::<usize>().expect("generated lookup count"));
    let count = counts.next().expect("generated lookup width");
    let min_extra = counts.next().expect("generated minimum extra components");
    let max_extra = counts.next().unwrap_or(min_extra);
    if value.count() != count && !(count + min_extra..=count + max_extra).contains(&value.count()) {
        return Ok(value.to_string()?.into_owned());
    }
    let mut number = 0;
    for index in 0..count {
        let Ok(byte) = u8::try_from(value.to_int64(index)?.value) else {
            return Ok(value.to_string()?.into_owned());
        };
        number = (number << 8) | i64::from(byte);
    }
    let labels = super::exif_tables::enum_labels(table)
        .ok_or(PrintError::UnsupportedPrinter("EXV_PRINT_COMBITAG"))?;
    Ok(labels.iter().find(|(code, _)| *code == number).map_or_else(
        || format!("Unknown (0x{number:0width$x})", width = count * 2).into_bytes(),
        |(_, label)| label.as_bytes().to_vec(),
    ))
}

pub(super) fn print_numeric_lookup(
    operator: &str,
    labels: &[(i64, &str)],
    value: &Value,
) -> Result<Vec<u8>, PrintError> {
    let text = match operator {
        "EXV_PRINT_TAG_NO_ERROR" => {
            let number = value.to_int64(0)?.value;
            labels
                .iter()
                .find(|(code, _)| *code == number)
                .map_or_else(|| number.to_string(), |(_, label)| (*label).to_owned())
        }
        "EXV_PRINT_TAG_BITMASK" => {
            let number = i64::from(value.to_uint32(0)?.value);
            if let (0, Some((0, label))) = (number, labels.first()) {
                return Ok(label.as_bytes().to_vec());
            }
            labels
                .iter()
                .filter(|(mask, _)| number & mask != 0)
                .map(|(_, label)| *label)
                .collect::<Vec<_>>()
                .join(", ")
        }
        "EXV_PRINT_TAG_BITLIST_ALL_LE" => {
            use std::fmt::Write;

            let max_bit = labels.last().map_or(-1, |(bit, _)| *bit);
            let mut output = String::new();
            let mut any_nonzero = false;
            let mut any_label = false;
            for index in 0..value.count() {
                let byte = value.to_uint32(index)?.value;
                any_nonzero |= byte != 0;
                for bit in 0..8 {
                    if byte & (1 << bit) == 0 {
                        continue;
                    }
                    let position = (index * 8 + bit) as i64;
                    if position > max_bit {
                        write!(output, ", [{position}]").unwrap();
                    } else if let Some((_, label)) = labels.iter().find(|(n, _)| *n == position) {
                        if any_label {
                            output.push_str(", ");
                        }
                        output.push_str(label);
                        any_label = true;
                    }
                }
            }
            if !any_nonzero {
                output.push_str("None");
            }
            output
        }
        _ => unreachable!("unrecognised numeric lookup"),
    };
    Ok(text.into_bytes())
}

pub(super) fn print_string_lookup(
    count: usize,
    labels: &[(&str, &str)],
    value: &Value,
) -> Result<Vec<u8>, PrintError> {
    let mut text = Vec::new();
    if value.count() < count {
        text.extend_from_slice(&value.to_string()?);
    } else {
        for index in 0..count {
            if index != 0 {
                text.push(b' ');
            }
            text.extend_from_slice(&value.to_string_at(index)?.value);
        }
        if let Some((_, label)) = labels.iter().find(|(key, _)| key.as_bytes() == text) {
            return Ok(label.as_bytes().to_vec());
        }
    }
    Ok([b"(".as_slice(), &text, b")"].concat())
}

impl From<ValueError> for PrintError {
    fn from(error: ValueError) -> Self {
        Self::Value(error)
    }
}

pub(super) fn print(printer: &'static str, value: &Value) -> Result<Vec<u8>, PrintError> {
    if let Some(name) = printer.strip_prefix("PentaxMakerNote::") {
        return pentax::print(name, value);
    }
    let fallback = || Ok([b"(".as_slice(), &value.to_string()?, b")"].concat());
    let ratio = |index| Ok::<_, ValueError>(value.to_rational(index)?.value);
    let float = |index| Ok::<_, ValueError>(value.to_float(index)?.value);
    let int = |index| Ok::<_, ValueError>(value.to_int64(index)?.value);
    let fmt = |value: f32, precision| format_float(f64::from(value), precision);

    let printed = match printer {
        "CanonMakerNote::printCs0x0002" if value.type_id() == TypeId::SHORT => match int(0)? {
            0 => "Off".to_owned(),
            timer => format!("{} s", format_float(timer as f64 / 10.0, 6)),
        },
        "CanonMakerNote::printCs0x0002" => return Ok(value.to_string()?.into_owned()),
        "Nikon1MakerNote::print0x0007" | "Nikon3MakerNote::print0x0007" => {
            let focus = value.to_string()?;
            match focus.as_ref() {
                b"AF-C  " => "Continuous autofocus".to_owned(),
                b"AF-S  " => "Single autofocus".to_owned(),
                b"AF-A  " => "Automatic".to_owned(),
                _ => return fallback(),
            }
        }
        "print0x8298" => {
            let raw = value.to_string()?;
            let Some(end) = raw.iter().position(|&b| b == 0) else {
                return Ok(raw.into_owned());
            };
            let photographer = &raw[..end];
            let editor = &raw[end + 1..];
            return Ok(if photographer == b" " {
                editor.to_vec()
            } else if editor.is_empty() {
                photographer.to_vec()
            } else {
                [photographer, b", ", editor].concat()
            });
        }
        "print0x0000" if value.type_id() == TypeId::BYTE && value.size() == 4 => {
            format!("{}.{}.{}.{}", int(0)?, int(1)?, int(2)?, int(3)?)
        }
        "print0x0000" => return Ok(value.to_string()?.into_owned()),
        "print0x8827" => int(0)?.to_string(),
        "print0x9101" => {
            let mut output = String::new();
            let codes = ["", "Y", "Cb", "Cr", "R", "G", "B"];
            for index in 0..value.count() {
                let number = int(index)?;
                if let Some(code) = codes.get(number as usize) {
                    output.push_str(code);
                } else {
                    use std::fmt::Write;
                    write!(output, "({number})").unwrap();
                }
            }
            output
        }
        "printExifVersion" if value.type_id() == TypeId::UNDEFINED && value.size() == 4 => {
            let data = value.copy(ByteOrder::Big);
            let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
            if end != 4 {
                return Ok([b"(".as_slice(), &data[..end], b")"].concat());
            }
            let start = usize::from(data[0] == b'0');
            return Ok([&data[start..2], b".", &data[2..]].concat());
        }
        "printXmpVersion" if value.type_id() == TypeId::XMP_TEXT && value.size() == 4 => {
            let bytes = value.to_string()?;
            let start = usize::from(bytes[0] == b'0');
            return Ok([&bytes[start..2], b".", &bytes[2..]].concat());
        }
        "printExifVersion" | "printXmpVersion" => return fallback(),
        "printXmpDate" => {
            let mut text = value.to_string()?.into_owned();
            if value.type_id() == TypeId::XMP_TEXT && matches!(text.len(), 19 | 20) {
                if text.len() == 20 && text[19] == b'Z' {
                    text.pop();
                }
                for byte in &mut text {
                    *byte = match *byte {
                        b'T' => b' ',
                        b'-' => b':',
                        another => another,
                    };
                }
            }
            return Ok(text);
        }
        "printUcs2" => {
            if value.type_id() == TypeId::BYTE {
                let data = value.copy(ByteOrder::Big);
                let words = data.as_chunks::<2>().0;
                let count = words
                    .iter()
                    .rposition(|word| *word != [0, 0])
                    .map_or(0, |n| n + 1);
                if valid_ucs2(&data[..2 * count], ByteOrder::Little) {
                    let text = words[..count]
                        .iter()
                        .map(|&word| char::from_u32(u32::from(u16::from_le_bytes(word))).unwrap())
                        .collect::<String>();
                    return Ok(text.into_bytes());
                }
            }
            return Ok(value.to_string()?.into_owned());
        }
        "print0x829a" if value.type_id() == TypeId::RATIONAL => {
            let (a, b) = ratio(0)?;
            let (a, b) = (a as u32, b as u32);
            if a == 0 || b == 0 {
                format!("({a}/{b})")
            } else if a == b {
                "1 s".to_owned()
            } else if b.is_multiple_of(a) {
                format!("1/{} s", b / a)
            } else {
                format!("{} s", fmt(a as f32 / b as f32, 6))
            }
        }
        "print0x829a" => return fallback(),
        "print0x9201" => {
            let converted = value.to_rational(0)?;
            let (numerator, denominator) = converted.value;
            if !converted.ok || denominator == 0 {
                return fallback();
            }
            let shutter_speed = numerator as f32 / denominator as f32;
            let scale = (std::f64::consts::LN_2 * f64::from(shutter_speed)).exp();
            let within_range = |value: f64| {
                if (0.0..=f64::from(u32::MAX)).contains(&value) {
                    value as u32
                } else {
                    1
                }
            };
            let (numerator, denominator) = if scale > 1.0 {
                (1, within_range(scale.round()))
            } else {
                (within_range(scale.recip().round()), 1)
            };
            if denominator > 1 {
                format!("{numerator}/{denominator} s")
            } else {
                format!("{numerator} s")
            }
        }
        "print0x9202" => {
            if ratio(0)?.1 == 0 {
                return fallback();
            }
            let number = (std::f32::consts::LN_2 * float(0)? / 2.0).exp();
            let number = if (f64::from(number) - 3.5).abs() < 0.1 {
                3.5
            } else {
                number
            };
            format!("F{}", fmt(number, 2))
        }
        "print0x829d" | "print0x920a" | "print0xa404" | "print0x0006" | "printFloat"
        | "printInt64" => {
            let (a, b) = ratio(0)?;
            if b == 0 {
                return if printer == "print0xa404" {
                    Ok(b"Digital zoom not used".to_vec())
                } else {
                    fallback()
                };
            }
            let quotient = || a as f32 / b as f32;
            match printer {
                "print0x829d" => format!("F{}", fmt(quotient(), 2)),
                "print0x920a" => format!("{:.1} mm", quotient()),
                "print0xa404" => format!("{:.1}", quotient()),
                "print0x0006" => format!("{:.*} m", usize::from(b > 1), float(0)?),
                "printFloat" => fmt(float(0)?, 6),
                _ if b > 0 => (i64::from(a) / i64::from(b)).to_string(),
                _ => return fallback(),
            }
        }
        "print0x9206" => match ratio(0)? {
            (0, _) => "Unknown".to_owned(),
            (-1, _) => "Infinity".to_owned(),
            (_, 0) => return fallback(),
            (a, b) => format!("{:.2} m", a as f32 / b as f32),
        },
        "print0x9204" => match ratio(0)? {
            (0 | i32::MIN, _) => "0 EV".to_owned(),
            (a, b) if b <= 0 => format!("({a}/{b})"),
            (a, b) => {
                let (mut x, mut y) = (a.abs(), b);
                while y != 0 {
                    (x, y) = (y, x % y);
                }
                let signed = format!("{:+}", a / x);
                if b == x {
                    format!("{signed} EV")
                } else {
                    format!("{signed}/{} EV", b / x)
                }
            }
        },
        "print0xa405" => match int(0)? {
            0 => "Unknown".to_owned(),
            length => format!("{length}.0 mm"),
        },
        "printDegrees" if value.count() == 3 => {
            let (d, d_den) = ratio(0)?;
            let (m, m_den) = ratio(1)?;
            let (mut s, mut s_den) = ratio(2)?;
            if d_den != 1 || m_den <= 0 || s_den <= 0 {
                return fallback();
            }
            let remaining = m % m_den;
            if m_den > 1 && remaining > 0 {
                if s != 0 || s_den != 1 || remaining > i32::MAX / 60 {
                    return fallback();
                }
                s = 60 * remaining;
                s_den = m_den;
            }
            let minutes = m / m_den;
            let precision = if s_den > 1 { 2 } else { 0 };
            let seconds = s as f32 / s_den as f32;
            format!("{d} deg {minutes}' {seconds:.precision$}\"")
        }
        "printDegrees" => return fallback(),
        "print0x0007" if value.count() == 3 => {
            if ratio(0)?.1 == 0 || ratio(1)?.1 == 0 || ratio(2)?.1 == 0 {
                return fallback();
            }
            let time = 3600.0 * int(0)? as f64 + 60.0 * int(1)? as f64 + f64::from(float(2)?);
            if !time.is_finite() {
                return Err(PrintError::Value(ValueError::InvalidText));
            }
            let seconds = time % 60.0;
            let minutes = (time - seconds) / 60.0;
            let minute = (minutes % 60.0) as i32;
            let hour = (((minutes - f64::from(minute)) / 60.0) % 24.0) as i32;
            let precision = usize::from(time % 1.0 != 0.0);
            let width = 2 + precision * 2;
            format!("{hour:02}:{minute:02}:{seconds:0width$.precision$}")
        }
        "print0x0007" => return Ok(value.to_string()?.into_owned()),
        "printLensSpecification" if value.count() == 4 && value.type_id() == TypeId::RATIONAL => {
            let mut values = [0.0; 4];
            for (index, number) in values.iter_mut().enumerate() {
                let (a, b) = ratio(index)?;
                if a != 0 {
                    if b == 0 {
                        return fallback();
                    }
                    *number = float(index)?;
                }
            }
            let [min_focal, max_focal, min_aperture, max_aperture] = values;
            if (min_focal > max_focal && max_focal > 0.0)
                || (min_aperture > max_aperture && max_aperture > 0.0)
            {
                return fallback();
            }
            if values == [0.0; 4] {
                return Ok(b"n/a".to_vec());
            }
            let mut output = if min_focal == 0.0 {
                "n/a".to_owned()
            } else {
                fmt(min_focal, 5)
            };
            if min_focal != max_focal {
                output.push('-');
                output.push_str(&if max_focal == 0.0 {
                    "n/a ".to_owned()
                } else {
                    fmt(max_focal, 5)
                });
            }
            output.push_str("mm");
            if min_aperture > 0.0 || max_aperture > 0.0 {
                output.push_str(" F");
                output.push_str(&if min_aperture == 0.0 {
                    " n/a".to_owned()
                } else {
                    fmt(min_aperture, 2)
                });
                if min_aperture != max_aperture {
                    output.push('-');
                    output.push_str(&if max_aperture == 0.0 {
                        "n/a".to_owned()
                    } else {
                        fmt(max_aperture, 2)
                    });
                }
            }
            output
        }
        "printLensSpecification" => return fallback(),
        _ => return Err(PrintError::UnsupportedPrinter(printer)),
    };
    Ok(printed.into_bytes())
}
