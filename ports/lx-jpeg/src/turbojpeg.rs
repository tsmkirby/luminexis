//! Safe Rust counterparts to the TurboJPEG 3 buffer and packed compression APIs.

mod handle;
mod image_file;
mod transform;

pub use handle::{Handle, HandleError, Init};

pub use image_file::{
    load_image, read_image, save_image, write_image, ImageFileFormat, ImageLoadOptions,
    ImagePrecision, ImageSaveOptions, LoadedImage,
};

pub use transform::{
    transform, transform_buffer_size, CoefficientFilter, CoefficientRegion, TransformCrop,
    TransformRequest, TransformSettings,
};

use std::{borrow::Cow, os::raw::c_ulong};

use crate::RawEncodePlane;
use crate::{
    encode, encode_12, encode_lossless, encode_raw, ArithmeticConditioning, CoefficientImage,
    ColorSpace, DctMethod, DecodeOptions, EncodeOptions, Error, ErrorKind, HorizontalCrop,
    JfifHeader, LosslessSettings, Progression, RestartInterval, Result, ScanlineDecoder, Warning,
};

/// Fallibly allocate a caller-owned TurboJPEG byte buffer. Dropping the
/// buffer releases it. Its bytes are initialized to zero for safe Rust access.
pub fn alloc(bytes: usize) -> Option<Vec<u8>> {
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(bytes).ok()?;
    buffer.resize(bytes, 0);
    Some(buffer)
}

/// Chroma subsampling variants in TurboJPEG 3.2 order.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i8)]
pub enum Subsampling {
    #[default]
    Unknown = -1,
    S444,
    S422,
    S420,
    Gray,
    S440,
    S411,
    S441,
    S410,
    S24,
}

impl Subsampling {
    /// Luma sampling factors, or `None` for unknown subsampling.
    pub const fn sampling(self) -> Option<[u8; 2]> {
        Some(match self {
            Self::Unknown => return None,
            Self::S444 | Self::Gray => [1, 1],
            Self::S422 => [2, 1],
            Self::S420 => [2, 2],
            Self::S440 => [1, 2],
            Self::S411 => [4, 1],
            Self::S441 => [1, 4],
            Self::S410 => [4, 2],
            Self::S24 => [2, 4],
        })
    }

    fn planes(self) -> i32 {
        if self == Self::Gray {
            1
        } else {
            3
        }
    }
}

/// Scaling factors supported by the TurboJPEG decompressor, largest first.
pub const SCALING_FACTORS: [(u8, u8); 16] = [
    (2, 1),
    (15, 8),
    (7, 4),
    (13, 8),
    (3, 2),
    (11, 8),
    (5, 4),
    (9, 8),
    (1, 1),
    (7, 8),
    (3, 4),
    (5, 8),
    (1, 2),
    (3, 8),
    (1, 4),
    (1, 8),
];

/// Worst-case JPEG buffer size. Unknown subsampling uses 4:4:4.
pub fn jpeg_buffer_size(width: i32, height: i32, subsampling: Subsampling) -> Option<usize> {
    let [mw, mh] = subsampling
        .sampling()
        .unwrap_or([1, 1])
        .map(|n| u64::from(n) * 8);
    let width = pad(positive(width)?, mw);
    let height = pad(positive(height)?, mh);
    let chroma = if subsampling == Subsampling::Gray {
        0
    } else {
        256 / (mw * mh)
    };
    native_size(
        width
            .checked_mul(height)?
            .checked_mul(2 + chroma)?
            .checked_add(2048)?,
    )
}

/// Padded width of one YUV plane, in samples.
pub fn yuv_plane_width(component: i32, width: i32, subsampling: Subsampling) -> Option<i32> {
    plane_extent(component, width, subsampling, 0)
}

/// Padded height of one YUV plane, in samples.
pub fn yuv_plane_height(component: i32, height: i32, subsampling: Subsampling) -> Option<i32> {
    plane_extent(component, height, subsampling, 1)
}

/// Buffer span of one YUV plane. Zero stride uses the plane width.
pub fn yuv_plane_size(
    component: i32,
    width: i32,
    stride: i32,
    height: i32,
    subsampling: Subsampling,
) -> Option<usize> {
    let width = yuv_plane_width(component, width, subsampling)? as u64;
    let height = yuv_plane_height(component, height, subsampling)? as u64;
    let stride = if stride == 0 {
        width
    } else {
        u64::from(stride.unsigned_abs())
    };
    native_size(stride * (height - 1) + width)
}

/// Contiguous YUV buffer size with the specified power-of-two row alignment.
pub fn yuv_buffer_size(
    width: i32,
    alignment: i32,
    height: i32,
    subsampling: Subsampling,
) -> Option<usize> {
    let alignment = positive(alignment)?;
    if !alignment.is_power_of_two() {
        return None;
    }
    let mut size = 0u64;
    for component in 0..subsampling.planes() {
        let w = yuv_plane_width(component, width, subsampling)? as u64;
        let h = yuv_plane_height(component, height, subsampling)? as u64;
        size = size.checked_add(pad(w, alignment) * h)?;
    }
    native_size(size)
}

fn plane_extent(component: i32, extent: i32, subsampling: Subsampling, axis: usize) -> Option<i32> {
    let factor = u64::from(subsampling.sampling()?[axis]);
    if !(0..subsampling.planes()).contains(&component) {
        return None;
    }
    let rounded = pad(positive(extent)?, factor);
    i32::try_from(if component == 0 {
        rounded
    } else {
        rounded / factor
    })
    .ok()
}

fn positive(value: i32) -> Option<u64> {
    (value > 0).then_some(value as u64)
}

fn pad(size: u64, unit: u64) -> u64 {
    size.div_ceil(unit) * unit
}

fn native_size(size: u64) -> Option<usize> {
    c_ulong::try_from(size).ok()?;
    usize::try_from(size).ok()
}

/// One packed TurboJPEG input raster. Pitch is measured in samples.
pub struct PackedImage<'a, T> {
    pub samples: &'a [T],
    pub width: usize,
    pub height: usize,
    /// Zero selects tightly packed rows.
    pub pitch: usize,
    pub color: ColorSpace,
}

/// TurboJPEG compression parameters for packed-pixel JPEGs.
#[derive(Clone, Debug, Default)]
pub struct CompressOptions<'a> {
    pub quality: Option<u8>,
    pub subsampling: Subsampling,
    /// Default selects grayscale, YCbCr, or YCCK as appropriate.
    pub jpeg_color: ColorSpace,
    pub bottom_up: bool,
    pub fast_dct: bool,
    pub optimize: bool,
    pub progressive: bool,
    pub arithmetic: bool,
    pub lossless: Option<LosslessSettings>,
    pub restart: RestartInterval,
    pub jfif: JfifHeader,
    pub icc_profile: &'a [u8],
}

impl CompressOptions<'_> {
    fn encoder_options(&self, input: ColorSpace) -> Result<EncodeOptions<'_>> {
        let (quality, factors) = match self.lossless {
            Some(_) => (75, [1, 1]),
            None => (
                self.quality
                    .filter(|value| (1..=100).contains(value))
                    .ok_or_else(|| invalid(ErrorKind::InvalidFrame))?,
                self.subsampling
                    .sampling()
                    .ok_or_else(|| invalid(ErrorKind::UnsupportedSampling))?,
            ),
        };
        let color = match (self.jpeg_color, self.subsampling, input) {
            (ColorSpace::Default, Subsampling::Gray, _) => ColorSpace::Gray,
            (ColorSpace::Default, _, ColorSpace::Cmyk) => ColorSpace::Ycck,
            (ColorSpace::Default, _, _) => ColorSpace::YCbCr,
            (color, _, _) => color,
        };
        let jfif = if self.lossless.is_some() {
            matches!(input, ColorSpace::Gray)
        } else {
            matches!(color, ColorSpace::Gray | ColorSpace::YCbCr)
        };
        Ok(EncodeOptions {
            quality: i32::from(quality),
            jpeg_color: color,
            jfif: Some(jfif.then_some(self.jfif)),
            icc_profile: self.icc_profile,
            sampling: Some([factors, [1, 1], [1, 1], factors]),
            dct_method: if self.fast_dct {
                DctMethod::Ifast
            } else {
                DctMethod::Islow
            },
            optimize_huffman: self.optimize,
            arithmetic: self.arithmetic.then(ArithmeticConditioning::default),
            progression: if self.progressive {
                Progression::DefaultScript
            } else {
                Progression::Sequential
            },
            restart: self.restart,
            ..EncodeOptions::default()
        })
    }
}

/// Encode packed bytes with the TurboJPEG `tj3Compress8` defaults.
pub fn compress8(image: PackedImage<'_, u8>, options: &CompressOptions<'_>) -> Result<Vec<u8>> {
    let samples = image.pack(options.bottom_up)?;
    let settings = options.encoder_options(image.color)?;
    if let Some(mut lossless) = options.lossless {
        if !(2..=8).contains(&lossless.precision) {
            lossless.precision = 8;
        }
        encode_lossless(
            &samples,
            image.width,
            image.height,
            image.color,
            lossless,
            &settings,
        )
    } else {
        encode(&samples, image.width, image.height, image.color, &settings)
    }
}

/// Encode packed 12-bit words with the TurboJPEG `tj3Compress12` defaults.
pub fn compress12(image: PackedImage<'_, u16>, options: &CompressOptions<'_>) -> Result<Vec<u8>> {
    let samples = image.pack(options.bottom_up)?;
    let mut settings = options.encoder_options(image.color)?;
    settings.optimize_huffman = false;
    if let Some(mut lossless) = options.lossless {
        if !(9..=12).contains(&lossless.precision) {
            lossless.precision = 12;
        }
        encode_lossless(
            &samples,
            image.width,
            image.height,
            image.color,
            lossless,
            &settings,
        )
    } else {
        encode_12(&samples, image.width, image.height, image.color, &settings)
    }
}

/// Encode packed predictive words with the TurboJPEG `tj3Compress16` defaults.
pub fn compress16(image: PackedImage<'_, u16>, options: &CompressOptions<'_>) -> Result<Vec<u8>> {
    let Some(mut lossless) = options.lossless else {
        return Err(invalid(ErrorKind::UnsupportedProcess));
    };
    if !(13..=16).contains(&lossless.precision) {
        lossless.precision = 16;
    }
    let samples = image.pack(options.bottom_up)?;
    let settings = options.encoder_options(image.color)?;
    encode_lossless(
        &samples,
        image.width,
        image.height,
        image.color,
        lossless,
        &settings,
    )
}

/// Compress a contiguous YUV buffer with power-of-two row alignment.
pub fn compress_from_yuv8(
    samples: &[u8],
    width: u16,
    height: u16,
    alignment: i32,
    options: &CompressOptions<'_>,
) -> Result<Vec<u8>> {
    let planes = yuv_views(samples, width, height, alignment, options.subsampling)?;
    compress_from_yuv_planes8(&planes, width, height, options)
}

fn yuv_views(
    samples: &[u8],
    width: u16,
    height: u16,
    alignment: i32,
    subsampling: Subsampling,
) -> Result<Vec<RawEncodePlane<'_, u8>>> {
    let size = yuv_buffer_size(i32::from(width), alignment, i32::from(height), subsampling)
        .ok_or_else(|| invalid(ErrorKind::InvalidFrame))?;
    let mut rest = samples
        .get(..size)
        .ok_or_else(|| invalid(ErrorKind::InvalidFrame))?;
    let mut planes = Vec::new();
    for component in 0..subsampling.planes() {
        let [width, height] =
            plane_dimensions(component, i32::from(width), i32::from(height), subsampling)?;
        let stride = pad(width as u64, alignment as u64) as usize;
        let (samples, next) = rest.split_at(stride * height);
        rest = next;
        planes.push(RawEncodePlane { samples, stride });
    }
    Ok(planes)
}

/// Compress separate YUV planes. Zero stride uses the packed width of the plane.
pub fn compress_from_yuv_planes8(
    planes: &[RawEncodePlane<'_, u8>],
    width: u16,
    height: u16,
    options: &CompressOptions<'_>,
) -> Result<Vec<u8>> {
    crate::encoder::validate_dimensions(usize::from(width), usize::from(height))?;
    let subsampling = options.subsampling;
    let maximum = subsampling
        .sampling()
        .ok_or_else(|| invalid(ErrorKind::UnsupportedSampling))?;
    if planes.len() != subsampling.planes() as usize {
        return Err(invalid(ErrorKind::InvalidFrame));
    }
    let mut lossy = options.clone();
    lossy.lossless = None;
    let settings = lossy.encoder_options(ColorSpace::ExtRgb)?;
    let color = settings.jpeg_color;
    let count = match color {
        ColorSpace::Gray => 1,
        ColorSpace::YCbCr | ColorSpace::Rgb if planes.len() == 3 => 3,
        _ => return Err(invalid(ErrorKind::UnsupportedColorConversion)),
    };
    let mut storage = Vec::with_capacity(count);
    for (component, plane) in planes.iter().take(count).enumerate() {
        let [input_width, input_height] = plane_dimensions(
            component as i32,
            i32::from(width),
            i32::from(height),
            subsampling,
        )?;
        let stride = if plane.stride == 0 {
            input_width
        } else {
            plane.stride
        };
        let span = stride
            .checked_mul(input_height - 1)
            .and_then(|n| n.checked_add(input_width))
            .ok_or_else(|| invalid(ErrorKind::ResourceLimit))?;
        if stride < input_width || plane.samples.len() < span {
            return Err(invalid(ErrorKind::InvalidFrame));
        }
        let sampling = if component == 0 { maximum } else { [1, 1] };
        let block_extent = |pixels: u16, axis: usize| {
            (usize::from(pixels) * usize::from(sampling[axis]))
                .div_ceil(8 * usize::from(maximum[axis]))
                * 8
        };
        let pitch = block_extent(width, 0);
        let rows = block_extent(height, 1);
        let mut buffer = Vec::new();
        let size = pitch
            .checked_mul(rows)
            .ok_or_else(|| invalid(ErrorKind::ResourceLimit))?;
        buffer
            .try_reserve_exact(size)
            .map_err(|_| invalid(ErrorKind::ResourceLimit))?;
        for y in 0..rows {
            let start = y.min(input_height - 1) * stride;
            let row = &plane.samples[start..start + input_width];
            buffer.extend_from_slice(row);
            buffer.resize(buffer.len() + pitch - input_width, row[input_width - 1]);
        }
        storage.push((buffer, pitch));
    }
    let raw: Vec<_> = storage
        .iter()
        .map(|(samples, stride)| RawEncodePlane {
            samples,
            stride: *stride,
        })
        .collect();
    encode_raw(
        &raw,
        usize::from(width),
        usize::from(height),
        color,
        &settings,
    )
}

fn plane_dimensions(
    component: i32,
    width: i32,
    height: i32,
    subsampling: Subsampling,
) -> Result<[usize; 2]> {
    let width = yuv_plane_width(component, width, subsampling)
        .ok_or_else(|| invalid(ErrorKind::InvalidFrame))?;
    let height = yuv_plane_height(component, height, subsampling)
        .ok_or_else(|| invalid(ErrorKind::InvalidFrame))?;
    Ok([width as usize, height as usize])
}

impl<'a, T: Copy> PackedImage<'a, T> {
    fn pack(&self, bottom_up: bool) -> Result<Cow<'a, [T]>> {
        let channels = match self.color {
            ColorSpace::Gray => 1,
            ColorSpace::Cmyk => 4,
            color => color
                .rgb_input_layout()
                .map(|(_, n)| n)
                .ok_or_else(|| invalid(ErrorKind::UnsupportedColorConversion))?,
        };
        crate::encoder::validate_dimensions(self.width, self.height)?;
        let width = self
            .width
            .checked_mul(channels)
            .ok_or_else(|| invalid(ErrorKind::ResourceLimit))?;
        let stride = if self.pitch == 0 { width } else { self.pitch };
        let span = stride
            .checked_mul(self.height - 1)
            .and_then(|n| n.checked_add(width))
            .ok_or_else(|| invalid(ErrorKind::ResourceLimit))?;
        if stride < width || self.samples.len() < span {
            return Err(invalid(ErrorKind::InvalidFrame));
        }
        if stride == width && !bottom_up {
            return Ok(Cow::Borrowed(&self.samples[..span]));
        }
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(width * self.height)
            .map_err(|_| invalid(ErrorKind::ResourceLimit))?;
        for row in 0..self.height {
            let source = if bottom_up {
                self.height - 1 - row
            } else {
                row
            } * stride;
            samples.extend_from_slice(&self.samples[source..source + width]);
        }
        Ok(Cow::Owned(samples))
    }
}

/// Metadata available after the first SOS header, before decoding coefficients.
#[derive(Debug)]
pub struct JpegHeader {
    pub width: u16,
    pub height: u16,
    pub precision: u8,
    pub subsampling: Subsampling,
    pub color: ColorSpace,
    pub progressive: bool,
    pub arithmetic: bool,
    pub lossless: Option<LosslessSettings>,
    pub scan_low: u8,
    pub jfif: JfifHeader,
    pub icc_profile: Option<Vec<u8>>,
    pub warnings: Vec<Warning>,
}

/// Read image metadata and reassemble a complete ICC profile from APP2 markers.
pub fn decompress_header(jpeg: &[u8]) -> Result<JpegHeader> {
    header_metadata(crate::decoder::read_header(jpeg)?)
}

fn header_metadata(header: crate::decoder::Header<'_>) -> Result<JpegHeader> {
    let image = &header.image;
    let color = match image.components.as_slice() {
        [_] => ColorSpace::Gray,
        [_, _, _] if image.saw_jfif => ColorSpace::YCbCr,
        [_, _, _] if image.adobe_transform == Some(0) => ColorSpace::Rgb,
        [r, g, b]
            if image.adobe_transform.is_none()
                && (image.lossless || [r.id, g.id, b.id] == *b"RGB") =>
        {
            ColorSpace::Rgb
        }
        [_, _, _] => ColorSpace::YCbCr,
        [_, _, _, _] if image.adobe_transform.unwrap_or(0) == 0 => ColorSpace::Cmyk,
        [_, _, _, _] => ColorSpace::Ycck,
        _ => return Err(invalid(ErrorKind::UnsupportedColorConversion)),
    };
    let profile = icc_profile(&header.markers);
    Ok(JpegHeader {
        width: image.width,
        height: image.height,
        precision: image.precision,
        subsampling: header_subsampling(image, color),
        color,
        progressive: image.progressive,
        arithmetic: header.arithmetic,
        lossless: image.lossless.then_some(LosslessSettings {
            precision: image.precision,
            predictor: header.scan_start,
            point_transform: header.scan_low,
        }),
        scan_low: header.scan_low,
        jfif: header.jfif,
        icc_profile: profile,
        warnings: header.warnings,
    })
}

fn header_subsampling(image: &CoefficientImage, color: ColorSpace) -> Subsampling {
    if color == ColorSpace::Gray {
        return Subsampling::Gray;
    }
    let sampling = |component: usize| {
        let plane = &image.components[component];
        [plane.horizontal_sampling, plane.vertical_sampling]
    };
    let luma = sampling(0);
    let matches = |reference| {
        (1..image.components.len())
            .all(|index| sampling(index) == if index == 3 { luma } else { reference })
    };
    for subsamp in [
        Subsampling::S444,
        Subsampling::S422,
        Subsampling::S420,
        Subsampling::S440,
        Subsampling::S411,
        Subsampling::S441,
        Subsampling::S410,
        Subsampling::S24,
    ] {
        let factors = subsamp.sampling().expect("known sampling factors");
        if luma == factors && matches([1, 1]) {
            return subsamp;
        }
        let [h, v] = factors;
        if matches!(subsamp, Subsampling::S422 | Subsampling::S440)
            && luma == [2, 2]
            && matches([v, h])
        {
            return subsamp;
        }
        if subsamp == Subsampling::S444 && luma[0] * luma[1] <= 3 && matches(luma) {
            return subsamp;
        }
    }
    Subsampling::Unknown
}

fn icc_profile(markers: &[crate::Marker<'_>]) -> Option<Vec<u8>> {
    let mut chunks = [None; 255];
    let mut count = 0;
    for marker in markers {
        if marker.code != 0xe2 {
            continue;
        }
        let Some(data) = marker.payload.strip_prefix(b"ICC_PROFILE\0") else {
            continue;
        };
        let [sequence, total, payload @ ..] = data else {
            continue;
        };
        if *sequence == 0 || sequence > total || (count != 0 && count != *total) {
            return None;
        }
        count = *total;
        if chunks[usize::from(*sequence - 1)]
            .replace(payload)
            .is_some()
        {
            return None;
        }
    }
    let mut profile = Vec::new();
    for chunk in &chunks[..usize::from(count)] {
        profile.extend_from_slice((*chunk)?);
    }
    (!profile.is_empty()).then_some(profile)
}

/// Crop measured in scaled pixels. Zero width or height extends to that edge.
#[derive(Clone, Copy, Debug, Default)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// TurboJPEG decompression parameters for packed-pixel output.
#[derive(Clone, Debug)]
pub struct DecompressOptions {
    pub scale: (u8, u8),
    pub crop: Region,
    pub bottom_up: bool,
    pub fast_dct: bool,
    pub fast_upsample: bool,
    /// A limit on source pixels. Zero disables this check.
    pub max_pixels: u64,
    pub max_blocks: usize,
    pub max_samples: usize,
}

impl Default for DecompressOptions {
    fn default() -> Self {
        let decode = DecodeOptions::default();
        Self {
            scale: (1, 1),
            crop: Region::default(),
            bottom_up: false,
            fast_dct: false,
            fast_upsample: false,
            max_pixels: 0,
            max_blocks: decode.max_blocks,
            max_samples: decode.max_samples,
        }
    }
}

/// Geometry written to the packed destination and any decoder warnings.
#[derive(Debug)]
pub struct Decompressed {
    pub width: usize,
    pub height: usize,
    pub precision: u8,
    pub warnings: Vec<Warning>,
}

/// Decode 8-bit samples to caller-owned packed storage. Pitch is in samples.
pub fn decompress8(
    jpeg: &[u8],
    output: &mut [u8],
    pitch: usize,
    color: ColorSpace,
    options: &DecompressOptions,
) -> Result<Decompressed> {
    decompress_packed(jpeg, output, pitch, color, options, 8, |sample| {
        sample as u8
    })
}

/// Decode up to 12 bits, including promotion of lossy 8-bit input to 12 bits.
pub fn decompress12(
    jpeg: &[u8],
    output: &mut [u16],
    pitch: usize,
    color: ColorSpace,
    options: &DecompressOptions,
) -> Result<Decompressed> {
    decompress_packed(jpeg, output, pitch, color, options, 12, |sample| sample)
}

/// Decode 13- through 16-bit predictive JPEG to packed unsigned words.
pub fn decompress16(
    jpeg: &[u8],
    output: &mut [u16],
    pitch: usize,
    color: ColorSpace,
    options: &DecompressOptions,
) -> Result<Decompressed> {
    decompress_packed(jpeg, output, pitch, color, options, 16, |sample| sample)
}

fn decompress_packed<T>(
    jpeg: &[u8],
    output: &mut [T],
    pitch: usize,
    color: ColorSpace,
    options: &DecompressOptions,
    bits: u8,
    convert: impl Fn(u16) -> T,
) -> Result<Decompressed> {
    decompress_packed_with_header(jpeg, output, pitch, color, options, None, (bits, convert), None)
}

type DecodeTables = (crate::decoder::CodingTables, usize);

#[allow(clippy::too_many_arguments)]
fn decompress_packed_with_header<T>(
    jpeg: &[u8],
    output: &mut [T],
    pitch: usize,
    color: ColorSpace,
    options: &DecompressOptions,
    header: Option<&JpegHeader>,
    (bits, convert): (u8, impl Fn(u16) -> T),
    tables: Option<DecodeTables>,
) -> Result<Decompressed> {
    if !matches!(color, ColorSpace::Gray | ColorSpace::Cmyk) && color.rgb_input_layout().is_none() {
        return Err(invalid(ErrorKind::UnsupportedColorConversion));
    }
    if !SCALING_FACTORS.contains(&options.scale) {
        return Err(invalid(ErrorKind::InvalidScale));
    }
    let parsed;
    let header = if let Some(header) = header {
        header
    } else {
        parsed = decompress_header(jpeg)?;
        &parsed
    };
    let original = header.precision;
    let lossless = header.lossless.is_some();
    let precision = match (bits, lossless, original) {
        (8, _, 2..=8) | (12, true, 9..=12) | (16, true, 13..=16) => original,
        (12, false, 8 | 12) => 12,
        _ => return Err(invalid(ErrorKind::UnsupportedPrecision)),
    };
    if options.max_pixels != 0
        && u64::from(header.width) * u64::from(header.height) > options.max_pixels
    {
        return Err(invalid(ErrorKind::ResourceLimit));
    }
    let (num, den) = if lossless { (1, 1) } else { options.scale };
    let scaled = |extent| (u32::from(extent) * u32::from(num)).div_ceil(u32::from(den));
    let full_width = scaled(header.width);
    let full_height = scaled(header.height);
    let Region {
        x,
        y,
        width,
        height,
    } = options.crop;
    let region = x != 0 || y != 0 || width != 0 || height != 0;
    let clip = |offset: u32, length: u32, bound: u32| {
        let room = bound.checked_sub(offset)?;
        if room == 0 || length > room {
            None
        } else {
            Some(if length == 0 { room } else { length })
        }
    };
    let width = clip(x, width, full_width).ok_or_else(|| invalid(ErrorKind::InvalidCrop))?;
    let height = clip(y, height, full_height).ok_or_else(|| invalid(ErrorKind::InvalidCrop))?;
    if region {
        let factors = header
            .subsampling
            .sampling()
            .ok_or_else(|| invalid(ErrorKind::UnsupportedSampling))?;
        if lossless || !x.is_multiple_of(scaled(u16::from(factors[0]) * 8)) {
            return Err(invalid(ErrorKind::InvalidCrop));
        }
    }
    let decode = DecodeOptions {
        color_space: color,
        output_precision: Some(precision),
        dct_method: if options.fast_dct {
            DctMethod::Ifast
        } else {
            DctMethod::Islow
        },
        fancy_upsampling: !options.fast_upsample,
        scale_num: u32::from(num),
        scale_denom: u32::from(den),
        max_blocks: options.max_blocks,
        max_samples: options.max_samples,
        ..DecodeOptions::default()
    };
    let horizontal = (x != 0 || width != full_width).then_some(HorizontalCrop { x, width });
    let mut decoder = match tables {
        Some((tables, limit)) => ScanlineDecoder::with_tables(jpeg, decode, horizontal, tables, limit)?,
        None => ScanlineDecoder::new(jpeg, decode, horizontal)?,
    };
    if decoder.x_offset() != x as usize || decoder.width() != width as usize {
        return Err(invalid(ErrorKind::InvalidCrop));
    }
    let (width, height) = (width as usize, height as usize);
    let stride = width * decoder.components();
    let pitch = if pitch == 0 { stride } else { pitch };
    let span = pitch
        .checked_mul(height - 1)
        .and_then(|n| n.checked_add(stride))
        .ok_or_else(|| invalid(ErrorKind::ResourceLimit))?;
    if pitch < stride || output.len() < span {
        return Err(invalid(ErrorKind::InvalidFrame));
    }
    if y != 0 && decoder.skip_scanlines(y as usize)? != y as usize {
        return Err(invalid(ErrorKind::InvalidCrop));
    }
    let mut row = vec![0; stride];
    for y in 0..height {
        let target = if options.bottom_up { height - 1 - y } else { y } * pitch;
        if decoder.read_scanlines(&mut row) != 1 {
            return Err(invalid(ErrorKind::Truncated));
        }
        for (dest, &sample) in output[target..target + stride].iter_mut().zip(&row) {
            *dest = convert(sample);
        }
    }
    Ok(Decompressed {
        width,
        height,
        precision,
        warnings: decoder.warnings().to_vec(),
    })
}

/// Caller-owned planar destination. Zero stride selects the padded plane width.
pub struct YuvPlaneMut<'a> {
    pub samples: &'a mut [u8],
    pub stride: usize,
}

/// Convert packed samples to a contiguous, row-aligned YUV buffer.
pub fn encode_yuv8(
    image: PackedImage<'_, u8>,
    output: &mut [u8],
    alignment: i32,
    options: &CompressOptions<'_>,
) -> Result<()> {
    let width = i32::try_from(image.width).map_err(|_| invalid(ErrorKind::ResourceLimit))?;
    let height = i32::try_from(image.height).map_err(|_| invalid(ErrorKind::ResourceLimit))?;
    let mut planes = yuv_views_mut(output, width, height, alignment, options.subsampling)?;
    encode_yuv_planes8(image, &mut planes, options)
}

/// Convert packed samples to separate, caller-owned YUV planes.
pub fn encode_yuv_planes8(
    image: PackedImage<'_, u8>,
    planes: &mut [YuvPlaneMut<'_>],
    options: &CompressOptions<'_>,
) -> Result<()> {
    let subsampling = options.subsampling;
    let sampling = subsampling
        .sampling()
        .ok_or_else(|| invalid(ErrorKind::UnsupportedSampling))?;
    if planes.len() != subsampling.planes() as usize {
        return Err(invalid(ErrorKind::InvalidFrame));
    }
    let width = i32::try_from(image.width).map_err(|_| invalid(ErrorKind::ResourceLimit))?;
    let height = i32::try_from(image.height).map_err(|_| invalid(ErrorKind::ResourceLimit))?;
    let mut layout = [(0, 0); 3];
    for (i, plane) in planes.iter().enumerate() {
        let [width, height] = plane_dimensions(i as i32, width, height, subsampling)?;
        layout[i] = (
            width,
            checked_stride(plane.stride, width, height, plane.samples.len())?,
        );
    }
    let samples = image.pack(options.bottom_up)?;
    let color = if subsampling == Subsampling::Gray {
        ColorSpace::Gray
    } else {
        ColorSpace::YCbCr
    };
    if options.jpeg_color != ColorSpace::Default && options.jpeg_color != color {
        return Err(invalid(ErrorKind::UnsupportedColorConversion));
    }
    let source = crate::encoder::samples::convert_yuv(
        &samples,
        [image.width, image.height],
        image.color,
        color,
        sampling.map(usize::from),
    )?;
    for ((plane, samples), (width, stride)) in planes.iter_mut().zip(source).zip(layout) {
        for (y, row) in samples.chunks_exact(width).enumerate() {
            plane.samples[y * stride..][..width].copy_from_slice(row);
        }
    }
    Ok(())
}

/// Packed destination for conversion from planar YUV samples.
pub struct PackedDestination<'a> {
    pub samples: &'a mut [u8],
    pub pitch: usize,
    pub color: ColorSpace,
    pub bottom_up: bool,
}

/// Convert contiguous YUV input to packed bytes with box upsampling.
pub fn decode_yuv8(
    input: &[u8],
    size: [u16; 2],
    alignment: i32,
    subsampling: Subsampling,
    output: PackedDestination<'_>,
) -> Result<()> {
    let [width, height] = size;
    let planes = yuv_views(input, width, height, alignment, subsampling)?;
    decode_yuv_planes8(&planes, size, subsampling, output)
}

/// Convert separate YUV planes to packed bytes with box upsampling.
pub fn decode_yuv_planes8(
    input: &[RawEncodePlane<'_, u8>],
    size: [u16; 2],
    subsampling: Subsampling,
    output: PackedDestination<'_>,
) -> Result<()> {
    let PackedDestination {
        samples: output,
        pitch,
        color,
        bottom_up,
    } = output;
    let sampling = subsampling
        .sampling()
        .ok_or_else(|| invalid(ErrorKind::UnsupportedSampling))?;
    let gray = subsampling == Subsampling::Gray;
    if input.len() != subsampling.planes() as usize {
        return Err(invalid(ErrorKind::InvalidFrame));
    }
    if color != ColorSpace::Gray && color.rgb_input_layout().is_none() {
        return Err(invalid(ErrorKind::UnsupportedColorConversion));
    }
    let conversion = crate::color::Conversion::for_yuv(gray, color)?;
    let [width, height] = size.map(usize::from);
    let row_len = width * conversion.components;
    let pitch = checked_stride(pitch, row_len, height, output.len())?;
    let mut planes = Vec::with_capacity(conversion.planes);
    for (i, plane) in input.iter().take(conversion.planes).enumerate() {
        let [w, h] = plane_dimensions(i as i32, width as i32, height as i32, subsampling)?;
        let stride = checked_stride(plane.stride, w, h, plane.samples.len())?;
        let mut samples = Vec::new();
        let count = w
            .checked_mul(h)
            .ok_or_else(|| invalid(ErrorKind::ResourceLimit))?;
        samples
            .try_reserve_exact(count)
            .map_err(|_| invalid(ErrorKind::ResourceLimit))?;
        for y in 0..h {
            samples.extend(
                plane.samples[y * stride..][..w]
                    .iter()
                    .map(|&sample| u16::from(sample)),
            );
        }
        let [horizontal, vertical] = if i == 0 {
            [1, 1]
        } else {
            sampling.map(usize::from)
        };
        planes.push(crate::upsample::Plane {
            width: w,
            height: h,
            horizontal,
            vertical,
            fancy: false,
            samples,
        });
    }
    let raster = crate::pixels::DctRaster {
        precision: 8,
        width,
        height,
        x_offset: 0,
        planes,
        conversion,
    };
    let pixels = crate::pixels::interleave(&raster, DecodeOptions::default(), None, width)?;
    for (y, row) in pixels.samples.chunks_exact(row_len).enumerate() {
        let start = if bottom_up { height - 1 - y } else { y } * pitch;
        for (out, &sample) in output[start..][..row_len].iter_mut().zip(row) {
            *out = sample as u8;
        }
    }
    Ok(())
}

fn checked_stride(pitch: usize, width: usize, height: usize, len: usize) -> Result<usize> {
    let pitch = if pitch == 0 { width } else { pitch };
    if width == 0 || height == 0 || pitch < width {
        return Err(invalid(ErrorKind::InvalidFrame));
    }
    let span = pitch
        .checked_mul(height - 1)
        .and_then(|n| n.checked_add(width))
        .ok_or_else(|| invalid(ErrorKind::ResourceLimit))?;
    if len < span {
        return Err(invalid(ErrorKind::InvalidFrame));
    }
    Ok(pitch)
}

fn yuv_views_mut(
    output: &mut [u8],
    width: i32,
    height: i32,
    alignment: i32,
    subsampling: Subsampling,
) -> Result<Vec<YuvPlaneMut<'_>>> {
    let alignment = positive(alignment)
        .filter(|n| n.is_power_of_two())
        .ok_or_else(|| invalid(ErrorKind::InvalidFrame))?;
    let mut rest = output;
    let mut planes = Vec::new();
    for component in 0..subsampling.planes() {
        let [width, height] = plane_dimensions(component, width, height, subsampling)?;
        let stride = usize::try_from(pad(width as u64, alignment))
            .map_err(|_| invalid(ErrorKind::ResourceLimit))?;
        let len = stride
            .checked_mul(height)
            .ok_or_else(|| invalid(ErrorKind::ResourceLimit))?;
        let (samples, next) = rest
            .split_at_mut_checked(len)
            .ok_or_else(|| invalid(ErrorKind::InvalidFrame))?;
        planes.push(YuvPlaneMut { samples, stride });
        rest = next;
    }
    Ok(planes)
}

/// Decode to a contiguous, row-aligned 8-bit YUV buffer.
pub fn decompress_to_yuv8(
    jpeg: &[u8],
    output: &mut [u8],
    alignment: i32,
    options: &DecompressOptions,
) -> Result<()> {
    let (width, height, subsampling) = yuv_output_layout(jpeg, options)?;
    let mut planes = yuv_views_mut(output, width, height, alignment, subsampling)?;
    decode_yuv_planes(jpeg, &mut planes, width, height, subsampling, options)
}

/// Decode YUV or grayscale JPEG into separate caller-owned planes.
pub fn decompress_to_yuv_planes8(
    jpeg: &[u8],
    planes: &mut [YuvPlaneMut<'_>],
    options: &DecompressOptions,
) -> Result<()> {
    let (width, height, subsampling) = yuv_output_layout(jpeg, options)?;
    decode_yuv_planes(jpeg, planes, width, height, subsampling, options)
}

fn yuv_output_layout(jpeg: &[u8], options: &DecompressOptions) -> Result<(i32, i32, Subsampling)> {
    if !SCALING_FACTORS.contains(&options.scale) {
        return Err(invalid(ErrorKind::InvalidScale));
    }
    let header = decompress_header(jpeg)?;
    if header.precision != 8 || header.lossless.is_some() {
        return Err(invalid(ErrorKind::UnsupportedPrecision));
    }
    if !matches!(
        header.color,
        ColorSpace::Gray | ColorSpace::Rgb | ColorSpace::YCbCr
    ) || header.subsampling == Subsampling::Unknown
    {
        return Err(invalid(ErrorKind::UnsupportedSampling));
    }
    let (num, den) = options.scale;
    if options.max_pixels != 0
        && u64::from(header.width) * u64::from(header.height) > options.max_pixels
    {
        return Err(invalid(ErrorKind::ResourceLimit));
    }
    let scale = |extent| (u32::from(extent) * u32::from(num)).div_ceil(u32::from(den)) as i32;
    Ok((
        scale(header.width),
        scale(header.height),
        header.subsampling,
    ))
}

fn decode_yuv_planes(
    jpeg: &[u8],
    planes: &mut [YuvPlaneMut<'_>],
    width: i32,
    height: i32,
    subsampling: Subsampling,
    options: &DecompressOptions,
) -> Result<()> {
    if planes.len() != subsampling.planes() as usize {
        return Err(invalid(ErrorKind::InvalidFrame));
    }
    let mut dimensions = [[0; 2]; 3];
    for (i, plane) in planes.iter().enumerate() {
        let [width, height] = plane_dimensions(i as i32, width, height, subsampling)?;
        let stride = if plane.stride == 0 {
            width
        } else {
            plane.stride
        };
        let span = stride
            .checked_mul(height - 1)
            .and_then(|len| len.checked_add(width))
            .ok_or_else(|| invalid(ErrorKind::ResourceLimit))?;
        if stride < width || plane.samples.len() < span {
            return Err(invalid(ErrorKind::InvalidFrame));
        }
        dimensions[i] = [width, height];
    }
    let (num, den) = options.scale;
    let decode = DecodeOptions {
        scale_num: u32::from(num),
        scale_denom: u32::from(den),
        dct_method: if (num, den) == (1, 1) && options.fast_dct {
            DctMethod::Ifast
        } else {
            DctMethod::Islow
        },
        max_blocks: options.max_blocks,
        max_samples: options.max_samples,
        ..DecodeOptions::default()
    };
    let raw = crate::pixels::decode_raw_layout(jpeg, decode, Some(&dimensions[..planes.len()]))?;
    for (plane, component) in planes.iter_mut().zip(raw.components) {
        let width = component.width as usize;
        let stride = if plane.stride == 0 {
            width
        } else {
            plane.stride
        };
        for (y, row) in component.samples.chunks_exact(width).enumerate() {
            for (dest, &sample) in plane.samples[y * stride..][..width].iter_mut().zip(row) {
                *dest = sample as u8;
            }
        }
    }
    Ok(())
}

fn invalid(kind: ErrorKind) -> Error {
    Error { kind, offset: 0 }
}
