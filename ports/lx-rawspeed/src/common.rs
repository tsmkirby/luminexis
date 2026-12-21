// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed common/RawImage.h, RawImage.cpp and ErrorLog.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2016-2025 Roman Lebedev

use std::sync::Mutex;

use crate::adt::{Point, Rational, Rectangle};
use crate::metadata::{BlackArea, ColorFilterArray};
use crate::{Error, ErrorKind, Result};

#[derive(Debug, Default)]
pub struct ErrorLog(Mutex<Vec<String>>);

impl ErrorLog {
    pub fn push(&self, error: impl Into<String>) {
        self.0.lock().unwrap().push(error.into());
    }

    pub fn first_if_at_least(&self, count: usize) -> Option<String> {
        let errors = self.0.lock().unwrap();
        if errors.len() >= count {
            return errors.first().cloned();
        }
        None
    }

    pub fn snapshot(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImageMetadata {
    pub pixel_aspect_ratio: f64,
    pub white_balance: Option<[f32; 4]>,
    pub color_matrix: Vec<Rational<i32>>,
    pub fuji_rotation_pos: u32,
    pub subsampling: Point,
    pub make: String,
    pub model: String,
    pub mode: String,
    pub canonical_make: String,
    pub canonical_model: String,
    pub canonical_alias: String,
    pub canonical_id: String,
    pub iso_speed: i32,
}

impl Default for ImageMetadata {
    fn default() -> Self {
        Self {
            pixel_aspect_ratio: 1.0,
            white_balance: None,
            color_matrix: Vec::new(),
            fuji_rotation_pos: 0,
            subsampling: Point::new(1, 1),
            make: String::new(),
            model: String::new(),
            mode: String::new(),
            canonical_make: String::new(),
            canonical_model: String::new(),
            canonical_alias: String::new(),
            canonical_id: String::new(),
            iso_speed: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawImageType {
    U16,
    F32,
}

impl RawImageType {
    fn bytes_per_component(self) -> usize {
        match self {
            Self::U16 => 2,
            Self::F32 => 4,
        }
    }
}

#[derive(Debug)]
enum Pixels {
    U16(Vec<u16>),
    F32(Vec<f32>),
}

#[derive(Debug)]
pub struct RawImage {
    pub dimensions: Point,
    pub is_cfa: bool,
    pub cfa: ColorFilterArray,
    pub black_level: i32,
    pub black_level_separate: Option<[i32; 4]>,
    pub white_point: Option<i32>,
    pub black_areas: Vec<BlackArea>,
    pub bad_pixel_positions: Vec<u32>,
    pub dither_scale: bool,
    pub metadata: ImageMetadata,
    pub errors: ErrorLog,
    pub lookup: Option<crate::lookup::TableLookup>,
    data_type: RawImageType,
    cpp: usize,
    pitch: usize,
    uncropped_dimensions: Point,
    crop_offset: Point,
    pixels: Option<Pixels>,
    bad_pixel_map: Vec<u8>,
    bad_pixel_map_pitch: usize,
}

impl RawImage {
    pub fn new(data_type: RawImageType) -> Self {
        Self {
            dimensions: Point::default(),
            is_cfa: true,
            cfa: ColorFilterArray::default(),
            black_level: -1,
            black_level_separate: None,
            white_point: None,
            black_areas: Vec::new(),
            bad_pixel_positions: Vec::new(),
            dither_scale: true,
            metadata: ImageMetadata::default(),
            errors: ErrorLog::default(),
            lookup: None,
            data_type,
            cpp: 1,
            pitch: 0,
            uncropped_dimensions: Point::default(),
            crop_offset: Point::default(),
            pixels: None,
            bad_pixel_map: Vec::new(),
            bad_pixel_map_pitch: 0,
        }
    }

    pub fn data_type(&self) -> RawImageType {
        self.data_type
    }
    pub fn cpp(&self) -> usize {
        self.cpp
    }
    pub fn bpp(&self) -> usize {
        self.cpp * self.data_type.bytes_per_component()
    }
    pub fn pitch(&self) -> usize {
        self.pitch
    }
    pub fn padding(&self) -> usize {
        self.pitch - self.uncropped_dimensions.x as usize * self.bpp()
    }
    pub fn uncropped_dimensions(&self) -> Point {
        self.uncropped_dimensions
    }
    pub fn crop_offset(&self) -> Point {
        self.crop_offset
    }
    pub fn is_allocated(&self) -> bool {
        self.pixels.is_some()
    }

    pub fn set_cpp(&mut self, cpp: usize) -> Result<()> {
        if self.is_allocated() {
            return Err(image_error(
                "Attempted to set Components per pixel after data allocation",
            ));
        }
        if cpp > 4 {
            return Err(image_error(
                "Only up to 4 components per pixel is supported",
            ));
        }
        self.cpp = cpp;
        Ok(())
    }

    pub fn create_data(&mut self) -> Result<()> {
        let (pitch, samples) = self.allocation_layout()?;
        let pixels = match self.data_type {
            RawImageType::U16 => Pixels::U16(allocate(samples)?),
            RawImageType::F32 => Pixels::F32(allocate(samples)?),
        };
        self.pixels = Some(pixels);
        self.pitch = pitch;
        self.uncropped_dimensions = self.dimensions;
        Ok(())
    }

    fn allocation_layout(&self) -> Result<(usize, usize)> {
        let dim = self.dimensions;
        if dim.x > 65535 || dim.y > 65535 {
            return Err(image_error("Dimensions too large for allocation."));
        }
        if !dim.has_positive_area() {
            return Err(image_error(
                "Dimension of one sides is less than 1 - cannot allocate image.",
            ));
        }
        if self.cpp == 0 {
            return Err(image_error(
                "Unspecified component count - cannot allocate image.",
            ));
        }
        if self.is_allocated() {
            return Err(image_error("Duplicate data allocation in createData."));
        }
        let pitch = (dim.x as usize * self.bpp()).next_multiple_of(16);
        let samples = (pitch / self.data_type.bytes_per_component())
            .checked_mul(dim.y as usize)
            .ok_or_else(|| image_error("Image size overflow"))?;
        Ok((pitch, samples))
    }

    /// Decode directly into fresh storage without writing each pixel twice.
    ///
    /// # Safety
    /// On success `write` must initialize the first `dimensions.x * cpp`
    /// samples of every row. The stride includes padding, which is cleared here.
    #[allow(unsafe_code)]
    pub(crate) unsafe fn create_u16_data_with<T>(
        &mut self,
        write: impl FnOnce(&mut [std::mem::MaybeUninit<u16>], usize) -> Result<T>,
    ) -> Result<T> {
        if self.data_type != RawImageType::U16 {
            return Err(image_error("Expected UINT16 image"));
        }
        let (pitch, samples) = self.allocation_layout()?;
        let stride = pitch / size_of::<u16>();
        let width = self.dimensions.x as usize * self.cpp;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(samples)
            .map_err(|_| image_error("memory allocation failed"))?;
        let storage = &mut pixels.spare_capacity_mut()[..samples];
        let value = write(storage, stride)?;
        if width != stride {
            for row in storage.chunks_exact_mut(stride) {
                row[width..].fill(std::mem::MaybeUninit::new(0));
            }
        }
        // The writer initialized the image area and we initialized its padding.
        unsafe { pixels.set_len(samples) };
        self.pixels = Some(Pixels::U16(pixels));
        self.pitch = pitch;
        self.uncropped_dimensions = self.dimensions;
        Ok(value)
    }

    pub fn sub_frame(&mut self, crop: Rectangle) -> Result<bool> {
        if !crop.dimensions.has_positive_area() {
            return Err(image_error("No positive crop area"));
        }
        let origin = crop.position;
        if origin.x < 0
            || origin.y < 0
            || crop.dimensions.x > self.dimensions.x.saturating_sub(origin.x)
            || crop.dimensions.y > self.dimensions.y.saturating_sub(origin.y)
        {
            return Ok(false);
        }
        if self.is_cfa && !matches!(self.cfa.dcraw_filter()?, 1 | 9) {
            self.cfa.shift(origin)?;
        }
        self.crop_offset = self.crop_offset + origin;
        self.dimensions = crop.dimensions;
        Ok(true)
    }

    pub(crate) fn u16_storage_mut(&mut self) -> Result<&mut [u16]> {
        match &mut self.pixels {
            Some(Pixels::U16(pixels)) => Ok(pixels),
            _ => Err(image_error("Expected allocated UINT16 image")),
        }
    }

    /// Take the uncropped integer samples, removing row padding in place.
    pub fn take_packed_u16(&mut self) -> Result<Vec<u16>> {
        if !matches!(&self.pixels, Some(Pixels::U16(_))) {
            return Err(image_error("Expected allocated UINT16 image"));
        }
        let Some(Pixels::U16(samples)) = self.pixels.take() else {
            unreachable!()
        };
        Ok(self.pack_rows(samples, self.pitch / size_of::<u16>()))
    }

    /// Take the uncropped float samples, removing row padding in place.
    pub fn take_packed_f32(&mut self) -> Result<Vec<f32>> {
        if !matches!(&self.pixels, Some(Pixels::F32(_))) {
            return Err(image_error("Expected allocated F32 image"));
        }
        let Some(Pixels::F32(samples)) = self.pixels.take() else {
            unreachable!()
        };
        Ok(self.pack_rows(samples, self.pitch / size_of::<f32>()))
    }

    fn pack_rows<T: Copy>(&self, mut samples: Vec<T>, stride: usize) -> Vec<T> {
        let width = self.uncropped_dimensions.x as usize * self.cpp;
        let height = self.uncropped_dimensions.y as usize;
        if stride != width {
            for y in 1..height {
                let start = y * stride;
                samples.copy_within(start..start + width, y * width);
            }
            samples.truncate(width * height);
        }
        samples
    }

    pub fn u16_row(&self, y: usize, cropped: bool) -> Result<&[u16]> {
        let range = self.row_range(y, cropped)?;
        match &self.pixels {
            Some(Pixels::U16(pixels)) => Ok(&pixels[range]),
            _ => Err(image_error("Expected allocated UINT16 image")),
        }
    }

    pub fn u16_row_mut(&mut self, y: usize, cropped: bool) -> Result<&mut [u16]> {
        let range = self.row_range(y, cropped)?;
        match &mut self.pixels {
            Some(Pixels::U16(pixels)) => Ok(&mut pixels[range]),
            _ => Err(image_error("Expected allocated UINT16 image")),
        }
    }

    pub fn f32_row(&self, y: usize, cropped: bool) -> Result<&[f32]> {
        let range = self.row_range(y, cropped)?;
        match &self.pixels {
            Some(Pixels::F32(pixels)) => Ok(&pixels[range]),
            _ => Err(image_error("Expected allocated F32 image")),
        }
    }

    pub fn f32_row_mut(&mut self, y: usize, cropped: bool) -> Result<&mut [f32]> {
        let range = self.row_range(y, cropped)?;
        match &mut self.pixels {
            Some(Pixels::F32(pixels)) => Ok(&mut pixels[range]),
            _ => Err(image_error("Expected allocated F32 image")),
        }
    }

    fn row_range(&self, y: usize, cropped: bool) -> Result<std::ops::Range<usize>> {
        let (origin, dim) = if cropped {
            (self.crop_offset, self.dimensions)
        } else {
            (Point::default(), self.uncropped_dimensions)
        };
        if y >= dim.y as usize || dim.x < 0 || dim.y < 0 || !self.is_allocated() {
            return Err(image_error("Row outside image"));
        }
        let start = (origin.y as usize + y) * (self.pitch / self.data_type.bytes_per_component())
            + origin.x as usize * self.cpp;
        let end = start + dim.x as usize * self.cpp;
        if origin.x as usize + dim.x as usize > self.uncropped_dimensions.x as usize
            || origin.y as usize + y >= self.uncropped_dimensions.y as usize
        {
            return Err(image_error("Row outside image"));
        }
        Ok(start..end)
    }

    pub fn bad_pixel_map(&self) -> (&[u8], usize) {
        (&self.bad_pixel_map, self.bad_pixel_map_pitch)
    }

    pub fn transfer_bad_pixels_to_map(&mut self) -> Result<()> {
        if self.bad_pixel_positions.is_empty() {
            return Ok(());
        }
        if !self.is_allocated() {
            return Err(image_error(
                "Bad pixel map cannot be allocated before image",
            ));
        }
        let dim = self.uncropped_dimensions;
        if self
            .bad_pixel_positions
            .iter()
            .any(|&p| (p & 65535) >= dim.x as u32 || p >> 16 >= dim.y as u32)
        {
            return Err(image_error("Bad pixel position outside image"));
        }
        if self.bad_pixel_map.is_empty() {
            let pitch = (dim.x as usize).div_ceil(8).next_multiple_of(16);
            self.bad_pixel_map = allocate(pitch * dim.y as usize)?;
            self.bad_pixel_map_pitch = pitch;
        }
        for p in self.bad_pixel_positions.drain(..) {
            let x = (p & 65535) as usize;
            let y = (p >> 16) as usize;
            self.bad_pixel_map[y * self.bad_pixel_map_pitch + (x >> 3)] |= 1 << (x & 7);
        }
        Ok(())
    }
}

// These sample types all have a valid zero bit pattern.
trait ZeroSample {}
impl ZeroSample for u8 {}
impl ZeroSample for u16 {}
impl ZeroSample for f32 {}

#[allow(unsafe_code)]
fn allocate<T: ZeroSample>(count: usize) -> Result<Vec<T>> {
    if count == 0 {
        return Ok(Vec::new());
    }
    let layout = std::alloc::Layout::array::<T>(count)
        .map_err(|error| Error::new(ErrorKind::RawDecoder, error.to_string()))?;
    // Use the global allocator's zeroed path so it can supply fresh pages
    // directly. The layout matches a Vec of count initialized T elements.
    let pointer = unsafe { std::alloc::alloc_zeroed(layout) }.cast::<T>();
    if pointer.is_null() {
        return Err(image_error("memory allocation failed"));
    }
    Ok(unsafe { Vec::from_raw_parts(pointer, count, count) })
}

fn image_error(message: &'static str) -> Error {
    Error::new(ErrorKind::RawDecoder, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::CfaColor;

    #[test]
    fn cropped_rows_share_uncropped_storage_and_adjust_bayer_phase() {
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(4, 3);
        image.cfa = ColorFilterArray::with_colors(
            Point::new(2, 2),
            &[
                CfaColor::Red,
                CfaColor::Green,
                CfaColor::Green,
                CfaColor::Blue,
            ],
        )
        .unwrap();
        image.create_data().unwrap();
        assert_eq!((image.pitch(), image.padding()), (16, 8));
        image
            .u16_row_mut(1, false)
            .unwrap()
            .copy_from_slice(&[3, 4, 5, 6]);
        assert!(image
            .sub_frame(Rectangle::new(Point::new(1, 1), Point::new(2, 2)))
            .unwrap());
        assert_eq!(image.u16_row(0, true).unwrap(), [4, 5]);
        assert_eq!(image.cfa.color_at(0, 0).unwrap(), CfaColor::Blue);
        assert_eq!(image.uncropped_dimensions(), Point::new(4, 3));
        image.bad_pixel_positions.push(2 | 1 << 16);
        image.transfer_bad_pixels_to_map().unwrap();
        assert!(image.bad_pixel_positions.is_empty());
        let (map, pitch) = image.bad_pixel_map();
        assert_eq!(map[pitch], 1 << 2);
    }

    #[test]
    fn float_rows_keep_sample_bits() {
        let mut image = RawImage::new(RawImageType::F32);
        image.dimensions = Point::new(1, 1);
        image.set_cpp(2).unwrap();
        image.create_data().unwrap();
        let row = image.f32_row_mut(0, false).unwrap();
        row[0] = f32::from_bits(0x7fc012ab);
        row[1] = -0.0;
        let row = image.f32_row(0, false).unwrap();
        assert_eq!(
            [row[0].to_bits(), row[1].to_bits()],
            [0x7fc012ab, 0x80000000]
        );
        assert!(image.create_data().is_err());
    }
}
