//! Stored form snapshots and the current darktable blend record.

use crate::{BLEND_SIZE, HistoryError, Instance, Result};

/// A complete form record as it appears in a sidecar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredForm {
    pub id: i32,
    pub kind: u32,
    pub name: String,
    pub version: i32,
    pub point_count: usize,
    pub points: Vec<u8>,
    pub source: [u8; 8],
}

/// The mask list recorded with an imported history row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskSnapshot {
    pub row: usize,
    pub forms: Vec<StoredForm>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlendParams {
    pub mask_mode: u32,
    pub space: i32,
    pub mode: u32,
    pub parameter: f32,
    pub opacity: f32,
    pub combine: u32,
    pub form_id: i32,
    pub channel_flags: u32,
    pub feather_radius: f32,
    pub feather_guide: u32,
    pub blur_radius: f32,
    pub contrast: f32,
    pub brightness: f32,
    pub details: f32,
    pub feather_version: u32,
    pub ranges: [[f32; 4]; 16],
    pub boosts: [f32; 16],
    pub raster_source: Option<Instance>,
    pub raster_id: i32,
    pub raster_invert: bool,
}

impl BlendParams {
    pub const UNIFORM: u32 = 1;
    pub const DRAWN: u32 = 2;
    pub const PARAMETRIC: u32 = 4;
    pub const RASTER: u32 = 8;
    pub const INVERT: u32 = 1;
    pub const INCLUSIVE: u32 = 2;
    pub const DRAWN_INVERT: u32 = 4;

    /// Encode this record using the current darktable sidecar ABI.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut bytes = vec![0; BLEND_SIZE];
        let mut write = |offset, value: u32| {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        for (offset, value) in [
            (0, self.mask_mode), (4, self.space as u32), (8, self.mode),
            (12, self.parameter.to_bits()), (16, self.opacity.to_bits()),
            (20, self.combine), (24, self.form_id as u32), (28, self.channel_flags),
            (32, self.feather_radius.to_bits()), (36, self.feather_guide),
            (40, self.blur_radius.to_bits()), (44, self.contrast.to_bits()),
            (48, self.brightness.to_bits()), (52, self.details.to_bits()),
            (56, self.feather_version), (412, self.raster_id as u32),
            (416, u32::from(self.raster_invert)),
        ] {
            write(offset, value);
        }
        for (channel, (range, boost)) in self.ranges.iter().zip(self.boosts).enumerate() {
            for (index, value) in range.iter().enumerate() {
                write(68 + 16 * channel + 4 * index, value.to_bits());
            }
            write(324 + 4 * channel, boost.to_bits());
        }
        if let Some(source) = &self.raster_source {
            let name = source.operation.as_bytes();
            if name.is_empty() || name.len() > 19 || name.contains(&0) {
                return Err(HistoryError::InvalidBlob);
            }
            write(408, source.priority as u32);
            bytes[388..388 + name.len()].copy_from_slice(name);
        }
        Ok(bytes)
    }

    /// Decode a version-14 record from a resolved history instance.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != BLEND_SIZE {
            return Err(HistoryError::InvalidBlob);
        }
        let word = |offset| <[u8; 4]>::try_from(&bytes[offset..offset + 4]).unwrap();
        let u = |offset| u32::from_le_bytes(word(offset));
        let i = |offset| i32::from_le_bytes(word(offset));
        let f = |offset| f32::from_le_bytes(word(offset));
        let source = &bytes[388..408];
        let source = &source[..source.iter().position(|&v| v == 0).unwrap_or(source.len())];
        let raster_source = if u(0) & Self::RASTER == 0 || source.is_empty() {
            None
        } else {
            let operation = std::str::from_utf8(source).map_err(|_| HistoryError::InvalidBlob)?;
            Some(Instance::new(operation, i(408)))
        };
        Ok(Self {
            mask_mode: u(0),
            space: i(4),
            mode: u(8),
            parameter: f(12),
            opacity: f(16),
            combine: u(20),
            form_id: i(24),
            channel_flags: u(28),
            feather_radius: f(32),
            feather_guide: u(36),
            blur_radius: f(40),
            contrast: f(44),
            brightness: f(48),
            details: f(52),
            feather_version: u(56),
            ranges: std::array::from_fn(|c| std::array::from_fn(|j| f(68 + 16 * c + 4 * j))),
            boosts: std::array::from_fn(|c| f(324 + 4 * c)),
            raster_source,
            raster_id: i(412),
            raster_invert: i(416) != 0,
        })
    }
}
