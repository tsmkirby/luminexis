// Derived from libjpeg-turbo 3.2.1 turbojpeg.c.
// See LICENSE.md and README.ijg.

use crate::decoder::{read_header, read_transcode_source};
use crate::encoder::transcode::{is_exif, transcode_source, FilterRow, TranscodeOutput};
use crate::{
    ArithmeticConditioning, Block, CropSpec, ErrorKind, MarkerCopy, Progression, RestartInterval,
    Result, Transform, TransformOptions,
};

use super::{header_subsampling, icc_profile, invalid, jpeg_buffer_size, Subsampling};

#[derive(Clone, Copy, Debug)]
pub struct TransformCrop {
    pub x: u32,
    pub y: u32,
    /// Zero extends to the right edge.
    pub width: u32,
    /// Zero extends to the bottom edge.
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TransformRequest {
    pub operation: Transform,
    pub crop: Option<TransformCrop>,
    pub perfect: bool,
    pub trim: bool,
    pub grayscale: bool,
    pub no_output: bool,
    pub copy_none: bool,
    pub optimize: bool,
    pub progressive: bool,
    pub arithmetic: bool,
    pub filter: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct TransformSettings<'a> {
    pub copy_markers: MarkerCopy,
    pub icc_profile: &'a [u8],
    pub optimize: bool,
    pub progressive: bool,
    pub arithmetic: bool,
    pub restart: RestartInterval,
    pub max_blocks: usize,
}

impl Default for TransformSettings<'_> {
    fn default() -> Self {
        Self {
            copy_markers: MarkerCopy::All,
            icc_profile: &[],
            optimize: false,
            progressive: false,
            arithmetic: false,
            restart: RestartInterval::None,
            max_blocks: TransformOptions::default().max_blocks,
        }
    }
}

/// An array or plane region in TurboJPEG coefficient coordinates. Eight
/// coordinate units span one block, and each supplied block has 64 values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CoefficientRegion {
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

pub type CoefficientFilter<'a> =
    dyn FnMut(&mut [Block], CoefficientRegion, CoefficientRegion, usize, usize) -> Result<()> + 'a;

fn operation(request: &TransformRequest) -> Result<bool> {
    match request.operation {
        Transform::Roll | Transform::Wipe => Err(invalid(ErrorKind::UnsupportedProcess)),
        operation => Ok(operation.transposes()),
    }
}

fn destination_subsampling(src: Subsampling, request: &TransformRequest) -> Result<Subsampling> {
    use Subsampling::*;
    let transpose = operation(request)?;
    Ok(match (src, transpose, request.grayscale) {
        (_, _, true) => Gray,
        (S422, true, false) => S440,
        (S440, true, false) => S422,
        (S411, true, false) => S441,
        (S441, true, false) => S411,
        (S410, true, false) => S24,
        (S24, true, false) => S410,
        (src, _, false) => src,
    })
}

fn check_alignment(crop: TransformCrop, subsampling: Subsampling) -> Result<()> {
    let [h, v] = subsampling
        .sampling()
        .ok_or_else(|| invalid(ErrorKind::UnsupportedSampling))?;
    if !crop.x.is_multiple_of(u32::from(h) * 8) || !crop.y.is_multiple_of(u32::from(v) * 8) {
        return Err(invalid(ErrorKind::InvalidCrop));
    }
    Ok(())
}

fn copy_mode(request: &TransformRequest, settings: &TransformSettings<'_>) -> MarkerCopy {
    if request.copy_none {
        MarkerCopy::None
    } else {
        settings.copy_markers
    }
}

fn copies_icc(mode: MarkerCopy) -> bool {
    matches!(mode, MarkerCopy::All | MarkerCopy::Icc)
}

/// Compute the TurboJPEG upper buffer size using the image header and marker
/// sizes. EXIF, comments and ICC profiles are counted as in the pinned ABI.
pub fn transform_buffer_size(
    jpeg: &[u8],
    request: &TransformRequest,
    settings: &TransformSettings<'_>,
) -> Result<usize> {
    let header = read_header(jpeg)?;
    let image = &header.image;
    let source = header_subsampling(image, crate::color::encoded_color(image));
    let sub = destination_subsampling(source, request)?;
    let mut width = u32::from(image.width);
    let mut height = u32::from(image.height);
    if request.operation.transposes() {
        std::mem::swap(&mut width, &mut height);
    }
    if let Some(crop) = request.crop {
        check_alignment(crop, sub)?;
        let available_width = width
            .checked_sub(crop.x)
            .filter(|&v| v > 0)
            .ok_or_else(|| invalid(ErrorKind::InvalidCrop))?;
        let available_height = height
            .checked_sub(crop.y)
            .filter(|&v| v > 0)
            .ok_or_else(|| invalid(ErrorKind::InvalidCrop))?;
        width = if crop.width == 0 {
            available_width
        } else {
            crop.width
        };
        height = if crop.height == 0 {
            available_height
        } else {
            crop.height
        };
        if width > available_width || height > available_height {
            return Err(invalid(ErrorKind::InvalidCrop));
        }
    }
    let max_size = || invalid(ErrorKind::ResourceLimit);
    let size = jpeg_buffer_size(width as i32, height as i32, sub).ok_or_else(max_size)?;
    let mode = copy_mode(request, settings);
    let profile_size = if copies_icc(mode) {
        icc_profile(&header.markers).map_or(0, |profile| profile.len())
    } else {
        settings.icc_profile.len()
    };
    let profile_size = if profile_size == 0 {
        0
    } else {
        profile_size.checked_add(18).ok_or_else(max_size)?
    };
    header
        .markers
        .iter()
        .filter(|m| !matches!(m.code, 0xe0 | 0xe2 | 0xee) && mode.selects(m.code))
        .try_fold(
            size.checked_add(profile_size).ok_or_else(max_size)?,
            |size, marker| {
                size.checked_add(marker.payload.len() + 4)
                    .ok_or_else(max_size)
            },
        )
}

/// Transform one source into one or more DCT JPEGs. Filter-enabled requests
/// invoke the callback in component and block-row order, including padded
/// bottom block rows. A no-output request can run its filter and returns None.
pub fn transform(
    jpeg: &[u8],
    requests: &[TransformRequest],
    settings: &TransformSettings<'_>,
    mut filter: Option<&mut CoefficientFilter<'_>>,
) -> Result<Vec<Option<Vec<u8>>>> {
    if requests.is_empty() {
        return Err(invalid(ErrorKind::InvalidFrame));
    }
    let keep_padding = requests.iter().any(|r| r.crop.is_some() || r.filter);
    let mut source = read_transcode_source(jpeg, settings.max_blocks, keep_padding)?;
    let subsampling = header_subsampling(&source.image, crate::color::encoded_color(&source.image));
    let mut exif = requests
        .iter()
        .any(|r| !r.copy_none)
        .then(|| {
            source
                .markers
                .iter()
                .find(|m| settings.copy_markers.selects(m.code))
                .filter(|m| is_exif(m))
                .map(|m| m.payload.to_vec())
        })
        .flatten();
    let mut result = Vec::with_capacity(requests.len());
    for (index, request) in requests.iter().enumerate() {
        operation(request)?;
        let crop = request
            .crop
            .map(|crop| {
                check_alignment(crop, destination_subsampling(subsampling, request)?)?;
                Ok(CropSpec {
                    size: [
                        (crop.width != 0).then_some(crop.width),
                        (crop.height != 0).then_some(crop.height),
                    ],
                    offset: [(crop.x, false), (crop.y, false)],
                    ..CropSpec::default()
                })
            })
            .transpose()?;
        let mode = copy_mode(request, settings);
        let options = TransformOptions {
            operation: request.operation,
            crop,
            perfect: request.perfect,
            trim: request.trim,
            grayscale: request.grayscale,
            copy_markers: mode,
            icc_profile: if copies_icc(mode) {
                &[]
            } else {
                settings.icc_profile
            },
            progression: if request.progressive || settings.progressive {
                Progression::DefaultScript
            } else {
                Progression::Sequential
            },
            optimize_huffman: request.optimize || settings.optimize,
            arithmetic: (request.arithmetic || settings.arithmetic)
                .then(ArithmeticConditioning::default),
            restart: settings.restart,
            max_blocks: settings.max_blocks,
        };
        let mut adapt = |row: FilterRow<'_>| {
            let filter = filter
                .as_deref_mut()
                .ok_or_else(|| invalid(ErrorKind::InvalidFrame))?;
            let array = CoefficientRegion {
                y: row.row * 8,
                width: row.width * 8,
                height: 8,
            };
            let plane = CoefficientRegion {
                y: 0,
                width: row.width * 8,
                height: row.height * 8,
            };
            filter(row.blocks, array, plane, row.component, index)
        };
        let bytes = transcode_source(
            &mut source,
            &options,
            None,
            Some(TranscodeOutput {
                filter: if request.filter {
                    Some(&mut adapt)
                } else {
                    None
                },
                no_output: request.no_output,
                multiple: requests.len() > 1,
                exif: exif.as_deref_mut(),
            }),
        )?;
        result.push((!request.no_output).then_some(bytes));
    }
    Ok(result)
}
