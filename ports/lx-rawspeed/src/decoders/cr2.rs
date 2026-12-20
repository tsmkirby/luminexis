// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed's Cr2Decoder.

#[path = "cr2_ljpeg.rs"]
mod cr2_ljpeg;

use self::cr2_ljpeg::Slices;
use crate::adt::{Array2D, Point, Rectangle};
use crate::common::{RawImage, RawImageType};
use crate::decoders::{
    decoder_error, DecoderInput, DecoderState, Family, RawDecoder, Registration,
};
use crate::interpolators::{interpolate_cr2_sraw, Cr2Conversion};
use crate::io::{Buffer, ByteStream, Endianness};
use crate::lookup::TableLookup;
use crate::metadata::{CameraMetadata, CfaColor, ColorFilterArray};
use crate::tiff::{tiff_error, TiffEntry, TiffRoot, TiffTag, TiffType};
use crate::Result;

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Cr2,
    check_tiff: Some(check_tiff),
    construct,
};

fn check_tiff(root: &TiffRoot<'_>, _file: Buffer<'_>) -> Result<bool> {
    let (make, model) = root.camera_id()?;
    Ok(make == "Canon" || (make == "Kodak" && matches!(model.as_ref(), "DCS520C" | "DCS560C")))
}

fn construct<'a>(input: DecoderInput<'a>) -> Result<Box<dyn RawDecoder + 'a>> {
    match input {
        DecoderInput::Tiff(root, file) => Ok(Box::new(Cr2Decoder {
            root,
            file,
            state: DecoderState::default(),
            precision: 0,
            exif_shift: 0,
        })),
        _ => Err(decoder_error("CR2 decoder requires TIFF input")),
    }
}

struct Cr2Decoder<'a> {
    root: TiffRoot<'a>,
    file: Buffer<'a>,
    state: DecoderState,
    precision: u8,
    exif_shift: u8,
}

impl Cr2Decoder<'_> {
    fn tag(&self, tag: TiffTag) -> Option<&TiffEntry<'_>> {
        self.root.ifd.entry_recursive(tag)
    }

    fn decode_old(&mut self) -> Result<()> {
        let offset = match self.tag(TiffTag::CANON_RAW_DATA_OFFSET) {
            Some(entry) => entry.get_u32(0)?,
            None => self
                .root
                .ifd
                .ifds_with_tag(TiffTag::CFAPATTERN)
                .first()
                .ok_or_else(|| decoder_error("Couldn't find CFA IFD"))?
                .entry(TiffTag::STRIPOFFSETS)?
                .get_u32(0)?,
        };
        let buffer = self
            .file
            .subview(offset, self.file.len().saturating_sub(offset))?;
        let mut header = ByteStream::new(buffer, Endianness::Big);
        header.skip(41)?;
        let mut height = i32::from(header.get::<u16>()?);
        let mut width = i32::from(header.get::<u16>()?);
        if width > 2 * height {
            height *= 2;
            width /= 2;
        }
        width *= 2;
        self.state.image.dimensions = Point::new(width, height);
        let input = ByteStream::new(buffer, Endianness::Big);
        self.precision = cr2_ljpeg::decode(
            input,
            &mut self.state.image,
            Some(Slices::single(width as usize)),
        )?;

        if let Some(curve) = self
            .tag(TiffTag(0x123))
            .filter(|curve| curve.kind == TiffType::Short && curve.count == 4096)
        {
            let values = (0..curve.count)
                .map(|i| curve.get_u16(i))
                .collect::<Result<Vec<_>>>()?;
            let uncorrected = self.state.options.uncorrected_raw_values;
            let table = TableLookup::new(&values, !uncorrected)?;
            if uncorrected {
                self.state.image.lookup = Some(table);
            } else {
                for y in 0..height {
                    let mut random = (width + y * 13) as u32 ^ 0x45694584;
                    for value in self.state.image.u16_row_mut(y as usize, false)? {
                        *value = table.lookup_image_sample(*value, &mut random);
                    }
                }
            }
        }
        Ok(())
    }

    fn is_subsampled(&self) -> Result<bool> {
        let ifds = self.root.ifd.sub_ifds();
        if ifds.len() != 4 {
            return Ok(false);
        }
        Ok(ifds[3]
            .entry_recursive(TiffTag::CANON_SRAWTYPE)
            .map(|entry| entry.get_u32(0))
            .transpose()?
            == Some(4))
    }

    fn sampling(&self) -> Result<Point> {
        let settings = self
            .tag(TiffTag::CANON_CAMERA_SETTINGS)
            .ok_or_else(|| decoder_error("CanonCameraSettings entry not found."))?;
        if settings.kind != TiffType::Short {
            return Err(decoder_error(
                "Unexpected CanonCameraSettings entry type encountered ",
            ));
        }
        let quality = if settings.count < 47 {
            0
        } else {
            settings.get_u16(46)?
        };
        match quality {
            0 => Ok(Point::new(1, 1)),
            1 => Ok(Point::new(2, 2)),
            2 => Ok(Point::new(2, 1)),
            _ => Err(decoder_error(format!(
                "Unexpected SRAWQuality value found: {quality}"
            ))),
        }
    }

    fn decode_new(&mut self) -> Result<()> {
        let sensor = self
            .tag(TiffTag::CANON_SENSOR_INFO)
            .ok_or_else(|| tiff_error("failed to get SensorInfo from MakerNote"))?;
        let mut dim = Point::new(i32::from(sensor.get_u16(1)?), i32::from(sensor.get_u16(2)?));
        let subsampled = self.is_subsampled()?;
        let sampling = self.sampling()?;
        if subsampled != (sampling != Point::new(1, 1)) {
            return Err(tiff_error("Subsampling sanity check failed"));
        }
        if subsampled {
            if dim.x % sampling.x != 0 {
                return Err(decoder_error(
                    "Raw width is not a multiple of horizontal subsampling factor",
                ));
            }
            if dim.y % sampling.y != 0 {
                return Err(decoder_error(
                    "Raw height is not a multiple of vertical subsampling factor",
                ));
            }
            dim.x = dim.x / sampling.x * (2 + sampling.x * sampling.y);
            dim.y /= sampling.y;
        }
        let raw = &self.root.ifd.sub_ifds()[3];
        let slices = raw
            .entry_recursive(TiffTag::CANONCR2SLICE)
            .map(read_slices)
            .transpose()?
            .flatten();
        let offset = raw.entry(TiffTag::STRIPOFFSETS)?.get_u32(0)?;
        let size = raw.entry(TiffTag::STRIPBYTECOUNTS)?.get_u32(0)?;
        let buffer = self.file.subview(offset, size)?;

        self.state.image.metadata.subsampling = sampling;
        self.state.image.is_cfa = !subsampled;
        self.state.image.dimensions = dim;
        self.precision = cr2_ljpeg::decode(
            ByteStream::new(buffer, Endianness::Big),
            &mut self.state.image,
            slices,
        )?;
        if subsampled {
            self.interpolate_sraw()?;
        }
        Ok(())
    }

    fn interpolate_sraw(&mut self) -> Result<()> {
        let wb = self
            .tag(TiffTag::CANONCOLORDATA)
            .ok_or_else(|| decoder_error("Unable to locate WB info."))?;
        let mut coeff = [
            i32::from(wb.get_u16(78)?),
            (i32::from(wb.get_u16(79)?) + i32::from(wb.get_u16(80)?) + 1) >> 1,
            i32::from(wb.get_u16(81)?),
        ];
        let hints = &self.state.hints;
        if hints.get("invert_sraw_wb").is_some() {
            for index in [0, 2] {
                let inverted = 1024.0_f32 / (coeff[index] as f32 / 1024.0);
                coeff[index] = if inverted.is_finite() {
                    inverted as i32
                } else {
                    i32::MIN
                };
            }
        }
        let packed = &self.state.image;
        let sampling = packed.metadata.subsampling;
        let area = sampling.x * sampling.y;
        let hue = if hints.get("old_sraw_hue").is_some() {
            area
        } else if let Some(tag) = self.tag(TiffTag(0x10)) {
            let model = tag.get_u32(0)?;
            if model >= 0x80000281
                || model == 0x80000218
                || hints.get("force_new_sraw_hue").is_some()
            {
                (area - 1) >> 1
            } else {
                area
            }
        } else {
            0
        };
        let conversion = if hints.get("sraw_40d").is_some() {
            Cr2Conversion::Eos40D
        } else if hints.get("sraw_new").is_some() {
            Cr2Conversion::Eos5dMarkIii
        } else {
            Cr2Conversion::Matrix
        };
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(
            sampling.x * (packed.dimensions.x / (2 + area)),
            sampling.y * packed.dimensions.y,
        );
        image.set_cpp(3)?;
        image.is_cfa = false;
        image.metadata.subsampling = sampling;
        image.create_data()?;

        let (width, height, pitch) = (
            packed.dimensions.x as usize,
            packed.dimensions.y as usize,
            packed.pitch() / 2,
        );
        let input = Array2D::new(&*self.state.image.u16_storage_mut()?, width, height, pitch)
            .ok_or_else(|| decoder_error("Invalid packed sRAW view"))?;
        let threads = std::env::var("OMP_NUM_THREADS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from));
        interpolate_cr2_sraw(&mut image, input, coeff, hue, conversion, threads)?;
        self.state.image = image;
        self.exif_shift = 2;
        Ok(())
    }

    fn parse_white_balance(&mut self) -> Result<()> {
        self.state.image.white_point = Some((1_i32 << self.precision) - 1);
        if self.decode_color_data()? {
            return Ok(());
        }
        if let (Some(shot), Some(wb)) = (
            self.tag(TiffTag::CANONSHOTINFO),
            self.tag(TiffTag::CANONPOWERSHOTG9WB),
        ) {
            let index = usize::from(shot.get_u16(7)?);
            let offset =
                2 + 8 * u32::from(b"012347800000005896".get(index).copied().unwrap_or(b'0') - b'0');
            self.state.image.metadata.white_balance = Some([
                wb.get_u32(offset + 1)? as f32,
                (wb.get_u32(offset)? as f32 + wb.get_u32(offset + 3)? as f32) / 2.0,
                wb.get_u32(offset + 2)? as f32,
                0.0,
            ]);
        } else if let Some(wb) = self.tag(TiffTag(0xa4)).filter(|wb| wb.count >= 3) {
            self.state.image.metadata.white_balance =
                Some([wb.get_float(0)?, wb.get_float(1)?, wb.get_float(2)?, 0.0]);
        }
        Ok(())
    }

    fn decode_color_data(&mut self) -> Result<bool> {
        let Some(data) = self.root.ifd.entry_recursive(TiffTag::CANONCOLORDATA) else {
            return Ok(false);
        };
        let version = if matches!(data.count, 582 | 653) {
            0
        } else {
            data.get_u16(0)? as i16
        };
        let (wb, levels) = match (data.count, version) {
            (582, _) => (50, None),
            (653, _) => (68, None),
            (_, 1) => (126, None),
            (_, 2 | 3) => (126, None),
            (_, 4 | 5) => (126, Some((692, 697))),
            (_, 6 | 7) => (126, Some((715, 720))),
            (_, 9) => (126, Some((719, 724))),
            (_, -4) => (142, Some((333, 1386))),
            (_, -3) => (142, Some((264, 662))),
            (_, 10) if matches!(data.count, 1273 | 1275) => (126, Some((479, 484))),
            (_, 10) => (126, Some((504, 509))),
            (_, 11) => (126, Some((728, 733))),
            (_, 12 | 13 | 15) => (126, Some((778, 783))),
            (_, 14) => (126, Some((556, 561))),
            _ => return Ok(false),
        };
        let base = wb / 2;
        self.state.image.metadata.white_balance = Some([
            f32::from(data.get_u16(base)?),
            f32::from(data.get_u16(base + 1)?),
            f32::from(data.get_u16(base + 3)?),
            0.0,
        ]);
        let Some((black, white)) = levels else {
            return Ok(false);
        };
        let shift = 14u8.saturating_sub(self.precision);
        self.state.image.white_point = Some(i32::from(data.get_u16(white)? >> shift));
        let shift = if version == -3 { 0 } else { shift };
        let mut separate = [0; 4];
        for (index, value) in separate.iter_mut().enumerate() {
            *value = i32::from(data.get_u16(black + index as u32)? >> shift);
        }
        self.state.image.black_level_separate = Some(separate);
        Ok(true)
    }
}

fn read_slices(entry: &TiffEntry<'_>) -> Result<Option<Slices>> {
    if entry.count != 3 {
        return Err(decoder_error(format!(
            "Found RawImageSegmentation tag with {} elements, should be 3.",
            entry.count
        )));
    }
    let count = usize::from(entry.get_u16(0)?);
    let width = usize::from(entry.get_u16(1)?);
    let last = usize::from(entry.get_u16(2)?);
    match (count, width, last) {
        (65535, 1.., 1..) => Err(decoder_error("Bad slice count: 0")),
        (_, 1.., 1..) => Ok(Some(Slices {
            count: count + 1,
            width,
            last,
        })),
        (0, 0, 1..) => Ok(None),
        _ => Err(decoder_error(format!(
            "Strange RawImageSegmentation tag: ({count}, {width}, {last}), image corrupt."
        ))),
    }
}

impl RawDecoder for Cr2Decoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.root.camera_id()?;
        let mode = if self.is_subsampled()? { "sRaw1" } else { "" };
        self.state
            .check_camera_supported(db, &make, &model, mode, 9)?;
        Ok(())
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        if self.root.ifd.sub_ifds().len() < 4 {
            self.decode_old()
        } else {
            self.decode_new()
        }
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        self.state.image.cfa = ColorFilterArray::with_colors(
            Point::new(2, 2),
            &[
                CfaColor::Red,
                CfaColor::Green,
                CfaColor::Green,
                CfaColor::Blue,
            ],
        )?;
        let mut iso = self
            .tag(TiffTag::ISOSPEEDRATINGS)
            .map(|entry| entry.get_u32(0))
            .transpose()?
            .unwrap_or(0);
        if iso == 65535 {
            if let Some(index) = self.tag(TiffTag::RECOMMENDEDEXPOSUREINDEX) {
                iso = index.get_u32(0)?;
            }
        }
        if let Err(error) = self.parse_white_balance() {
            self.state.image.errors.push(error.message);
        }
        let (make, model) = self.root.camera_id()?;
        let mode = match self.state.image.metadata.subsampling {
            Point { x: 2, y: 2 } => "sRaw1",
            Point { x: 2, y: 1 } => "sRaw2",
            _ => "",
        };
        let crop = Rectangle::new(Point::default(), self.state.image.dimensions);
        self.state
            .set_metadata(db, &make, &model, mode, iso as i32, crop)?;

        if self.exif_shift != 0 {
            self.state.image.black_level = 0;
            self.state.image.black_level_separate = None;
            if let Some(white) = self.state.image.white_point.as_mut() {
                *white = scale_sraw_white(*white, self.exif_shift);
            }
        }
        Ok(())
    }
}

fn scale_sraw_white(white: i32, shift: u8) -> i32 {
    if (white + 1).count_ones() == 1 {
        ((white + 1) << shift) - 1
    } else {
        white << shift
    }
}
