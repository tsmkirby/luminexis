//! Rust port of libjpeg-turbo 3.2.1.
//!
//! The encoder takes packed sample buffers and emits a JPEG byte stream. The
//! decoder exposes whole-image pixels and intermediate DCT coefficient
//! planes. DCT coefficients are signed and in natural (row-major frequency)
//! order. See the P4-88 task log for implemented and verified coverage.
#![deny(unsafe_op_in_unsafe_fn)]

mod buffered;
mod color;
mod decoder;
pub mod diagnostics;
mod dimensions;
mod encoder;
mod huffman;
mod idct;
mod marker;
mod pixels;
#[cfg(feature = "stage-profile")]
#[doc(hidden)]
pub mod profile;
mod quantize;
mod scanlines;
mod streaming;
pub mod turbojpeg;
mod upsample;

use std::{error::Error as StdError, fmt};

pub use buffered::{has_multiple_scans, BufferedDecoder};
pub use dimensions::{
    calc_jpeg_dimensions, calc_output_dimensions, core_output_dimensions, ComponentDimensions,
    CoreOutputDimensions, JpegDimensions, OutputDimensions,
};
pub use encoder::coefficients::{
    copy_critical_parameters, write_coefficients, CriticalComponent, CriticalParameters,
};
pub use encoder::lossless::{encode_lossless, LosslessSettings};
pub use encoder::raw::RawEncoder;
pub use encoder::scanlines::{JpegDestination, ScanlineEncoder, ScanlineEncoding};
pub use encoder::transcode::{
    drop_jpeg, transform, AdjustedTransform, CropMode, CropSpec, MarkerCopy, Transform,
    TransformCoefficients, TransformOptions, TransformWithMarkers, TransformWorkspace,
};
pub use encoder::{
    encode, encode_12, encode_abbreviated, encode_abbreviated_12, encode_raw, encode_raw_12,
    encode_rgb, encode_rgb_rows, encode_tables, quality_scale, FillRows, RunStrips,
    scale_quantization_table, ArithmeticConditioning, EncodeOptions, HuffmanTable, HuffmanTables, JfifHeader, Marker,
    Progression, RawEncodePlane, RestartInterval, Scan, SentTables,
};
pub use marker::{RestartAction, RestartMismatch, SavedMarker};
pub use pixels::{decode_raw, RawComponent, RawDecoder, RawImage, RawImcu};
pub use scanlines::{HorizontalCrop, ScanlineDecoder};
pub use streaming::{ScanStatus, StreamingDecoder};

pub type Block = [i16; 64];
pub type QuantizationTable = [u16; 64];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorKind {
    EmptyInput,
    InputClosed,
    MissingSoi,
    Truncated,
    InvalidMarker,
    DuplicateSoi,
    DuplicateSof,
    MissingSof,
    MissingSos,
    NoImage,
    UnexpectedAdditionalScan,
    UnsupportedSof {
        marker: u8,
    },
    EmptyImage,
    ImageTooBig {
        maximum: u16,
    },
    TooManyComponents {
        count: u8,
        maximum: u8,
    },
    InvalidSamplingFactors,
    InterleavedMcuTooLarge,
    UnsupportedDataPrecision {
        precision: u8,
    },
    InvalidQuantizationTableIndex {
        index: u8,
    },
    InvalidArithmeticTableIndex {
        index: u8,
    },
    InvalidArithmeticConditioning {
        value: u8,
    },
    MissingQuantizationTable {
        index: u8,
    },
    MissingHuffmanTable {
        index: u8,
    },
    InvalidScanProgression {
        start: u8,
        end: u8,
        high: u8,
        low: u8,
    },
    UnknownMarker {
        marker: u8,
    },
    InvalidFrame,
    InvalidScan,
    InvalidComponentId {
        id: u8,
    },
    NoOutputScan,
    InvalidTable,
    InvalidHuffmanTable,
    InvalidHuffmanTableIndex {
        index: u8,
    },
    MissingTable,
    InvalidHuffmanCode,
    InvalidArithmeticCode,
    BadRestart,
    InvalidRestartInterval {
        interval: u16,
        mcus_per_row: usize,
    },
    UnsupportedProcess,
    UnsupportedColorConversion,
    UnsupportedSampling,
    InvalidScale,
    InvalidCrop,
    ImperfectTransform,
    MismatchedDropSampling {
        component: u8,
        vertical: bool,
        canvas: [u8; 2],
        insert: [u8; 2],
    },
    MismatchedQuantizationTable {
        index: u8,
    },
    UnsupportedScanlineOperation,
    UnsupportedQuantization,
    InvalidColormap,
    TooManyQuantizationComponents,
    TooFewQuantizationColors {
        minimum: u16,
    },
    TooManyQuantizationColors {
        maximum: u16,
    },
    UnsupportedPrecision,
    ResourceLimit,
    ScanLimitExceeded { limit: usize },
}

impl ErrorKind {
    /// Returns the libjpeg-turbo 3.2.1 JPEG 8 ABI message code for diagnostics
    /// with a specific reference equivalent.
    pub fn jpeg_code(self) -> Option<u16> {
        Some(match self {
            Self::InvalidComponentId { .. } => 4,
            Self::InvalidHuffmanTable => 9,
            Self::InvalidMarker => 12,
            Self::InterleavedMcuTooLarge => 14,
            Self::UnsupportedDataPrecision { .. } => 16,
            Self::InvalidScanProgression { .. } => 17,
            Self::InvalidSamplingFactors => 19,
            Self::TooManyComponents { .. } => 27,
            Self::UnsupportedColorConversion => 28,
            Self::InvalidArithmeticTableIndex { .. } => 29,
            Self::InvalidArithmeticConditioning { .. } => 30,
            Self::InvalidHuffmanTableIndex { .. } => 31,
            Self::InvalidQuantizationTableIndex { .. } => 32,
            Self::EmptyImage => 33,
            Self::UnexpectedAdditionalScan => 36,
            Self::UnsupportedSampling => 39,
            Self::ImageTooBig { .. } => 42,
            Self::EmptyInput => 43,
            Self::UnsupportedScanlineOperation => 48,
            Self::MissingHuffmanTable { .. } => 52,
            Self::NoImage => 53,
            Self::MissingQuantizationTable { .. } => 54,
            Self::MissingSoi => 55,
            Self::TooManyQuantizationComponents => 57,
            Self::TooFewQuantizationColors { .. } => 58,
            Self::TooManyQuantizationColors { .. } => 59,
            Self::DuplicateSof => 60,
            Self::MissingSos => 61,
            Self::UnsupportedSof { .. } => 62,
            Self::DuplicateSoi => 63,
            Self::MissingSof => 64,
            Self::UnknownMarker { .. } => 70,
            Self::InvalidCrop => 72,
            Self::BadRestart | Self::InvalidRestartInterval { .. } => 128,
            _ => return None,
        })
    }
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
    PrematureEntropyMarker,
    InvalidArithmeticCode,
    InvalidProgression {
        component: usize,
        coefficient: usize,
    },
    NonSequentialScan,
    TooManyScanlines,
    UnknownAdobeTransform {
        transform: u8,
    },
    UnknownJfifRevision {
        major: u8,
        minor: u8,
    },
    InvalidHuffmanCode,
    RestartResync {
        actual: u8,
        expected: u8,
    },
    ExtraneousBytes {
        count: usize,
        next_marker: u8,
    },
}

impl WarningKind {
    /// Returns the libjpeg-turbo 3.2.1 JPEG 8 ABI message code.
    pub fn jpeg_code(self) -> u16 {
        match self {
            Self::UnknownAdobeTransform { .. } => 116,
            Self::InvalidArithmeticCode => 117,
            Self::InvalidProgression { .. } => 118,
            Self::ExtraneousBytes { .. } => 119,
            Self::PrematureEntropyMarker => 120,
            Self::InvalidHuffmanCode => 121,
            Self::UnknownJfifRevision { .. } => 122,
            Self::PrematureEndOfFile => 123,
            Self::RestartResync { .. } => 124,
            Self::NonSequentialScan => 125,
            Self::TooManyScanlines => 126,
        }
    }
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

/// Output color space for the decoder.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum ColorSpace {
    #[default]
    Default,
    Gray,
    Rgb,
    ExtRgb,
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
    /// One packed RGB565 word per pixel.
    Rgb565,
    /// Pass through components of a JPEG whose color space is unknown.
    Unknown,
}

/// Dithering mode. RGB565 uses ordered dithering for both non-None modes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DitherMode {
    None,
    Ordered,
    #[default]
    FloydSteinberg,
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
    pub dither_mode: DitherMode,
    /// Request palette quantization with this upper bound on colors.
    pub desired_colors: Option<u16>,
    /// Use an image-adaptive palette for three-component output.
    /// Other supported layouts use one-pass quantization.
    pub two_pass_quantization: bool,
    /// Estimate unresolved low-frequency coefficients in buffered output.
    pub block_smoothing: bool,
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
            dither_mode: DitherMode::default(),
            desired_colors: None,
            two_pass_quantization: true,
            block_smoothing: true,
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
    /// Interleaved unsigned samples, from the top-left pixel. For RGB565,
    /// each element holds a packed word regardless of the sample precision.
    pub samples: Vec<u16>,
    /// Component-major palette. When present, each sample is a palette index.
    pub colormap: Option<Vec<Vec<u16>>>,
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
    decode_pixels(data, options, None)
}

/// Renders a DCT JPEG with a caller-supplied palette in output component order.
/// The output must have three color components, such as RGB or BGR.
pub fn decode_with_palette(
    data: &[u8],
    options: DecodeOptions,
    palette: &[[u16; 3]],
) -> Result<PixelImage> {
    decode_pixels(data, options, Some(palette)).0
}

fn decode_pixels(
    data: &[u8],
    options: DecodeOptions,
    palette: Option<&[[u16; 3]]>,
) -> (Result<PixelImage>, Vec<Warning>) {
    let mut input = match marker::Input::new(data) {
        Ok(input) => input,
        Err(error) => return (Err(error), Vec::new()),
    };
    #[cfg(feature = "stage-profile")]
    let stage_timer = crate::profile::Timer::start(crate::profile::Stage::Entropy);
    let decode = |input: &mut _| {
        decoder::decode_stream(input, options.max_blocks, Some(options.max_samples))
            .map(decoder::PixelSource::Planes)
    };
    #[cfg(target_arch = "x86_64")]
    let decoded = if palette.is_none() {
        decoder::decode_pixel_stream(&mut input, options)
    } else {
        decode(&mut input)
    };
    #[cfg(not(target_arch = "x86_64"))]
    let decoded = decode(&mut input);
    #[cfg(feature = "stage-profile")]
    drop(stage_timer);
    use decoder::{Decoded, PixelSource};
    let result = decoded.and_then(|source| match source {
        #[cfg(target_arch = "x86_64")]
        PixelSource::Rendered(image) => Ok(image),
        PixelSource::Planes(Decoded::Dct(image)) => pixels::render(&image, options, palette),
        PixelSource::Planes(Decoded::Lossless(..)) if palette.is_some() => Err(Error {
            kind: ErrorKind::UnsupportedQuantization,
            offset: 0,
        }),
        PixelSource::Planes(Decoded::Lossless(image, planes)) => {
            pixels::render_lossless(&image, planes, options)
        }
    });
    (result, input.cursor.warnings)
}
