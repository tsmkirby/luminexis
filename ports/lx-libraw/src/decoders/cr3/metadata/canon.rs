// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/metadata/canon.cpp and src/metadata/exif_gps.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{ExifExposure, Metadata, TiffDirectory, TiffTag};
use crate::Error;

#[derive(Debug)]
pub struct ShootingInfo {
    pub drive_mode: i16,
    pub focus_mode: i16,
    pub metering_mode: i16,
    pub af_point: i16,
    pub exposure_mode: i16,
    pub exposure_program: i16,
    pub image_stabilization: i16,
    pub body_serial: Vec<u8>,
    pub internal_body_serial: Vec<u8>,
}

impl Default for ShootingInfo {
    fn default() -> Self {
        Self {
            drive_mode: -1,
            focus_mode: -1,
            metering_mode: -1,
            af_point: -1,
            exposure_mode: -1,
            exposure_program: -1,
            image_stabilization: -1,
            body_serial: Vec::new(),
            internal_body_serial: Vec::new(),
        }
    }
}

#[derive(Debug, Default)]
pub struct LensInfo {
    pub make: Vec<u8>,
    pub model: Vec<u8>,
    pub serial: Vec<u8>,
    pub focal_length_35mm: u16,
    /// Minimum focal length, maximum focal length, and maximum apertures at those lengths.
    pub specification: [f32; 4],
    pub exif_max_aperture: f32,
    pub canon_model: Vec<u8>,
    pub canon_id: Option<u16>,
    pub focal_type: i16,
    pub focal_units: u16,
    pub min_focal: f32,
    pub max_focal: f32,
    pub current_focal: f32,
    pub max_aperture: f32,
    pub min_aperture: f32,
    pub current_aperture: f32,
}

#[derive(Debug)]
pub struct CanonSettings {
    pub quality: i16,
    pub record_mode: i16,
    pub sraw_quality: i16,
    pub wb_index: u32,
    pub iso_gain: [i16; 2],
    pub rf_lens_id: i16,
    pub auto_lighting_optimizer: i32,
    pub highlight_tone_priority: i32,
    pub log: i32,
    pub multishot: [u32; 4],
    pub af_micro_adjustment_mode: i32,
    pub af_micro_adjustment: f32,
}

impl Default for CanonSettings {
    fn default() -> Self {
        Self {
            quality: 0,
            record_mode: 0,
            sraw_quality: 0,
            wb_index: 0,
            iso_gain: [0; 2],
            rf_lens_id: 0,
            auto_lighting_optimizer: 3,
            highlight_tone_priority: 0,
            log: 0,
            multishot: [0; 4],
            af_micro_adjustment_mode: 0,
            af_micro_adjustment: 0.0,
        }
    }
}

#[derive(Debug, Default)]
pub struct Other {
    pub exposure: ExifExposure,
    pub shot_order: u32,
    pub description: Vec<u8>,
    pub artist: Vec<u8>,
}

pub(super) fn tiff_text(bytes: &[u8], max: usize) -> &[u8] {
    let prefix = &bytes[..bytes.len().min(max)];
    prefix.split(|&byte| byte == 0).next().unwrap_or_default()
}

fn text(tag: TiffTag<'_>) -> Vec<u8> {
    tiff_text(tag.bytes, 63).to_vec()
}

pub(super) fn read_exif(
    metadata: &Metadata<'_>,
    lens: &mut LensInfo,
    shooting: &mut ShootingInfo,
    other: &mut Other,
) -> Result<(), Error> {
    lens.focal_units = 1;
    other.exposure = metadata.exif_exposure()?;
    let Some(payload) = metadata.exif else {
        return Ok(());
    };
    for tag in TiffDirectory::from_cr3(payload)?.tags() {
        let tag = tag?;
        match tag.id {
            0x9205 => lens.exif_max_aperture = exp2(tag.real(0).unwrap_or_default() as f32 / 2.0),
            0xa405 => lens.focal_length_35mm = tag.word(0).unwrap_or_default(),
            0xa431 => shooting.body_serial = text(tag),
            0xa432 => {
                lens.specification = std::array::from_fn(|i| tag.real(i).unwrap_or_default() as f32)
            }
            0xa433 => lens.make = text(tag),
            0xa434 => lens.model = text(tag),
            0xa435 => lens.serial = text(tag),
            _ => continue,
        }
    }
    for value in [&mut lens.model, &mut lens.serial] {
        if value.starts_with(b"----") {
            value.clear();
        }
    }
    Ok(())
}

impl CanonSettings {
    pub(super) fn read(
        &mut self,
        tag: TiffTag<'_>,
        lens: &mut LensInfo,
        shooting: &mut ShootingInfo,
        other: &mut Other,
    ) {
        let word = |index| tag.word(index).unwrap_or(u16::MAX);
        let short = |index| word(index) as i16;
        let long = |index| tag.long(index).unwrap_or(u32::MAX);
        match tag.id {
            0x0001 => {
                self.quality = short(3);
                self.record_mode = short(9);
                shooting.drive_mode = short(5);
                shooting.focus_mode = short(7);
                shooting.metering_mode = short(17);
                shooting.af_point = short(19);
                shooting.exposure_mode = short(20);
                lens.canon_id = Some(word(22));
                lens.focal_units = word(25);
                let divisor = f32::from(lens.focal_units.max(1));
                lens.max_focal = f32::from(word(23)) / divisor;
                lens.min_focal = f32::from(word(24)) / divisor;
                lens.max_aperture = canon_aperture(word(26));
                lens.min_aperture = canon_aperture(word(27));
                if tag.count >= 36 {
                    shooting.image_stabilization = short(34);
                }
                if tag.count >= 48 {
                    self.sraw_quality = short(46);
                }
            }
            0x0002 => {
                lens.focal_type = short(0);
                lens.current_focal = f32::from(word(1)) / f32::from(lens.focal_units.max(1));
            }
            0x0004 => {
                self.iso_gain = [short(1), short(2)];
                if self.iso_gain[1] != 0x7fff && matches!(other.exposure.iso, 0.0 | 65535.0) {
                    let sum = i32::from(self.iso_gain[0]) + i32::from(self.iso_gain[1]);
                    other.exposure.iso = (100.0 * exp2(sum as f32 / 32.0 - 5.0)).floor();
                }
                if word(5) != u16::MAX && other.exposure.shutter == 0.0 {
                    other.exposure.shutter = exp2(f32::from(short(5)) / -32.0);
                }
                self.wb_index = u32::from(word(7));
                other.shot_order = u32::from(word(9));
                if word(4) != 0x7fff {
                    lens.current_aperture = canon_aperture(word(4));
                }
                if lens.current_aperture < 0.7 {
                    lens.current_aperture = canon_aperture(word(21));
                }
                if other.exposure.aperture == 0.0 {
                    other.exposure.aperture = lens.current_aperture;
                }
            }
            0x0008 => other.shot_order = long(0),
            0x0009 => other.artist = text(tag),
            0x000c => shooting.body_serial = (long(0) as i32).to_string().into_bytes(),
            0x0093 if self.rf_lens_id == 0 => self.rf_lens_id = short(0x3d),
            0x0095 if lens.canon_model.is_empty() => {
                lens.canon_model = text(tag);
                for prefix in ["EF-S", "EF-M", "CN-E", "TS-E", "MP-E", "RF-S", "EF", "RF"] {
                    if lens.canon_model.starts_with(prefix.as_bytes()) {
                        lens.canon_model.insert(prefix.len(), b' ');
                        lens.canon_model.truncate(63);
                        break;
                    }
                }
            }
            0x4013 => {
                self.af_micro_adjustment_mode = long(1) as i32;
                let denominator = long(3) as f32;
                if denominator > 0.001 {
                    self.af_micro_adjustment = long(2) as f32 / denominator;
                }
            }
            0x4018 => {
                let alo = long(2) as i32;
                let htp = long(3) as i32;
                self.auto_lighting_optimizer = if (0..=3).contains(&alo) { alo } else { 3 };
                self.highlight_tone_priority = if (0..=5).contains(&htp) { htp } else { 0 };
            }
            0x4021 => {
                self.multishot[0] = long(0);
                if self.multishot[0] != 0 {
                    self.multishot[1] = long(1);
                    if self.multishot[1] != 0 && tag.count >= 4 {
                        self.multishot[2] = long(2);
                        self.multishot[3] = long(3);
                    }
                }
            }
            0x4026 => self.log = long(11) as i32,
            _ => {}
        }
    }
}

fn exp2(exponent: f32) -> f32 {
    f64::from(exponent).exp2() as f32
}

fn canon_aperture(value: u16) -> f32 {
    if matches!(value, 0xffe0 | 0x7fff) {
        return 0.0;
    }
    exp2(f32::from(value) / 64.0)
}
