// Derived from libjpeg-turbo 3.2.1 jctrans.c.
// See LICENSE.md and README.ijg.

use crate::decoder::read_transcode_source;
use crate::{
    Block, CoefficientImage, ColorSpace, ErrorKind, JfifHeader, QuantizationTable, Result,
};

use super::transcode::{validate_quantization_slots, write_transcoded};
use super::{error, validate_image, Component, EncodeOptions, FrameParameters};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CriticalComponent {
    pub id: u8,
    pub sampling: [u8; 2],
    pub quantization_slot: u8,
}

#[derive(Clone, Debug)]
pub struct CriticalParameters {
    pub width: u16,
    pub height: u16,
    pub precision: u8,
    pub color: ColorSpace,
    pub components: Vec<CriticalComponent>,
    pub quantization: [Option<QuantizationTable>; 4],
    pub jfif: JfifHeader,
}

/// Read DCT coefficients and copy their critical compression parameters.
/// A source that redefined a quantizer after a component latched it cannot be
/// represented with one global table per slot and is rejected.
pub fn copy_critical_parameters(
    jpeg: &[u8],
    max_blocks: usize,
) -> Result<(CriticalParameters, CoefficientImage)> {
    let source = read_transcode_source(jpeg, max_blocks, false)?;
    validate_quantization_slots(&source)?;
    let image = source.image;
    let parameters = CriticalParameters {
        width: image.width,
        height: image.height,
        precision: image.precision,
        color: crate::color::encoded_color(&image),
        components: image
            .components
            .iter()
            .zip(source.quantization_ids)
            .map(|(plane, slot)| CriticalComponent {
                id: plane.id,
                sampling: [plane.horizontal_sampling, plane.vertical_sampling],
                quantization_slot: slot as u8,
            })
            .collect(),
        quantization: source.quantization,
        jfif: source.jfif,
    };
    Ok((parameters, image))
}

/// Write caller-supplied natural-order DCT blocks. Supply each visible
/// component block grid in row order. Dummy MCU blocks are generated.
/// The coding and metadata fields of `options` apply. Geometry, precision,
/// color space and quantization are taken from `parameters`.
pub fn write_coefficients(
    parameters: &CriticalParameters,
    planes: Vec<Vec<Block>>,
    options: &EncodeOptions<'_>,
) -> Result<Vec<u8>> {
    let [width, height] = [parameters.width.into(), parameters.height.into()];
    validate_image(width, height, options)?;
    if !matches!(parameters.precision, 8 | 12) {
        return Err(error(ErrorKind::UnsupportedPrecision));
    }
    if let Some(conditioning) = options.arithmetic {
        conditioning.validate()?;
    }
    let count = parameters.components.len();
    let color = parameters.color;
    let valid_color = match color {
        ColorSpace::Gray => count == 1,
        ColorSpace::YCbCr | ColorSpace::Rgb => count == 3,
        ColorSpace::Cmyk | ColorSpace::Ycck => count == 4,
        ColorSpace::Unknown => (1..=10).contains(&count),
        _ => false,
    };
    if !valid_color || count != planes.len() {
        return Err(error(ErrorKind::InvalidFrame));
    }
    if parameters
        .components
        .iter()
        .any(|c| c.sampling.iter().any(|f| !(1..=4).contains(f)))
    {
        return Err(error(ErrorKind::InvalidSamplingFactors));
    }
    let max_h = parameters
        .components
        .iter()
        .map(|c| c.sampling[0] as usize)
        .max()
        .unwrap();
    let max_v = parameters
        .components
        .iter()
        .map(|c| c.sampling[1] as usize)
        .max()
        .unwrap();
    let mut components = Vec::with_capacity(count);
    for (i, (spec, blocks)) in parameters.components.iter().zip(planes).enumerate() {
        let [h, v] = spec.sampling.map(usize::from);
        let quant = usize::from(spec.quantization_slot);
        let width = (width * h).div_ceil(max_h * 8);
        let height = (height * v).div_ceil(max_v * 8);
        if parameters
            .quantization
            .get(quant)
            .and_then(Option::as_ref)
            .is_none()
        {
            return Err(error(ErrorKind::MissingQuantizationTable {
                index: spec.quantization_slot,
            }));
        }
        if blocks.len() != width * height {
            return Err(error(ErrorKind::InvalidFrame));
        }
        let chroma = matches!(color, ColorSpace::YCbCr | ColorSpace::Ycck) && matches!(i, 1 | 2);
        components.push(Component {
            id: spec.id,
            h,
            v,
            quant,
            huffman: [usize::from(chroma); 2],
            width,
            height,
            blocks,
        });
    }
    let jfif = matches!(color, ColorSpace::Gray | ColorSpace::YCbCr);
    let options = EncodeOptions {
        jfif: options.jfif.or(Some(jfif.then_some(parameters.jfif))),
        ..options.clone()
    };
    write_transcoded(
        &components,
        &parameters.quantization,
        FrameParameters {
            dimensions: [parameters.width, parameters.height],
            precision: parameters.precision,
            color,
        },
        &options,
    )
}
