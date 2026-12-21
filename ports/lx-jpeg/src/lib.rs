//! Rust port of libjpeg-turbo 3.2.1.
//!
//! The decoder exposes whole-image pixels and intermediate DCT coefficient
//! planes. DCT coefficients are signed and in natural (row-major frequency)
//! order. See the P4-88 task log for implemented and verified coverage.
#![deny(unsafe_op_in_unsafe_fn)]

mod color;
mod decoder;
mod huffman;
mod idct;
mod marker;
mod pixels;
mod upsample;

use std::{error::Error as StdError, fmt};

pub type Block = [i16; 64];
pub type QuantizationTable = [u16; 64];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorKind {
    MissingSoi,
    Truncated,
    InvalidMarker,
    InvalidFrame,
    InvalidScan,
    InvalidTable,
    MissingTable,
    InvalidHuffmanCode,
    InvalidArithmeticCode,
    BadRestart,
    UnsupportedProcess,
    UnsupportedColorConversion,
    UnsupportedSampling,
    InvalidScale,
    UnsupportedPrecision,
    ResourceLimit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Error {
    pub kind: ErrorKind,
    pub offset: usize,
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{:?} at byte {}", self.kind, self.offset)
    }
}

impl StdError for Error {}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum WarningKind {
    PrematureEndOfFile,
    ExtraneousBytes { count: usize, next_marker: u8 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Warning {
    pub kind: WarningKind,
    pub offset: usize,
}

#[derive(Debug)]
pub struct CoefficientImage {
    pub width: u16,
    pub height: u16,
    pub precision: u8,
    pub progressive: bool,
    pub(crate) lossless: bool,
    pub(crate) saw_jfif: bool,
    pub(crate) adobe_transform: Option<u8>,
    pub components: Vec<CoefficientPlane>,
}

#[derive(Debug)]
pub struct CoefficientPlane {
    pub id: u8,
    pub horizontal_sampling: u8,
    pub vertical_sampling: u8,
    pub blocks_wide: usize,
    pub blocks_high: usize,
    /// Quantization values latched when this component first appears in a scan.
    pub quantization: Option<QuantizationTable>,
    /// Visible block grid, excluding the dummy padding blocks at MCU edges.
    pub blocks: Vec<Block>,
}

/// Reads coefficients through EOI. The default storage limit is four million
/// blocks (512 MiB).
pub fn decode_coefficients(data: &[u8]) -> Result<CoefficientImage> {
    decode_coefficients_with_limit(data, 4 * 1024 * 1024)
}

/// Reads coefficients with a caller-supplied limit on the total number of
/// stored blocks across all components.
pub fn decode_coefficients_with_limit(data: &[u8], max_blocks: usize) -> Result<CoefficientImage> {
    match decoder::decode(data, max_blocks, None)? {
        decoder::Decoded::Dct(image) => Ok(image),
        decoder::Decoded::Lossless(_, _) => unreachable!("lossless disabled for coefficients"),
    }
}

/// Output color space for the full-size decoder.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum ColorSpace {
    #[default]
    Default,
    Gray,
    Rgb,
    YCbCr,
    Cmyk,
    Ycck,
    Bgr,
    Rgbx,
    Bgrx,
    Xbgr,
    Xrgb,
    Rgba,
    Bgra,
    Abgr,
    Argb,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DctMethod {
    #[default]
    Islow,
    Ifast,
    Float,
}

#[derive(Clone, Copy, Debug)]
pub struct DecodeOptions {
    pub color_space: ColorSpace,
    pub fancy_upsampling: bool,
    pub dct_method: DctMethod,
    /// Output precision override. An 8-bit DCT JPEG can be rendered at 12 bits.
    pub output_precision: Option<u8>,
    pub scale_num: u32,
    pub scale_denom: u32,
    /// Apply the x86 SIMD IDCT arithmetic to 8-bit data.
    pub match_x86_idct: bool,
    pub max_blocks: usize,
    pub max_samples: usize,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self {
            color_space: ColorSpace::Default,
            fancy_upsampling: true,
            dct_method: DctMethod::Islow,
            output_precision: None,
            scale_num: 1,
            scale_denom: 1,
            match_x86_idct: cfg!(target_arch = "x86_64"),
            max_blocks: 4 * 1024 * 1024,
            max_samples: 256 * 1024 * 1024,
        }
    }
}

#[derive(Debug)]
pub struct PixelImage {
    pub width: u32,
    pub height: u32,
    pub precision: u8,
    pub components: usize,
    /// Interleaved unsigned samples, from the top-left pixel.
    pub samples: Vec<u16>,
}

/// Renders a DCT or Huffman predictive lossless JPEG.
pub fn decode(data: &[u8], options: DecodeOptions) -> Result<PixelImage> {
    decode_with_diagnostics(data, options).0
}

/// Exposes the warnings collected by the marker reader, including before a
/// later decoding error. Entropy-decoder recovery is still incomplete.
pub fn decode_with_diagnostics(
    data: &[u8],
    options: DecodeOptions,
) -> (Result<PixelImage>, Vec<Warning>) {
    let mut input = match marker::Input::new(data) {
        Ok(input) => input,
        Err(error) => return (Err(error), Vec::new()),
    };
    let result = decoder::decode_stream(&mut input, options.max_blocks, Some(options.max_samples))
        .and_then(|decoded| match decoded {
            decoder::Decoded::Dct(image) => pixels::render(&image, options),
            decoder::Decoded::Lossless(image, planes) => {
                pixels::render_lossless(&image, planes, options)
            }
        });
    (result, input.warnings)
}
