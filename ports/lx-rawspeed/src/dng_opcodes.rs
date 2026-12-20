// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed common/DngOpcodes.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017 Axel Waggershauser and Roman Lebedev

use crate::adt::{Point, Rectangle};
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::io::{ByteStream, Endianness};
use crate::Result;

struct PixelRegion {
    rect: Rectangle,
    planes: std::ops::Range<usize>,
    row_pitch: usize,
    col_pitch: usize,
}

impl PixelRegion {
    fn read(bs: &mut ByteStream<'_>, size: Point, cpp: usize) -> Result<Self> {
        let rect = read_rectangle(bs, size)?;
        let first = bs.get::<u32>()? as usize;
        let count = bs.get::<u32>()? as usize;
        if count == 0 || first > cpp || count > cpp || first + count > cpp {
            return Err(decoder_error(format!(
                "Bad plane params (first {first}, num {count}), got planes = {cpp}"
            )));
        }
        let row_pitch = bs.get::<u32>()? as usize;
        let col_pitch = bs.get::<u32>()? as usize;
        if !(1..=rect.dimensions.y as usize).contains(&row_pitch)
            || !(1..=rect.dimensions.x as usize).contains(&col_pitch)
        {
            return Err(decoder_error("Invalid pitch"));
        }
        Ok(Self {
            rect,
            planes: first..first + count,
            row_pitch,
            col_pitch,
        })
    }

    fn rows(&self) -> impl Iterator<Item = usize> {
        (self.rect.position.y as usize..self.rect.bottom_right().y as usize).step_by(self.row_pitch)
    }

    fn columns(&self, cpp: usize) -> impl Iterator<Item = usize> {
        (self.rect.position.x as usize..self.rect.bottom_right().x as usize)
            .step_by(self.col_pitch)
            .map(move |x| x * cpp)
    }
}

fn read_rectangle(bs: &mut ByteStream<'_>, size: Point) -> Result<Rectangle> {
    let [top, left, bottom, right] = [
        bs.get::<i32>()?,
        bs.get::<i32>()?,
        bs.get::<i32>()?,
        bs.get::<i32>()?,
    ];
    if top < 0 || left < 0 || top > bottom || left > right || bottom > size.y || right > size.x {
        return Err(decoder_error(format!(
            "Rectangle ({left}, {top}, {right}, {bottom}) not inside image (0, 0, {}, {}).",
            size.x, size.y
        )));
    }
    Ok(Rectangle::from_corners(
        Point::new(left, top),
        Point::new(right, bottom),
    ))
}

enum Opcode {
    Constant(u32),
    BadPixels(Vec<u32>),
    Trim(Rectangle),
    Lookup(PixelRegion, Vec<u16>),
    Delta(PixelRegion, Vec<f32>, bool, bool),
}

/// A validated DNG opcode list. Coordinates are relative to the image and crop
/// supplied to `parse`. Apply the list to that image before changing its crop.
pub struct DngOpcodes {
    ops: Vec<Opcode>,
    bounds: Rectangle,
    uncropped: Point,
    cpp: usize,
    data_type: RawImageType,
}

impl DngOpcodes {
    pub fn parse(image: &RawImage, mut bs: ByteStream<'_>) -> Result<Self> {
        bs.set_byte_order(Endianness::Big);
        let count = bs.get::<u32>()?;
        let mut validation = bs;
        for _ in 0..count {
            validation.skip(12)?;
            let size = validation.get::<u32>()?;
            validation.skip(size)?;
        }

        let mut ops = Vec::with_capacity(count as usize);
        let mut size = image.dimensions;
        for _ in 0..count {
            let code = bs.get::<u32>()?;
            bs.skip(4)?;
            let flags = bs.get::<u32>()?;
            let length = bs.get::<u32>()?;
            let mut payload = bs.get_stream(length)?;
            let op = match code {
                4 => {
                    let value = payload.get()?;
                    payload.skip(4)?;
                    Some(Opcode::Constant(value))
                }
                5 => Some(Opcode::BadPixels(read_bad_pixels(
                    &mut payload,
                    image.uncropped_dimensions(),
                )?)),
                6 => {
                    let trim = read_rectangle(&mut payload, size)?;
                    size = trim.dimensions;
                    Some(Opcode::Trim(trim))
                }
                7 | 8 => {
                    let region = PixelRegion::read(&mut payload, size, image.cpp())?;
                    Some(Opcode::Lookup(region, read_lookup(&mut payload, code)?))
                }
                10..=13 => {
                    let region = PixelRegion::read(&mut payload, size, image.cpp())?;
                    let by_row = code % 2 == 0;
                    let expected = if by_row {
                        (region.rect.dimensions.y as usize).div_ceil(region.row_pitch)
                    } else {
                        (region.rect.dimensions.x as usize).div_ceil(region.col_pitch)
                    };
                    let count = payload.get::<u32>()?;
                    let deltas = payload.get_vec::<f32>(count)?;
                    if count as usize != expected {
                        return Err(decoder_error(format!(
                            "Got unexpected number of elements ({expected}), expected {count}."
                        )));
                    }
                    if let Some(value) = deltas.iter().find(|value| !value.is_finite()) {
                        return Err(decoder_error(format!(
                            "Got bad float {}.",
                            format_float(*value)
                        )));
                    }
                    Some(Opcode::Delta(region, deltas, by_row, code >= 12))
                }
                1 | 2 | 3 | 9 | 14 => {
                    let name = match code {
                        1 => "WarpRectilinear",
                        2 => "WarpFisheye",
                        3 => "FixVignetteRadial",
                        9 => "GainMap",
                        _ => "WarpRectilinear2",
                    };
                    if flags & 1 == 0 {
                        return Err(list_error(
                            720,
                            format!("Unsupported Opcode: {code} ({name})"),
                        ));
                    }
                    None
                }
                _ => return Err(list_error(711, format!("Unknown unhandled Opcode: {code}"))),
            };
            if payload.remaining() != 0 {
                return Err(list_error(724, "Inconsistent length of opcode"));
            }
            ops.extend(op);
        }
        Ok(Self {
            ops,
            bounds: Rectangle::new(image.crop_offset(), image.dimensions),
            uncropped: image.uncropped_dimensions(),
            cpp: image.cpp(),
            data_type: image.data_type(),
        })
    }

    pub fn apply(&self, image: &mut RawImage) -> Result<()> {
        if self.bounds != Rectangle::new(image.crop_offset(), image.dimensions)
            || self.uncropped != image.uncropped_dimensions()
            || self.cpp != image.cpp()
            || self.data_type != image.data_type()
        {
            return Err(decoder_error(
                "Image geometry or sample format changed since parsing opcodes",
            ));
        }
        for op in &self.ops {
            let cpp = image.cpp();
            match op {
                Opcode::Constant(value) => {
                    require_u16(image, true)?;
                    if cpp > 1 {
                        return Err(opcode_error("virtual void rawspeed::DngOpcodes::FixBadPixelsConstant::setup(const rawspeed::RawImage&)", 169, "Only 1 component images supported"));
                    }
                    let offset = image.crop_offset();
                    let mut positions = Vec::new();
                    for y in 0..image.dimensions.y as usize {
                        for (x, &sample) in image.u16_row(y, true)?.iter().enumerate() {
                            if u32::from(sample) == *value {
                                positions.push(
                                    ((offset.y as u32 + y as u32) << 16)
                                        | (offset.x as u32 + x as u32),
                                );
                            }
                        }
                    }
                    image.bad_pixel_positions.extend(positions);
                }
                Opcode::BadPixels(positions) => {
                    image
                        .bad_pixel_positions
                        .splice(..0, positions.iter().copied());
                }
                Opcode::Trim(rect) => {
                    if !rect.dimensions.has_positive_area() {
                        return Err(opcode_error(
                            "void rawspeed::RawImageData::subFrame(rawspeed::iRectangle2D)",
                            177,
                            "No positive crop area",
                        ));
                    }
                    image.sub_frame(*rect)?;
                }
                Opcode::Lookup(region, table) => {
                    require_u16(image, false)?;
                    for y in region.rows() {
                        let row = image.u16_row_mut(y, true)?;
                        for col in region.columns(cpp) {
                            for plane in region.planes.clone() {
                                let pixel = &mut row[col + plane];
                                *pixel = table[*pixel as usize];
                            }
                        }
                    }
                }
                Opcode::Delta(region, deltas, by_row, scale) => {
                    apply_delta(image, region, deltas, *by_row, *scale)?;
                }
            }
        }
        Ok(())
    }
}

fn format_float(value: f32) -> String {
    if value.is_nan() {
        return if value.is_sign_negative() {
            "-nan"
        } else {
            "nan"
        }
        .to_owned();
    }
    format!("{value:.6}")
}

fn require_u16(image: &RawImage, constant: bool) -> Result<()> {
    if image.data_type() != RawImageType::U16 {
        let (operation, line) = if constant {
            ("virtual void rawspeed::DngOpcodes::FixBadPixelsConstant::setup(const rawspeed::RawImage&)", 166)
        } else {
            (
                "virtual void rawspeed::DngOpcodes::LookupOpcode::setup(const rawspeed::RawImage&)",
                430,
            )
        };
        return Err(opcode_error(
            operation,
            line,
            "Only 16 bit images supported",
        ));
    }
    Ok(())
}

fn read_bad_pixels(bs: &mut ByteStream<'_>, size: Point) -> Result<Vec<u32>> {
    bs.skip(4)?;
    let points = bs.get::<u32>()?;
    let rects = bs.get::<u32>()?;
    let required = u64::from(points) * 8 + u64::from(rects) * 16;
    if required > u64::from(bs.remaining()) {
        return Err(crate::Error::io("Truncated bad-pixel list"));
    }
    let full = Rectangle::new(Point::default(), size);
    let mut result = Vec::with_capacity(points as usize);
    for _ in 0..points {
        let y = bs.get::<i32>()?;
        let x = bs.get::<i32>()?;
        if !full.contains(Point::new(x, y)) {
            return Err(decoder_error("Bad point not inside image."));
        }
        result.push((y as u32) << 16 | x as u32);
    }
    for _ in 0..rects {
        let rect = read_rectangle(bs, size)?;
        let end = rect.bottom_right();
        for y in rect.position.y..end.y {
            for x in rect.position.x..end.x {
                result.push((y as u32) << 16 | x as u32);
            }
        }
    }
    Ok(result)
}

fn read_lookup(bs: &mut ByteStream<'_>, code: u32) -> Result<Vec<u16>> {
    let count = bs.get::<u32>()?;
    if code == 7 {
        if !(1..=65536).contains(&count) {
            return Err(decoder_error("Invalid size of lookup table"));
        }
        let mut table = bs.get_vec::<u16>(count)?;
        table.resize(65536, table[count as usize - 1]);
        return Ok(table);
    }
    let terms = u64::from(count) + 1;
    if terms * 8 > u64::from(bs.remaining()) {
        return Err(crate::Error::io("Truncated polynomial"));
    }
    if terms > 9 {
        return Err(decoder_error(
            "A polynomial with more than 8 degrees not allowed",
        ));
    }
    let coeff = bs.get_vec::<f64>(terms as u32)?;
    Ok((0..65536)
        .map(|i| {
            let x = f64::from(i) / 65536.0;
            let mut val = coeff[0];
            for (j, coefficient) in coeff.iter().enumerate().skip(1) {
                val += coefficient * x.powf(j as f64);
            }
            (val * 65535.5).clamp(0.0, 65535.0) as u16
        })
        .collect())
}

fn apply_delta(
    image: &mut RawImage,
    region: &PixelRegion,
    deltas: &[f32],
    by_row: bool,
    scale: bool,
) -> Result<()> {
    let cpp = image.cpp();
    let index = |x, y| if by_row { y } else { x };
    if image.data_type() == RawImageType::U16 {
        let mut ints = Vec::with_capacity(deltas.len());
        for &value in deltas {
            let valid = if scale {
                value >= 0.0 && f64::from(value) <= f64::from(i32::MAX - 512) / 65535.0 / 1024.0
            } else {
                value.abs() <= 1.0
            };
            if !valid {
                return Err(decoder_error(format!(
                    "Got float {value:.6} which is unacceptable."
                )));
            }
            ints.push((value * if scale { 1024.0 } else { 65535.0 }) as i32);
        }
        for (y, row_index) in region.rows().enumerate() {
            let row = image.u16_row_mut(row_index, true)?;
            for (x, col) in region.columns(cpp).enumerate() {
                let delta = ints[index(x, y)];
                for plane in region.planes.clone() {
                    let pixel = &mut row[col + plane];
                    let value = i32::from(*pixel);
                    *pixel = (if scale {
                        (delta * value + 512) >> 10
                    } else {
                        delta + value
                    })
                    .clamp(0, 65535) as u16;
                }
            }
        }
    } else {
        for (y, row_index) in region.rows().enumerate() {
            let row = image.f32_row_mut(row_index, true)?;
            for (x, col) in region.columns(cpp).enumerate() {
                let delta = deltas[index(x, y)];
                for plane in region.planes.clone() {
                    let pixel = &mut row[col + plane];
                    *pixel = if scale {
                        delta * *pixel
                    } else {
                        delta + *pixel
                    };
                }
            }
        }
    }
    Ok(())
}

fn list_error(line: u32, message: impl std::fmt::Display) -> crate::Error {
    decoder_error(format!(
        "rawspeed::DngOpcodes::DngOpcodes(const rawspeed::RawImage&, rawspeed::ByteStream), line {line}: {message}"
    ))
}
fn opcode_error(function: &str, line: u32, message: impl std::fmt::Display) -> crate::Error {
    decoder_error(format!("{function}, line {line}: {message}"))
}
