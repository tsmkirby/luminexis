// Derived from libjpeg-turbo 3.2.1 jcmaster.c, jdinput.c and jdmaster.c.
// See LICENSE.md and README.ijg.

use crate::{decoder, ColorSpace, DecodeOptions, Result};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JpegDimensions {
    pub width: u32,
    pub height: u32,
    /// Minimum horizontal and vertical data unit size.
    pub data_unit: u8,
}

/// Calculate stored dimensions before compression. The JPEG 8 ABI uses the
/// input dimensions directly for both DCT and predictive lossless images.
pub fn calc_jpeg_dimensions(width: u32, height: u32, lossless: bool) -> JpegDimensions {
    JpegDimensions {
        width,
        height,
        data_unit: if lossless { 1 } else { 8 },
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ComponentDimensions {
    pub samples_per_block: u8,
    pub downsampled_width: u32,
    pub downsampled_height: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoreOutputDimensions {
    pub width: u32,
    pub height: u32,
    pub min_samples_per_block: u8,
    pub components: Vec<ComponentDimensions>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutputDimensions {
    pub core: CoreOutputDimensions,
    /// The JPEG 8 ABI reports three channels for RGB565 packed into one word.
    pub color_components: usize,
    pub output_components: usize,
    pub recommended_buffer_height: u8,
}

/// Calculate transcoding geometry from the header through the first SOS.
/// Component dimensions retain the unscaled downsampled dimensions.
pub fn core_output_dimensions(
    jpeg: &[u8],
    scale_num: u32,
    scale_denom: u32,
) -> Result<CoreOutputDimensions> {
    let image = decoder::read_header(jpeg)?.image;
    Ok(output_geometry(&image, scale_num, scale_denom, false))
}

/// Calculate full decompression geometry from the header through the first
/// SOS, including component-specific IDCT scaling and output row geometry.
pub fn calc_output_dimensions(jpeg: &[u8], options: DecodeOptions) -> Result<OutputDimensions> {
    use ColorSpace::*;

    let image = decoder::read_header(jpeg)?.image;
    let core = output_geometry(&image, options.scale_num, options.scale_denom, true);
    let encoded = crate::color::encoded_color(&image);
    let output = match (options.color_space, encoded) {
        (Default, YCbCr | Rgb) => Rgb,
        (Default, Ycck) => Cmyk,
        (Default, color) => color,
        (color, _) => color,
    };
    let color_components = match output {
        Gray => 1,
        YCbCr | Rgb565 => 3,
        Cmyk | Ycck => 4,
        _ => output
            .rgb_layout()
            .map_or(image.components.len(), |(_, count)| count),
    };
    let recommended_buffer_height = match image.components.as_slice() {
        [y, cb, cr]
            if !image.lossless
                && !options.fancy_upsampling
                && encoded == YCbCr
                && (output == Rgb565 || output.rgb_layout().is_some())
                && [
                    y.horizontal_sampling,
                    cb.horizontal_sampling,
                    cr.horizontal_sampling,
                ] == [2, 1, 1]
                && y.vertical_sampling <= 2
                && cb.vertical_sampling == 1
                && cr.vertical_sampling == 1
                && core
                    .components
                    .iter()
                    .all(|c| c.samples_per_block == core.min_samples_per_block) =>
        {
            y.vertical_sampling
        }
        _ => 1,
    };
    Ok(OutputDimensions {
        core,
        color_components,
        output_components: if options.desired_colors.is_some() {
            1
        } else {
            color_components
        },
        recommended_buffer_height,
    })
}

fn output_geometry(
    image: &crate::CoefficientImage,
    scale_num: u32,
    scale_denom: u32,
    full: bool,
) -> CoreOutputDimensions {
    let unit = if image.lossless { 1 } else { 8 };
    // The ABI compares unsigned products, including zero denominators.
    let size = if image.lossless {
        1
    } else {
        (1..16)
            .find(|&size| scale_num.wrapping_mul(8) <= scale_denom.wrapping_mul(size))
            .unwrap_or(16) as usize
    };
    let max_h = image
        .components
        .iter()
        .map(|c| c.horizontal_sampling as usize)
        .max()
        .unwrap();
    let max_v = image
        .components
        .iter()
        .map(|c| c.vertical_sampling as usize)
        .max()
        .unwrap();
    let width = usize::from(image.width);
    let height = usize::from(image.height);
    let components = image
        .components
        .iter()
        .map(|component| {
            let h = usize::from(component.horizontal_sampling);
            let v = usize::from(component.vertical_sampling);
            let block = if full && !image.lossless {
                component_block_size(size, [max_h, max_v], [h, v])
            } else {
                size
            };
            let sample_scale = if full { block } else { unit };
            ComponentDimensions {
                samples_per_block: block as u8,
                downsampled_width: (width * h * sample_scale).div_ceil(max_h * unit) as u32,
                downsampled_height: (height * v * sample_scale).div_ceil(max_v * unit) as u32,
            }
        })
        .collect();
    CoreOutputDimensions {
        width: (width * size).div_ceil(unit) as u32,
        height: (height * size).div_ceil(unit) as u32,
        min_samples_per_block: size as u8,
        components,
    }
}

pub(crate) fn component_block_size(
    size: usize,
    [max_h, max_v]: [usize; 2],
    [h, v]: [usize; 2],
) -> usize {
    let mut block = size;
    while block < 8
        && (max_h * size).is_multiple_of(h * block * 2)
        && (max_v * size).is_multiple_of(v * block * 2)
    {
        block *= 2;
    }
    block
}
