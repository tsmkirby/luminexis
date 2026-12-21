use crate::color::Conversion;
use crate::upsample::Plane;
use crate::{
    CoefficientImage, CoefficientPlane, DecodeOptions, Error, ErrorKind, PixelImage, Result,
};

pub(crate) fn render(image: &CoefficientImage, options: DecodeOptions) -> Result<PixelImage> {
    let precision = options.output_precision.unwrap_or(image.precision);
    if precision != image.precision && (image.lossless || image.precision != 8 || precision != 12) {
        return Err(error(ErrorKind::UnsupportedPrecision));
    }
    let conversion = Conversion::new(image, options.color_space, precision)?;
    if options.scale_denom == 0 {
        return Err(error(ErrorKind::InvalidScale));
    }
    let size = (u64::from(options.scale_num) * 8)
        .div_ceil(u64::from(options.scale_denom))
        .clamp(1, 16) as usize;
    let width = usize::from(image.width);
    let height = usize::from(image.height);
    let max_h = image
        .components
        .iter()
        .map(|c| usize::from(c.horizontal_sampling))
        .max()
        .unwrap();
    let max_v = image
        .components
        .iter()
        .map(|c| usize::from(c.vertical_sampling))
        .max()
        .unwrap();
    let mut planes = Vec::with_capacity(conversion.planes);
    for source in &image.components[..conversion.planes] {
        let component_h = usize::from(source.horizontal_sampling);
        let component_v = usize::from(source.vertical_sampling);
        let mut block_size = size;
        while block_size < 8
            && (max_h * size).is_multiple_of(component_h * block_size * 2)
            && (max_v * size).is_multiple_of(component_v * block_size * 2)
        {
            block_size *= 2;
        }
        let h = component_h * block_size;
        let v = component_v * block_size;
        if !(max_h * size).is_multiple_of(h) || !(max_v * size).is_multiple_of(v) {
            return Err(error(ErrorKind::UnsupportedSampling));
        }
        let pw = (width * h).div_ceil(max_h * 8);
        let ph = (height * v).div_ceil(max_v * 8);
        let horizontal = max_h * size / h;
        let vertical = max_v * size / v;
        let fancy = options.fancy_upsampling
            && size > 1
            && match (horizontal, vertical) {
                (1, 2) => true,
                (2, 1 | 2) => pw > 2,
                _ => false,
            };
        planes.push(Plane {
            width: pw,
            height: ph,
            horizontal,
            vertical,
            fancy,
            samples: reconstruct(
                source,
                pw,
                ph,
                block_size,
                crate::idct::Precision {
                    bits: precision,
                    scale: if precision == image.precision { 1 } else { 16 },
                },
                options,
            )?,
        });
    }

    interleave(
        precision,
        (width * size).div_ceil(8),
        (height * size).div_ceil(8),
        &planes,
        &conversion,
        options.max_samples,
    )
}

pub(crate) fn render_lossless(
    image: &CoefficientImage,
    planes: Vec<Plane>,
    options: DecodeOptions,
) -> Result<PixelImage> {
    let precision = options.output_precision.unwrap_or(image.precision);
    if precision != image.precision && (image.lossless || image.precision != 8 || precision != 12) {
        return Err(error(ErrorKind::UnsupportedPrecision));
    }
    let conversion = Conversion::new(image, options.color_space, precision)?;
    interleave(
        precision,
        usize::from(image.width),
        usize::from(image.height),
        &planes,
        &conversion,
        options.max_samples,
    )
}

fn interleave(
    precision: u8,
    width: usize,
    height: usize,
    planes: &[Plane],
    conversion: &Conversion,
    max_samples: usize,
) -> Result<PixelImage> {
    let count = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(conversion.components))
        .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
    if count > max_samples {
        return Err(error(ErrorKind::ResourceLimit));
    }
    let mut samples = zeroed(count)?;
    let mut scratch = vec![vec![0; width]; conversion.planes];
    for (y, row) in samples
        .chunks_exact_mut(width * conversion.components)
        .enumerate()
    {
        let mut input = [&[][..]; 10];
        for ((input_row, plane), scratch_row) in input.iter_mut().zip(planes).zip(&mut scratch) {
            *input_row = plane.output_row(y, scratch_row);
        }
        conversion.row(&input[..conversion.planes], row);
    }
    Ok(PixelImage {
        width: width as u32,
        height: height as u32,
        precision,
        components: conversion.components,
        samples,
    })
}

fn reconstruct(
    plane: &CoefficientPlane,
    width: usize,
    height: usize,
    block_size: usize,
    precision: crate::idct::Precision,
    options: DecodeOptions,
) -> Result<Vec<u16>> {
    let mut samples = zeroed(
        width
            .checked_mul(height)
            .ok_or_else(|| error(ErrorKind::ResourceLimit))?,
    )?;
    let Some(table) = &plane.quantization else {
        samples.fill(1 << (precision.bits - 1));
        return Ok(samples);
    };
    let inverse = crate::idct::Inverse::new(table, precision, options);
    for (by, row) in plane.blocks.chunks_exact(plane.blocks_wide).enumerate() {
        for (bx, block) in row.iter().enumerate() {
            let x = bx * block_size;
            let y = by * block_size;
            if block_size == 8 {
                copy_block(
                    &inverse.transform(block),
                    &mut samples,
                    width,
                    height,
                    x,
                    y,
                    block_size,
                );
            } else {
                let block = crate::idct::scaled::scaled(
                    block,
                    table,
                    block_size,
                    precision,
                    options.match_x86_idct,
                );
                copy_block(&block, &mut samples, width, height, x, y, block_size);
            }
        }
    }
    Ok(samples)
}

fn copy_block<const N: usize>(
    block: &[[u16; N]; N],
    samples: &mut [u16],
    width: usize,
    height: usize,
    x: usize,
    y: usize,
    size: usize,
) {
    let copy_width = (width - x).min(size);
    let copy_height = (height - y).min(size);
    for (dy, row) in block[..copy_height].iter().enumerate() {
        let start = (y + dy) * width + x;
        samples[start..start + copy_width].copy_from_slice(&row[..copy_width]);
    }
}

fn zeroed(count: usize) -> Result<Vec<u16>> {
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(count)
        .map_err(|_| error(ErrorKind::ResourceLimit))?;
    samples.resize(count, 0);
    Ok(samples)
}

fn error(kind: ErrorKind) -> Error {
    Error { kind, offset: 0 }
}
