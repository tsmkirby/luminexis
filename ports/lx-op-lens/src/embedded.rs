//! Native extraction of the coefficient records consumed by the lens module.
//! SPDX-License-Identifier: GPL-3.0-or-later

use rawler::{
    bits::Endian,
    formats::tiff::{TiffError, Value, IFD},
    tags::{DngTag, ExifTag, TiffCommonTag},
};
use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub enum EmbeddedCorrection {
    Sony(SonyCorrection),
    Fujifilm(FujifilmCorrection),
    Dng(DngCorrection),
    Olympus(OlympusCorrection),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SonyCorrection {
    pub count: usize,
    pub distortion: [i16; 16],
    pub red: [i16; 16],
    pub blue: [i16; 16],
    pub vignetting: [i16; 16],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FujifilmCorrection {
    pub count: usize,
    pub crop_factor: f32,
    pub knots: [f32; 11],
    pub distortion: [f32; 11],
    pub red: [f32; 11],
    pub blue: [f32; 11],
    pub vignetting: [f32; 11],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DngCorrection {
    pub planes: usize,
    pub warp: [[f32; 6]; 3],
    pub warp_center: [f32; 2],
    pub vignetting: [f32; 5],
    pub vignette_center: [f32; 2],
    pub has_warp: bool,
    pub has_vignette: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OlympusCorrection {
    pub has_distortion: bool,
    pub distortion: [f32; 4],
    pub has_ca: bool,
    pub ca: [f32; 6],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExifPass {
    /// The additional-tag pass used after RawSpeed or LibRaw loading.
    #[default]
    Additional,
    /// The main EXIF read short-circuits vendor parsing if an opcode list exists.
    Primary,
}

/// Read the lens correction record without decoding the RAW image pixels.
pub fn extract_embedded(
    path: impl AsRef<Path>,
    pass: ExifPass,
) -> Result<Option<EmbeddedCorrection>, TiffError> {
    let mut file = File::open(path)?;
    read_embedded(&mut file, pass)
}

fn read_embedded<R: Read + Seek>(
    reader: &mut R,
    pass: ExifPass,
) -> Result<Option<EmbeddedCorrection>, TiffError> {
    let mut header = [0_u8; 104];
    let mut count = 0;
    while count < header.len() {
        let read = reader.read(&mut header[count..])?;
        if read == 0 {
            break;
        }
        count += read;
    }
    let mut raf_tiff = None;
    let root = match &header[..4] {
        b"II\x2a\0" | b"MM\0\x2a" => IFD::new_root(reader, 0)?,
        b"FUJI" if header.starts_with(b"FUJIFILMCCD-RAW ") && count >= 88 => {
            let jpeg = u32::from_be_bytes(header[84..88].try_into().unwrap());
            if count >= 104 {
                let raw_base = u32::from_be_bytes(header[100..104].try_into().unwrap());
                // Older RAFs may contain a non-TIFF pixel payload at this offset.
                raf_tiff = raf_correction_ifd(reader, raw_base)?;
            }
            let base = jpeg
                .checked_add(12)
                .ok_or_else(|| TiffError::General("invalid RAF EXIF offset".into()))?;
            IFD::new_root(reader, base)?
        }
        b"IIRO" | b"IIRS" | b"MMOR" => {
            let (offset, endian) = if header.starts_with(b"II") {
                (
                    u32::from_le_bytes(header[4..8].try_into().unwrap()),
                    Endian::Little,
                )
            } else {
                (
                    u32::from_be_bytes(header[4..8].try_into().unwrap()),
                    Endian::Big,
                )
            };
            IFD::new(
                reader,
                offset,
                0,
                0,
                endian,
                &[u16::from(TiffCommonTag::ExifIFDPointer)],
            )?
        }
        _ => return Ok(None),
    };
    let sub = root.get_sub_ifd(TiffCommonTag::SubIFDs);
    let opcode = |tag| {
        sub.and_then(|ifd| ifd.get_entry(tag))
            .or_else(|| root.get_entry(tag))
    };
    let list3 = opcode(DngTag::OpcodeList3);
    let dng = list3
        .and_then(|entry| match &entry.value {
            Value::Undefined(bytes) | Value::Byte(bytes) => dng_opcodes(bytes),
            _ => None,
        })
        .map(EmbeddedCorrection::Dng);
    if pass == ExifPass::Primary && (list3.is_some() || opcode(DngTag::OpcodeList2).is_some()) {
        return Ok(dng);
    }

    let sony = sub
        .and_then(sony_tags)
        .or_else(|| sony_tags(&root))
        .and_then(|[dist, ca, vig]| sony_correction(dist, ca, vig));
    let Some(exif) = root.get_sub_ifd(TiffCommonTag::ExifIFDPointer) else {
        return Ok(sony.map(EmbeddedCorrection::Sony).or(dng));
    };
    let vendor = maker_note(reader, exif, raf_tiff.as_ref())?;
    Ok(vendor
        .or_else(|| sony.map(EmbeddedCorrection::Sony))
        .or(dng))
}

fn raf_correction_ifd<R: Read + Seek>(reader: &mut R, base: u32) -> Result<Option<IFD>, TiffError> {
    let Ok(root) = IFD::new_root_with_correction(reader, 0, base, 0, 1, &[]) else {
        return Ok(None);
    };
    // RAF uses TIFF type 13 (an inline IFD pointer) for its private raw-data IFD.
    let Some(raw) = root.get_entry_raw_with_len(0xf000_u16, reader, 4)? else {
        return Ok(None);
    };
    let offset = raw.get_force_u32(0);
    if offset == 0 || base.checked_add(offset).is_none() {
        return Ok(None);
    }
    IFD::new(reader, offset, base, 0, root.endian, &[]).map(Some)
}

fn sony_tags(ifd: &IFD) -> Option<[&Value; 3]> {
    Some([
        &ifd.get_entry(0x7037_u16)?.value,
        &ifd.get_entry(0x7035_u16)?.value,
        &ifd.get_entry(0x7032_u16)?.value,
    ])
    .filter(|tags| tags.iter().all(|tag| tag.count() > 0))
}

fn sony_correction(dist: &Value, ca: &Value, vig: &Value) -> Option<SonyCorrection> {
    let count = usize::try_from(integer(dist, 0)?).ok()?;
    if count > 16 || integer(ca, 0)? != 2 * count as i32 || integer(vig, 0)? != count as i32 {
        return None;
    }
    let mut result = SonyCorrection {
        count,
        ..SonyCorrection::default()
    };
    for index in 0..count {
        result.distortion[index] = integer(dist, index + 1)? as i16;
        result.red[index] = integer(ca, index + 1)? as i16;
        result.blue[index] = integer(ca, count + index + 1)? as i16;
        result.vignetting[index] = integer(vig, index + 1)? as i16;
    }
    Some(result)
}

fn maker_note<R: Read + Seek>(
    reader: &mut R,
    exif: &IFD,
    raf_raw: Option<&IFD>,
) -> Result<Option<EmbeddedCorrection>, TiffError> {
    let Some(entry) = exif.get_entry(ExifTag::MakerNotes) else {
        return Ok(None);
    };
    let (Some(offset), Value::Undefined(data)) = (entry.offset(), &entry.value) else {
        return Ok(None);
    };
    let base = exif
        .base
        .checked_add(offset as u32)
        .ok_or_else(|| TiffError::General("EXIF maker-note offset overflows".into()))?;
    if data.starts_with(b"FUJIFILM") && data.len() >= 12 {
        let ifd_offset = u32::from_le_bytes(data[8..12].try_into().unwrap());
        let note = IFD::new(reader, ifd_offset, base, 0, Endian::Little, &[])?;
        return Ok(fuji_correction(&note, raf_raw).map(EmbeddedCorrection::Fujifilm));
    }

    let (offset, endian, relative) = if data.starts_with(b"OLYMPUS\0") && data.len() >= 12 {
        (12, maker_endian(data, 8, exif.endian), true)
    } else if data.starts_with(b"OM SYSTEM\0") && data.len() >= 16 {
        (16, maker_endian(data, 12, exif.endian), true)
    } else if data.starts_with(b"OLYMP\0") && data.len() >= 8 {
        (8, exif.endian, false)
    } else {
        return Ok(None);
    };
    let tiff_base = if relative { base } else { exif.base };
    let note = IFD::new(reader, base - tiff_base + offset, tiff_base, 0, endian, &[])?;
    let Some(raw) = note.get_entry_raw_with_len(0x2040_u16, reader, 4)? else {
        return Ok(None);
    };
    let image_processor = raw.get_force_u32(0);
    if image_processor == 0 {
        return Ok(None);
    }
    let img = IFD::new(reader, image_processor, tiff_base, 0, endian, &[])?;
    Ok(olympus_correction(&img).map(EmbeddedCorrection::Olympus))
}

fn maker_endian(bytes: &[u8], offset: usize, fallback: Endian) -> Endian {
    match &bytes[offset..offset + 2] {
        b"II" => Endian::Little,
        b"MM" => Endian::Big,
        _ => fallback,
    }
}

fn fuji_correction(maker: &IFD, raf_raw: Option<&IFD>) -> Option<FujifilmCorrection> {
    let value = |key: u16| {
        maker
            .get_entry(key)
            .or_else(|| raf_raw.and_then(|raw| raw.get_entry(key)))
            .map(|entry| &entry.value)
    };
    let dist = value(0xf00b)?;
    let ca = value(0xf00f)?;
    let vig = value(0xf010)?;
    let count = match (dist.count(), ca.count(), vig.count()) {
        (19, 29, 19) => 9,
        (23, 31, 23) => 11,
        _ => return None,
    };
    let crop = maker
        .get_entry(0x104d_u16)
        .and_then(|tag| integer(&tag.value, 0));
    let mut result = FujifilmCorrection {
        count,
        crop_factor: if matches!(crop, Some(2 | 4)) {
            1.25
        } else {
            1.0
        },
        ..FujifilmCorrection::default()
    };
    for i in 0..count {
        let knot = number(dist, i + 1)?;
        let ca_knot = if count == 9 {
            number(ca, i + 1)?
        } else if i == 0 {
            0.0
        } else {
            number(ca, i)?
        };
        if knot != ca_knot || knot != number(vig, i + 1)? {
            return None;
        }
        result.knots[i] = knot;
        result.distortion[i] = number(dist, i + count + 1)?;
        result.vignetting[i] = number(vig, i + count + 1)?;
        if count == 9 || i > 0 {
            result.red[i] = number(ca, i + 10)?;
            result.blue[i] = number(ca, i + if count == 9 { 19 } else { 20 })?;
        }
    }
    Some(result)
}

fn olympus_correction(image_processor: &IFD) -> Option<OlympusCorrection> {
    fn components<const N: usize>(ifd: &IFD, id: u16) -> Option<[f32; N]> {
        let value = &ifd.get_entry(id)?.value;
        if value.count() != N {
            return None;
        }
        let mut result = [0.0; N];
        for (index, component) in result.iter_mut().enumerate() {
            *component = number(value, index)?;
        }
        Some(result)
    }
    let distortion = components(image_processor, 0x150a).unwrap_or_default();
    let ca = components(image_processor, 0x150c).unwrap_or_default();
    let has_distortion = distortion[..3].iter().any(|&v| v != 0.0);
    let has_ca = ca.iter().any(|&v| v != 0.0);
    (has_distortion || has_ca).then_some(OlympusCorrection {
        has_distortion,
        distortion,
        has_ca,
        ca,
    })
}

fn integer(value: &Value, i: usize) -> Option<i32> {
    match value {
        Value::Byte(v) => v.get(i).map(|&x| i32::from(x)),
        Value::Short(v) => v.get(i).map(|&x| i32::from(x)),
        Value::Long(v) => v.get(i).map(|&x| x as i32),
        Value::SByte(v) => v.get(i).map(|&x| i32::from(x)),
        Value::SShort(v) => v.get(i).map(|&x| i32::from(x)),
        Value::SLong(v) => v.get(i).copied(),
        _ => None,
    }
}

fn number(value: &Value, i: usize) -> Option<f32> {
    match value {
        Value::Rational(v) => v.get(i).map(|x| x.n as f32 / x.d as f32),
        Value::SRational(v) => v.get(i).map(|x| x.n as f32 / x.d as f32),
        Value::Float(v) => v.get(i).copied(),
        Value::Double(v) => v.get(i).map(|&x| x as f32),
        _ => integer(value, i).map(|x| x as f32),
    }
}

fn dng_opcodes(bytes: &[u8]) -> Option<DngCorrection> {
    fn long(bytes: &[u8], offset: usize) -> Option<u32> {
        Some(u32::from_be_bytes(
            bytes.get(offset..offset + 4)?.try_into().ok()?,
        ))
    }
    fn double(bytes: &[u8], offset: usize) -> Option<f32> {
        Some(f64::from_be_bytes(bytes.get(offset..offset + 8)?.try_into().ok()?) as f32)
    }
    fn warp(parameters: &[u8], dng: &mut DngCorrection) -> Option<()> {
        let planes = long(parameters, 0)? as usize;
        if !matches!(planes, 1 | 3) || parameters.len() < 4 + planes * 48 + 16 {
            return None;
        }
        dng.planes = planes;
        for (index, value) in dng.warp[..planes].iter_mut().flatten().enumerate() {
            *value = double(parameters, 4 + 8 * index)?;
        }
        for (i, center) in dng.warp_center.iter_mut().enumerate() {
            *center = double(parameters, 4 + 8 * (planes * 6 + i))?;
        }
        dng.has_warp = true;
        Some(())
    }

    let mut dng = DngCorrection::default();
    let count = long(bytes, 0)?;
    let mut rest = &bytes[4..];
    for _ in 0..count {
        let (Some(id), Some(size)) = (long(rest, 0), long(rest, 12)) else {
            break;
        };
        let Some((parameters, tail)) = rest[16..].split_at_checked(size as usize) else {
            break;
        };
        rest = tail;
        match id {
            1 if warp(parameters, &mut dng).is_none() => break,
            3 if parameters.len() < 56 => break,
            3 => {
                for (i, coefficient) in dng
                    .vignetting
                    .iter_mut()
                    .chain(&mut dng.vignette_center)
                    .enumerate()
                {
                    *coefficient = double(parameters, 8 * i)?;
                }
                dng.has_vignette = true;
            }
            _ => {}
        }
    }
    (dng.has_warp || dng.has_vignette).then_some(dng)
}

#[path = "embedded_math.rs"]
mod math;
pub(crate) use math::{spline, Geometry};
pub use math::{MetadataCoefficients, MetadataLens, MetadataParams, MetadataVersion};
