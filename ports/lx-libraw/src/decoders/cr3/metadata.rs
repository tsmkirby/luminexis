// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/metadata/cr3_parser.cpp and src/decoders/unpack_thumb.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{be16, be64, sample_slice, select_track, tracks, Atoms, Track};
use crate::Error;
use std::borrow::Cow;

mod canon;
mod color;
mod import;
mod tables;
mod tiff;
pub use canon::{CanonSettings, LensInfo, Other, ShootingInfo};
pub use color::{CanonColor, Color};
pub use import::{
    CanonSensor, Cr3, Identification, InsetCrop, Raw2ImageOptions, Sizes, UnpackedCr3,
};
pub use tiff::{TiffDirectory, TiffTag};

const CANON_UUID: &[u8; 16] = b"\x85\xc0\xb6\x87\x82\x0f\x11\xe0\x81\x11\xf4\xce\x46\x2b\x6a\x48";
const PREVIEW_UUID: &[u8; 16] = b"\xea\xf4\x2b\x5e\x1c\x98\x4b\x88\xb9\xfb\xb7\xdc\x40\x6e\x4d\x16";
const XMP_UUID: &[u8; 16] = b"\xbe\x7a\xcf\xcb\x97\xa9\x42\xe8\x9c\x71\x99\x94\x91\xe3\xaf\xac";
const MAX_PREVIEWS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewFormat {
    JpegCandidate,
    H265,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewSource {
    ThumbnailBox,
    PreviewUuid,
    Track,
}

#[derive(Debug, Clone, Copy)]
pub struct Preview<'a> {
    pub offset: u64,
    pub width: u16,
    pub height: u16,
    pub source: PreviewSource,
    pub format: PreviewFormat,
    pub bytes: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ThumbnailFormat {
    Unknown = 0,
    Jpeg = 1,
    H265 = 6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum ThumbnailError {
    OutOfOrder = -4,
    NoThumbnail = -5,
    Unsupported = -6,
    NonexistentIndex = -9,
}

#[derive(Debug)]
pub struct Thumbnail<'a> {
    pub format: ThumbnailFormat,
    pub width: u16,
    pub height: u16,
    pub colors: u8,
    pub bytes: Cow<'a, [u8]>,
}

/// Stateful thumbnail access with LibRaw's default and indexed call ordering.
#[derive(Debug)]
pub struct ThumbnailSession<'m, 'a> {
    selected: Option<Preview<'a>>,
    previews: &'m [Preview<'a>],
    current: Option<Thumbnail<'a>>,
    loaded: bool,
}

impl<'a> ThumbnailSession<'_, 'a> {
    pub fn unpack(&mut self) -> Result<&Thumbnail<'a>, ThumbnailError> {
        self.load()?;
        self.current.as_ref().ok_or(ThumbnailError::NoThumbnail)
    }

    pub fn unpack_index(&mut self, index: usize) -> Result<&Thumbnail<'a>, ThumbnailError> {
        self.selected = Some(
            *self
                .previews
                .get(index)
                .ok_or(ThumbnailError::NonexistentIndex)?,
        );
        let result = self.load();
        self.loaded = false;
        result?;
        self.current.as_ref().ok_or(ThumbnailError::NoThumbnail)
    }

    fn load(&mut self) -> Result<(), ThumbnailError> {
        if self.loaded {
            return Err(ThumbnailError::OutOfOrder);
        }
        let preview = self.selected.ok_or(ThumbnailError::NoThumbnail)?;
        let mut thumbnail = preview.unpack()?;
        if thumbnail.format == ThumbnailFormat::H265 {
            thumbnail.colors = self.current.as_ref().map_or(0, |current| current.colors);
        }
        self.current = Some(thumbnail);
        self.loaded = true;
        Ok(())
    }
}

impl<'a> Preview<'a> {
    /// Extract the embedded preview, restoring the SOI marker for JPEG data.
    pub fn unpack(self) -> Result<Thumbnail<'a>, ThumbnailError> {
        if self.bytes.len() < 64 {
            return Err(ThumbnailError::NoThumbnail);
        }
        if self.bytes.len() > 512 * 1024 * 1024 {
            return Err(ThumbnailError::Unsupported);
        }
        let (format, colors, bytes) = if self.format == PreviewFormat::H265 {
            (ThumbnailFormat::H265, 0, Cow::Borrowed(self.bytes))
        } else if let Some((_, _, components)) = jpeg_header(&self.bytes[2..]) {
            let mut bytes = Cow::Borrowed(self.bytes);
            if !bytes.starts_with(b"\xff\xd8") {
                bytes.to_mut()[..2].copy_from_slice(b"\xff\xd8");
            }
            (
                ThumbnailFormat::Jpeg,
                if components <= 3 { components } else { 3 },
                bytes,
            )
        } else {
            (ThumbnailFormat::Unknown, 3, Cow::Borrowed(self.bytes))
        };
        Ok(Thumbnail {
            format,
            width: self.width,
            height: self.height,
            colors,
            bytes,
        })
    }
}

fn jpeg_header(mut data: &[u8]) -> Option<(u16, u16, u8)> {
    let mut frame = None;
    while let Some(marker) = data.iter().position(|&byte| byte == 0xff) {
        data = &data[marker + 1..];
        while let Some(rest) = data.strip_prefix(&[0xff]) {
            data = rest;
        }
        let (&marker, rest) = data.split_first()?;
        data = rest;
        match marker {
            0xd9 | 0xd8 => return None,
            0x00 | 0x01 | 0xd0..=0xd7 => continue,
            _ => {}
        }
        let size = usize::from(be16(data.get(..2)?));
        if size < 2 {
            return None;
        }
        let (segment, rest) = data.split_at_checked(size)?;
        data = rest;
        match marker {
            0xc0..=0xc3 | 0xc9 | 0xca => {
                let count = *segment.get(7)?;
                if count == 0 || size != 8 + 3 * usize::from(count) || frame.is_some() {
                    return None;
                }
                frame = Some((be16(&segment[5..]), be16(&segment[3..]), count));
            }
            0xda => {
                let count = usize::from(*segment.get(2)?);
                return (count != 0 && size == 6 + 2 * count)
                    .then_some(frame)
                    .flatten();
            }
            0xc5..=0xc7 | 0xcb | 0xcd..=0xcf => return None,
            _ => {}
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanonAreas {
    /// Coordinates are left, top, right, bottom.
    pub recommended: [u16; 4],
    pub left_optical_black: [u16; 4],
    pub upper_optical_black: [u16; 4],
    pub active: [u16; 4],
}

#[derive(Debug, Clone, Copy)]
pub struct FrameMakerNote<'a> {
    pub item_type: u16,
    pub tiff: &'a [u8],
}

#[derive(Debug, Default)]
pub struct Gps {
    pub latitude: [f32; 3],
    pub longitude: [f32; 3],
    pub timestamp: [f32; 3],
    pub altitude: f32,
    pub altitude_ref: u8,
    pub latitude_ref: u8,
    pub longitude_ref: u8,
    pub status: u8,
    pub parsed: bool,
}

#[derive(Debug, Default)]
pub struct ExifExposure {
    pub iso: f32,
    pub shutter: f32,
    pub aperture: f32,
    pub focal_length: f32,
}

#[derive(Debug, Default)]
pub struct Metadata<'a> {
    pub ifd0: Option<&'a [u8]>,
    pub exif: Option<&'a [u8]>,
    pub maker_note: Option<&'a [u8]>,
    pub gps: Option<&'a [u8]>,
    pub xmp: Option<&'a [u8]>,
    pub canon_areas: Option<CanonAreas>,
    pub frame_maker_notes: Vec<FrameMakerNote<'a>>,
    pub previews: Vec<Preview<'a>>,
    pub default_preview: Option<Preview<'a>>,
}

impl<'a> Metadata<'a> {
    pub fn thumbnail_session(&self) -> ThumbnailSession<'_, 'a> {
        ThumbnailSession {
            selected: self.default_preview,
            previews: &self.previews,
            current: None,
            loaded: false,
        }
    }

    /// Read the exposure fields supplied by the CR3 EXIF directory.
    pub fn exif_exposure(&self) -> Result<ExifExposure, Error> {
        let mut exposure = ExifExposure::default();
        let Some(payload) = self.exif else {
            return Ok(exposure);
        };
        let directory = TiffDirectory::from_cr3(payload)?;
        for tag in directory.tags() {
            let tag = tag?;
            let Some(value) = tag.real(0) else {
                continue;
            };
            match tag.id {
                0x829a => exposure.shutter = value as f32,
                0x829d => exposure.aperture = value as f32,
                0x8827 => exposure.iso = value as f32,
                0x8832 if exposure.iso == 65535.0 => exposure.iso = value as f32,
                0x9201 if exposure.shutter == 0.0 && -value < 128.0 => {
                    exposure.shutter = f64::from(-value as f32).exp2() as f32;
                }
                0x9202 if exposure.aperture == 0.0 && value.abs() < 256.0 => {
                    exposure.aperture = f64::from((value / 2.0) as f32).exp2() as f32;
                }
                0x920a => exposure.focal_length = value as f32,
                _ => {}
            }
        }
        Ok(exposure)
    }

    pub fn parsed_gps(&self) -> Result<Gps, Error> {
        let mut gps = Gps::default();
        let Some(payload) = self.gps else {
            return Ok(gps);
        };
        let directory = TiffDirectory::from_cr3(payload)?;
        if directory.len() > 40 {
            return Ok(gps);
        }
        gps.parsed = !directory.is_empty();
        for tag in directory.tags() {
            let tag = tag?;
            if tag.count > 1024 {
                continue;
            }
            let byte = || tag.bytes.first().copied().unwrap_or(0);
            let real = |index| tag.real(index).unwrap_or(0.0) as f32;
            match tag.id {
                1 => gps.latitude_ref = byte(),
                2 if tag.count == 3 => gps.latitude = std::array::from_fn(real),
                3 => gps.longitude_ref = byte(),
                4 if tag.count == 3 => gps.longitude = std::array::from_fn(real),
                5 => gps.altitude_ref = byte(),
                6 => gps.altitude = real(0),
                7 if tag.count == 3 => gps.timestamp = std::array::from_fn(real),
                9 => gps.status = byte(),
                _ => {}
            }
        }
        Ok(gps)
    }

    /// Camera ID from the Canon model ID tag, including frame-specific overrides.
    pub fn canon_model_id(&self) -> Result<Option<u32>, Error> {
        let mut model = None;
        let frames = self
            .frame_maker_notes
            .iter()
            .filter(|note| matches!(note.item_type, 7 | 8))
            .map(|note| note.tiff);
        for payload in self.maker_note.into_iter().chain(frames) {
            let directory = TiffDirectory::from_cr3(payload)?;
            for tag in directory.tags() {
                let tag = tag?;
                if tag.id == 0x0010 {
                    model = tag.unsigned_long(0);
                }
            }
        }
        Ok(model)
    }

    fn push_preview(&mut self, preview: Preview<'a>) {
        if self.previews.len() < MAX_PREVIEWS
            && !self
                .previews
                .iter()
                .any(|entry| entry.offset == preview.offset)
        {
            self.previews.push(preview);
        }
    }
}

fn boxes(data: &[u8], root: bool) -> Atoms<'_> {
    Atoms { rest: data, root }
}

fn preview<'a>(
    file: &'a [u8],
    bytes: &'a [u8],
    dimensions: [u16; 2],
    source: PreviewSource,
) -> Preview<'a> {
    let h265 = bytes.len() > 0xe0 && bytes.starts_with(&[0, 0, 0]) && &bytes[4..8] == b"CISZ";
    Preview {
        offset: (bytes.as_ptr() as usize - file.as_ptr() as usize) as u64,
        width: dimensions[0],
        height: dimensions[1],
        source,
        format: if h265 {
            PreviewFormat::H265
        } else {
            PreviewFormat::JpegCandidate
        },
        bytes,
    }
}

fn parse_canon_uuid<'a>(
    file: &'a [u8],
    contents: &'a [u8],
    metadata: &mut Metadata<'a>,
) -> Result<(), Error> {
    let mut atoms = boxes(contents, false);
    while let Some(entry) = atoms.next()? {
        match &entry.tag {
            b"CMT1" => metadata.ifd0 = Some(entry.data),
            b"CMT2" => metadata.exif = Some(entry.data),
            b"CMT3" => metadata.maker_note = Some(entry.data),
            b"CMT4" => metadata.gps = Some(entry.data),
            b"THMB" if entry.data.len() > 16 => {
                metadata.push_preview(preview(
                    file,
                    &entry.data[16..],
                    [be16(&entry.data[4..]), be16(&entry.data[6..])],
                    PreviewSource::ThumbnailBox,
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_areas(bytes: &[u8]) -> Option<CanonAreas> {
    if bytes.len() < 60 || be64(bytes) != 0x38 || &bytes[8..12] != b"IAD1" {
        return None;
    }
    let area = |offset| std::array::from_fn(|index| be16(&bytes[offset + 2 * index..]));
    Some(CanonAreas {
        recommended: area(28),
        left_optical_black: area(36),
        upper_optical_black: area(44),
        active: area(52),
    })
}

fn ctmd_makernotes<'a>(
    mut sample: &'a [u8],
    notes: &mut Vec<FrameMakerNote<'a>>,
) -> Result<(), Error> {
    while sample.len() > 6 {
        let size = u32::from_le_bytes(sample[..4].try_into().unwrap()) as usize;
        let item_type = u16::from_le_bytes(sample[4..6].try_into().unwrap());
        if size < 6 || size > sample.len() {
            return Err(Error::InvalidAtom);
        }
        let (item, tail) = sample.split_at(size);
        sample = tail;
        if let (7..=9, Some(mut fields)) = (item_type, item.get(12..)) {
            while fields.len() > 8 {
                let size = u32::from_le_bytes(fields[..4].try_into().unwrap()) as usize;
                let tag = u32::from_le_bytes(fields[4..8].try_into().unwrap());
                if size < 8 || size > fields.len() {
                    return Err(Error::InvalidAtom);
                }
                if tag == 0x927c {
                    notes.push(FrameMakerNote {
                        item_type,
                        tiff: &fields[8..size],
                    });
                }
                fields = &fields[size..];
            }
        }
    }
    Ok(())
}

fn auxiliary_sample<'a>(file: &'a [u8], track: &Track<'_>, frame: u32) -> Result<&'a [u8], Error> {
    let frame = frame.min(track.sample_count);
    let (offset, size) = track.sample(frame).or_else(|_| track.sample(0))?;
    sample_slice(file, offset, size)
}

/// Locate CR3 metadata payloads and embedded previews for the selected frame.
pub fn read_metadata(file: &[u8], shot_select: u32) -> Result<Metadata<'_>, Error> {
    if file.get(4..12) != Some(b"ftypcrx ") {
        return Err(Error::UnsupportedFormat);
    }
    let mut metadata = Metadata::default();
    let mut root = boxes(file, true);
    while let Some(entry) = root.next()? {
        match &entry.tag {
            b"uuid"
                if entry.data.starts_with(XMP_UUID)
                    && (17..1_023_992).contains(&entry.data.len()) =>
            {
                metadata.xmp = Some(&entry.data[16..]);
            }
            b"uuid"
                if entry.data.starts_with(PREVIEW_UUID)
                    && entry.data.len() < 102_399_992
                    && entry.data.get(28..32) == Some(b"PRVW") =>
            {
                if let Some(bytes) = entry.data.get(48..) {
                    let image = preview(
                        file,
                        bytes,
                        [be16(&entry.data[38..]), be16(&entry.data[40..])],
                        PreviewSource::PreviewUuid,
                    );
                    metadata.push_preview(image);
                    metadata.default_preview = Some(image);
                }
            }
            b"moov" => {
                let mut movie = boxes(entry.data, false);
                while let Some(entry) = movie.next()? {
                    if &entry.tag == b"uuid" {
                        if let Some(contents) = entry.data.strip_prefix(CANON_UUID) {
                            parse_canon_uuid(file, contents, &mut metadata)?;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let tracks = tracks(file)?;
    let (_, frame, _) = select_track(&tracks, shot_select)?;
    let mut max_jpeg = 0;
    for track in &tracks {
        if let Some(areas) = track.cdi1.and_then(parse_areas) {
            metadata.canon_areas = Some(areas);
        }
        if track.ctmd {
            // The upstream track selector keeps the metadata parsed before a CTMD error.
            if let Ok(sample) = auxiliary_sample(file, track, frame) {
                let _ = ctmd_makernotes(sample, &mut metadata.frame_maker_notes);
            }
        } else if track.jpeg {
            let bytes = auxiliary_sample(file, track, frame)?;
            if bytes.len() > max_jpeg {
                max_jpeg = bytes.len();
                let image = preview(file, bytes, [0, 0], PreviewSource::Track);
                metadata.push_preview(image);
                metadata.default_preview = Some(image);
            }
        }
    }
    if let Some(default) = &mut metadata.default_preview {
        if default.height == 0 {
            if let Some((width, height, _)) = default
                .bytes
                .strip_prefix(b"\xff\xd8")
                .and_then(jpeg_header)
            {
                default.width = width;
                default.height = height;
            }
        }
    }
    Ok(metadata)
}
