// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed MosDecoder.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014-2015 Pedro Côrte-Real

use super::{
    decoder_error, AbstractTiffDecoder, DecoderInput, DecoderState, Family, RawDecoder,
    Registration,
};
use crate::adt::{Point, Rectangle};
use crate::bitstreams::BitOrder;
use crate::io::{Buffer, ByteStream, Endianness};
use crate::metadata::CameraMetadata;
use crate::tiff::{trim_spaces, TiffRoot, TiffTag};
use crate::uncompressed::Uncompressed;
use crate::{ErrorKind, Result};

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Mos,
    check_tiff: Some(check_tiff),
    construct,
};

fn check_tiff(root: &TiffRoot<'_>, file: Buffer<'_>) -> Result<bool> {
    match root.camera_id() {
        Ok((make, _)) => Ok(make == "Leaf" && !super::iiq::has_magic(file)?),
        Err(error) if error.kind == ErrorKind::TiffParser => {
            let Some(software) = root.ifd.entry_recursive(TiffTag::SOFTWARE) else {
                return Ok(false);
            };
            Ok(trim_spaces(software.get_string()?) == b"Camera Library")
        }
        Err(error) => Err(error),
    }
}

fn construct(input: DecoderInput<'_>) -> Result<Box<dyn RawDecoder + '_>> {
    let DecoderInput::Tiff(root, file) = input else {
        return Err(decoder_error("Invalid MOS decoder input"));
    };
    let (make, model) = if root.ifd.entry_recursive(TiffTag::MAKE).is_some() {
        let (make, model) = root.camera_id()?;
        (make.into_owned(), model.into_owned())
    } else {
        let xmp = root
            .ifd
            .entry_recursive(TiffTag::XMP)
            .ok_or_else(|| decoder_error("Couldn't find the XMP"))?;
        let xmp = String::from_utf8_lossy(xmp.get_string()?);
        (xmp_tag(&xmp, "Make")?, xmp_tag(&xmp, "Model")?)
    };
    Ok(Box::new(MosDecoder {
        tiff: AbstractTiffDecoder::new(root, file),
        make,
        model,
    }))
}

fn xmp_tag(text: &str, tag: &str) -> Result<String> {
    let open = format!("<tiff:{tag}>");
    let close = format!("</tiff:{tag}>");
    let value = text
        .find(&open)
        .zip(text.find(&close))
        .and_then(|(start, end)| text.get(start + open.len()..end))
        .ok_or_else(|| decoder_error(format!("Couldn't find tag '{tag}' in the XMP")))?;
    Ok(value.to_owned())
}

struct MosDecoder<'a> {
    tiff: AbstractTiffDecoder<'a>,
    make: String,
    model: String,
}

impl RawDecoder for MosDecoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.tiff.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        self.tiff
            .state
            .check_camera_supported(db, &self.make, &self.model, "", 0)?;
        Ok(())
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        let root = &self.tiff.root.ifd;
        let (raw, offset_tag) = if root.entry_recursive(TiffTag::TILEOFFSETS).is_some() {
            (
                root.ifd_with_tag(TiffTag::TILEOFFSETS, 0)?,
                TiffTag::TILEOFFSETS,
            )
        } else {
            (
                root.ifd_with_tag(TiffTag::CFAPATTERN, 0)?,
                TiffTag::STRIPOFFSETS,
            )
        };
        let offset = raw.entry(offset_tag)?.get_u32(0)?;
        let width = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
        let height = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
        if !(1..=10328).contains(&width) || !(1..=7760).contains(&height) {
            return Err(decoder_error(format!(
                "Unexpected image dimensions found: ({width}; {height})"
            )));
        }
        let image = &mut self.tiff.state.image;
        image.dimensions = Point::new(width as i32, height as i32);
        let data = self.tiff.file.tail(offset)?;
        if data.is_empty() {
            return Err(decoder_error("Input buffer is empty"));
        }
        match raw.entry(TiffTag::COMPRESSION)?.get_u32(0)? as i32 {
            1 => {
                let order = if self.tiff.root.data.order == Endianness::Big {
                    BitOrder::Msb
                } else {
                    BitOrder::Lsb
                };
                let stream = ByteStream::new(data, Endianness::Little);
                let tile = Rectangle::new(Point::default(), image.dimensions);
                image.create_data()?;
                Uncompressed::new(stream, image, tile, 2 * width as i32, 16, order)?.read()
            }
            7 | 99 => Err(decoder_error("Leaf LJpeg not yet supported")),
            compression => Err(decoder_error(format!(
                "Unsupported compression: {compression}"
            ))),
        }
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let state = &mut self.tiff.state;
        let crop = Rectangle::new(Point::default(), state.image.dimensions);
        state.set_metadata(db, &self.make, &self.model, "", 0, crop)?;
        if let Some(entry) = self.tiff.root.ifd.entry_recursive(TiffTag::LEAFMETADATA) {
            if let Some(wb) = neutrals(entry.data())? {
                state.image.metadata.white_balance = Some(wb);
            }
        }
        Ok(())
    }
}

fn neutrals(mut stream: ByteStream<'_>) -> Result<Option<[f32; 4]>> {
    while stream.remaining() > 52 {
        if stream.skip_prefix(b"NeutObj_neutrals") {
            stream.skip(28)?;
            let Ok(mut text) = stream.peek_c_string() else {
                break;
            };
            let mut values = [0; 4];
            for value in &mut values {
                let Some(parsed) = read_unsigned(&mut text) else {
                    return Ok(None);
                };
                *value = parsed;
            }
            if values.contains(&0) {
                break;
            }
            return Ok(Some([
                values[0] as f32 / values[1] as f32,
                values[0] as f32 / values[2] as f32,
                values[0] as f32 / values[3] as f32,
                0.0,
            ]));
        }
        stream.skip(1)?;
    }
    Ok(None)
}

fn read_unsigned(text: &mut &[u8]) -> Option<u32> {
    let whitespace = text
        .iter()
        .take_while(|&&byte| matches!(byte, b' ' | b'\t'..=b'\r'))
        .count();
    *text = &text[whitespace..];
    let negative = text.first() == Some(&b'-');
    if matches!(text.first(), Some(b'-' | b'+')) {
        *text = &text[1..];
    }
    let digits = text.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let value: u32 = std::str::from_utf8(&text[..digits]).ok()?.parse().ok()?;
    *text = &text[digits..];
    Some(if negative {
        value.wrapping_neg()
    } else {
        value
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaf_neutrals_examine_the_first_record_and_require_a_terminator() {
        let mut bytes = b"prefix NeutObj_neutrals".to_vec();
        bytes.extend([0; 28]);
        bytes.extend(b"900\x0b300 +600 450");
        let find = |bytes: &[u8]| {
            neutrals(ByteStream::new(
                Buffer::new(bytes).unwrap(),
                Endianness::Little,
            ))
            .unwrap()
        };
        assert_eq!(find(&bytes), None);
        bytes.push(0);
        assert_eq!(find(&bytes), Some([3.0, 1.5, 2.0, 0.0]));
        // The fourth extraction may finish before trailing text.
        bytes.pop();
        bytes.extend(b"ignored\0");
        assert_eq!(find(&bytes), Some([3.0, 1.5, 2.0, 0.0]));
    }
}
