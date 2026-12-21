// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's x3f_parse_process.cpp and normalize_model.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum LensMount {
    #[default]
    Unknown = 0,
    /// Historical value written directly by the X3F property parser.
    LegacyX3f = 22,
    SigmaX3f = 39,
    FixedLens = 43,
    InterchangeableUnknown = 44,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum CameraFormat {
    #[default]
    Unknown = 0,
    Apsc = 1,
    SigmaApsc = 17,
    SigmaMerrill = 18,
    SigmaApsh = 19,
}

/// The native X3F property-list fields and LibRaw's Sigma body/lens classification.
#[derive(Debug)]
pub struct X3fMetadata {
    pub iso_speed: f32,
    pub shutter: f32,
    pub aperture: f32,
    pub focal_length: f32,
    pub focal_length_in_35mm_format: f32,
    pub timestamp: i64,
    pub sensor_temperature: f32,
    pub body_serial: Vec<u8>,
    pub white_balance_description: Vec<u8>,
    pub lens_id: u64,
    pub camera_mount: LensMount,
    pub camera_format: CameraFormat,
    pub lens_mount: LensMount,
    pub lens_format: CameraFormat,
    pub minimum_focal_length: f32,
    pub maximum_focal_length: f32,
    pub maximum_aperture_at_current_focal_length: f32,
    pub minimum_aperture_at_current_focal_length: f32,
}

impl X3fMetadata {
    pub(super) fn read(properties: &[(String, String)], make: &str, model: &str) -> Self {
        let model_prefix = if make.eq_ignore_ascii_case("Sigma") {
            model.as_bytes().get(..2).unwrap_or_default()
        } else {
            b""
        };
        let (camera_mount, camera_format) = if model_prefix.eq_ignore_ascii_case(b"SD") {
            let format = if model == "SD1" || model.as_bytes().get(4) == Some(&b'M') {
                CameraFormat::SigmaMerrill
            } else if model.as_bytes().get(11) == Some(&b'H') {
                CameraFormat::SigmaApsh
            } else if model.as_bytes().get(4) == Some(&b'Q') {
                CameraFormat::Apsc
            } else {
                CameraFormat::SigmaApsc
            };
            (LensMount::SigmaX3f, format)
        } else if model_prefix.eq_ignore_ascii_case(b"DP") {
            let format = match model.as_bytes().get(4) {
                Some(b'M') => CameraFormat::SigmaMerrill,
                Some(b'Q') => CameraFormat::Apsc,
                _ => CameraFormat::SigmaApsc,
            };
            (LensMount::FixedLens, format)
        } else {
            (LensMount::Unknown, CameraFormat::Unknown)
        };
        let mut result = Self {
            iso_speed: 0.0,
            shutter: 0.0,
            aperture: 0.0,
            focal_length: 0.0,
            focal_length_in_35mm_format: 0.0,
            timestamp: 0,
            sensor_temperature: -1000.0,
            body_serial: Vec::new(),
            white_balance_description: Vec::new(),
            lens_id: u64::MAX,
            camera_mount,
            camera_format,
            lens_mount: LensMount::Unknown,
            lens_format: CameraFormat::Unknown,
            minimum_focal_length: 0.0,
            maximum_focal_length: 0.0,
            maximum_aperture_at_current_focal_length: 0.0,
            minimum_aperture_at_current_focal_length: 0.0,
        };
        for (name, value) in properties {
            let last = || {
                value
                    .rsplit_once(' ')
                    .map_or(value.as_str(), |(_, suffix)| suffix)
            };
            match name.as_str() {
                "ISO" => result.iso_speed = integer(value, 10) as f32,
                "TIME" => result.timestamp = i64::from(integer(value, 10)),
                "CAMSERIAL" => result.body_serial = text(value, 63),
                "WB_DESC" => result.white_balance_description = text(value, 63),
                "SHUTTER" => result.shutter = reading(value),
                "APERTURE" => result.aperture = reading(value),
                "FLENGTH" => result.focal_length = reading(value),
                "FLEQ35MM" => result.focal_length_in_35mm_format = reading(value),
                "IMAGERTEMP" => result.sensor_temperature = reading(value),
                "LENSARANGE" => {
                    let (mut first, mut last) = (reading(value), reading(last()));
                    if first > last {
                        std::mem::swap(&mut first, &mut last);
                    }
                    result.maximum_aperture_at_current_focal_length = first;
                    result.minimum_aperture_at_current_focal_length = last;
                }
                "LENSFRANGE" => {
                    let (mut first, mut last) = (reading(value), reading(last()));
                    if last + 0.17 < first {
                        std::mem::swap(&mut first, &mut last);
                    }
                    result.minimum_focal_length = first;
                    result.maximum_focal_length = last;
                }
                "LENSMODEL" => {
                    result.lens_id = integer(value, 16) as u64;
                    if result.lens_id != 0 {
                        result.lens_mount = LensMount::LegacyX3f;
                    }
                }
                _ => {}
            }
        }
        if camera_mount == LensMount::FixedLens {
            result.lens_format = camera_format;
        }
        if result.lens_mount == LensMount::Unknown && camera_mount != LensMount::Unknown {
            result.lens_mount =
                if camera_mount != LensMount::FixedLens && result.lens_id == u64::MAX {
                    LensMount::InterchangeableUnknown
                } else {
                    camera_mount
                };
        }
        result
    }
}

fn text(value: &str, limit: usize) -> Vec<u8> {
    value
        .chars()
        .map(|c| c as u8)
        .take_while(|&byte| byte != 0)
        .take(limit)
        .collect()
}

fn reading(value: &str) -> f32 {
    let value = value.trim_start();
    let length = value
        .bytes()
        .take_while(|byte| matches!(byte, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E'))
        .count();
    // atof consumes the longest valid prefix, including when a suffix follows it.
    (1..=length)
        .rev()
        .find_map(|end| value[..end].parse::<f64>().ok())
        .unwrap_or(0.0) as f32
}

fn integer(value: &str, radix: u32) -> i32 {
    let value = value.trim_start();
    let negative = value.starts_with('-');
    let value = value.strip_prefix(['-', '+']).unwrap_or(value);
    let value = if radix == 16 {
        value
            .strip_prefix("0x")
            .or_else(|| value.strip_prefix("0X"))
            .unwrap_or(value)
    } else {
        value
    };
    value
        .chars()
        .map_while(|digit| digit.to_digit(radix))
        .fold(0i32, |value, digit| {
            let digit = digit as i32;
            let value = value.saturating_mul(radix as i32);
            if negative {
                value.saturating_sub(digit)
            } else {
                value.saturating_add(digit)
            }
        })
}
