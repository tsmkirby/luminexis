// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decoders/{RawDecoder,AbstractTiffDecoder,SimpleTiffDecoder}
// and parsers/{RawParser,TiffParser}.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use crate::adt::{Point, Rectangle};
use crate::bitstreams::BitOrder;
use crate::ciff::{ciff_error, CiffIfd};
use crate::common::{RawImage, RawImageType};
use crate::io::{Buffer, ByteStream, Endianness};
use crate::metadata::{Camera, CameraMetadata, Hints, SupportStatus};
use crate::parsers::{fiff_error, parse_fiff};
use crate::tiff::{tiff_error, TiffIfd, TiffRoot, TiffTag};
use crate::uncompressed::Uncompressed;
use crate::{Error, ErrorKind, Result};

pub(crate) fn worker_count(jobs: usize) -> usize {
    ["LX_THREADS", "OMP_NUM_THREADS"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok()?.parse::<usize>().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from))
        .clamp(1, jobs.max(1))
}

#[derive(Debug, Clone, Copy)]
pub struct DecoderOptions {
    pub fail_on_unknown: bool,
    pub interpolate_bad_pixels: bool,
    pub apply_stage1_dng_opcodes: bool,
    pub apply_crop: bool,
    pub uncorrected_raw_values: bool,
    pub fuji_rotate: bool,
    pub iiq_quadrant_multipliers: bool,
}

impl Default for DecoderOptions {
    fn default() -> Self {
        Self {
            fail_on_unknown: false,
            interpolate_bad_pixels: true,
            apply_stage1_dng_opcodes: true,
            apply_crop: true,
            uncorrected_raw_values: false,
            fuji_rotate: true,
            iiq_quadrant_multipliers: true,
        }
    }
}

#[derive(Debug)]
pub struct DecoderState {
    pub image: RawImage,
    pub hints: Hints,
    pub options: DecoderOptions,
    pub no_samples: bool,
}

impl Default for DecoderState {
    fn default() -> Self {
        Self {
            image: RawImage::new(RawImageType::U16),
            hints: Hints::default(),
            options: DecoderOptions::default(),
            no_samples: false,
        }
    }
}

impl DecoderState {
    fn camera<'a>(
        &mut self,
        db: &'a CameraMetadata,
        make: &str,
        model: &str,
        mode: &str,
    ) -> Result<Option<&'a Camera>> {
        let camera = db.camera(make, model, mode);
        let status = camera.map_or(SupportStatus::UnknownCamera, |c| c.support);
        match status {
            SupportStatus::UnknownCamera if mode != "dng" => self.no_samples = true,
            SupportStatus::UnknownNoSamples | SupportStatus::SupportedNoSamples => {
                self.no_samples = true
            }
            _ => {}
        }
        match status {
            SupportStatus::Unsupported => Err(decoder_error("Camera not supported (explicit). Sorry.")),
            SupportStatus::Supported | SupportStatus::SupportedNoSamples => Ok(camera),
            _ if self.options.fail_on_unknown => Err(decoder_error(format!(
                "Camera '{make}' '{model}', mode '{mode}' not supported, and not allowed to guess. Sorry."))),
            _ => Ok(camera),
        }
    }

    pub fn check_camera_supported(
        &mut self,
        db: &CameraMetadata,
        make: &str,
        model: &str,
        mode: &str,
        version: i32,
    ) -> Result<bool> {
        self.image.metadata.make = make.to_owned();
        self.image.metadata.model = model.to_owned();
        let Some(camera) = self.camera(db, make, model, mode)? else {
            return Ok(false);
        };
        if camera.decoder_version > version {
            return Err(decoder_error(
                "Camera not supported in this version. Update RawSpeed for support.",
            ));
        }
        self.hints = camera.hints.clone();
        Ok(true)
    }

    pub fn set_metadata(
        &mut self,
        db: &CameraMetadata,
        make: &str,
        model: &str,
        mode: &str,
        iso: i32,
        default_crop: Rectangle,
    ) -> Result<()> {
        self.image.metadata.iso_speed = iso;
        let Some(camera) = self.camera(db, make, model, mode)? else {
            return Ok(());
        };
        let image = &mut self.image;
        if camera.cfa.size().has_positive_area() {
            image.cfa = camera.cfa.clone();
        }
        let metadata = &mut image.metadata;
        if !camera.color_matrix.is_empty() {
            metadata.color_matrix.clone_from(&camera.color_matrix);
        }
        metadata.canonical_make.clone_from(&camera.canonical_make);
        metadata.canonical_model.clone_from(&camera.canonical_model);
        metadata.canonical_alias.clone_from(&camera.canonical_alias);
        metadata.canonical_id.clone_from(&camera.canonical_id);
        metadata.make = make.to_owned();
        metadata.model = model.to_owned();
        metadata.mode = mode.to_owned();
        if self.options.apply_crop {
            let crop = camera.crop.map_or(default_crop, |mut crop| {
                if crop.dimensions.x <= 0 {
                    crop.dimensions.x += image.dimensions.x - crop.position.x;
                }
                if crop.dimensions.y <= 0 {
                    crop.dimensions.y += image.dimensions.y - crop.position.y;
                }
                crop
            });
            image.sub_frame(crop)?;
        }
        image.black_areas.clone_from(&camera.black_areas);
        if let Some(sensor) = camera.sensor_info(iso) {
            image.black_level = sensor.black;
            image.white_point = Some(sensor.white);
            let count = if image.is_cfa {
                image.cfa.size().area() as usize
            } else {
                image.cpp()
            };
            if image.black_areas.is_empty()
                && !sensor.black_colors.is_empty()
                && count <= sensor.black_colors.len()
            {
                if count > 4 {
                    return Err(decoder_error("Separate black levels exceed 2x2 storage"));
                }
                let levels = image.black_level_separate.get_or_insert([0; 4]);
                levels[..count].copy_from_slice(&sensor.black_colors[..count]);
            }
        }
        if let Some(value) = self
            .hints
            .get("final_cfa_black")
            .and_then(|v| v.split_ascii_whitespace().next())
        {
            let numbers: Vec<_> = value.split(',').filter(|v| !v.is_empty()).collect();
            if numbers.len() != 4 {
                image
                    .errors
                    .push("Expected 4 values '10,20,30,20' as values for final_cfa_black hint.");
            } else {
                let mut levels = [0; 4];
                for (level, number) in levels.iter_mut().zip(numbers) {
                    *level = number
                        .parse()
                        .map_err(|_| decoder_error("Invalid final_cfa_black hint"))?;
                }
                image.black_level_separate = Some(levels);
            }
        }
        Ok(())
    }
}

pub trait RawDecoder {
    fn state(&mut self) -> &mut DecoderState;
    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()>;
    fn decode_raw_internal(&mut self) -> Result<()>;
    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()>;
}

impl dyn RawDecoder + '_ {
    pub fn check_support(&mut self, db: &CameraMetadata) -> Result<()> {
        self.check_support_internal(db).map_err(decoder_exception)
    }

    pub fn decode_raw(&mut self) -> Result<&mut RawImage> {
        self.decode_raw_internal().map_err(decoder_exception)?;
        let state = self.state();
        if let Some(value) = state
            .hints
            .get("pixel_aspect_ratio")
            .and_then(|v| v.split_ascii_whitespace().next())
        {
            state.image.metadata.pixel_aspect_ratio = value
                .parse()
                .unwrap_or(state.image.metadata.pixel_aspect_ratio);
        }
        if state.options.interpolate_bad_pixels {
            state.image.fix_bad_pixels()?;
        }
        Ok(&mut state.image)
    }

    pub fn decode_metadata(&mut self, db: &CameraMetadata) -> Result<()> {
        self.decode_metadata_internal(db).map_err(decoder_exception)
    }
}

#[derive(Debug)]
pub struct AbstractTiffDecoder<'a> {
    pub root: TiffRoot<'a>,
    pub file: Buffer<'a>,
    pub state: DecoderState,
}

impl<'a> AbstractTiffDecoder<'a> {
    pub fn new(root: TiffRoot<'a>, file: Buffer<'a>) -> Self {
        Self {
            root,
            file,
            state: DecoderState::default(),
        }
    }

    pub fn check_support(&mut self, db: &CameraMetadata, version: i32) -> Result<()> {
        let (make, model) = self.root.camera_id()?;
        self.state
            .check_camera_supported(db, &make, &model, "", version)?;
        Ok(())
    }

    pub fn set_metadata(
        &mut self,
        db: &CameraMetadata,
        mode: &str,
        iso: i32,
        default_crop: Rectangle,
    ) -> Result<()> {
        let (make, model) = self.root.camera_id()?;
        self.state
            .set_metadata(db, &make, &model, mode, iso, default_crop)
    }

    pub fn largest_ifd(&self, filter: TiffTag) -> Result<&TiffIfd<'a>> {
        let ifds = self.root.ifd.ifds_with_tag(filter);
        let mut result = ifds.first().copied().ok_or_else(|| {
            decoder_error(format!(
                "No suitable IFD with tag 0x{:04x} found.",
                filter.0
            ))
        })?;
        let mut width = result.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
        for ifd in ifds {
            let entry = ifd.entry(TiffTag::IMAGEWIDTH)?;
            if entry.count == 1 && entry.get_u32(0)? > width {
                result = ifd;
                width = entry.get_u32(0)?;
            }
        }
        Ok(result)
    }
}

/// Shared strip selection for SimpleTiffDecoder subclasses. The family
/// supplies its dimension check before the image dimensions are committed.
pub fn prepare_simple_tiff<'s, 'a>(
    decoder: &'s AbstractTiffDecoder<'a>,
    check_dimensions: impl FnOnce(Point) -> Result<()>,
) -> Result<(&'s TiffIfd<'a>, Point, Buffer<'a>)> {
    let raw = decoder.largest_ifd(TiffTag::IMAGEWIDTH)?;
    let width = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
    let height = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
    let offset = raw.entry(TiffTag::STRIPOFFSETS)?.get_u32(0)?;
    let size = raw.entry(TiffTag::STRIPBYTECOUNTS)?.get_u32(0)?;
    if !decoder.file.is_valid(offset, size) {
        return Err(decoder_error("Image is truncated."));
    }
    if size == 0 {
        return Err(decoder_error("No image data found."));
    }
    if width == 0 || height == 0 {
        return Err(decoder_error("Image has zero size."));
    }
    let dim = Point::new(width as i32, height as i32);
    check_dimensions(dim)?;
    Ok((raw, dim, decoder.file.subview(offset, size)?))
}

/// RawDecoder's common 12/14-bit TIFF strip path.
pub fn decode_uncompressed_strips(
    file: Buffer<'_>,
    raw: &TiffIfd<'_>,
    image: &mut RawImage,
    order: BitOrder,
) -> Result<()> {
    let offsets = raw.entry(TiffTag::STRIPOFFSETS)?;
    let counts = raw.entry(TiffTag::STRIPBYTECOUNTS)?;
    let strip_height = raw.entry(TiffTag::ROWSPERSTRIP)?.get_u32(0)?;
    let width = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
    let height = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
    let bps = raw.entry(TiffTag::BITSPERSAMPLE)?.get_u32(0)?;
    if width == 0 || height == 0 || width > 5632 || height > 3720 {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({width}; {height})"
        )));
    }
    image.dimensions = Point::new(width as i32, height as i32);
    if counts.count != offsets.count {
        return Err(decoder_error(format!(
            "Byte count number does not match strip size: count:{}, stips:{} ",
            counts.count, offsets.count
        )));
    }
    if strip_height == 0 || strip_height > height || height.div_ceil(strip_height) != counts.count {
        return Err(decoder_error(format!(
            "Invalid y per slice {strip_height} or strip count {} (height = {height})",
            counts.count
        )));
    }
    if !matches!(bps, 12 | 14) {
        return Err(decoder_error(format!("Unexpected bits per pixel: {bps}.")));
    }

    let mut strips = Vec::with_capacity(counts.count as usize);
    for i in 0..counts.count {
        let offset = offsets.get_u32(i)?;
        let size = counts.get_u32(i)?;
        if size == 0 {
            return Err(decoder_error(format!("Slice {i} is empty")));
        }
        if !file.is_valid(offset, size) {
            return Err(decoder_error("Slice offset/count invalid"));
        }
        strips.push(file.subview(offset, size)?);
    }

    image.create_data()?;
    image.white_point = Some((1 << bps) - 1);
    for (i, buffer) in strips.into_iter().enumerate() {
        let y = i as u32 * strip_height;
        let rows = strip_height.min(height - y);
        let bits = (u64::from(buffer.len()) * 8) / u64::from(rows * width);
        let pitch = u64::from(width) * bits / 8;
        if pitch == 0 {
            return Err(decoder_error("Bad input pitch. Can not decode anything."));
        }
        let bits = u8::try_from(bits).map_err(|_| decoder_error("Unsupported bit depth"))?;
        let pitch = i32::try_from(pitch).map_err(|_| decoder_error("Input pitch too large"))?;
        let tile = Rectangle::new(
            Point::new(0, y as i32),
            Point::new(width as i32, rows as i32),
        );
        let stream = ByteStream::new(buffer, Endianness::Little);
        Uncompressed::new(stream, image, tile, pitch, bits, order)?.read()?;
    }
    Ok(())
}

/// TIFF families in the vendored dispatch order.
const TIFF_ORDER: &[Family] = &[
    Family::Dng,
    Family::Mos,
    Family::Iiq,
    Family::Cr2,
    Family::Nef,
    Family::Orf,
    Family::Arw,
    Family::Pef,
    Family::Rw2,
    Family::Srw,
    Family::Mef,
    Family::Dcr,
    Family::Dcs,
    Family::Kdc,
    Family::Erf,
    Family::Sti,
    Family::Threefr,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Dng,
    Mos,
    Iiq,
    Cr2,
    Nef,
    Orf,
    Arw,
    Pef,
    Rw2,
    Srw,
    Mef,
    Dcr,
    Dcs,
    Kdc,
    Erf,
    Sti,
    Threefr,
    Mrw,
    Raf,
    Crw,
    Naked,
}

pub enum DecoderInput<'a> {
    File(Buffer<'a>),
    Tiff(TiffRoot<'a>, Buffer<'a>),
    Ciff(CiffIfd<'a>, Buffer<'a>),
    Naked(&'a Camera, Buffer<'a>),
}

pub type DecoderFactory = for<'a> fn(DecoderInput<'a>) -> Result<Box<dyn RawDecoder + 'a>>;
pub type TiffChecker = for<'a> fn(&TiffRoot<'a>, Buffer<'a>) -> Result<bool>;

pub struct Registration {
    pub family: Family,
    pub check_tiff: Option<TiffChecker>,
    pub construct: DecoderFactory,
}

macro_rules! register_families {
    ($($module:ident),* $(,)?) => {
        $(mod $module;)*
        const REGISTRY: &[Registration] = &[$($module::REGISTRATION),*];
    };
}

register_families! {
    dng,
    panasonic,
    raf,
    cr2,
    crw,
    nef,
    orf,
    arw,
    mrw,
    pef,
    mef,
    dcr,
    dcs,
    kdc,
    erf,
    sti,
    threefr,
    naked,
    srw,
    iiq,
    mos,
}

pub fn open<'a>(
    file: Buffer<'a>,
    db: Option<&'a CameraMetadata>,
) -> Result<Box<dyn RawDecoder + 'a>> {
    open_with_registry(file, db, REGISTRY)
}

fn open_with_registry<'a>(
    file: Buffer<'a>,
    db: Option<&'a CameraMetadata>,
    registry: &[Registration],
) -> Result<Box<dyn RawDecoder + 'a>> {
    if file.len() <= 104 {
        return Err(decoder_error("File too small"));
    }
    let find = |family| {
        registry
            .iter()
            .find(|registration| registration.family == family)
    };
    if file.bytes().starts_with(b"\0MRM") {
        if let Some(registration) = find(Family::Mrw) {
            match (registration.construct)(DecoderInput::File(file)) {
                Err(error) if error.kind == ErrorKind::RawDecoder => {}
                other => return other,
            }
        }
    }

    if file.bytes().starts_with(b"FUJIFILMCCD-RAW ") {
        let raf = (|| {
            let root = parse_fiff(file)?;
            let result = (|| {
                let registration =
                    find(Family::Raf).ok_or_else(|| tiff_error("No decoder found. Sorry."))?;
                let (make, _) = root.camera_id()?;
                if make != "FUJIFILM" {
                    return Err(fiff_error("Not a FUJIFILM RAF FIFF."));
                }
                (registration.construct)(DecoderInput::Tiff(root, file))
            })();
            result.map_err(|error| {
                if error.kind == ErrorKind::TiffParser {
                    fiff_error("No decoder found. Sorry.")
                } else {
                    error
                }
            })
        })();
        match raf {
            Err(error) if error.kind == ErrorKind::FiffParser => {}
            other => return other,
        }
    }

    let tiff = (|| {
        let root = TiffRoot::parse(file)?;
        for &family in TIFF_ORDER {
            if let Some(registration) = find(family) {
                let check = registration
                    .check_tiff
                    .ok_or_else(|| decoder_error("TIFF registration missing checker"))?;
                if check(&root, file)? {
                    return (registration.construct)(DecoderInput::Tiff(root, file));
                }
            }
        }
        Err(tiff_error("No decoder found. Sorry."))
    })();
    match tiff {
        Err(error) if error.kind == ErrorKind::TiffParser => {}
        other => return other,
    }

    let ciff = (|| {
        let root = CiffIfd::parse(file)?;
        if root.is_canon()? {
            if let Some(registration) = find(Family::Crw) {
                return (registration.construct)(DecoderInput::Ciff(root, file));
            }
        }
        Err(ciff_error("No decoder found. Sorry."))
    })();
    match ciff {
        Err(error) if error.kind == ErrorKind::CiffParser => {}
        other => return other,
    }

    if let (Some(camera), Some(registration)) = (
        db.and_then(|db| db.chdk_camera(file.len())),
        find(Family::Naked),
    ) {
        match (registration.construct)(DecoderInput::Naked(camera, file)) {
            Err(error) if error.kind == ErrorKind::RawDecoder => {}
            other => return other,
        }
    }
    Err(decoder_error("No decoder found. Sorry."))
}

fn decoder_exception(mut error: Error) -> Error {
    if matches!(
        error.kind,
        ErrorKind::TiffParser | ErrorKind::Io | ErrorKind::FileIo
    ) {
        error.kind = ErrorKind::RawDecoder;
    }
    error
}

pub(crate) fn decoder_error(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::RawDecoder, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_preserves_tiff_priority_and_constructor_errors() {
        let mut bytes = [0; 120];
        bytes[..4].copy_from_slice(b"II\x2a\0");
        let file = Buffer::new(&bytes).unwrap();
        let registry = [
            Registration {
                family: Family::Nef,
                check_tiff: Some(|_, _| Ok(true)),
                construct: |_| Err(decoder_error("NEF")),
            },
            Registration {
                family: Family::Dng,
                check_tiff: Some(|_, _| Ok(true)),
                construct: |_| Err(decoder_error("DNG")),
            },
        ];
        let error = open_with_registry(file, None, &registry).err().unwrap();
        assert_eq!(error.message, "DNG");

        let tiny = Buffer::new(b"too short").unwrap();
        let error = open_with_registry(tiny, None, &registry).err().unwrap();
        assert_eq!(error.message, "File too small");
    }

    #[test]
    fn camera_support_sets_hints_and_checks_version_before_decode() {
        let db = CameraMetadata::from_xml(
            r#"<Cameras>
            <Camera make="Test" model="Model" decoder_version="2" supported="no-samples">
                <Hints><Hint name="enabled" value="true"/></Hints>
                <Crop x="1" y="1" width="-1" height="-2"/>
                <Sensor black="64" white="4095"/>
            </Camera></Cameras>"#,
        )
        .unwrap();
        let mut state = DecoderState::default();
        assert!(state
            .check_camera_supported(&db, "Test", "Model", "", 1)
            .is_err());
        assert!(state.no_samples);
        assert!(!state.hints.bool("enabled", false));
        assert!(state
            .check_camera_supported(&db, "Test", "Model", "", 2)
            .unwrap());
        assert!(state.hints.bool("enabled", false));

        state.image.dimensions = Point::new(10, 10);
        state.image.create_data().unwrap();
        let default_crop = Rectangle::new(Point::default(), state.image.dimensions);
        state
            .set_metadata(&db, "Test", "Model", "", 200, default_crop)
            .unwrap();
        assert_eq!(state.image.dimensions, Point::new(8, 7));
        assert_eq!(state.image.crop_offset(), Point::new(1, 1));
        assert_eq!(state.image.metadata.iso_speed, 200);
        assert_eq!(state.image.white_point, Some(4095));
    }
}
