use crate::color::Conversion;
use crate::decoder::{self, smoothing::Smoothing, Decoded};
use crate::marker;
use crate::pixels::{self, DctRaster};
use crate::quantize::OnePass;
use crate::upsample::Plane;
use crate::{
    CoefficientImage, DecodeOptions, Error, ErrorKind, PixelImage, Result, Warning, WarningKind,
};

/// Horizontal crop measured in scaled output pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HorizontalCrop {
    pub x: u32,
    pub width: u32,
}

/// Reads scanlines into caller-owned storage after entropy decoding.
/// DCT planes are reconstructed for the requested horizontal window.
/// Two-pass quantization prepares the palette and indexed rows at startup.
pub struct ScanlineDecoder {
    output: Output,
    width: usize,
    height: usize,
    components: usize,
    precision: u8,
    x_offset: usize,
    cursor: usize,
    can_skip: bool,
    warnings: Vec<Warning>,
}

enum Output {
    Raster(RasterRows),
    Quantized(PixelImage),
}

struct RasterRows {
    raster: DctRaster,
    scratch: Vec<Vec<u16>>,
    one_pass: Option<OnePass>,
    quantized_row: usize,
    color_row: Vec<u16>,
}

impl ScanlineDecoder {
    /// Starts scanline output. A crop rounds its left edge down to the
    /// nearest iMCU boundary and keeps the requested right edge.
    pub fn new(data: &[u8], options: DecodeOptions, crop: Option<HorizontalCrop>) -> Result<Self> {
        Self::with_tables(data, options, crop, decoder::CodingTables::default(), 0)
    }

    pub(crate) fn with_tables(
        data: &[u8],
        options: DecodeOptions,
        crop: Option<HorizontalCrop>,
        tables: decoder::CodingTables,
        scan_limit: usize,
    ) -> Result<Self> {
        let mut input = marker::Input::new(data)?;
        let decoded = decoder::decode_stream_with_tables(
            &mut input, options.max_blocks, Some(options.max_samples), tables, scan_limit,
        )?;
        let warnings = input.cursor.warnings;
        match decoded {
            Decoded::Dct(image) => Self::from_dct(&image, options, crop, None, warnings),
            Decoded::Lossless(image, planes) => {
                if crop.is_some() {
                    return Err(unsupported());
                }
                Self::from_lossless(&image, planes, options, warnings)
            }
        }
    }

    pub(crate) fn from_dct(
        image: &CoefficientImage,
        options: DecodeOptions,
        crop: Option<HorizontalCrop>,
        smoothing: Option<&Smoothing>,
        warnings: Vec<Warning>,
    ) -> Result<Self> {
        let can_skip = !(options.desired_colors.is_some() && options.two_pass_quantization);
        if let Some((x_offset, image)) =
            DctRaster::quantized_scanlines(image, options, crop, smoothing)?
        {
            return Ok(Self::from_indexed(image, x_offset, can_skip, warnings));
        }
        let raster = DctRaster::new(image, options, crop, smoothing)?;
        Self::from_raster(raster, options, can_skip, warnings)
    }

    pub(crate) fn from_indexed(
        image: PixelImage,
        x_offset: usize,
        can_skip: bool,
        warnings: Vec<Warning>,
    ) -> Self {
        Self {
            width: image.width as usize,
            height: image.height as usize,
            components: image.components,
            precision: image.precision,
            x_offset,
            cursor: 0,
            can_skip,
            output: Output::Quantized(image),
            warnings,
        }
    }

    pub(crate) fn from_lossless(
        image: &CoefficientImage,
        planes: Vec<Plane>,
        options: DecodeOptions,
        warnings: Vec<Warning>,
    ) -> Result<Self> {
        if options.desired_colors.is_some() {
            return Err(unsupported());
        }
        let precision = options.output_precision.unwrap_or(image.precision);
        if precision != image.precision {
            return Err(Error {
                kind: ErrorKind::UnsupportedPrecision,
                offset: 0,
            });
        }
        let raster = DctRaster {
            precision,
            width: usize::from(image.width),
            height: usize::from(image.height),
            x_offset: 0,
            conversion: Conversion::new(image, options, precision)?,
            planes,
        };
        Self::from_raster(raster, options, false, warnings)
    }

    fn from_raster(
        raster: DctRaster,
        options: DecodeOptions,
        can_skip: bool,
        warnings: Vec<Warning>,
    ) -> Result<Self> {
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
            width: raster.width,
            height: raster.height,
            components: if one_pass.is_some() {
                1
            } else {
                raster.conversion.components
            },
            precision: raster.precision,
            x_offset: raster.x_offset,
            cursor: 0,
            can_skip,
            output: Output::Raster(RasterRows {
                raster,
                scratch,
                one_pass,
                quantized_row: 0,
                color_row,
            }),
            warnings,
        })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn precision(&self) -> u8 {
        self.precision
    }

    pub fn components(&self) -> usize {
        self.components
    }

    pub fn x_offset(&self) -> usize {
        self.x_offset
    }

    pub fn output_scanline(&self) -> usize {
        self.cursor
    }

    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    pub fn colormap(&self) -> Option<&[Vec<u16>]> {
        match &self.output {
            Output::Raster(output) => output.one_pass.as_ref().map(OnePass::colormap),
            Output::Quantized(image) => image.colormap.as_deref(),
        }
    }

    /// Writes as many complete rows as fit and returns their count.
    /// Reads after the last row return zero and record a warning.
    pub fn read_scanlines(&mut self, output: &mut [u16]) -> usize {
        if self.cursor == self.height {
            self.warnings.push(Warning {
                kind: WarningKind::TooManyScanlines,
                offset: 0,
            });
            return 0;
        }
        let stride = self.width * self.components;
        let rows = (output.len() / stride).min(self.height - self.cursor);
        let output = &mut output[..rows * stride];
        match &mut self.output {
            Output::Raster(raster) => {
                for (y, row) in (self.cursor..).zip(output.chunks_exact_mut(stride)) {
                    raster.read_row(row, y);
                }
            }
            Output::Quantized(image) => {
                let start = self.cursor * stride;
                output.copy_from_slice(&image.samples[start..start + output.len()]);
            }
        }
        self.cursor += rows;
        rows
    }

    /// Advances the output cursor by at most the remaining row count.
    /// The DLL disallows skipping for lossless output and two-pass requests.
    pub fn skip_scanlines(&mut self, count: usize) -> Result<usize> {
        if !self.can_skip {
            return Err(unsupported());
        }
        let skipped = count.min(self.height() - self.cursor);
        self.cursor += skipped;
        Ok(skipped)
    }
}

impl RasterRows {
    fn read_row(&mut self, row: &mut [u16], y: usize) {
        let color_row = if self.one_pass.is_some() {
            &mut self.color_row
        } else {
            &mut *row
        };
        pixels::write_color_row(
            &self.raster.planes,
            &mut self.scratch,
            &self.raster.conversion,
            color_row,
            y,
        );
        if let Some(quantizer) = &mut self.one_pass {
            quantizer.row(&self.color_row, row, self.quantized_row);
            self.quantized_row += 1;
        }
    }
}

fn unsupported() -> Error {
    Error {
        kind: ErrorKind::UnsupportedScanlineOperation,
        offset: 0,
    }
}
