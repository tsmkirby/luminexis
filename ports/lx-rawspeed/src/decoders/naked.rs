// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decoders/NakedDecoder.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014 Pedro Côrte-Real

use super::mef::other::unpack;
use super::{decoder_error, DecoderInput, DecoderState, Family, RawDecoder, Registration};
use crate::adt::{Point, Rectangle};
use crate::bitstreams::BitOrder;
use crate::io::Buffer;
use crate::metadata::{Camera, CameraMetadata, Hints};
use crate::Result;

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Naked,
    check_tiff: None,
    construct: |input| {
        let DecoderInput::Naked(camera, file) = input else {
            return Err(decoder_error("Expected naked decoder input"));
        };
        Ok(Box::new(Naked {
            camera,
            file,
            state: DecoderState::default(),
        }))
    },
};

struct Naked<'a> {
    camera: &'a Camera,
    file: Buffer<'a>,
    state: DecoderState,
}

impl RawDecoder for Naked<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let camera = self.camera;
        self.state
            .check_camera_supported(db, &camera.make, &camera.model, &camera.mode, 0)?;
        Ok(())
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        let camera = self.camera;
        let hints = &camera.hints;
        let required = |name: &str| {
            if hints.get(name).is_none() {
                return Err(decoder_error(format!(
                    "{} {}: couldn't find {name}",
                    camera.make, camera.model
                )));
            }
            Ok(unsigned_hint(hints, name, 0))
        };
        let width = required("full_width")?;
        let height = required("full_height")?;
        if width == 0 || height == 0 {
            return Err(decoder_error("Image is of zero size"));
        }
        let filesize = required("filesize")?;
        let offset = hints.int("offset", 0) as u32;
        if filesize == 0 || offset >= filesize {
            return Err(decoder_error("No image data found"));
        }
        let inferred = (filesize - offset).wrapping_mul(8) / width / height;
        let bits = unsigned_hint(hints, "bits", inferred);
        if !(1..=16).contains(&bits) {
            return Err(decoder_error(format!("Invalid image bpp: {bits}")));
        }
        let order = match hints
            .get("order")
            .and_then(|v| v.split_ascii_whitespace().next())
        {
            Some("plain") => BitOrder::Lsb,
            Some("jpeg") => BitOrder::Msb,
            None | Some("jpeg16") => BitOrder::Msb16,
            Some("jpeg32") => BitOrder::Msb32,
            Some(other) => return Err(decoder_error(format!("Unknown order: {other}"))),
        };
        let dim = Point::new(width as i32, height as i32);
        let pitch = (width.wrapping_mul(bits) / 8) as i32;
        unpack(
            self.file.tail(offset)?,
            &mut self.state.image,
            dim,
            pitch,
            bits as u8,
            order,
        )
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let camera = self.camera;
        let full = Rectangle::new(Point::default(), self.state.image.dimensions);
        self.state
            .set_metadata(db, &camera.make, &camera.model, &camera.mode, 0, full)
    }
}

fn unsigned_hint(hints: &Hints, key: &str, default: u32) -> u32 {
    let Some(token) = hints
        .get(key)
        .and_then(|s| s.split_ascii_whitespace().next())
    else {
        return default;
    };
    let (negative, digits) = if let Some(rest) = token.strip_prefix('-') {
        (true, rest)
    } else {
        (false, token.strip_prefix('+').unwrap_or(token))
    };
    let length = digits.bytes().take_while(u8::is_ascii_digit).count();
    if length == 0 {
        return 0;
    }
    match digits[..length].parse::<u32>() {
        Ok(value) if negative => value.wrapping_neg(),
        Ok(value) => value,
        Err(_) => u32::MAX,
    }
}
