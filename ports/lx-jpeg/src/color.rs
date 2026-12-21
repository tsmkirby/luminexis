// Derived from libjpeg-turbo 3.2.1 jdapimin.c, jdcolor.c, jdcolext.c and jdcol565.c.
// See LICENSE.md and README.ijg.

#[cfg(target_arch = "x86_64")]
mod x86_64;

use std::mem::MaybeUninit;

use crate::{CoefficientImage, ColorSpace, DecodeOptions, DitherMode, Error, ErrorKind, Result};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Encoded {
    Gray,
    Rgb,
    YCbCr,
    Cmyk,
    Ycck,
    Unknown,
}

#[cfg(target_arch = "x86_64")]
type RgbRow = unsafe fn(&[&[u16]], &mut [MaybeUninit<u16>], [usize; 4]) -> usize;

pub(crate) struct Conversion {
    /// Source planes to read, in component order.
    pub(crate) planes: usize,
    pub(crate) components: usize,
    pub(crate) output: ColorSpace,
    operation: Operation,
    order: [usize; 4],
    maximum: u16,
    opaque: u16,
    #[cfg(target_arch = "x86_64")]
    simd_rgb: Option<RgbRow>,
}

#[derive(Clone, Copy)]
enum Operation {
    Copy,
    RgbLayout,
    GrayToRgb,
    RgbToGray,
    YccToRgb,
    YcckToCmyk,
    Rgb565 { input: Encoded, dither: bool },
}

pub(crate) fn encoded_color(image: &CoefficientImage) -> ColorSpace {
    match image.components.as_slice() {
        [_] => ColorSpace::Gray,
        [_, _, _] if image.saw_jfif => ColorSpace::YCbCr,
        [_, _, _] if image.adobe_transform == Some(0) => ColorSpace::Rgb,
        [r, g, b] if image.adobe_transform.is_none() && [r.id, g.id, b.id] == *b"RGB" => {
            ColorSpace::Rgb
        }
        [_, _, _] if image.lossless && image.adobe_transform.is_none() => ColorSpace::Rgb,
        [_, _, _] => ColorSpace::YCbCr,
        [_, _, _, _] if image.adobe_transform.unwrap_or(0) == 0 => ColorSpace::Cmyk,
        [_, _, _, _] => ColorSpace::Ycck,
        _ => ColorSpace::Unknown,
    }
}

impl Conversion {
    pub(crate) fn new(
        image: &CoefficientImage,
        options: DecodeOptions,
        precision: u8,
    ) -> Result<Self> {
        use Encoded as In;
        let encoded = match encoded_color(image) {
            ColorSpace::Gray => In::Gray,
            ColorSpace::Rgb => In::Rgb,
            ColorSpace::YCbCr => In::YCbCr,
            ColorSpace::Cmyk => In::Cmyk,
            ColorSpace::Ycck => In::Ycck,
            _ => In::Unknown,
        };
        Self::configure(encoded, image.components.len(), image.lossless, options, precision)
    }

    pub(crate) fn for_yuv(grayscale: bool, layout: ColorSpace) -> Result<Self> {
        let encoded = if grayscale { Encoded::Gray } else { Encoded::YCbCr };
        Self::configure(encoded, if grayscale { 1 } else { 3 }, false, DecodeOptions {
            color_space: layout,
            ..DecodeOptions::default()
        }, 8)
    }

    fn configure(
        encoded: Encoded, count: usize, lossless: bool, options: DecodeOptions, precision: u8,
    ) -> Result<Self> {
        use ColorSpace as Out;
        use Encoded as In;
        let output = match (options.color_space, encoded) {
            (Out::Default, In::Gray) => Out::Gray,
            (Out::Default, In::Rgb | In::YCbCr) => Out::Rgb,
            (Out::Default, In::Cmyk | In::Ycck) => Out::Cmyk,
            (other, _) => other,
        };
        if lossless {
            let unconverted = matches!(
                (output, encoded),
                (Out::Gray, In::Gray)
                    | (Out::Cmyk, In::Cmyk)
                    | (Out::YCbCr, In::YCbCr)
                    | (Out::Ycck, In::Ycck)
                    | (Out::Default | Out::Unknown, In::Unknown)
            ) || encoded == In::Rgb && output.rgb_layout().is_some();
            if !unconverted {
                return Err(unsupported());
            }
        }
        let (operation, planes, components) = match (output, encoded) {
            (Out::Gray, In::Gray | In::YCbCr) => (Operation::Copy, 1, 1),
            (Out::Gray, In::Rgb) => (Operation::RgbToGray, 3, 1),
            (Out::YCbCr, In::YCbCr) => (Operation::Copy, 3, 3),
            (Out::Ycck, In::Ycck) | (Out::Cmyk, In::Cmyk) => (Operation::Copy, 4, 4),
            (Out::Cmyk, In::Ycck) => (Operation::YcckToCmyk, 4, 4),
            (Out::Default | Out::Unknown, In::Unknown) => {
                (Operation::Copy, count, count)
            }
            (Out::Rgb565, input @ (In::Gray | In::Rgb | In::YCbCr)) => (
                Operation::Rgb565 {
                    input,
                    dither: options.dither_mode != DitherMode::None,
                },
                if input == In::Gray { 1 } else { 3 },
                1,
            ),
            (layout, input) if layout.rgb_layout().is_some() => {
                let operation = match input {
                    In::Gray => Operation::GrayToRgb,
                    In::Rgb => Operation::RgbLayout,
                    In::YCbCr => Operation::YccToRgb,
                    _ => return Err(unsupported()),
                };
                let planes = if input == In::Gray { 1 } else { 3 };
                (operation, planes, layout.rgb_layout().unwrap().1)
            }
            _ => return Err(unsupported()),
        };
        Ok(Self {
            planes,
            components,
            operation,
            output,
            order: output.rgb_layout().map_or([0, 1, 2, 3], |(order, _)| order),
            maximum: (u32::from(u16::MAX) >> (16 - precision)) as u16,
            // The reference fills the extra channel with the sample type's
            // maximum, including predictive streams below that type's precision.
            opaque: match precision {
                0..=8 => 255,
                9..=12 => 4095,
                _ => u16::MAX,
            },
            #[cfg(target_arch = "x86_64")]
            simd_rgb: if precision == 8 && matches!(operation, Operation::YccToRgb) {
                match (components, std::arch::is_x86_feature_detected!("avx2")) {
                    (3, true) => Some(x86_64::rgb_row_avx2::<3, false>),
                    (4, true) => Some(x86_64::rgb_row_avx2::<4, false>),
                    (3, false) => Some(x86_64::rgb_row::<3>),
                    (4, false) => Some(x86_64::rgb_row::<4>),
                    _ => None,
                }
            } else {
                None
            },
        })
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    pub(crate) unsafe fn rgb_byte_row<const MERGED: bool>(
        &self,
        input: [&[u8]; 3],
        output: &mut [MaybeUninit<u16>],
    ) {
        let start = unsafe { x86_64::rgb_byte_row::<MERGED>(input, output, self.order[0] == 2) };
        let [y, cb, cr] = input;
        let shift = usize::from(MERGED);
        for (x, pixel) in output.as_chunks_mut::<3>().0.iter_mut().enumerate().skip(start) {
            let samples = [y[x], cb[x >> shift], cr[x >> shift]].map(u16::from);
            let rgb = self.ycc_to_rgb(&samples);
            for (sample, &index) in pixel.iter_mut().zip(&self.order) {
                sample.write(rgb[index]);
            }
        }
    }

    pub(crate) fn merged_2x(
        &self,
        planes: &[crate::upsample::Plane],
        output: &mut [MaybeUninit<u16>],
        y: usize,
    ) -> bool {
        if !matches!(self.operation, Operation::YccToRgb) || self.maximum != 255 {
            return false;
        }
        let [luma, cb, cr] = planes else {
            return false;
        };
        if luma.horizontal != 1 || luma.vertical != 1
            || cb.horizontal != 2 || cr.horizontal != 2
            || cb.vertical != cr.vertical || !matches!(cb.vertical, 1 | 2)
            || cb.fancy || cr.fancy
        {
            return false;
        }
        let count = output.len() / self.components;
        let chroma_width = count.div_ceil(2);
        let chroma_y = y / cb.vertical;
        let input = [
            &luma.row(y)[..count],
            &cb.row(chroma_y)[..chroma_width],
            &cr.row(chroma_y)[..chroma_width],
        ];
        #[cfg(feature = "stage-profile")]
        let _timer = crate::profile::Timer::start(crate::profile::Stage::Color);
        #[allow(unused_mut)]
        let mut start = 0;
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            // The output layout has three or four components and AVX2 was checked.
            start = unsafe {
                match self.components {
                    3 => x86_64::rgb_row_avx2::<3, true>(&input, output, self.order),
                    4 => x86_64::rgb_row_avx2::<4, true>(&input, output, self.order),
                    _ => unreachable!(),
                }
            };
        }
        for (((pair, ys), &cb), &cr) in output[start * self.components..]
            .chunks_mut(2 * self.components)
            .zip(input[0][start..].chunks(2))
            .zip(&input[1][start / 2..])
            .zip(&input[2][start / 2..])
        {
            let delta = self.ycc_to_rgb_unclamped(&[0, cb, cr]);
            for (pixel, &y) in pair.chunks_exact_mut(self.components).zip(ys) {
                let [r, g, b] = delta.map(|term| (i32::from(y) + term).clamp(0, 255) as u16);
                let channels = [r, g, b, self.opaque];
                for (sample, &index) in pixel.iter_mut().zip(&self.order) {
                    sample.write(channels[index]);
                }
            }
        }
        true
    }
    pub(crate) fn row(&self, input: &[&[u16]], output: &mut [MaybeUninit<u16>], y: usize) {
        assert_eq!(output.len() % self.components, 0);
        debug_assert!(input
            .iter()
            .all(|row| row.len() == output.len() / self.components));
        match self.operation {
            Operation::Copy if self.components == 1 => {
                output.write_copy_of_slice(input[0]);
            }
            Operation::YccToRgb => {
                #[allow(unused_mut)]
                let mut start = 0;
                #[cfg(target_arch = "x86_64")]
                if let Some(convert) = self.simd_rgb {
                    // Construction checked the selected kernel's CPU features.
                    start = unsafe { convert(input, output, self.order) };
                }
                for (((pixel, &y), &cb), &cr) in output[self.components * start..]
                    .chunks_exact_mut(self.components)
                    .zip(&input[0][start..])
                    .zip(&input[1][start..])
                    .zip(&input[2][start..])
                {
                    let [r, g, b] = self.ycc_to_rgb(&[y, cb, cr]);
                    let channels = [r, g, b, self.opaque];
                    for (sample, &index) in pixel.iter_mut().zip(&self.order) {
                        sample.write(channels[index]);
                    }
                }
            }
            Operation::Rgb565 {
                input: encoded,
                dither,
            } => {
                self.rgb565_row(encoded, dither, input, output, y);
            }
            _ => {
                let mut components = [0; 10];
                for (x, pixel) in output.chunks_exact_mut(self.components).enumerate() {
                    for (sample, row) in components.iter_mut().zip(input) {
                        *sample = row[x];
                    }
                    self.pixel(&components[..self.planes], pixel);
                }
            }
        }
    }

    fn pixel(&self, input: &[u16], output: &mut [MaybeUninit<u16>]) {
        let rgb = match self.operation {
            Operation::Copy => {
                output.write_copy_of_slice(input);
                return;
            }
            Operation::GrayToRgb => [input[0]; 3],
            Operation::RgbLayout => input[..3].try_into().unwrap(),
            Operation::RgbToGray => {
                let r = u32::from(input[0]);
                let g = u32::from(input[1]);
                let b = u32::from(input[2]);
                output[0].write(((19595 * r + 38470 * g + 7471 * b + 32768) >> 16) as u16);
                return;
            }
            Operation::YccToRgb => self.ycc_to_rgb(input),
            Operation::YcckToCmyk => {
                let [r, g, b] = self.ycc_to_rgb(input);
                output.write_copy_of_slice(&[
                    self.maximum - r,
                    self.maximum - g,
                    self.maximum - b,
                    input[3],
                ]);
                return;
            }
            Operation::Rgb565 { .. } => unreachable!(),
        };
        let channels = [rgb[0], rgb[1], rgb[2], self.opaque];
        for (sample, &index) in output.iter_mut().zip(&self.order) {
            sample.write(channels[index]);
        }
    }

    fn ycc_to_rgb(&self, input: &[u16]) -> [u16; 3] {
        self.ycc_to_rgb_unclamped(input)
            .map(|value| self.limit(value))
    }

    fn ycc_to_rgb_unclamped(&self, input: &[u16]) -> [i32; 3] {
        let y = i32::from(input[0]);
        let center = i32::from(self.maximum / 2 + 1);
        let cb = i32::from(input[1]) - center;
        let cr = i32::from(input[2]) - center;
        let r = (91881 * cr + 32768) >> 16;
        let g = (-22554 * cb - 46802 * cr + 32768) >> 16;
        let b = (116130 * cb + 32768) >> 16;
        [y + r, y + g, y + b]
    }

    fn limit(&self, value: i32) -> u16 {
        value.clamp(0, i32::from(self.maximum)) as u16
    }

    fn rgb565_row(
        &self,
        encoded: Encoded,
        dither: bool,
        input: &[&[u16]],
        output: &mut [MaybeUninit<u16>],
        y: usize,
    ) {
        const MATRIX: [[i32; 4]; 4] =
            [[10, 2, 8, 0], [6, 14, 4, 12], [9, 1, 11, 3], [5, 13, 7, 15]];
        let offsets = if dither { MATRIX[y % 4] } else { [0; 4] };
        for (x, pixel) in output.iter_mut().enumerate() {
            let [r, g, b] = match encoded {
                Encoded::Gray => [i32::from(input[0][x]); 3],
                Encoded::Rgb => [input[0][x], input[1][x], input[2][x]].map(i32::from),
                Encoded::YCbCr => {
                    self.ycc_to_rgb_unclamped(&[input[0][x], input[1][x], input[2][x]])
                }
                _ => unreachable!(),
            };
            let offset = offsets[x % 4];
            let r = self.limit(r + offset);
            let g = self.limit(
                g + if encoded == Encoded::Gray {
                    offset
                } else {
                    offset / 2
                },
            );
            let b = self.limit(b + offset);
            pixel.write(((r << 8) & 0xf800) | ((g << 3) & 0x07e0) | (b >> 3));
        }
    }
}

fn unsupported() -> Error {
    Error {
        kind: ErrorKind::UnsupportedColorConversion,
        offset: 0,
    }
}

impl ColorSpace {
    pub(crate) fn rgb_input_layout(self) -> Option<([usize; 4], usize)> {
        let (layout, channels) = self.rgb_layout()?;
        let mut order = [0; 4];
        for (position, channel) in layout.into_iter().enumerate() {
            order[channel] = position;
        }
        Some((order, channels))
    }

    pub(crate) fn rgb_layout(self) -> Option<([usize; 4], usize)> {
        Some(match self {
            Self::Rgb | Self::ExtRgb => ([0, 1, 2, 3], 3),
            Self::Bgr => ([2, 1, 0, 3], 3),
            Self::Rgba | Self::Rgbx => ([0, 1, 2, 3], 4),
            Self::Bgra | Self::Bgrx => ([2, 1, 0, 3], 4),
            Self::Argb | Self::Xrgb => ([3, 0, 1, 2], 4),
            Self::Abgr | Self::Xbgr => ([3, 2, 1, 0], 4),
            _ => return None,
        })
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;

    #[test]
    fn packed_ycc_simd_matches_scalar_in_every_layout() {
        use ColorSpace::*;

        let y: [u16; 35] = std::array::from_fn(|x| ((x * 91 + 117) % 256) as u16);
        let cb: [u16; 35] = std::array::from_fn(|x| ((x * 55 + 37) % 256) as u16);
        let cr: [u16; 35] = std::array::from_fn(|x| ((x * 29 + 163) % 256) as u16);
        let input: &[&[u16]] = &[&y, &cb, &cr];
        for layout in [
            Rgb, ExtRgb, Bgr, Rgbx, Bgrx, Xrgb, Xbgr, Rgba,
            Bgra, Argb, Abgr,
        ] {
            let mut conversion = Conversion::for_yuv(false, layout).unwrap();
            let selected = conversion.simd_rgb;
            let length = y.len() * conversion.components;
            let render = |conversion: &Conversion| {
                let mut output = vec![MaybeUninit::uninit(); length];
                conversion.row(input, &mut output, 0);
                output.into_iter().map(|sample| {
                    // Conversion::row initializes the entire output row.
                    unsafe { sample.assume_init() }
                }).collect::<Vec<_>>()
            };
            conversion.simd_rgb = None;
            let expected = render(&conversion);
            conversion.simd_rgb = Some(match conversion.components {
                3 => x86_64::rgb_row::<3>,
                _ => x86_64::rgb_row::<4>,
            });
            assert_eq!(render(&conversion), expected, "{layout:?} SSE2");
            conversion.simd_rgb = selected;
            assert_eq!(render(&conversion), expected, "{layout:?} native dispatch");
        }
    }
}
