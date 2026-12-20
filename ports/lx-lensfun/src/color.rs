// Port of Lensfun mod-color.cpp, mod-color-sse.cpp, and mod-color-sse2.cpp.
// Copyright (C) 2007 by Andrew Zabolotny
// Copyright (C) 2014 by Roman Lebedev
// SPDX-License-Identifier: LGPL-3.0-only

use std::{error::Error, fmt};

use crate::text::insert_sorted;
use crate::{Coord, OutputTooShort, VignettingCalibration, VignettingModel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum PixelFormat {
    U8,
    U16,
    U32,
    F32,
    F64,
}

pub enum PixelsMut<'a> {
    U8(&'a mut [u8]),
    U16(&'a mut [u16]),
    U32(&'a mut [u32]),
    F32(&'a mut [f32]),
    F64(&'a mut [f64]),
}

impl PixelsMut<'_> {
    pub fn format(&self) -> PixelFormat {
        match self {
            Self::U8(_) => PixelFormat::U8,
            Self::U16(_) => PixelFormat::U16,
            Self::U32(_) => PixelFormat::U32,
            Self::F32(_) => PixelFormat::F32,
            Self::F64(_) => PixelFormat::F64,
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::U8(s) => s.len(),
            Self::U16(s) => s.len(),
            Self::U32(s) => s.len(),
            Self::F32(s) => s.len(),
            Self::F64(s) => s.len(),
        }
    }

    fn row(&mut self, start: usize, len: usize) -> PixelsMut<'_> {
        let range = start..start + len;
        match self {
            Self::U8(s) => PixelsMut::U8(&mut s[range]),
            Self::U16(s) => PixelsMut::U16(&mut s[range]),
            Self::U32(s) => PixelsMut::U32(&mut s[range]),
            Self::F32(s) => PixelsMut::F32(&mut s[range]),
            Self::F64(s) => PixelsMut::F64(&mut s[range]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ComponentRole {
    End,
    Next,
    Unknown,
    Intensity,
    Red,
    Green,
    Blue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComponentRoles(u32);

impl ComponentRoles {
    pub const fn new<const N: usize>(roles: [ComponentRole; N]) -> Self {
        assert!(N <= 8, "Lensfun encodes up to eight component roles");
        let mut bits = 0;
        let mut i = 0;
        while i < N {
            bits |= (roles[i] as u32) << (4 * i);
            i += 1;
        }
        Self(bits)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    fn four_components(self) -> bool {
        let bits = self.0;
        (bits >> 16) == 0 && (0..4).all(|index| ((bits >> (4 * index)) & 15) > 1)
    }

    fn row_len(self, width: usize) -> Option<usize> {
        // A packed pattern repeats after all roles have been consumed. Use one
        // pass over the pattern to count its components and logical pixels.
        let mut remaining = self.0;
        let mut groups = [0usize; 8];
        let mut group = 0;
        while remaining != 0 {
            match remaining & 15 {
                0 => {
                    // END with any higher bits is terminal.
                    return groups[..=group]
                        .iter()
                        .take(width)
                        .try_fold(0usize, |sum, count| sum.checked_add(*count));
                }
                1 => {
                    group += 1;
                    remaining >>= 4;
                    if remaining == 0 {
                        break;
                    }
                }
                _ => {
                    groups[group] += 1;
                    remaining >>= 4;
                    if remaining == 0 {
                        group += 1;
                    }
                }
            }
        }
        if group == 0 {
            return Some(0);
        }
        let per_cycle = groups[..group].iter().sum::<usize>();
        let partial = groups[..width % group].iter().sum::<usize>();
        (width / group).checked_mul(per_cycle)?.checked_add(partial)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorError {
    OutputTooShort,
    PixelFormatMismatch,
}

impl From<OutputTooShort> for ColorError {
    fn from(_: OutputTooShort) -> Self {
        Self::OutputTooShort
    }
}

impl fmt::Display for ColorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutputTooShort => OutputTooShort.fmt(f),
            Self::PixelFormatMismatch => {
                f.write_str("pixel format differs from the registered vignetting callback")
            }
        }
    }
}

impl Error for ColorError {}

type ColorCallback = dyn Fn(Coord, &mut PixelsMut<'_>, ComponentRoles, usize) + Send + Sync;

struct ColorStage {
    priority: i32,
    format: Option<PixelFormat>,
    callback: Box<ColorCallback>,
}

#[derive(Default)]
pub(crate) struct ColorStages(Vec<ColorStage>);

impl ColorStages {
    pub(crate) fn add_callback(
        &mut self,
        priority: i32,
        callback: impl Fn(Coord, &mut PixelsMut<'_>, ComponentRoles, usize) + Send + Sync + 'static,
    ) {
        self.add(ColorStage {
            priority,
            format: None,
            callback: Box::new(callback),
        });
    }

    fn add(&mut self, stage: ColorStage) {
        insert_sorted(&mut self.0, stage, |a, b| a.priority.cmp(&b.priority));
    }

    pub(crate) fn add_vignetting(
        &mut self,
        calibration: VignettingCalibration,
        format: PixelFormat,
        reverse: bool,
        step: f32,
        aspect: f32,
    ) -> bool {
        if calibration.model != VignettingModel::Pa {
            return false;
        }
        let model = Vignetting {
            terms: calibration.terms,
            step,
            aspect,
            reverse,
        };
        self.add(ColorStage {
            priority: if reverse { 250 } else { 750 },
            format: Some(format),
            callback: Box::new(move |origin, pixels, roles, count| {
                model.apply(origin, pixels, roles, count)
            }),
        });
        true
    }

    pub(crate) fn apply(
        &self,
        mut pixels: PixelsMut<'_>,
        origin: Coord,
        [width, height]: [usize; 2],
        roles: ComponentRoles,
        row_stride: usize,
        step: f64,
    ) -> Result<bool, ColorError> {
        if self.0.is_empty() || height == 0 {
            return Ok(false);
        }
        if self
            .0
            .iter()
            .any(|stage| stage.format.is_some_and(|format| format != pixels.format()))
        {
            return Err(ColorError::PixelFormatMismatch);
        }
        let row_len = roles.row_len(width).ok_or(OutputTooShort)?;
        let required = (height - 1)
            .checked_mul(row_stride)
            .and_then(|last| last.checked_add(row_len))
            .ok_or(OutputTooShort)?;
        if pixels.len() < required {
            return Err(ColorError::OutputTooShort);
        }

        let [x, mut y] = origin;
        for row in 0..height {
            let mut output = pixels.row(row * row_stride, row_len);
            for stage in &self.0 {
                (stage.callback)([x, y], &mut output, roles, width);
            }
            y = (f64::from(y) + step) as f32;
        }
        Ok(true)
    }
}

struct Vignetting {
    terms: [f32; 3],
    step: f32,
    aspect: f32,
    reverse: bool,
}

impl Vignetting {
    fn apply(
        &self,
        origin: Coord,
        pixels: &mut PixelsMut<'_>,
        roles: ComponentRoles,
        count: usize,
    ) {
        let accelerated = !self.reverse && roles.four_components();
        match pixels {
            PixelsMut::U8(pixels) => self.scalar(origin, pixels, roles, count),
            PixelsMut::U32(pixels) => self.scalar(origin, pixels, roles, count),
            PixelsMut::F64(pixels) => self.scalar(origin, pixels, roles, count),
            PixelsMut::F32(pixels) => {
                if accelerated && pixels.as_ptr().addr() & 15 == 0 && crate::modifier_sse::has_sse()
                {
                    self.f32_sse_arithmetic(origin, pixels, count);
                } else {
                    self.scalar(origin, pixels, roles, count);
                }
            }
            PixelsMut::U16(pixels) => {
                if accelerated
                    && pixels.as_ptr().addr() & 15 == 0
                    && crate::modifier_sse::has_sse2()
                {
                    let prefix = self.u16_sse2_arithmetic(origin, pixels, count);
                    let shifted = origin.map(|value| value + prefix as f32);
                    self.scalar(shifted, &mut pixels[prefix * 4..], roles, count - prefix);
                } else {
                    self.scalar(origin, pixels, roles, count);
                }
            }
        }
    }

    fn scalar<T: Pixel>(
        &self,
        origin: Coord,
        pixels: &mut [T],
        roles: ComponentRoles,
        count: usize,
    ) {
        let [mut x, y] = origin.map(|value| value * self.aspect);
        let mut r2 = x * x + y * y;
        let d1 = 2.0 * self.step;
        let d2 = self.step * self.step;
        let [a, b, c] = self.terms;
        let mut remaining = 0;
        let mut index = 0;
        for _ in 0..count {
            let r4 = r2 * r2;
            let r6 = r4 * r2;
            let falloff = (1.0 + f64::from(a * r2) + f64::from(b * r4) + f64::from(c * r6)) as f32;
            let factor = if self.reverse { falloff } else { 1.0 / falloff };
            if remaining == 0 {
                remaining = roles.bits();
            }
            loop {
                match remaining & 15 {
                    0 => break,
                    1 => {
                        remaining >>= 4;
                        break;
                    }
                    2 => {}
                    _ => pixels[index].multiply(factor),
                }
                remaining >>= 4;
                index += 1;
            }
            r2 += d1 * x + d2;
            x += self.step;
        }
    }

    fn f32_sse_arithmetic(&self, origin: Coord, pixels: &mut [f32], count: usize) {
        let [mut x, y] = origin.map(|value| value * self.aspect);
        let mut r2 = x * x + y * y;
        let [a, b, c] = self.terms;
        let d1 = 2.0 * self.step;
        let d2 = self.step * self.step;
        for rgba in pixels[..count * 4].as_chunks_mut::<4>().0 {
            let r4 = r2 * r2;
            let r6 = r4 * r2;
            let falloff = ((1.0 + a * r2) + r4 * b) + r6 * c;
            for sample in rgba {
                let value = *sample / falloff;
                *sample = if value > 0.0 { value } else { 0.0 };
            }
            r2 = (d2 + r2) + d1 * x;
            x += self.step;
        }
    }

    fn u16_sse2_arithmetic(&self, origin: Coord, pixels: &mut [u16], count: usize) -> usize {
        let [mut x, y] = origin.map(|value| value * self.aspect);
        let y2 = y * y;
        let mut base_x = x;
        let mut r2: [f32; 4] = std::array::from_fn(|_| {
            let value = x * x + y2;
            x += self.step;
            value
        });
        let [a, b, c] = self.terms;
        let d1 = 8.0 * self.step;
        let add_four = 16.0 * self.step * self.step;
        let step = 4.0 * self.step;
        let prefix = count / 4 * 4;
        for group in pixels[..prefix * 4].as_chunks_mut::<16>().0 {
            let factors = r2.map(|r2| {
                let r4 = r2 * r2;
                let r6 = r4 * r2;
                ((1.0 + a * r2) + r4 * b) + r6 * c
            });
            let fractions = crate::modifier_sse::reciprocals(factors).map(|c| {
                truncate_i32(c * 1024.0).clamp(i16::MIN as i32, i16::MAX as i32) as i16 as u16
            });
            for (rgba, fraction) in group.as_chunks_mut::<4>().0.iter_mut().zip(fractions) {
                for pixel in rgba {
                    let value = i32::from(*pixel)
                        .wrapping_mul(i32::from(fraction))
                        .wrapping_add(512)
                        >> 10;
                    *pixel = value.clamp(0, 65535) as u16;
                }
            }
            r2 = r2.map(|r| (add_four + r) + d1 * base_x);
            base_x += step;
        }
        prefix
    }
}

trait Pixel {
    fn multiply(&mut self, factor: f32);
}

fn truncate_i32(value: f32) -> i32 {
    if (-2147483648.0..2147483648.0).contains(&value) {
        value as i32
    } else {
        i32::MIN
    }
}

impl Pixel for u8 {
    fn multiply(&mut self, factor: f32) {
        let multiplier = truncate_i32(factor * 4096.0).min(2047 << 12);
        *self = ((i32::from(*self).wrapping_mul(multiplier).wrapping_add(2048) >> 12).clamp(0, 255))
            as u8;
    }
}

impl Pixel for u16 {
    fn multiply(&mut self, factor: f32) {
        let multiplier = truncate_i32(factor * 1024.0).min(31 << 10);
        *self = ((i32::from(*self).wrapping_mul(multiplier).wrapping_add(512) >> 10)
            .clamp(0, 65535)) as u16;
    }
}

impl Pixel for u32 {
    fn multiply(&mut self, factor: f32) {
        *self = (f64::from(*self) * f64::from(factor)) as u32;
    }
}

// Compare the encoding so optimization cannot fold a negative zero into the
// lower bound. Lensfun clamps strictly negative values and preserves -0.
fn clamp_color(value: f64) -> f64 {
    let bits = value.to_bits();
    if bits > (-0.0_f64).to_bits() && bits <= f64::NEG_INFINITY.to_bits() {
        0.0
    } else {
        value
    }
}

impl Pixel for f32 {
    fn multiply(&mut self, factor: f32) {
        let value = f64::from(*self) * f64::from(factor);
        *self = clamp_color(value) as f32;
    }
}

impl Pixel for f64 {
    fn multiply(&mut self, factor: f32) {
        let value = *self * f64::from(factor);
        *self = clamp_color(value);
    }
}
