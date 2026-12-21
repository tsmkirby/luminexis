use super::{
    components, encode_raw, encode_raw_12, error, validate_image, ColorSpace, EncodeOptions,
    ErrorKind, RawEncodePlane,
};
use crate::Result;

struct Plane<T> {
    stride: usize,
    height: usize,
    group_height: usize,
    samples: Vec<T>,
}

/// Buffered DCT compressor that accepts one raw iMCU row per write. Planes
/// are in JPEG component order and include the samples of partial 8x8 blocks.
pub struct RawEncoder<'a, T> {
    width: usize,
    height: usize,
    color: ColorSpace,
    options: EncodeOptions<'a>,
    lines_per_imcu: usize,
    next_scanline: usize,
    planes: Vec<Plane<T>>,
}

impl<'a> RawEncoder<'a, u8> {
    pub fn new(
        width: usize,
        height: usize,
        color: ColorSpace,
        options: &EncodeOptions<'a>,
    ) -> Result<Self> {
        Self::start(width, height, color, options)
    }

    pub fn finish(&self) -> Result<Vec<u8>> {
        encode_raw(
            &self.complete_planes()?,
            self.width,
            self.height,
            self.color,
            &self.options,
        )
    }
}

impl<'a> RawEncoder<'a, u16> {
    pub fn new_12(
        width: usize,
        height: usize,
        color: ColorSpace,
        options: &EncodeOptions<'a>,
    ) -> Result<Self> {
        Self::start(width, height, color, options)
    }

    pub fn finish(&self) -> Result<Vec<u8>> {
        encode_raw_12(
            &self.complete_planes()?,
            self.width,
            self.height,
            self.color,
            &self.options,
        )
    }
}

impl<'a, T> RawEncoder<'a, T> {
    fn start(
        width: usize,
        height: usize,
        color: ColorSpace,
        options: &EncodeOptions<'a>,
    ) -> Result<Self> {
        validate_image(width, height, options)?;
        if options.jpeg_color != ColorSpace::Default && options.jpeg_color != color {
            return Err(error(ErrorKind::UnsupportedColorConversion));
        }
        let components = components(color, options)?;
        let max_h = components.iter().map(|c| c.h).max().unwrap();
        let max_v = components.iter().map(|c| c.v).max().unwrap();
        let planes = components
            .iter()
            .map(|component| Plane {
                stride: (width * component.h).div_ceil(max_h * 8) * 8,
                height: (height * component.v).div_ceil(max_v * 8) * 8,
                group_height: component.v * 8,
                samples: Vec::new(),
            })
            .collect();
        Ok(Self {
            width,
            height,
            color,
            options: options.clone(),
            lines_per_imcu: max_v * 8,
            next_scanline: 0,
            planes,
        })
    }

    /// Number of full-resolution rows advanced by each successful write.
    pub fn lines_per_imcu(&self) -> usize {
        self.lines_per_imcu
    }

    /// Full-resolution cursor, including the final iMCU's padding.
    pub fn next_scanline(&self) -> usize {
        self.next_scanline
    }

    fn complete_planes(&self) -> Result<Vec<RawEncodePlane<'_, T>>> {
        if self.next_scanline < self.height {
            return Err(error(ErrorKind::InvalidFrame));
        }
        Ok(self
            .planes
            .iter()
            .map(|plane| RawEncodePlane {
                stride: plane.stride,
                samples: &plane.samples,
            })
            .collect())
    }
}

impl<T: Copy + Into<u16>> RawEncoder<'_, T> {
    /// Accept one iMCU row and return its height in full-resolution lines.
    /// Dummy block rows at the bottom and extra input stride are ignored.
    /// Returns zero after the last group. An error leaves the cursor and
    /// submitted samples intact so the group can be retried.
    pub fn write_imcu(&mut self, source: &[RawEncodePlane<'_, T>]) -> Result<usize> {
        if self.next_scanline >= self.height {
            return Ok(0);
        }
        if source.len() != self.planes.len() {
            return Err(error(ErrorKind::InvalidFrame));
        }
        let group = self.next_scanline / self.lines_per_imcu;
        for (input, plane) in source.iter().zip(&mut self.planes) {
            let rows = (plane.height - group * plane.group_height).min(plane.group_height);
            let required = input
                .stride
                .checked_mul(rows - 1)
                .and_then(|offset| offset.checked_add(plane.stride))
                .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
            if input.stride < plane.stride || input.samples.len() < required {
                return Err(error(ErrorKind::InvalidFrame));
            }
            let valid = input.samples[..required].chunks(input.stride).all(|row| {
                row[..plane.stride]
                    .iter()
                    .all(|&value| value.into() <= 4095)
            });
            if !valid {
                return Err(error(ErrorKind::InvalidFrame));
            }
            plane
                .samples
                .try_reserve(rows * plane.stride)
                .map_err(|_| error(ErrorKind::ResourceLimit))?;
        }
        for (input, plane) in source.iter().zip(&mut self.planes) {
            let rows = (plane.height - group * plane.group_height).min(plane.group_height);
            for row in 0..rows {
                let offset = row * input.stride;
                plane
                    .samples
                    .extend_from_slice(&input.samples[offset..offset + plane.stride]);
            }
        }
        self.next_scanline += self.lines_per_imcu;
        Ok(self.lines_per_imcu)
    }
}
