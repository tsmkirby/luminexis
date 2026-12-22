// SPDX-License-Identifier: GPL-2.0-or-later
// Container dispatch derived from Exiv2 0.28.9 by the Exiv2 authors.

//! EXIF directory extraction from TIFF-based images and selected raw containers.

use super::{maker, ByteOrder, TiffError, TiffParser, TiffTree, GPS, IMAGE, PANASONIC_RAW, PHOTO};
use crate::metadata::{ExifDatum, ExifKey};
use crate::value::{TypeId, Value};

pub struct ImageExif {
    pub order: ByteOrder,
    sections: Vec<Section>,
}

enum Section {
    Directories(TiffTree),
    Tags(Vec<ExifDatum>),
}

impl ImageExif {
    pub fn visit_exif<'a>(&'a self, mut visit: impl FnMut(&'a ExifDatum)) {
        for section in &self.sections {
            match section {
                Section::Directories(tree) => tree.visit_exif(&mut visit),
                Section::Tags(tags) => tags.iter().for_each(&mut visit),
            }
        }
    }
}

pub fn decode_exif(bytes: &[u8]) -> Result<ImageExif, TiffError> {
    if bytes.is_empty() {
        return Err(TiffError::InvalidHeader);
    }
    if let Some(payload) = bytes
        .strip_prefix(b"\xff\xd8")
        .or_else(|| bytes.strip_prefix(b"\xff\x01Exiv2"))
    {
        return jpeg_exif(payload)?.map_or_else(
            || {
                Ok(ImageExif {
                    order: ByteOrder::Big,
                    sections: Vec::new(),
                })
            },
            |tiff| TiffParser::decode(tiff).map(single_tree),
        );
    }
    if bytes.get(4..12) == Some(b"ftypcrx ") {
        let mut sections = Vec::new();
        canon_boxes(bytes, 0, &mut sections)?;
        return Ok(ImageExif {
            order: ByteOrder::Big,
            sections,
        });
    }
    if bytes.starts_with(b"FUJIFILM") {
        return raf_exif(bytes);
    }
    if bytes.starts_with(b"\0MRM") {
        return mrw_exif(bytes);
    }
    if bytes.starts_with(b"IIU\0") {
        return rw2_exif(bytes);
    }
    TiffParser::decode(bytes).map(single_tree)
}

fn single_tree(tree: TiffTree) -> ImageExif {
    ImageExif {
        order: tree.order,
        sections: vec![Section::Directories(tree)],
    }
}

fn u32_be(bytes: &[u8], offset: usize) -> Result<usize, TiffError> {
    let word = bytes
        .get(offset..offset + 4)
        .ok_or(TiffError::InvalidHeader)?;
    Ok(u32::from_be_bytes(word.try_into().unwrap()) as usize)
}

fn region(bytes: &[u8], offset: usize, size: usize) -> Result<&[u8], TiffError> {
    let end = offset.checked_add(size).ok_or(TiffError::InvalidHeader)?;
    bytes.get(offset..end).ok_or(TiffError::InvalidHeader)
}

fn raf_exif(bytes: &[u8]) -> Result<ImageExif, TiffError> {
    let preview_offset = u32_be(bytes, 84)?;
    let preview_size = u32_be(bytes, 88)?;
    let preview = region(bytes, preview_offset, preview_size)?;
    if preview.len() < 12 {
        return Err(TiffError::InvalidHeader);
    }
    let mut image = preview
        .strip_prefix(b"\xff\xd8")
        .and_then(|jpeg| jpeg_exif(jpeg).ok().flatten())
        .and_then(|tiff| TiffParser::decode(tiff).ok())
        .map_or_else(
            || ImageExif {
                order: ByteOrder::Big,
                sections: Vec::new(),
            },
            single_tree,
        );
    let mut tags = Vec::new();
    for (tag, data) in [(0x0201, &bytes[84..88]), (0x0202, &bytes[88..92])] {
        let key = ExifKey::new(tag, "Image2").expect("registered Image2 group");
        let value =
            Value::from_bytes(TypeId::LONG, data, ByteOrder::Big).map_err(TiffError::Value)?;
        tags.push(ExifDatum::new(key, Some(value)));
    }
    image.sections.push(Section::Tags(tags));
    let offset = u32_be(bytes, 100)?;
    let tiff = region(bytes, offset, u32_be(bytes, 104)?)?;
    if tiff.starts_with(b"II*\0") || tiff.starts_with(b"MM\0*") {
        image
            .sections
            .push(Section::Directories(TiffParser::decode(tiff)?));
    }
    Ok(image)
}

fn mrw_exif(bytes: &[u8]) -> Result<ImageExif, TiffError> {
    let limit = u32_be(bytes, 4)?;
    let mut offset = 8;
    while offset + 8 <= limit {
        let header = region(bytes, offset, 8)?;
        let size = u32_be(header, 4)?;
        offset += 8;
        if &header[1..4] == b"TTW" {
            return TiffParser::decode(region(bytes, offset, size)?).map(single_tree);
        }
        if size > limit - offset {
            break;
        }
        offset += size;
    }
    Err(TiffError::InvalidHeader)
}

fn rw2_exif(bytes: &[u8]) -> Result<ImageExif, TiffError> {
    let tree = TiffParser::decode_root(bytes, PANASONIC_RAW)?;
    let Some(preview) = tree.root.as_ref().and_then(|root| {
        let mut previews = root
            .entries
            .iter()
            .filter(|entry| entry.datum.key().tag() == 0x002e);
        let preview = previews.next()?;
        previews.next().is_none().then_some(preview)
    }) else {
        return Ok(single_tree(tree));
    };
    let jpeg = region(bytes, preview.value_offset, preview.datum.size())?;
    let Some(payload) = jpeg.strip_prefix(b"\xff\xd8") else {
        return Ok(single_tree(tree));
    };
    let Some(tiff) = jpeg_exif(payload)? else {
        return Ok(single_tree(tree));
    };
    let preview = TiffParser::decode(tiff)?;
    let mut preview_tags = Vec::new();
    preview.visit_exif(|datum| preview_tags.push(datum.clone()));
    let remove = |tags: &mut Vec<ExifDatum>, key: &ExifKey| {
        if let Some(index) = tags
            .iter()
            .position(|datum| datum.key().tag() == key.tag() && datum.key().group() == key.group())
        {
            tags.remove(index);
        }
    };
    tree.visit_exif(|datum| {
        if datum.key().group().id != PANASONIC_RAW {
            remove(&mut preview_tags, datum.key());
        }
    });
    for key in RW2_PREVIEW_FILTER {
        remove(
            &mut preview_tags,
            &key.parse().expect("registered RW2 filter tag"),
        );
    }
    let mut image = single_tree(tree);
    image.sections.push(Section::Tags(preview_tags));
    Ok(image)
}

const RW2_PREVIEW_FILTER: &[&str] = &[
    "Exif.Photo.ComponentsConfiguration",
    "Exif.Photo.CompressedBitsPerPixel",
    "Exif.Panasonic.ColorEffect",
    "Exif.Panasonic.Contrast",
    "Exif.Panasonic.NoiseReduction",
    "Exif.Panasonic.ColorMode",
    "Exif.Panasonic.OpticalZoomMode",
    "Exif.Panasonic.Contrast",
    "Exif.Panasonic.Saturation",
    "Exif.Panasonic.Sharpness",
    "Exif.Panasonic.FilmMode",
    "Exif.Panasonic.SceneMode",
    "Exif.Panasonic.WBRedLevel",
    "Exif.Panasonic.WBGreenLevel",
    "Exif.Panasonic.WBBlueLevel",
    "Exif.Photo.ColorSpace",
    "Exif.Photo.PixelXDimension",
    "Exif.Photo.PixelYDimension",
    "Exif.Photo.SceneType",
    "Exif.Photo.CustomRendered",
    "Exif.Photo.DigitalZoomRatio",
    "Exif.Photo.SceneCaptureType",
    "Exif.Photo.GainControl",
    "Exif.Photo.Contrast",
    "Exif.Photo.Saturation",
    "Exif.Photo.Sharpness",
    "Exif.Image.PrintImageMatching",
    "Exif.Image.YCbCrPositioning",
];

fn jpeg_exif(mut bytes: &[u8]) -> Result<Option<&[u8]>, TiffError> {
    while let Some(marker) = bytes.strip_prefix(b"\xff") {
        let Some(index) = marker.iter().position(|&byte| byte != 0xff) else {
            break;
        };
        let (tag, tail) = marker[index..]
            .split_first()
            .ok_or(TiffError::InvalidHeader)?;
        if matches!(*tag, 0xd9 | 0xda) {
            break;
        }
        if matches!(*tag, 0x01 | 0xd0..=0xd7) {
            bytes = tail;
            continue;
        }
        let length = tail.get(..2).ok_or(TiffError::InvalidHeader)?;
        let length = usize::from(u16::from_be_bytes(length.try_into().unwrap()));
        let payload = tail.get(2..length).ok_or(TiffError::InvalidHeader)?;
        if *tag == 0xe1 {
            if let Some(tiff) = payload.strip_prefix(b"Exif\0\0") {
                return Ok(Some(tiff));
            }
        }
        bytes = &tail[length..];
    }
    Ok(None)
}

const CANON: &[u8; 16] = b"\x85\xc0\xb6\x87\x82\x0f\x11\xe0\x81\x11\xf4\xce\x46\x2b\x6a\x48";
const CANON_PREVIEW: &[u8; 16] =
    b"\xea\xf4\x2b\x5e\x1c\x98\x4b\x88\xb9\xfb\xb7\xdc\x40\x6e\x4d\x16";

fn canon_boxes(mut bytes: &[u8], depth: u8, sections: &mut Vec<Section>) -> Result<(), TiffError> {
    if depth == 32 {
        return Err(TiffError::InvalidHeader);
    }
    while !bytes.is_empty() {
        let header = bytes.get(..8).ok_or(TiffError::InvalidHeader)?;
        let size = u32::from_be_bytes(header[..4].try_into().unwrap());
        let (header_size, size) = match size {
            0 => (8, bytes.len()),
            1 => {
                let raw = bytes.get(8..16).ok_or(TiffError::InvalidHeader)?;
                let size = usize::try_from(u64::from_be_bytes(raw.try_into().unwrap()))
                    .map_err(|_| TiffError::InvalidHeader)?;
                (16, size)
            }
            size => (8, size as usize),
        };
        let body = bytes
            .get(header_size..size)
            .ok_or(TiffError::InvalidHeader)?;
        let group = match &header[4..8] {
            b"moov" => {
                canon_boxes(body, depth + 1, sections)?;
                None
            }
            b"uuid" => {
                if let Some(boxes) = body.strip_prefix(CANON) {
                    canon_boxes(boxes, depth + 1, sections)?;
                } else if let Some(preview) = body.strip_prefix(CANON_PREVIEW) {
                    let boxes = preview.get(8..).ok_or(TiffError::InvalidHeader)?;
                    canon_boxes(boxes, depth + 1, sections)?;
                }
                None
            }
            b"CMT1" => Some(IMAGE),
            b"CMT2" => Some(PHOTO),
            b"CMT3" => Some(maker::ifd_id("Canon")),
            b"CMT4" => Some(GPS),
            _ => None,
        };
        if let Some(group) = group {
            if !body.is_empty() {
                sections.push(Section::Directories(TiffParser::decode_root(body, group)?));
            }
        }
        bytes = &bytes[size..];
    }
    Ok(())
}
