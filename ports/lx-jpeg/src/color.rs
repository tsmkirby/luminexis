// Derived from libjpeg-turbo 3.2.1 jdapimin.c, jdcolor.c and jdcolext.c.
// See LICENSE.md and README.ijg.

use crate::{CoefficientImage, ColorSpace, Error, ErrorKind, Result};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Encoded {
    Gray,
    Rgb,
    YCbCr,
    Cmyk,
    Ycck,
    Unknown,
}

pub(crate) struct Conversion {
    /// Source planes to read, in component order.
    pub(crate) planes: usize,
    pub(crate) components: usize,
    operation: Operation,
    order: [usize; 4],
    maximum: u16,
}

#[derive(Clone, Copy)]
enum Operation {
    Copy,
    RgbLayout,
    GrayToRgb,
    RgbToGray,
    YccToRgb,
    YcckToCmyk,
}

impl Conversion {
    pub(crate) fn new(
        image: &CoefficientImage,
        requested: ColorSpace,
        precision: u8,
    ) -> Result<Self> {
        use ColorSpace as Out;
        use Encoded as In;
        let encoded = match image.components.as_slice() {
            [_] => In::Gray,
            [_, _, _] if image.saw_jfif => In::YCbCr,
            [_, _, _] if image.adobe_transform == Some(0) => In::Rgb,
            [r, g, b] if image.adobe_transform.is_none() && [r.id, g.id, b.id] == *b"RGB" => {
                In::Rgb
            }
            [_, _, _] if image.lossless && image.adobe_transform.is_none() => In::Rgb,
            [_, _, _] => In::YCbCr,
            [_, _, _, _] if image.adobe_transform.unwrap_or(0) == 0 => In::Cmyk,
            [_, _, _, _] => In::Ycck,
            _ => In::Unknown,
        };
        let output = match (requested, encoded) {
            (Out::Default, In::Gray) => Out::Gray,
            (Out::Default, In::Rgb | In::YCbCr) => Out::Rgb,
            (Out::Default, In::Cmyk | In::Ycck) => Out::Cmyk,
            (other, _) => other,
        };
        if image.lossless {
            let unconverted = matches!(
                (output, encoded),
                (Out::Gray, In::Gray)
                    | (Out::Cmyk, In::Cmyk)
                    | (Out::YCbCr, In::YCbCr)
                    | (Out::Ycck, In::Ycck)
                    | (Out::Default, In::Unknown)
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
            (Out::Default, In::Unknown) => {
                let count = image.components.len();
                (Operation::Copy, count, count)
            }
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
            order: output.rgb_layout().map_or([0, 1, 2, 3], |(order, _)| order),
            maximum: (u32::from(u16::MAX) >> (16 - precision)) as u16,
        })
    }

    pub(crate) fn row(&self, input: &[&[u16]], output: &mut [u16]) {
        match self.operation {
            Operation::Copy if self.components == 1 => output.copy_from_slice(input[0]),
            Operation::YccToRgb if self.order == [0, 1, 2, 3] && self.components == 3 => {
                for (((pixel, &y), &cb), &cr) in output
                    .as_chunks_mut::<3>()
                    .0
                    .iter_mut()
                    .zip(input[0])
                    .zip(input[1])
                    .zip(input[2])
                {
                    pixel.copy_from_slice(&self.ycc_to_rgb(&[y, cb, cr]));
                }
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

    fn pixel(&self, input: &[u16], output: &mut [u16]) {
        let rgb = match self.operation {
            Operation::Copy => {
                output.copy_from_slice(input);
                return;
            }
            Operation::GrayToRgb => [input[0]; 3],
            Operation::RgbLayout => input[..3].try_into().unwrap(),
            Operation::RgbToGray => {
                let r = u32::from(input[0]);
                let g = u32::from(input[1]);
                let b = u32::from(input[2]);
                output[0] = ((19595 * r + 38470 * g + 7471 * b + 32768) >> 16) as u16;
                return;
            }
            Operation::YccToRgb => self.ycc_to_rgb(input),
            Operation::YcckToCmyk => {
                let [r, g, b] = self.ycc_to_rgb(input);
                output.copy_from_slice(&[
                    self.maximum - r,
                    self.maximum - g,
                    self.maximum - b,
                    input[3],
                ]);
                return;
            }
        };
        let channels = [rgb[0], rgb[1], rgb[2], self.maximum];
        for (sample, &index) in output.iter_mut().zip(&self.order) {
            *sample = channels[index];
        }
    }

    fn ycc_to_rgb(&self, input: &[u16]) -> [u16; 3] {
        let y = i32::from(input[0]);
        let center = i32::from(self.maximum / 2 + 1);
        let cb = i32::from(input[1]) - center;
        let cr = i32::from(input[2]) - center;
        let r = (91881 * cr + 32768) >> 16;
        let g = (-22554 * cb - 46802 * cr + 32768) >> 16;
        let b = (116130 * cb + 32768) >> 16;
        [r, g, b].map(|delta| (y + delta).clamp(0, i32::from(self.maximum)) as u16)
    }
}

fn unsupported() -> Error {
    Error {
        kind: ErrorKind::UnsupportedColorConversion,
        offset: 0,
    }
}

impl ColorSpace {
    fn rgb_layout(self) -> Option<([usize; 4], usize)> {
        Some(match self {
            Self::Rgb => ([0, 1, 2, 3], 3),
            Self::Bgr => ([2, 1, 0, 3], 3),
            Self::Rgba | Self::Rgbx => ([0, 1, 2, 3], 4),
            Self::Bgra | Self::Bgrx => ([2, 1, 0, 3], 4),
            Self::Argb | Self::Xrgb => ([3, 0, 1, 2], 4),
            Self::Abgr | Self::Xbgr => ([3, 2, 1, 0], 4),
            _ => return None,
        })
    }
}
