use crate::color::Conversion;
use crate::decoder::{self, Decoded};
use crate::marker;
use crate::pixels::{self, DctRaster};
use crate::quantize::OnePass;
use crate::{DecodeOptions, Error, ErrorKind, Result, Warning};

/// Horizontal crop measured in scaled output pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HorizontalCrop {
    pub x: u32,
    pub width: u32,
}

/// Reads scanlines into caller-owned storage after entropy decoding.
/// DCT planes are reconstructed for the requested horizontal window.
pub struct ScanlineDecoder {
    raster: DctRaster,
    scratch: Vec<Vec<u16>>,
    cursor: usize,
    lossless: bool,
    one_pass: Option<OnePass>,
    quantized_row: usize,
    color_row: Vec<u16>,
    warnings: Vec<Warning>,
}

impl ScanlineDecoder {
    /// Starts scanline output. A crop rounds its left edge down to the
    /// nearest iMCU boundary and keeps the requested right edge.
    pub fn new(data: &[u8], options: DecodeOptions, crop: Option<HorizontalCrop>) -> Result<Self> {
        let mut input = marker::Input::new(data)?;
        let decoded =
            decoder::decode_stream(&mut input, options.max_blocks, Some(options.max_samples))?;
        let lossless = matches!(&decoded, Decoded::Lossless(..));
        let raster = match decoded {
            Decoded::Dct(image) => DctRaster::new(&image, options, crop, None)?,
            Decoded::Lossless(image, planes) => {
                if crop.is_some() || options.desired_colors.is_some() {
                    return Err(unsupported());
                }
                let precision = options.output_precision.unwrap_or(image.precision);
                if precision != image.precision {
                    return Err(Error {
                        kind: ErrorKind::UnsupportedPrecision,
                        offset: 0,
                    });
                }
                DctRaster {
                    precision,
                    width: usize::from(image.width),
                    height: usize::from(image.height),
                    x_offset: 0,
                    conversion: Conversion::new(&image, options, precision)?,
                    planes,
                }
            }
        };
        if options.desired_colors.is_some() && options.two_pass_quantization {
            return Err(unsupported());
        }
        let one_pass = options
            .desired_colors
            .map(|colors| {
                OnePass::new(
                    &raster.conversion,
                    raster.precision,
                    raster.width,
                    colors,
                    options.dither_mode,
                )
            })
            .transpose()?;
        let color_row = if one_pass.is_some() {
            vec![0; raster.width * raster.conversion.components]
        } else {
            Vec::new()
        };
        let scratch = vec![vec![0; raster.width]; raster.conversion.planes];
        Ok(Self {
            raster,
            scratch,
            cursor: 0,
            lossless,
            one_pass,
            quantized_row: 0,
            color_row,
            warnings: input.warnings,
        })
    }

    pub fn width(&self) -> usize {
        self.raster.width
    }

    pub fn height(&self) -> usize {
        self.raster.height
    }

    pub fn precision(&self) -> u8 {
        self.raster.precision
    }

    pub fn components(&self) -> usize {
        if self.one_pass.is_some() {
            1
        } else {
            self.raster.conversion.components
        }
    }

    pub fn x_offset(&self) -> usize {
        self.raster.x_offset
    }

    pub fn output_scanline(&self) -> usize {
        self.cursor
    }

    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    pub fn colormap(&self) -> Option<&[Vec<u16>]> {
        self.one_pass.as_ref().map(OnePass::colormap)
    }

    /// Writes as many complete rows as fit and returns their count.
    pub fn read_scanlines(&mut self, output: &mut [u16]) -> usize {
        let stride = self.width() * self.components();
        let rows = (output.len() / stride).min(self.height() - self.cursor);
        for row in output[..rows * stride].chunks_exact_mut(stride) {
            if let Some(quantizer) = &mut self.one_pass {
                pixels::write_color_row(
                    &self.raster.planes,
                    &mut self.scratch,
                    &self.raster.conversion,
                    &mut self.color_row,
                    self.cursor,
                );
                quantizer.row(&self.color_row, row, self.quantized_row);
                self.quantized_row += 1;
            } else {
                pixels::write_color_row(
                    &self.raster.planes,
                    &mut self.scratch,
                    &self.raster.conversion,
                    row,
                    self.cursor,
                );
            }
            self.cursor += 1;
        }
        rows
    }

    /// Advances the output cursor by at most the remaining row count.
    pub fn skip_scanlines(&mut self, count: usize) -> Result<usize> {
        if self.lossless {
            return Err(unsupported());
        }
        let skipped = count.min(self.height() - self.cursor);
        self.cursor += skipped;
        Ok(skipped)
    }
}

fn unsupported() -> Error {
    Error {
        kind: ErrorKind::UnsupportedScanlineOperation,
        offset: 0,
    }
}
