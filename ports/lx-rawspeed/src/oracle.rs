// SPDX-License-Identifier: LGPL-2.1-or-later
//! Binary RawImage comparison against the vendored archive driver.

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};

use crate::adt::Point;
use crate::common::{RawImage, RawImageType};
use crate::Error;

const MAGIC: &str = "LXRAWSPEED 1\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    CameraDatabase,
    Read,
    Dispatch,
    CheckSupport,
    DecodeRaw,
    DecodeMetadata,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Self::CameraDatabase => "camera_database",
            Self::Read => "read",
            Self::Dispatch => "dispatch",
            Self::CheckSupport => "check_support",
            Self::DecodeRaw => "decode_raw",
            Self::DecodeMetadata => "decode_metadata",
        }
    }
}

pub fn write_error(mut out: impl Write, stage: Stage, error: &Error) -> io::Result<()> {
    write!(
        out,
        "{MAGIC}status=error\nstage={}\nkind={:?}\n",
        stage.name(),
        error.kind
    )?;
    string_field(&mut out, "message", error.message.as_bytes())?;
    writeln!(out)
}

pub fn write_image(mut out: impl Write, image: &RawImage, no_samples: bool) -> io::Result<()> {
    writeln!(out, "{MAGIC}status=ok")?;
    point_field(&mut out, "dimensions", image.dimensions)?;
    point_field(
        &mut out,
        "uncropped_dimensions",
        image.uncropped_dimensions(),
    )?;
    point_field(&mut out, "crop_offset", image.crop_offset())?;
    let name = match image.data_type() {
        RawImageType::U16 => "u16",
        RawImageType::F32 => "f32",
    };
    writeln!(
        out,
        "type={name}\ncpp={}\nbpp={}\npitch={}\npadding={}\nis_cfa={}",
        image.cpp(),
        image.bpp(),
        image.pitch(),
        image.padding(),
        u8::from(image.is_cfa)
    )?;
    point_field(&mut out, "cfa_size", image.cfa.size())?;
    write!(out, "cfa=")?;
    for &color in image.cfa.colors() {
        write!(out, "{},", color as u8)?;
    }
    write!(
        out,
        "\nblack_level={}\nblack_level_separate=",
        image.black_level
    )?;
    if let Some(black) = image.black_level_separate {
        write!(out, "2,2:")?;
        for value in black {
            write!(out, "{value},")?;
        }
    } else {
        write!(out, "-")?;
    }
    write!(out, "\nwhite_point=")?;
    if let Some(white) = image.white_point {
        write!(out, "{white}")?;
    } else {
        write!(out, "-")?;
    }
    write!(out, "\nblack_areas=")?;
    for area in &image.black_areas {
        write!(
            out,
            "{},{},{};",
            area.offset,
            area.size,
            u8::from(area.vertical)
        )?;
    }
    write!(out, "\nbad_pixel_positions=")?;
    for value in &image.bad_pixel_positions {
        write!(out, "{value},")?;
    }
    let (map, pitch) = image.bad_pixel_map();
    writeln!(out, "\nbad_pixel_map_pitch={pitch}")?;
    string_field(&mut out, "bad_pixel_map", map)?;
    writeln!(
        out,
        "dither_scale={}\nno_samples={}",
        u8::from(image.dither_scale),
        u8::from(no_samples)
    )?;
    let meta = &image.metadata;
    write!(
        out,
        "pixel_aspect_ratio_bits={}\nwhite_balance_bits=",
        meta.pixel_aspect_ratio.to_bits()
    )?;
    if let Some(wb) = meta.white_balance {
        for value in wb {
            write!(out, "{},", value.to_bits())?;
        }
    } else {
        write!(out, "-")?;
    }
    write!(out, "\ncolor_matrix=")?;
    for value in &meta.color_matrix {
        write!(out, "{},{};", value.numerator, value.denominator)?;
    }
    writeln!(out, "\nfuji_rotation_pos={}", meta.fuji_rotation_pos)?;
    point_field(&mut out, "subsampling", meta.subsampling)?;
    for (name, value) in [
        ("make", &meta.make),
        ("model", &meta.model),
        ("mode", &meta.mode),
        ("canonical_make", &meta.canonical_make),
        ("canonical_model", &meta.canonical_model),
        ("canonical_alias", &meta.canonical_alias),
        ("canonical_id", &meta.canonical_id),
    ] {
        string_field(&mut out, name, value.as_bytes())?;
    }
    write!(out, "iso_speed={}\nerrors=", meta.iso_speed)?;
    for error in image.errors.snapshot() {
        hex(&mut out, error.as_bytes())?;
        write!(out, ";")?;
    }
    write!(out, "\n\n")?;
    let dim = image.uncropped_dimensions();
    let mut row = vec![0; dim.x as usize * image.bpp()];
    match image.data_type() {
        RawImageType::U16 => {
            for y in 0..dim.y as usize {
                let samples = image.u16_row(y, false).map_err(io::Error::other)?;
                for (bytes, value) in row.as_chunks_mut::<2>().0.iter_mut().zip(samples) {
                    *bytes = value.to_le_bytes();
                }
                out.write_all(&row)?;
            }
        }
        RawImageType::F32 => {
            for y in 0..dim.y as usize {
                let samples = image.f32_row(y, false).map_err(io::Error::other)?;
                for (bytes, value) in row.as_chunks_mut::<4>().0.iter_mut().zip(samples) {
                    *bytes = value.to_le_bytes();
                }
                out.write_all(&row)?;
            }
        }
    }
    Ok(())
}

fn point_field(out: &mut impl Write, key: &str, point: Point) -> io::Result<()> {
    writeln!(out, "{key}={},{}", point.x, point.y)
}

fn string_field(out: &mut impl Write, key: &str, value: &[u8]) -> io::Result<()> {
    write!(out, "{key}=")?;
    hex(out, value)?;
    writeln!(out)
}

fn hex(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut scratch = [0; 8192];
    for group in bytes.chunks(scratch.len() / 2) {
        for (&byte, pair) in group.iter().zip(scratch.as_chunks_mut::<2>().0) {
            pair[0] = DIGITS[(byte >> 4) as usize];
            pair[1] = DIGITS[(byte & 15) as usize];
        }
        out.write_all(&scratch[..2 * group.len()])?;
    }
    Ok(())
}

/// Compare successful images field by field and byte for byte. For typed
/// failures compare the failing stage and the exception class.
pub fn compare(mut expected: impl BufRead, mut actual: impl BufRead) -> io::Result<()> {
    let mut expected_fields = read_header(&mut expected)?;
    let mut actual_fields = read_header(&mut actual)?;
    let error = expected_fields
        .get("status")
        .is_some_and(|status| status == "error")
        && actual_fields
            .get("status")
            .is_some_and(|status| status == "error");
    if error
        && (expected_fields.remove("message").is_none()
            || actual_fields.remove("message").is_none())
    {
        return Err(invalid("Typed error is missing its diagnostic"));
    }
    for (field, value) in &expected_fields {
        if actual_fields.get(field) != Some(value) {
            return Err(invalid(format!(
                "Oracle field {field} differs: expected {:?}, got {:?}",
                preview(value),
                actual_fields.get(field).map(|s| preview(s))
            )));
        }
    }
    if let Some(field) = actual_fields
        .keys()
        .find(|key| !expected_fields.contains_key(*key))
    {
        return Err(invalid(format!("Unexpected oracle field {field}")));
    }
    let size = payload_size(&expected_fields)?;
    let mut left = [0; 8192];
    let mut right = [0; 8192];
    let mut offset = 0;
    while offset < size {
        let step = left.len().min(size - offset);
        expected.read_exact(&mut left[..step])?;
        actual.read_exact(&mut right[..step])?;
        if let Some(index) = left[..step]
            .iter()
            .zip(&right[..step])
            .position(|(a, b)| a != b)
        {
            return Err(invalid(format!(
                "Pixel payload differs at byte {}",
                offset + index
            )));
        }
        offset += step;
    }
    if expected.read(&mut left[..1])? != 0 || actual.read(&mut right[..1])? != 0 {
        return Err(invalid("Unexpected trailing oracle pixel data"));
    }
    Ok(())
}

fn payload_size(fields: &BTreeMap<String, String>) -> io::Result<usize> {
    match fields.get("status").map(String::as_str) {
        Some("error") if fields.contains_key("kind") && fields.contains_key("stage") => Ok(0),
        Some("ok") => {
            let (w, h) = fields
                .get("uncropped_dimensions")
                .and_then(|s| s.split_once(','))
                .ok_or_else(|| invalid("Missing oracle dimensions"))?;
            let size = w
                .parse::<usize>()
                .ok()
                .and_then(|width| width.checked_mul(h.parse().ok()?))
                .and_then(|area| area.checked_mul(fields.get("bpp")?.parse().ok()?))
                .ok_or_else(|| invalid("Invalid oracle pixel count"))?;
            Ok(size)
        }
        _ => Err(invalid("Invalid oracle status")),
    }
}

fn preview(value: &str) -> &str {
    value.get(..value.floor_char_boundary(80)).unwrap_or(value)
}

fn read_header(input: &mut impl BufRead) -> io::Result<BTreeMap<String, String>> {
    let mut line = String::new();
    input.read_line(&mut line)?;
    if line != MAGIC {
        return Err(invalid("Unrecognized oracle dump"));
    }
    let mut fields = BTreeMap::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            return Err(invalid("Truncated oracle header"));
        }
        if line == "\n" {
            return Ok(fields);
        }
        let (key, value) = line
            .trim_end_matches('\n')
            .split_once('=')
            .ok_or_else(|| invalid("Malformed oracle header"))?;
        if fields.insert(key.to_owned(), value.to_owned()).is_some() {
            return Err(invalid("Duplicate oracle field"));
        }
    }
}

fn invalid(error: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Error, ErrorKind};

    #[test]
    fn reports_pixel_bits_metadata_and_typed_exception_differences() {
        let mut image = RawImage::new(RawImageType::F32);
        image.dimensions = Point::new(1, 1);
        image.create_data().unwrap();
        image.f32_row_mut(0, false).unwrap()[0] = f32::from_bits(0x7fc01234);
        let mut first = Vec::new();
        let mut second = Vec::new();
        write_image(&mut first, &image, false).unwrap();
        assert!(compare(&first[..], &first[..]).is_ok());
        image.f32_row_mut(0, false).unwrap()[0] = f32::from_bits(0x7fc01334);
        write_image(&mut second, &image, false).unwrap();
        assert!(compare(&first[..], &second[..])
            .unwrap_err()
            .to_string()
            .contains("byte 1"));
        second.clear();
        write_image(&mut second, &image, true).unwrap();
        assert!(compare(&first[..], &second[..])
            .unwrap_err()
            .to_string()
            .contains("no_samples"));
        first.clear();
        second.clear();
        let error = Error::new(ErrorKind::RawDecoder, "archive message");
        write_error(&mut first, Stage::Dispatch, &error).unwrap();
        write_error(
            &mut second,
            Stage::Dispatch,
            &Error::new(error.kind, "Rust message"),
        )
        .unwrap();
        assert!(compare(&first[..], &second[..]).is_ok());
        second.clear();
        write_error(
            &mut second,
            Stage::Dispatch,
            &Error::new(ErrorKind::TiffParser, "parse"),
        )
        .unwrap();
        assert!(compare(&first[..], &second[..])
            .unwrap_err()
            .to_string()
            .contains("kind"));
    }
}
