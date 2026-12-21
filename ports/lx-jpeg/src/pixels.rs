use std::mem::MaybeUninit;

#[cfg(target_arch = "x86_64")]
pub(crate) mod row_groups;

use crate::color::Conversion;
use crate::decoder::smoothing::{Component, Smoothing};
use crate::quantize::{OnePass, Palette, TwoPass};
use crate::upsample::Plane;
use crate::{
    CoefficientImage, CoefficientPlane, DecodeOptions, Error, ErrorKind, PixelImage, Result,
};

pub(crate) fn validate_external_palette(
    image: &CoefficientImage,
    options: DecodeOptions,
    entries: &[[u16; 3]],
) -> Result<()> {
    if image.lossless {
        return Err(error(ErrorKind::UnsupportedQuantization));
    }
    let precision = dct_precision(image, options)?.bits;
    let conversion = Conversion::new(image, options, precision)?;
    if conversion.components != 3 {
        return Err(error(ErrorKind::UnsupportedQuantization));
    }
    TwoPass::new(conversion.output, precision, Palette::External(entries))?;
    Ok(())
}

pub(crate) fn render(
    image: &CoefficientImage,
    options: DecodeOptions,
    palette: Option<&[[u16; 3]]>,
) -> Result<PixelImage> {
    #[cfg(target_arch = "x86_64")]
    if palette.is_none() {
        if let Some(output) = row_groups::render(image, options)? {
            return Ok(output);
        }
    }
    render_dct(image, options, palette, None)
}

pub(crate) fn render_dct(
    image: &CoefficientImage,
    options: DecodeOptions,
    palette: Option<&[[u16; 3]]>,
    smoothing: Option<&Smoothing>,
) -> Result<PixelImage> {
    let raster = DctRaster::new(image, options, None, smoothing)?;
    interleave(&raster, options, palette, raster.width)
}

/// Render the output prefix whose source iMCU rows and context are ready.
pub(crate) fn render_prefix(
    image: &CoefficientImage,
    options: DecodeOptions,
    smoothing: Option<&Smoothing>,
    imcu_rows: usize,
    dc_scan: bool,
) -> Result<Option<PixelImage>> {
    let geometry = Geometry::new(image, options)?;
    let lookahead = usize::from(
        dc_scan && options.block_smoothing && smoothing.is_some_and(|s| s.applicable(image))
    ) * 2;
    let rows = imcu_rows.saturating_sub(lookahead);
    if rows == 0 {
        return Ok(None);
    }
    let mut raster = DctRaster::limited(image, options, None, smoothing, Some(rows))?;
    if options.desired_colors.is_some() && options.two_pass_quantization && raster.conversion.components == 3 {
        return Ok(None);
    }
    let context = raster.planes.iter().any(|plane| plane.fancy && plane.vertical == 2);
    let ready = (rows * geometry.size - usize::from(context)) * geometry.max_v;
    raster.height = raster.height.min(ready);
    interleave(&raster, options, None, raster.width).map(Some)
}

pub(crate) struct DctRaster {
    pub(crate) precision: u8,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) x_offset: usize,
    pub(crate) planes: Vec<Plane>,
    pub(crate) conversion: Conversion,
}

struct Sampling {
    block_size: usize,
    width: usize,
    full_width: usize,
    height: usize,
    horizontal: usize,
    vertical: usize,
}

struct Geometry {
    size: usize,
    max_h: usize,
    max_v: usize,
}

impl Geometry {
    fn new(image: &CoefficientImage, options: DecodeOptions) -> Result<Self> {
        if options.scale_denom == 0 {
            return Err(error(ErrorKind::InvalidScale));
        }
        let size = (u64::from(options.scale_num) * 8)
            .div_ceil(u64::from(options.scale_denom))
            .clamp(1, 16) as usize;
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
        Ok(Self { size, max_h, max_v })
    }

    fn component_scale(&self, source: &CoefficientPlane) -> (usize, usize, usize) {
        let component_h = usize::from(source.horizontal_sampling);
        let component_v = usize::from(source.vertical_sampling);
        let block_size = crate::dimensions::component_block_size(
            self.size, [self.max_h, self.max_v], [component_h, component_v],
        );
        (
            block_size,
            component_h * block_size,
            component_v * block_size,
        )
    }
    fn horizontal_window(
        &self,
        image: &CoefficientImage,
        crop: Option<crate::HorizontalCrop>,
    ) -> Result<(usize, usize)> {
        let full_width = (usize::from(image.width) * self.size).div_ceil(8);
        let Some(crop) = crop else {
            return Ok((0, full_width));
        };
        let align = if image.components.len() == 1 {
            self.size
        } else {
            self.max_h * self.size
        };
        let end = u64::from(crop.x) + u64::from(crop.width);
        if crop.width == 0 || end > full_width as u64 {
            return Err(error(ErrorKind::InvalidCrop));
        }
        let start = crop.x as usize / align * align;
        Ok((start, end as usize - start))
    }
}

fn dct_precision(
    image: &CoefficientImage,
    options: DecodeOptions,
) -> Result<crate::idct::Precision> {
    let bits = options.output_precision.unwrap_or(image.precision);
    if bits != image.precision && (image.precision != 8 || bits != 12) {
        return Err(error(ErrorKind::UnsupportedPrecision));
    }
    Ok(crate::idct::Precision {
        bits,
        scale: if bits == image.precision { 1 } else { 16 },
    })
}

impl DctRaster {
    pub(crate) fn quantized_scanlines(
        image: &CoefficientImage,
        options: DecodeOptions,
        crop: Option<crate::HorizontalCrop>,
        smoothing: Option<&Smoothing>,
    ) -> Result<Option<(usize, PixelImage)>> {
        if options.desired_colors.is_none() || !options.two_pass_quantization {
            return Ok(None);
        }
        let precision = dct_precision(image, options)?;
        let conversion = Conversion::new(image, options, precision.bits)?;
        if conversion.components != 3 {
            return Ok(None);
        }
        let (offset, width) = Geometry::new(image, options)?.horizontal_window(image, crop)?;
        // The DLL saves the full color image before crop changes the width
        // consumed by the second pass.
        let raster = Self::new(image, options, None, smoothing)?;
        Ok(Some((offset, interleave(&raster, options, None, width)?)))
    }

    pub(crate) fn new(
        image: &CoefficientImage,
        options: DecodeOptions,
        crop: Option<crate::HorizontalCrop>,
        smoothing: Option<&Smoothing>,
    ) -> Result<Self> {
        Self::limited(image, options, crop, smoothing, None)
    }

    fn limited(
        image: &CoefficientImage,
        options: DecodeOptions,
        crop: Option<crate::HorizontalCrop>,
        smoothing: Option<&Smoothing>,
        imcu_rows: Option<usize>,
    ) -> Result<Self> {
        let precision = dct_precision(image, options)?;
        let conversion = Conversion::new(image, options, precision.bits)?;
        let geometry = Geometry::new(image, options)?;
        let Geometry { size, max_h, max_v } = geometry;
        let input_width = usize::from(image.width);
        let height = usize::from(image.height);
        let (x_offset, width) = geometry.horizontal_window(image, crop)?;

        let sources = &image.components[..conversion.planes];
        let sampling = sources
            .iter()
            .map(|source| {
                let (block_size, h, v) = geometry.component_scale(source);
                if !(max_h * size).is_multiple_of(h) || !(max_v * size).is_multiple_of(v) {
                    return Err(error(ErrorKind::UnsupportedSampling));
                }
                let horizontal = max_h * size / h;
                let full_height = (height * v).div_ceil(max_v * 8);
                Ok(Sampling {
                    block_size,
                    width: width.div_ceil(horizontal),
                    full_width: (input_width * h).div_ceil(max_h * 8),
                    height: imcu_rows.map_or(full_height, |rows| full_height.min(rows * v)),
                    horizontal,
                    vertical: max_v * size / v,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let reinit_upsampler = sampling.iter().any(|s| s.width < 2 && s.full_width >= 2);
        let mut planes = Vec::with_capacity(conversion.planes);
        let smoothing =
            smoothing.filter(|state| options.block_smoothing && state.applicable(image));
        for (i, (source, s)) in sources.iter().zip(sampling).enumerate() {
            let fancy_width = if reinit_upsampler {
                s.width
            } else {
                s.full_width
            };
            let fancy = options.fancy_upsampling
                && size > 1
                && match (s.horizontal, s.vertical) {
                    (1, 2) => true,
                    (2, 1 | 2) => fancy_width > 2,
                    _ => false,
                };
            planes.push(Plane {
                width: s.width,
                height: s.height,
                horizontal: s.horizontal,
                vertical: s.vertical,
                fancy,
                samples: reconstruct(
                    source,
                    &s,
                    [x_offset / s.horizontal / s.block_size, 0],
                    precision,
                    options,
                    smoothing.map(|state| &state.components[i]),
                )?,
            });
        }
        Ok(Self {
            precision: precision.bits,
            width,
            height: (height * size).div_ceil(8),
            x_offset,
            planes,
            conversion,
        })
    }
}

/// Downsampled DCT samples before upsampling and color conversion.
#[derive(Debug)]
pub struct RawImage {
    pub width: u32,
    pub height: u32,
    pub precision: u8,
    pub components: Vec<RawComponent>,
}

/// One raw component plane. The parent image or group defines its padding.
#[derive(Debug)]
pub struct RawComponent {
    pub id: u8,
    pub width: u32,
    pub height: u32,
    pub horizontal_sampling: u8,
    pub vertical_sampling: u8,
    pub samples_per_block: u8,
    pub samples: Vec<u16>,
}

/// One iMCU row of reconstructed samples. Planes include the full sample
/// blocks at the right and bottom boundaries, excluding dummy blocks.
#[derive(Debug)]
pub struct RawImcu {
    pub first_scanline: u32,
    pub lines: u32,
    pub components: Vec<RawComponent>,
}

/// Reads raw data one iMCU at a time. Entropy input is decoded when opened,
/// while IDCT and sample allocation are performed per group.
pub struct RawDecoder {
    image: CoefficientImage,
    options: DecodeOptions,
    precision: crate::idct::Precision,
    geometry: Geometry,
    next_scanline: u32,
}

impl RawDecoder {
    pub fn new(data: &[u8], options: DecodeOptions) -> Result<Self> {
        if options.desired_colors.is_some() {
            return Err(error(ErrorKind::UnsupportedQuantization));
        }
        let image = crate::decode_coefficients_with_limit(data, options.max_blocks)?;
        let precision = dct_precision(&image, options)?;
        let geometry = Geometry::new(&image, options)?;
        let mut remaining = options.max_samples;
        for component in &image.components {
            let (size, _, _) = geometry.component_scale(component);
            remaining = component.blocks_wide
                .checked_mul(component.blocks_high)
                .and_then(|count| count.checked_mul(size * size))
                .and_then(|count| remaining.checked_sub(count))
                .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
        }
        Ok(Self { image, options, precision, geometry, next_scanline: 0 })
    }

    pub fn width(&self) -> u32 {
        (u32::from(self.image.width) * self.geometry.size as u32).div_ceil(8)
    }

    pub fn height(&self) -> u32 {
        (u32::from(self.image.height) * self.geometry.size as u32).div_ceil(8)
    }

    pub fn precision(&self) -> u8 {
        self.precision.bits
    }

    pub fn next_scanline(&self) -> u32 {
        self.next_scanline
    }

    pub fn lines_per_imcu(&self) -> u32 {
        (self.geometry.max_v * self.geometry.size) as u32
    }

    /// Reconstruct the next iMCU group, or return `None` at the end of the
    /// image. The cursor advances only after all planes are available.
    pub fn read_imcu(&mut self) -> Result<Option<RawImcu>> {
        if self.next_scanline >= self.height() {
            return Ok(None);
        }
        let lines = self.lines_per_imcu();
        let group = (self.next_scanline / lines) as usize;
        let mut components = Vec::with_capacity(self.image.components.len());
        for source in &self.image.components {
            let (block_size, _, _) = self.geometry.component_scale(source);
            let group_blocks = usize::from(source.vertical_sampling);
            let first_row = group * group_blocks;
            let width = source.blocks_wide * block_size;
            let height = (source.blocks_high - first_row).min(group_blocks) * block_size;
            let sampling = Sampling {
                block_size, width, height, full_width: width, horizontal: 1, vertical: 1,
            };
            components.push(RawComponent {
                id: source.id,
                width: width as u32,
                height: height as u32,
                horizontal_sampling: source.horizontal_sampling,
                vertical_sampling: source.vertical_sampling,
                samples_per_block: block_size as u8,
                samples: reconstruct(source, &sampling, [0, first_row], self.precision, self.options, None)?,
            });
        }
        let first_scanline = self.next_scanline;
        self.next_scanline += lines;
        Ok(Some(RawImcu { first_scanline, lines, components }))
    }
}

/// Decodes DCT components at their native sampling ratios. Scale, precision,
/// DCT method and resource limits apply. Upsampling and color conversion are
/// bypassed, and palette quantization is unavailable with raw output.
pub fn decode_raw(data: &[u8], options: DecodeOptions) -> Result<RawImage> {
    decode_raw_layout(data, options, None)
}

pub(crate) fn decode_raw_layout(
    data: &[u8], options: DecodeOptions, padded: Option<&[[usize; 2]]>,
) -> Result<RawImage> {
    if options.desired_colors.is_some() {
        return Err(error(ErrorKind::UnsupportedQuantization));
    }
    let image = crate::decode_coefficients_with_limit(data, options.max_blocks)?;
    let precision = dct_precision(&image, options)?;
    let geometry = Geometry::new(&image, options)?;
    let input_width = usize::from(image.width);
    let input_height = usize::from(image.height);
    let mut remaining = options.max_samples;
    let mut components = Vec::with_capacity(image.components.len());
    for (index, source) in image.components.iter().enumerate() {
        let (block_size, width, height) = if let Some(dimensions) = padded {
            let [width, height] = dimensions[index];
            let size = geometry.size;
            if width > source.blocks_wide * size || height > source.blocks_high * size {
                return Err(error(ErrorKind::UnsupportedSampling));
            }
            (size, width, height)
        } else {
            let (block_size, h, v) = geometry.component_scale(source);
            let width = (input_width * h).div_ceil(geometry.max_h * 8);
            let height = (input_height * v).div_ceil(geometry.max_v * 8);
            (block_size, width, height)
        };
        remaining = width
            .checked_mul(height)
            .and_then(|count| remaining.checked_sub(count))
            .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
        let sampling = Sampling {
            block_size,
            width,
            height,
            full_width: width,
            horizontal: 1,
            vertical: 1,
        };
        components.push(RawComponent {
            id: source.id,
            width: width as u32,
            height: height as u32,
            horizontal_sampling: source.horizontal_sampling,
            vertical_sampling: source.vertical_sampling,
            samples_per_block: block_size as u8,
            samples: reconstruct(source, &sampling, [0, 0], precision, options, None)?,
        });
    }
    Ok(RawImage {
        width: (input_width * geometry.size).div_ceil(8) as u32,
        height: (input_height * geometry.size).div_ceil(8) as u32,
        precision: precision.bits,
        components,
    })
}

pub(crate) fn render_lossless(
    image: &CoefficientImage,
    planes: Vec<Plane>,
    options: DecodeOptions,
) -> Result<PixelImage> {
    render_lossless_rows(image, planes, options, usize::from(image.height))
}

pub(crate) fn render_lossless_rows(
    image: &CoefficientImage,
    planes: Vec<Plane>,
    options: DecodeOptions,
    rows: usize,
) -> Result<PixelImage> {
    let precision = options.output_precision.unwrap_or(image.precision);
    if precision != image.precision && (image.lossless || image.precision != 8 || precision != 12) {
        return Err(error(ErrorKind::UnsupportedPrecision));
    }
    if options.desired_colors.is_some() {
        return Err(error(ErrorKind::UnsupportedQuantization));
    }
    let conversion = Conversion::new(image, options, precision)?;
    let width = usize::from(image.width);
    let raster = DctRaster {
        precision,
        width,
        height: rows,
        x_offset: 0,
        planes,
        conversion,
    };
    interleave(&raster, options, None, width)
}

pub(crate) fn interleave(
    raster: &DctRaster,
    options: DecodeOptions,
    palette: Option<&[[u16; 3]]>,
    output_width: usize,
) -> Result<PixelImage> {
    let DctRaster {
        precision,
        width,
        height,
        planes,
        conversion,
        ..
    } = raster;
    let (precision, width, height) = (*precision, *width, *height);
    if palette.is_some() && conversion.components != 3 {
        return Err(error(ErrorKind::UnsupportedQuantization));
    }
    let two_pass = palette
        .map(Palette::External)
        .or_else(|| {
            options
                .desired_colors
                .filter(|_| options.two_pass_quantization && conversion.components == 3)
                .map(Palette::Generate)
        })
        .map(|palette| TwoPass::new(conversion.output, precision, palette))
        .transpose()?;
    let mut quantizer = if two_pass.is_none() {
        options
            .desired_colors
            .map(|desired| OnePass::new(conversion, precision, width, desired, options.dither_mode))
            .transpose()?
    } else {
        None
    };
    let components = if quantizer.is_some() {
        1
    } else {
        conversion.components
    };
    let count = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(components))
        .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
    if count > options.max_samples {
        return Err(error(ErrorKind::ResourceLimit));
    }
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(count)
        .map_err(|_| error(ErrorKind::ResourceLimit))?;
    let mut scratch = vec![vec![0; width]; conversion.planes];
    if let Some(quantizer) = &mut quantizer {
        let mut color_row = zeroed(width * conversion.components)?;
        let mut index_row = zeroed(width)?;
        for y in 0..height {
            write_color_row(planes, &mut scratch, conversion, &mut color_row, y);
            quantizer.row(&color_row, &mut index_row, y);
            #[cfg(feature = "stage-profile")]
            let _stage_timer = crate::profile::Timer::start(crate::profile::Stage::PixelCopy);
            samples.extend_from_slice(&index_row);
        }
    } else {
        let stride = width * conversion.components;
        for (y, row) in samples.spare_capacity_mut()[..count]
            .chunks_exact_mut(stride)
            .enumerate()
        {
            convert_row(planes, &mut scratch, conversion, row, y);
        }
        // Each row conversion initializes all stride samples, including the
        // scalar tails of SIMD groups. The reserved slice contains height rows.
        unsafe { samples.set_len(count) };
    }
    let colormap = match two_pass {
        Some(quantizer) => {
            Some(quantizer.quantize(&mut samples, width, output_width, options.dither_mode))
        }
        None => quantizer.map(OnePass::into_colormap),
    };
    Ok(PixelImage {
        width: output_width as u32,
        height: height as u32,
        precision,
        components: if colormap.is_some() { 1 } else { components },
        samples,
        colormap,
    })
}

pub(crate) fn write_color_row(
    planes: &[Plane],
    scratch: &mut [Vec<u16>],
    conversion: &Conversion,
    row: &mut [u16],
    y: usize,
) {
    // MaybeUninit has the same layout as u16. The converter only writes initialized samples.
    let row = unsafe { std::slice::from_raw_parts_mut(row.as_mut_ptr().cast(), row.len()) };
    convert_row(planes, scratch, conversion, row, y);
}

fn convert_row(
    planes: &[Plane],
    scratch: &mut [Vec<u16>],
    conversion: &Conversion,
    row: &mut [MaybeUninit<u16>],
    y: usize,
) {
    if conversion.merged_2x(planes, row, y) {
        return;
    }
    #[cfg(feature = "stage-profile")]
    let stage_timer = crate::profile::Timer::start(crate::profile::Stage::Sampling);
    let mut input = [&[][..]; 10];
    for ((input_row, plane), scratch_row) in input.iter_mut().zip(planes).zip(scratch) {
        *input_row = plane.output_row(y, scratch_row);
    }
    #[cfg(feature = "stage-profile")]
    drop(stage_timer);
    #[cfg(feature = "stage-profile")]
    let _stage_timer = crate::profile::Timer::start(crate::profile::Stage::Color);
    conversion.row(&input[..conversion.planes], row, y);
}

fn reconstruct(
    plane: &CoefficientPlane,
    sampling: &Sampling,
    [first_block, first_row]: [usize; 2],
    precision: crate::idct::Precision,
    options: DecodeOptions,
    smoothing: Option<&Component>,
) -> Result<Vec<u16>> {
    let Sampling {
        width,
        height,
        block_size,
        ..
    } = *sampling;
    let count = width
        .checked_mul(height)
        .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
    let mut raster = Vec::new();
    raster.try_reserve_exact(count).map_err(|_| error(ErrorKind::ResourceLimit))?;
    let samples = &mut raster.spare_capacity_mut()[..count];
    let Some(table) = &plane.quantization else {
        raster.resize(count, 1 << (precision.bits - 1));
        return Ok(raster);
    };
    #[cfg(feature = "stage-profile")]
    let _stage_timer = crate::profile::Timer::start(crate::profile::Stage::Transform);
    let inverse = crate::idct::Inverse::new(table, precision, options);
    let mut initialized_rows = 0;
    for (by, row) in plane.blocks.chunks_exact(plane.blocks_wide)
        .skip(first_row).take(height.div_ceil(block_size)).enumerate() {
        let blocks = &row[first_block..first_block + width.div_ceil(block_size)];
        let y = by * block_size;
        initialized_rows = (y + block_size).min(height);
        for (bx, block) in blocks.iter().enumerate() {
            let smoothed;
            let block = if let Some(state) = smoothing {
                smoothed = state.block(plane, first_block + bx, first_row + by, first_block);
                &smoothed
            } else {
                block
            };
            let x = bx * block_size;
            if block_size == 8 {
                #[cfg(target_arch = "x86_64")]
                if x + 8 <= width
                    && y + 8 <= height
                    && inverse.write_full_block(block, &mut samples[y * width + x..], width)
                {
                    continue;
                }
                copy_block(
                    &inverse.transform(block),
                    samples,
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
                copy_block(&block, samples, width, height, x, y, block_size);
            }
        }
    }
    samples[initialized_rows * width..].fill(MaybeUninit::new(0));
    // Each completed block row covers the entire raster width, including
    // cropped edges. Any rows without coefficients were filled above.
    unsafe { raster.set_len(count) };
    Ok(raster)
}

fn copy_block<const N: usize>(
    block: &[[u16; N]; N],
    samples: &mut [MaybeUninit<u16>],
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
        samples[start..start + copy_width].write_copy_of_slice(&row[..copy_width]);
    }
}

fn zeroed(count: usize) -> Result<Vec<u16>> {
    #[cfg(feature = "stage-profile")]
    let _stage_timer = crate::profile::Timer::start(crate::profile::Stage::PixelAllocation);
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
