// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/tiff.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::tiff::{Order, TiffDirectory};
use crate::Error::{self, InvalidRawImage};

#[derive(Clone, Debug, PartialEq)]
pub struct PanasonicMakerNotes {
    pub compression: u16,
    pub black_level_dim: u16,
    pub black_level: [f32; 8],
    pub multishot: u32,
    pub gamma: f32,
    pub high_iso_multiplier: [i32; 3],
    pub focus_step_near: i16,
    pub focus_step_count: i16,
    pub zoom_position: u32,
    pub lens_manufacturer: u32,
    /// Lens identifier supplied by the CameraIFD, when present.
    pub lens_id: Option<u64>,
}

impl Default for PanasonicMakerNotes {
    fn default() -> Self {
        Self {
            compression: 0,
            black_level_dim: 0,
            black_level: [0.; 8],
            multishot: 0,
            gamma: 0.,
            high_iso_multiplier: [0; 3],
            focus_step_near: 0,
            focus_step_count: 0,
            zoom_position: 0,
            lens_manufacturer: u32::MAX,
            lens_id: None,
        }
    }
}

impl PanasonicMakerNotes {
    pub fn read(data: &[u8]) -> Result<Self, Error> {
        let (order, offset) = TiffDirectory::header_with_magic(data, 0x55)?;
        let directory = TiffDirectory::at(data, order, offset)?.0;
        let mut notes = Self::default();
        let mut precision = 0;
        let mut encoding = 0;
        for tag in directory.tags() {
            let tag = tag?;
            match tag.id {
                0x000a => precision = tag.word(0).ok_or(InvalidRawImage)?.clamp(8, 16),
                0x000b => notes.compression = tag.word(0).ok_or(InvalidRawImage)?,
                0x0018..=0x001a => {
                    notes.high_iso_multiplier[usize::from(tag.id - 0x18)] =
                        i32::from(tag.word(0).ok_or(InvalidRawImage)?);
                }
                0x002d => encoding = tag.word(0).ok_or(InvalidRawImage)?,
                0x011c => {
                    let n = f32::from(tag.word(0).ok_or(InvalidRawImage)?);
                    let base = if n >= 1024. {
                        1024.
                    } else if n >= 256. {
                        256.
                    } else {
                        100.
                    };
                    notes.gamma = n / base;
                }
                0x0120 => {
                    let base = tag
                        .offset
                        .and_then(|offset| data.get(offset..))
                        .unwrap_or(tag.bytes);
                    notes.read_camera_ifd(base, encoding, precision)?;
                }
                0x0121 => notes.multishot = tag.long(0).ok_or(InvalidRawImage)?,
                _ => {}
            }
        }
        Ok(notes)
    }

    fn read_camera_ifd(&mut self, data: &[u8], encoding: u16, precision: u16) -> Result<(), Error> {
        let order = match data.get(..2) {
            Some(b"II") => Order::Little,
            Some(b"MM") => Order::Big,
            _ => return Err(InvalidRawImage),
        };
        let header = data.first_chunk::<8>().ok_or(InvalidRawImage)?;
        let first = order.u32(&header[4..]) as usize;
        let mut l_mount = false;
        for tag in TiffDirectory::at(data, order, first)?.0.tags() {
            let tag = tag?;
            match tag.id {
                0x1001 if self.multishot == 0 => {
                    let value = tag.long(0).ok_or(InvalidRawImage)?;
                    if value != 0 {
                        self.multishot = value.wrapping_add(65535);
                    }
                }
                0x1100 => self.focus_step_near = tag.word(0).ok_or(InvalidRawImage)? as i16,
                0x1101 => self.focus_step_count = tag.word(0).ok_or(InvalidRawImage)? as i16,
                0x1105 => self.zoom_position = tag.long(0).ok_or(InvalidRawImage)?,
                0x1201 if tag.kind == 3 => {
                    self.lens_manufacturer = u32::from(*tag.bytes.first().ok_or(InvalidRawImage)?);
                }
                0x1201 if tag.kind == 258 => {
                    self.lens_manufacturer = tag.long(0).ok_or(InvalidRawImage)?;
                    l_mount |= self.lens_manufacturer >= 257;
                }
                0x1202 if l_mount => {
                    let code = tag.word(0).ok_or(InvalidRawImage)?;
                    if code != 0 {
                        self.lens_id = Some(u64::from(code));
                    }
                }
                0x1202 if !matches!(self.lens_manufacturer, 0xff | u32::MAX) => {
                    let code = tag.bytes.first_chunk::<2>().ok_or(InvalidRawImage)?;
                    let code = u16::from_be_bytes(*code);
                    if code != 0 {
                        self.lens_id =
                            Some(u64::from((self.lens_manufacturer << 16) + u32::from(code)));
                    }
                }
                0x2009 if matches!(encoding, 4 | 5) => {
                    self.black_level_dim = tag.count as u16;
                    let divisor = 2f32.powi(14 - i32::from(precision));
                    for i in 0..tag.count.min(8) {
                        self.black_level[i ^ 3] =
                            f32::from(tag.word(i).ok_or(InvalidRawImage)?) / divisor;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}
