// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/metadata/identify.cpp, src/utils/open.cpp, and src/decoders/unpack.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::canon::{read_exif, tiff_text, CanonSettings, LensInfo, Other, ShootingInfo};
use super::color::{CanonColor, Color};
use super::tables::{CALIBRATIONS, MODEL_IDS, SENSOR_GEOMETRY};
use super::{read_metadata, Metadata, TiffDirectory};
use crate::decoders::cr3::{Media, Mosaic};
use crate::processing::{
    aahd_bayer, ahd_bayer, convert_to_rgb_with_workers, dcb_bayer, dcb_bayer_enhanced,
    default_scale_gains, dht_bayer, mix_green, pre_interpolate_bayer, scale_without_black, stretch,
    BayerCfa, BayerPreparation, RgbHistogram,
};
use crate::raw2image::{self, BayerGeometry, Image};
use crate::{open_crx_media, Error};

#[derive(Debug, Clone, Copy)]
pub struct InsetCrop {
    pub left: u16,
    pub top: u16,
    pub width: u16,
    pub height: u16,
}

impl Default for InsetCrop {
    fn default() -> Self {
        Self {
            left: u16::MAX,
            top: u16::MAX,
            width: 0,
            height: 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Sizes {
    pub bayer: BayerGeometry,
    pub iwidth: u16,
    pub iheight: u16,
    pub pixel_aspect: f64,
    pub flip: i32,
    pub raw_aspect: u16,
    pub inset_crops: [InsetCrop; 2],
    pub mask: [[i32; 4]; 8],
}

impl Sizes {
    /// Select an acceptable inset crop, giving the second slot priority.
    /// Return the one-based crop index, or zero when no crop is selected.
    pub fn adjust_to_inset_crop(&mut self, mask: u32, max_crop: f32) -> usize {
        let min_width = (f32::from(self.bayer.width) * max_crop) as i32;
        let min_height = (f32::from(self.bayer.height) * max_crop) as i32;
        for (index, crop) in self.inset_crops.iter().enumerate().rev() {
            if mask & (1 << index) != 0
                && crop.top != u16::MAX
                && crop.left != u16::MAX
                && u32::from(crop.left) + u32::from(crop.width) <= u32::from(self.bayer.raw_width)
                && u32::from(crop.top) + u32::from(crop.height) <= u32::from(self.bayer.raw_height)
                && i32::from(crop.width) >= min_width
                && i32::from(crop.height) >= min_height
            {
                self.bayer.left_margin = crop.left;
                self.bayer.top_margin = crop.top;
                self.bayer.width = crop.width;
                self.bayer.height = crop.height;
                return index + 1;
            }
        }
        0
    }

    /// Compute output dimensions, applying the transpose bit to the dimensions.
    pub fn oriented_sizes(self, options: Raw2ImageOptions) -> Self {
        let (mut sizes, _) = options.prepare(self);
        if sizes.flip & 4 != 0 {
            std::mem::swap(&mut sizes.iwidth, &mut sizes.iheight);
        }
        sizes
    }
}

#[derive(Debug, Clone)]
pub struct Identification<'a> {
    pub guard: [u8; 4],
    pub make: &'static str,
    pub model: String,
    pub model_storage: [u8; 64],
    pub software: [u8; 64],
    pub normalized_make: &'static str,
    pub normalized_model: String,
    pub maker_index: u32,
    pub raw_count: u32,
    pub dng_version: u32,
    pub is_foveon: u32,
    pub colors: i32,
    pub filters: u32,
    pub xtrans: [[u8; 6]; 6],
    pub xtrans_abs: [[u8; 6]; 6],
    pub cdesc: [u8; 5],
    pub xmplen: u32,
    pub xmp: Option<&'a [u8]>,
}

#[derive(Debug, Default)]
pub struct CanonSensor {
    pub width: u16,
    pub height: u16,
    pub default_crop: Option<[u16; 4]>,
}

#[derive(Debug)]
pub struct Cr3<'a> {
    pub idata: Identification<'a>,
    pub sizes: Sizes,
    pub color: Color,
    pub canon_color: CanonColor,
    pub canon_sensor: CanonSensor,
    pub canon_settings: CanonSettings,
    pub lens: LensInfo,
    pub shootinginfo: ShootingInfo,
    pub other: Other,
    pub metadata: Metadata<'a>,
    media: Media<'a>,
    shot_select: u32,
}

#[derive(Debug)]
pub struct UnpackedCr3<'a> {
    pub idata: Identification<'a>,
    pub sizes: Sizes,
    pub color: Color,
    pub mosaic: Mosaic,
}

impl<'a> Cr3<'a> {
    pub fn open(data: &'a [u8], shot_select: u32) -> Result<Self, Error> {
        let media = open_crx_media(data, shot_select)?;
        let metadata = read_metadata(data, shot_select)?;
        let compression = media.compression;
        let raw_width = u16::try_from(compression.width).map_err(|_| Error::InvalidRawImage)?;
        let raw_height = u16::try_from(compression.height).map_err(|_| Error::InvalidRawImage)?;
        let mut geometry = BayerGeometry {
            raw_width,
            raw_height,
            pitch_bytes: 0,
            width: raw_width,
            height: raw_height,
            left_margin: 0,
            top_margin: 0,
            filters: [0x9494_9494, 0x6161_6161, 0x4949_4949, 0x1616_1616]
                [usize::from(compression.cfa_layout)],
        };
        let mut model_storage = [0; 64];
        let mut software = [0; 64];
        let mut flip = 0;
        let mut other = Other::default();
        if let Some(payload) = metadata.ifd0 {
            for tag in TiffDirectory::from_cr3(payload)?.tags() {
                let tag = tag?;
                match tag.id {
                    0x0110 => {
                        read_identification_line(data, tag.bytes, &mut model_storage);
                    }
                    0x0112 => {
                        flip =
                            i32::from(b"50132467"[usize::from(tag.word(0).unwrap_or(0) & 7)] - b'0')
                    }
                    0x0131 => read_identification_line(data, tag.bytes, &mut software),
                    0x010e => other.description = tiff_text(tag.bytes, 511).to_vec(),
                    0x013b => other.artist = tiff_text(tag.bytes, 63).to_vec(),
                    _ => {}
                }
            }
        }
        let name = tiff_text(&model_storage, 63);
        let trimmed = name.trim_ascii_end().len();
        let length = name.len();
        model_storage[trimmed..length].fill(0);
        if model_storage[..6].eq_ignore_ascii_case(b"Canon ") {
            model_storage.copy_within(6.., 0);
        }
        model_storage[63] = 0;
        let mut model = String::from_utf8_lossy(tiff_text(&model_storage, 63)).into_owned();
        if let Some(model_id) = metadata.canon_model_id()? {
            if let Some((_, name)) = MODEL_IDS.iter().find(|(id, _)| *id == model_id) {
                if model != "EOS Ra" {
                    model = (*name).into();
                    model_storage[..name.len()].copy_from_slice(name.as_bytes());
                    model_storage[name.len()] = 0;
                }
            }
        }

        let mut canon_sensor = CanonSensor::default();
        let mut canon_color = CanonColor::default();
        let mut canon_settings = CanonSettings::default();
        let mut lens = LensInfo::default();
        let mut shootinginfo = ShootingInfo::default();
        read_exif(&metadata, &mut lens, &mut shootinginfo, &mut other)?;
        let mut color = Color::default();
        let mut raw_aspect = 0;
        let mut crop = InsetCrop::default();
        let frames = metadata
            .frame_maker_notes
            .iter()
            .filter(|note| matches!(note.item_type, 7 | 8))
            .map(|note| note.tiff);
        for payload in metadata.maker_note.into_iter().chain(frames) {
            canon_settings.wb_index = 0;
            for tag in TiffDirectory::from_cr3(payload)?.tags() {
                let tag = tag?;
                canon_settings.read(tag, &mut lens, &mut shootinginfo, &mut other);
                let word = |i| tag.word(i).ok_or(Error::InvalidAtom);
                let long = |i| tag.long(i).ok_or(Error::InvalidAtom);
                match tag.id {
                    0x009a => {
                        raw_aspect = match long(0)? {
                            0 | 12 | 13 => 1500,
                            1 => 1000,
                            2 | 0x102 => 1333,
                            7 => 1777,
                            8 => 1250,
                            _ => 1,
                        };
                        crop = InsetCrop {
                            width: long(1)? as u16,
                            height: long(2)? as u16,
                            left: long(3)? as u16,
                            top: long(4)? as u16,
                        };
                    }
                    0x00e0 => {
                        canon_sensor.width = word(1)?;
                        canon_sensor.height = word(2)?;
                        canon_sensor.default_crop = Some([word(5)?, word(6)?, word(7)?, word(8)?]);
                    }
                    0x4001 => canon_color.read(tag, &mut color)?,
                    0x4021 if tag.long(0).unwrap_or(0) != 0 && tag.long(1).unwrap_or(0) != 0 => {
                        color.cam_mul.fill(1024.0)
                    }
                    _ => {}
                }
            }
        }

        let mut mask = [[0; 4]; 8];
        if let Some(&[_, _, left, top, right, bottom, m01, m03, m11, m13, cfa]) = SENSOR_GEOMETRY
            .iter()
            .rev()
            .find(|entry| entry[..2] == [raw_width, raw_height])
        {
            geometry.left_margin = left;
            geometry.top_margin = top;
            geometry.width = raw_width - left - right;
            geometry.height = raw_height - top - bottom;
            mask[0][1] = i32::from(m01);
            mask[0][3] = -i32::from(m03);
            mask[1][1] = i32::from(m11);
            mask[1][3] = -i32::from(m13);
            if cfa != 0 {
                geometry.filters = u32::from(cfa) * 0x0101_0101;
            }
        } else if canon_color.average_black != 0 {
            color.cblack = canon_color.channel_black;
            mask[0] = [0, 2, 0, 1];
            if [canon_sensor.width, canon_sensor.height] == [raw_width, raw_height] {
                if let Some([left, top, right, bottom]) = canon_sensor.default_crop {
                    geometry.left_margin = left.wrapping_add(1) & !1;
                    geometry.top_margin = top.wrapping_add(1) & !1;
                    geometry.width = right
                        .checked_sub(geometry.left_margin)
                        .ok_or(Error::InvalidRawImage)?;
                    geometry.height = bottom
                        .checked_sub(geometry.top_margin)
                        .ok_or(Error::InvalidRawImage)?;
                }
            }
        }
        if !(22..=64000).contains(&raw_width)
            || !(22..=64000).contains(&raw_height)
            || geometry.width < 22
            || geometry.height < 22
            || geometry.left_margin >= raw_width
            || geometry.top_margin >= raw_height
        {
            return Err(Error::InvalidRawImage);
        }
        let filters = geometry.filters;
        geometry.filters |=
            ((filters >> 2 & 0x2222_2222) | (filters << 2 & 0x8888_8888)) & (filters << 1);

        if model.is_empty() {
            model = format!("{}x{}", geometry.width, geometry.height);
            model_storage[..model.len()].copy_from_slice(model.as_bytes());
            model_storage[model.len()] = 0;
        }
        if let Some(calibration) = CALIBRATIONS.iter().find(|entry| {
            model
                .as_bytes()
                .get(..entry.prefix.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(entry.prefix.as_bytes()))
        }) {
            color.apply_calibration(calibration);
        }
        let min = color.cam_mul[..3].iter().copied().reduce(f32::min).unwrap();
        let max = color.cam_mul[..3].iter().copied().reduce(f32::max).unwrap();
        if min <= 0.001 || f64::from(max) / f64::from(min) > 100.0 {
            color.cam_mul[0] = 0.0;
            color.cam_mul[3] = 0.0;
        }
        // LibRaw's standard illuminant fallbacks use tungsten and neutral fluorescent.
        for (destination, source) in [(17, 3), (21, 13)] {
            if color.wb_coeffs[destination][0] == 0 {
                color.wb_coeffs[destination] = color.wb_coeffs[source];
            }
        }
        color.raw_bps = u32::from(if compression.encoding == 3 {
            compression.median_bits
        } else {
            compression.bits
        });
        let precision_max = 1u32
            .checked_shl(color.raw_bps)
            .ok_or(Error::InvalidCrxHeader)?
            - 1;
        if color.maximum == 0 {
            color.maximum = precision_max;
        }
        if color.raw_bps < 14 && canon_color.specular_white > precision_max as i32 {
            let shift = 14 - color.raw_bps;
            color
                .linear_max
                .iter_mut()
                .for_each(|value| *value >>= shift);
            canon_color
                .channel_black
                .iter_mut()
                .for_each(|value| *value >>= shift);
            canon_color.average_black >>= shift;
            canon_color.normal_white >>= shift;
            canon_color.specular_white >>= shift;
        }

        if crop.left == 0 && crop.top == 0 && u32::from(crop.width) < u32::from(raw_width) * 4 / 5 {
            crop = InsetCrop::default();
        }
        if let Some([left, top, right, bottom]) = canon_sensor.default_crop {
            if raw_aspect == 0 {
                crop = InsetCrop {
                    left,
                    top,
                    width: right.wrapping_sub(left).wrapping_add(1),
                    height: bottom.wrapping_sub(top).wrapping_add(1),
                };
            } else {
                crop.left = crop.left.wrapping_add(left);
                crop.top = crop.top.wrapping_add(top);
            }
        }
        let inset = aspect_inset(crop, raw_aspect, raw_width, raw_height);
        let xmp = metadata.xmp;
        Ok(Self {
            idata: Identification {
                guard: [0; 4],
                make: "Canon",
                normalized_make: "Canon",
                normalized_model: model.clone(),
                model,
                model_storage,
                software,
                maker_index: 8,
                raw_count: media.raw_count,
                dng_version: 0,
                is_foveon: 0,
                colors: 3,
                filters: geometry.filters,
                xtrans: [[0; 6]; 6],
                xtrans_abs: [[0; 6]; 6],
                cdesc: *b"RGBG\0",
                xmplen: xmp.map_or(0, |payload| payload.len() as u32 + 1),
                xmp,
            },
            sizes: Sizes {
                bayer: geometry,
                iwidth: geometry.width,
                iheight: geometry.height,
                pixel_aspect: 1.0,
                flip,
                raw_aspect,
                inset_crops: [crop, inset],
                mask,
            },
            color,
            canon_color,
            canon_sensor,
            canon_settings,
            lens,
            shootinginfo,
            other,
            metadata,
            media,
            shot_select,
        })
    }

    pub fn unpack(&self, workers: usize) -> Result<UnpackedCr3<'a>, Error> {
        if self.shot_select >= self.idata.raw_count {
            return Err(Error::NonexistentImage);
        }
        let mosaic = self.media.unpack(workers)?;
        let mut sizes = self.sizes;
        sizes.bayer.pitch_bytes = u32::from(sizes.bayer.raw_width) * 2;
        let mut color = self.color.clone();
        color.maximum = u32::from(mosaic.maximum);
        masked_pixels(&mut sizes, &mut color, &mosaic);
        let minimum = color.cblack.into_iter().min().unwrap();
        color.cblack.iter_mut().for_each(|value| *value -= minimum);
        color.black += minimum;
        Ok(UnpackedCr3 {
            idata: self.idata.clone(),
            sizes,
            color,
            mosaic,
        })
    }
}

fn read_identification_line(file: &[u8], tag_data: &[u8], storage: &mut [u8; 64]) {
    // LibRaw calls getline at the value offset, through NUL bytes up to newline or 63 bytes.
    let Some(offset) = (tag_data.as_ptr() as usize).checked_sub(file.as_ptr() as usize) else {
        return;
    };
    let Some(tail) = file.get(offset..) else {
        return;
    };
    let bytes = &tail[..tail.len().min(63)];
    let len = bytes
        .iter()
        .position(|&byte| byte == b'\n')
        .unwrap_or(bytes.len());
    storage[..len].copy_from_slice(&bytes[..len]);
    storage[len] = 0;
}

fn aspect_inset(crop: InsetCrop, aspect: u16, raw_width: u16, raw_height: u16) -> InsetCrop {
    if !(99..=10000).contains(&aspect)
        || crop.width == 0
        || crop.height == 0
        || u32::from(crop.left) + u32::from(crop.width) > u32::from(raw_width)
        || u32::from(crop.top) + u32::from(crop.height) > u32::from(raw_height)
    {
        return InsetCrop::default();
    }
    let original = f32::from(crop.width) / f32::from(crop.height);
    let requested = f32::from(aspect) / 1000.0;
    if (0.98..=1.02).contains(&f64::from(original / requested)) {
        return InsetCrop::default();
    }
    if requested > original {
        let height = (f32::from(crop.width) / requested) as u16;
        InsetCrop {
            top: crop.top + (crop.height - height) / 2,
            height,
            ..crop
        }
    } else {
        let width = (f32::from(crop.height) * requested) as u16;
        InsetCrop {
            left: crop.left + (crop.width - width) / 2,
            width,
            ..crop
        }
    }
}

fn masked_pixels(sizes: &mut Sizes, color: &mut Color, mosaic: &Mosaic) {
    let g = sizes.bayer;
    let mask = &mut sizes.mask;
    if mask[0][3] <= 0 {
        mask[1][1] += 2;
        mask[0][1] = mask[1][1];
        mask[0][3] += i32::from(g.left_margin) - 2;
        mask[1][1] += i32::from(g.left_margin) + i32::from(g.width);
        mask[1][3] += i32::from(g.raw_width);
        for entry in &mut mask[..2] {
            entry[0] = i32::from(g.top_margin);
            entry[2] = i32::from(g.top_margin) + i32::from(g.height);
        }
    }
    let mut zero = 0;
    for &[top, left, bottom, right] in mask.iter() {
        for row in top.max(0)..bottom.min(i32::from(g.raw_height)) {
            for column in left.max(0)..right.min(i32::from(g.raw_width)) {
                let bit = (((row & 7) << 1) | (column & 1)) << 1;
                let channel = ((g.filters >> bit) & 3) as usize;
                let val = mosaic.pixels[row as usize * mosaic.width + column as usize];
                color.black_stat[channel] = color.black_stat[channel].wrapping_add(u32::from(val));
                color.black_stat[4 + channel] += 1;
                zero += u32::from(val == 0);
            }
        }
    }
    if zero < color.black_stat[4] && color.black_stat[5..].iter().all(|&count| count != 0) {
        color.black = 0;
        for channel in 0..4 {
            color.cblack[channel] = color.black_stat[channel] / color.black_stat[4 + channel];
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Raw2ImageOptions {
    pub user_flip: Option<i32>,
    pub half_size: bool,
    pub threshold: f32,
    pub aberration: [f64; 4],
}

impl Default for Raw2ImageOptions {
    fn default() -> Self {
        Self {
            user_flip: None,
            half_size: false,
            threshold: 0.0,
            aberration: [1.0; 4],
        }
    }
}

impl Raw2ImageOptions {
    fn prepare(self, mut sizes: Sizes) -> (Sizes, bool) {
        sizes.flip = self
            .user_flip
            .filter(|&flip| flip >= 0)
            .unwrap_or(sizes.flip);
        sizes.flip = match (i64::from(sizes.flip) + 3600) % 360 {
            270 => 5,
            180 => 3,
            90 => 6,
            _ => sizes.flip,
        };
        let aberration = self.aberration.map(|value| {
            if value < 0.001 || value > 1000.0 {
                1.0
            } else {
                value
            }
        });
        let shrink =
            self.half_size || self.threshold != 0.0 || aberration[0] != 1.0 || aberration[2] != 1.0;
        let shift = u32::from(shrink);
        sizes.iwidth = ((u32::from(sizes.bayer.width) + shift) >> shift) as u16;
        sizes.iheight = ((u32::from(sizes.bayer.height) + shift) >> shift) as u16;
        (sizes, shrink)
    }
}

impl UnpackedCr3<'_> {
    /// Match darktable's 3-color correction of LibRaw's split-green CFA.
    pub fn darktable_filters(&self) -> u32 {
        let filters = self.sizes.bayer.filters;
        filters & !((filters & 0x5555_5555) << 1)
    }

    /// Return the updated sizes and four-channel bitmap in sensor orientation.
    pub fn raw2image(
        &self,
        options: Raw2ImageOptions,
        workers: usize,
    ) -> Result<(Sizes, Image), Error> {
        let (sizes, shrink) = options.prepare(self.sizes);
        let image = raw2image::copy_bayer(&self.mosaic.pixels, sizes.bayer, shrink, workers)?;
        Ok((sizes, image))
    }

    /// Process half-size, black-subtracted camera-space pixels with auto scale disabled.
    /// The output stays in sensor orientation and includes LibRaw's RGB histogram.
    pub fn process_half_size_camera_space(
        &self,
        workers: usize,
    ) -> Result<(Image, RgbHistogram), Error> {
        self.process_pixels(true, false, Demosaic::Ahd, workers)
    }

    /// Process full-size camera-space pixels using AHD with auto scale disabled.
    pub fn process_ahd_camera_space(&self, workers: usize) -> Result<(Image, RgbHistogram), Error> {
        self.process_pixels(false, false, Demosaic::Ahd, workers)
    }

    /// Run the default CR3 pixel processing path through linear sRGB and its histogram.
    pub fn process_srgb(&self, workers: usize) -> Result<(Image, RgbHistogram), Error> {
        self.process_pixels(false, true, Demosaic::Ahd, workers)
    }

    /// Process full-size linear sRGB using DCB (quality 4).
    pub fn process_srgb_dcb(
        &self,
        iterations: usize,
        enhance: bool,
        workers: usize,
    ) -> Result<(Image, RgbHistogram), Error> {
        self.process_pixels(
            false,
            true,
            Demosaic::Dcb {
                iterations,
                enhance,
            },
            workers,
        )
    }

    /// Process full-size linear sRGB using DHT (quality 11).
    pub fn process_srgb_dht(&self, workers: usize) -> Result<(Image, RgbHistogram), Error> {
        self.process_pixels(false, true, Demosaic::Dht, workers)
    }

    /// Process full-size linear sRGB using AAHD (quality 12).
    pub fn process_srgb_aahd(&self, workers: usize) -> Result<(Image, RgbHistogram), Error> {
        self.process_pixels(false, true, Demosaic::Aahd, workers)
    }

    fn process_pixels(
        &self,
        half_size: bool,
        srgb: bool,
        demosaic: Demosaic,
        workers: usize,
    ) -> Result<(Image, RgbHistogram), Error> {
        if self.idata.colors != 3 {
            return Err(Error::UnsupportedFormat);
        }
        let black = self
            .color
            .cblack
            .map(|value| value.wrapping_add(self.color.black) as u16);
        let geometry = self.sizes.bayer;
        let (mut image, measured) = if srgb {
            raw2image::copy_bayer_subtract_black::<true>(
                &self.mosaic.pixels,
                geometry,
                half_size,
                black,
                workers,
            )?
        } else {
            raw2image::copy_bayer_subtract_black::<false>(
                &self.mosaic.pixels,
                geometry,
                half_size,
                black,
                workers,
            )?
        };
        if srgb {
            let common_black = self
                .color
                .black
                .wrapping_add(self.color.cblack.into_iter().min().unwrap());
            let mut maximum = self.color.maximum.wrapping_sub(common_black);
            let measured = u32::from(measured);
            if measured < maximum && measured as f32 > maximum as f32 * 0.75 {
                maximum = measured;
            }
            let gains = default_scale_gains(self.color.pre_mul, maximum);
            scale_without_black(&mut image.pixels, gains, workers);
        }
        let mut cfa = BayerCfa {
            filters: geometry.filters,
            colors: self.idata.colors as usize,
        };
        let mixed = pre_interpolate_bayer(
            &mut image,
            &mut cfa,
            BayerPreparation {
                active_width: usize::from(geometry.width),
                active_height: usize::from(geometry.height),
                shrink: half_size,
                half_size,
                four_color_rgb: false,
            },
        )?;
        if !half_size {
            match demosaic {
                Demosaic::Ahd => ahd_bayer(&mut image, cfa, self.color.rgb_cam, workers)?,
                Demosaic::Dcb {
                    iterations,
                    enhance: true,
                } => dcb_bayer_enhanced(&mut image, cfa, iterations)?,
                Demosaic::Dcb {
                    iterations,
                    enhance: false,
                } => dcb_bayer(&mut image, cfa, iterations)?,
                Demosaic::Dht => dht_bayer(&mut image, cfa)?,
                Demosaic::Aahd => aahd_bayer(&mut image, cfa, self.color.rgb_cam)?,
            }
        }
        if mixed {
            mix_green(&mut image, &mut cfa.colors)?;
        }
        let mut raw_color = !srgb || self.color.cam_xyz.iter().flatten().all(|&x| x == 0.);
        let histogram = convert_to_rgb_with_workers(
            &mut image,
            &mut cfa.colors,
            self.color.rgb_cam,
            i32::from(srgb),
            &mut raw_color,
            workers,
        )?;
        if srgb {
            stretch(&mut image, self.sizes.pixel_aspect, cfa.colors)?;
        }
        Ok((image, histogram))
    }
}

enum Demosaic {
    Ahd,
    Dcb { iterations: usize, enhance: bool },
    Dht,
    Aahd,
}
