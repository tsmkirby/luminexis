// Color conversion, edge extension, and downsampling from jccolor.c and jcsample.c.
use crate::{Block, ColorSpace, Error, ErrorKind};

#[cfg(target_arch = "x86_64")]
mod x86_64;

use super::{error, fdct::Transform};

pub(super) struct Converter {
    channels: usize,
    operation: Operation,
}

enum Operation {
    Copy(usize),
    Rgb([usize; 4]),
    Luma([usize; 4]),
    Ycc([usize; 4]),
    Ycck,
}

impl Converter {
    pub(super) fn new(input: ColorSpace, jpeg: ColorSpace) -> Result<Self, Error> {
        use ColorSpace::{Cmyk, Gray, Rgb, YCbCr, Ycck};
        let (channels, operation) = if let Some((order, channels)) = input.rgb_input_layout() {
            let operation = match jpeg {
                Rgb => Operation::Rgb(order),
                Gray => Operation::Luma(order),
                YCbCr => Operation::Ycc(order),
                _ => return Err(error(ErrorKind::UnsupportedColorConversion)),
            };
            (channels, operation)
        } else {
            match (input, jpeg) {
                (Gray, Gray) => (1, Operation::Copy(1)),
                (YCbCr, Gray) => (3, Operation::Copy(1)),
                (YCbCr, YCbCr) => (3, Operation::Copy(3)),
                (Cmyk, Cmyk) | (Ycck, Ycck) => (4, Operation::Copy(4)),
                (Cmyk, Ycck) => (4, Operation::Ycck),
                _ => return Err(error(ErrorKind::UnsupportedColorConversion)),
            }
        };
        Ok(Self {
            channels,
            operation,
        })
    }

    pub(super) fn channels(&self) -> usize {
        self.channels
    }

    pub(super) fn planes(
        &self,
        pixels: &[u8],
        count: usize,
        components: usize,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let mut planes = allocate_planes(count, components)?;
        match self.operation {
            Operation::Copy(channels) => {
                for pixel in pixels.chunks_exact(self.channels) {
                    for (plane, &value) in planes.iter_mut().zip(&pixel[..channels]) {
                        plane.push(value);
                    }
                }
            }
            Operation::Rgb(order) => {
                for pixel in pixels.chunks_exact(self.channels) {
                    for (plane, channel) in planes.iter_mut().zip(order) {
                        plane.push(pixel[channel]);
                    }
                }
            }
            Operation::Luma(order) => {
                for pixel in pixels.chunks_exact(self.channels) {
                    planes[0].push(luma(pixel[order[0]], pixel[order[1]], pixel[order[2]]));
                }
            }
            Operation::Ycc([0, 1, 2, _]) if self.channels == 3 => {
                let [luma, cb, cr] = planes.as_mut_slice() else {
                    unreachable!()
                };
                #[cfg(target_arch = "x86_64")]
                if std::is_x86_feature_detected!("ssse3") {
                    let y_out = &mut luma.spare_capacity_mut()[..count];
                    let cb_out = &mut cb.spare_capacity_mut()[..count];
                    let cr_out = &mut cr.spare_capacity_mut()[..count];
                    // Both dispatches initialize every sample, including the scalar tail.
                    // The output slices have one byte per validated input pixel.
                    unsafe {
                        if std::is_x86_feature_detected!("avx2") {
                            x86_64::convert_avx2(pixels, y_out, cb_out, cr_out);
                        } else {
                            x86_64::convert(pixels, y_out, cb_out, cr_out);
                        }
                        luma.set_len(count);
                        cb.set_len(count);
                        cr.set_len(count);
                    }
                    return Ok(planes);
                }
                for &[r, g, b] in pixels.as_chunks::<3>().0 {
                    let [y, u, v] = ycc(r, g, b);
                    luma.push(y);
                    cb.push(u);
                    cr.push(v);
                }
            }
            #[cfg(target_arch = "x86_64")]
            Operation::Ycc(order) if self.channels == 4 => {
                let [luma, cb, cr] = planes.as_mut_slice() else {
                    unreachable!()
                };
                let output = [
                    &mut luma.spare_capacity_mut()[..count],
                    &mut cb.spare_capacity_mut()[..count],
                    &mut cr.spare_capacity_mut()[..count],
                ];
                x86_64::convert_four_channels(pixels, output, order);
                // The converter initializes all count samples in each plane.
                unsafe {
                    luma.set_len(count);
                    cb.set_len(count);
                    cr.set_len(count);
                }
            }
            Operation::Ycc(order) => {
                for pixel in pixels.chunks_exact(self.channels) {
                    let ycc = ycc(pixel[order[0]], pixel[order[1]], pixel[order[2]]);
                    for (plane, value) in planes.iter_mut().zip(ycc) {
                        plane.push(value);
                    }
                }
            }
            Operation::Ycck => {
                for [c, m, y, k] in pixels.as_chunks::<4>().0 {
                    let [luma, cb, cr] = ycc(255 - c, 255 - m, 255 - y);
                    for (plane, value) in planes.iter_mut().zip([luma, cb, cr, *k]) {
                        plane.push(value);
                    }
                }
            }
        }
        Ok(planes)
    }

    pub(super) fn planes12(
        &self,
        pixels: &[u16],
        count: usize,
        components: usize,
    ) -> Result<Vec<Vec<u16>>, Error> {
        let mut planes = allocate_planes(count, components)?;
        for pixel in pixels.chunks_exact(self.channels) {
            let values = match self.operation {
                Operation::Copy(channels) => {
                    for (plane, &value) in planes.iter_mut().zip(&pixel[..channels]) {
                        plane.push(value);
                    }
                    continue;
                }
                Operation::Rgb([r, g, b, _]) => [pixel[r], pixel[g], pixel[b], 0],
                Operation::Luma([r, g, b, _]) => [
                    luma_sample(pixel[r].into(), pixel[g].into(), pixel[b].into()) as u16,
                    0,
                    0,
                    0,
                ],
                Operation::Ycc([r, g, b, _]) => {
                    let [y, cb, cr] =
                        ycc_samples([pixel[r], pixel[g], pixel[b]].map(i32::from), 2048);
                    [y, cb, cr, 0]
                }
                Operation::Ycck => {
                    let rgb = [pixel[0], pixel[1], pixel[2]].map(|c| 4095 - i32::from(c));
                    let [y, cb, cr] = ycc_samples(rgb, 2048);
                    [y, cb, cr, pixel[3]]
                }
            };
            for (plane, value) in planes.iter_mut().zip(values) {
                plane.push(value);
            }
        }
        Ok(planes)
    }
}

pub(crate) fn convert_yuv(
    pixels: &[u8],
    dimensions: [usize; 2],
    input: ColorSpace,
    output: ColorSpace,
    sampling: [usize; 2],
) -> Result<Vec<Vec<u8>>, Error> {
    let [width, height] = dimensions;
    let channels = if output == ColorSpace::Gray { 1 } else { 3 };
    let planes = Converter::new(input, output)?.planes(pixels, width * height, channels)?;
    let mut output = Vec::with_capacity(channels);
    for (index, plane) in planes.iter().enumerate() {
        let ratios = if index == 0 { [1, 1] } else { sampling };
        let cols = width.div_ceil(sampling[0]) * sampling[0] / ratios[0];
        let rows = height.div_ceil(sampling[1]) * sampling[1] / ratios[1];
        let downsample = Downsample::new(plane, dimensions, ratios, cols.div_ceil(8), 0, rows);
        let mut samples = Vec::new();
        let size = cols.checked_mul(rows).ok_or_else(|| error(ErrorKind::ResourceLimit))?;
        samples.try_reserve_exact(size).map_err(|_| error(ErrorKind::ResourceLimit))?;
        for y in 0..rows {
            for x in 0..cols {
                samples.push(downsample.at(x, y) as u8);
            }
        }
        output.push(samples);
    }
    Ok(output)
}

fn allocate_planes<T>(count: usize, components: usize) -> Result<Vec<Vec<T>>, Error> {
    let mut planes = Vec::with_capacity(components);
    for _ in 0..components {
        let mut plane = Vec::new();
        plane
            .try_reserve_exact(count)
            .map_err(|_| error(ErrorKind::ResourceLimit))?;
        planes.push(plane);
    }
    Ok(planes)
}

fn luma_sample(r: i32, g: i32, b: i32) -> i32 {
    (19595 * r + 38470 * g + 7471 * b + 32768) >> 16
}

fn luma(r: u8, g: u8, b: u8) -> u8 {
    luma_sample(r.into(), g.into(), b.into()) as u8
}

fn ycc_samples([r, g, b]: [i32; 3], center: i32) -> [u16; 3] {
    let y = luma_sample(r, g, b);
    let offset = (center << 16) + 32767;
    let cb = (-11059 * r - 21709 * g + 32768 * b + offset) >> 16;
    let cr = (32768 * r - 27439 * g - 5329 * b + offset) >> 16;
    [y as u16, cb as u16, cr as u16]
}

fn ycc(r: u8, g: u8, b: u8) -> [u8; 3] {
    ycc_samples([r, g, b].map(i32::from), 128).map(|sample| sample as u8)
}

/// jccolor/jcsample/forward_DCT storage shared by each RGB 4:2:0 iMCU row.
#[cfg(target_arch = "x86_64")]
pub(super) struct Rgb420Strip {
    width: usize,
    transforms: [Transform; 3],
    planes: [Vec<std::mem::MaybeUninit<u8>>; 3],
    chroma: Vec<u8>,
}

#[cfg(target_arch = "x86_64")]
impl Rgb420Strip {
    pub(super) fn new(
        width: usize,
        components: &[super::Component],
        quant: &[Option<super::QuantizationTable>; 4],
        method: super::DctMethod,
    ) -> Self {
        let transforms = std::array::from_fn(|i| {
            Transform::new(method, quant[components[i].quant].as_ref().unwrap())
        });
        Self {
            width,
            transforms,
            planes: [(); 3].map(|()| vec![std::mem::MaybeUninit::uninit(); width * 16]),
            chroma: vec![0; components[1].width * 8 * 8],
        }
    }

    pub(super) fn append_blocks(&mut self, pixels: &[u8], components: &mut [super::Component]) {
        let width = self.width;
        let count = pixels.len() / 3;
        let row_count = count / width;
        let [y, cb, cr] = &mut self.planes;
        #[cfg(feature = "stage-profile")]
        let timer = crate::profile::Timer::start(crate::profile::Stage::Color);
        // AVX2 was selected at entry. Each output plane reserves count pixels.
        unsafe { x86_64::convert_avx2(pixels, &mut y[..count], &mut cb[..count], &mut cr[..count]) };
        #[cfg(feature = "stage-profile")]
        drop(timer);

        let chroma_width = components[1].width * 8;
        for (index, (plane, component)) in self.planes.iter().zip(components).enumerate() {
            // Conversion initialized the whole strip, including its scalar tail.
            let plane = unsafe { std::slice::from_raw_parts(plane.as_ptr().cast::<u8>(), count) };
            let (plane, stride, rows, block_rows) = if index == 0 {
                (plane, width, row_count, row_count.div_ceil(8))
            } else {
                #[cfg(feature = "stage-profile")]
                let _timer = crate::profile::Timer::start(crate::profile::Stage::Downsample);
                for (row, dest) in self.chroma.chunks_exact_mut(chroma_width).take(row_count.div_ceil(2)).enumerate() {
                    let upper = 2 * row * width;
                    let lower = (2 * row + 1).min(row_count - 1) * width;
                    // Both source rows contain width samples.
                    unsafe { x86_64::downsample_row_2x2(
                        &plane[upper..upper + width], &plane[lower..lower + width], dest,
                    ) };
                }
                (&self.chroma[..], chroma_width, row_count.div_ceil(2), 1)
            };
            for by in 0..block_rows {
                for bx in 0..component.width {
                    component.blocks.push(full_resolution_block(
                        plane, stride, rows, bx * 8, by * 8, &self.transforms[index],
                    ));
                }
            }
        }
    }
}

#[inline]
fn full_resolution_block(
    plane: &[u8], width: usize, height: usize, x: usize, y: usize, transform: &Transform,
) -> Block {
    #[cfg(target_arch = "x86_64")]
    if x + 8 <= width && y + 8 <= height {
        if let Some(coefficients) = transform.strided_block(&plane[y * width + x..], width) {
            return coefficients;
        }
    }
    let mut block = [0; 64];
    let actual = (width - x).min(8);
    for (dy, row) in block.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let start = (y + dy).min(height - 1) * width + x;
        row[..actual].copy_from_slice(&plane[start..start + actual]);
        row[actual..].fill(plane[start + actual - 1]);
    }
    transform.block(block)
}

pub(super) fn blocks(
    plane: &[u8],
    [width, height]: [usize; 2],
    [h, v]: [usize; 2],
    [columns, rows]: [usize; 2],
    smoothing: u8,
    sample_rows: usize,
    transform: &Transform,
) -> Result<Vec<Block>, Error> {
    let mut blocks = Vec::new();
    blocks
        .try_reserve_exact(columns * rows)
        .map_err(|_| error(ErrorKind::ResourceLimit))?;
    let downsample = Downsample::new(
        plane,
        [width, height],
        [h, v],
        columns,
        smoothing,
        sample_rows,
    );
    let smooth = i32::from(smoothing);
    #[cfg(target_arch = "x86_64")]
    let simd_downsample = smooth == 0 && h == 2 && v <= 2;
    #[cfg(target_arch = "x86_64")]
    let avx2 = simd_downsample && is_x86_feature_detected!("avx2");
    for by in 0..rows {
        for bx in 0..columns {
            #[cfg(target_arch = "x86_64")]
            if simd_downsample && bx * 16 + 16 <= width && by * 8 * v + 8 * v <= height {
                let start = by * 8 * v * width + bx * 16;
                // The complete 16-by-(8*v) rectangle is present. AVX2 is checked above.
                #[cfg(feature = "stage-profile")]
                let timer = crate::profile::Timer::start(crate::profile::Stage::Downsample);
                let block = unsafe {
                    match (avx2, v) {
                        (true, 2) => x86_64::downsample_block::<true>(&plane[start..], width),
                        (true, _) => x86_64::downsample_block::<false>(&plane[start..], width),
                        (false, 2) => x86_64::downsample_block_sse2::<true>(&plane[start..], width),
                        (false, _) => x86_64::downsample_block_sse2::<false>(&plane[start..], width),
                    }
                };
                #[cfg(feature = "stage-profile")]
                drop(timer);
                blocks.push(transform.block(block));
                continue;
            }
            let mut block = [0; 64];
            if smooth == 0 && h == 1 && v == 1 {
                blocks.push(full_resolution_block(plane, width, height, bx * 8, by * 8, transform));
                continue;
            } else if cfg!(not(target_arch = "x86_64"))
                && smooth == 0
                && h == 2
                && v == 2
                && bx * 16 + 16 <= width
                && by * 16 + 16 <= height
            {
                for (dy, row) in block.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                    let offset = (by * 8 + dy) * 2 * width + bx * 16;
                    let upper = &plane[offset..offset + 16];
                    let lower = &plane[offset + width..offset + width + 16];
                    for (x, value) in row.iter_mut().enumerate() {
                        let sum = u16::from(upper[x * 2])
                            + u16::from(upper[x * 2 + 1])
                            + u16::from(lower[x * 2])
                            + u16::from(lower[x * 2 + 1]);
                        *value = ((sum + 1 + (x as u16 & 1)) >> 2) as u8;
                    }
                }
            } else {
                #[cfg(feature = "stage-profile")]
                let _timer = crate::profile::Timer::start(crate::profile::Stage::Downsample);
                block =
                    std::array::from_fn(|i| downsample.at(bx * 8 + i % 8, by * 8 + i / 8) as u8);
            }
            blocks.push(transform.block(block));
        }
    }
    Ok(blocks)
}

pub(super) fn blocks12(
    plane: &[u16],
    dimensions: [usize; 2],
    ratios: [usize; 2],
    [columns, rows]: [usize; 2],
    smoothing: u8,
    sample_rows: usize,
    transform: &super::fdct::Transform12,
) -> Result<Vec<Block>, Error> {
    let downsample = Downsample::new(plane, dimensions, ratios, columns, smoothing, sample_rows);
    let mut blocks = Vec::new();
    blocks
        .try_reserve_exact(columns * rows)
        .map_err(|_| error(ErrorKind::ResourceLimit))?;
    for y in 0..rows {
        for x in 0..columns {
            let block = std::array::from_fn(|i| downsample.at(x * 8 + i % 8, y * 8 + i / 8) as u16);
            blocks.push(transform.block(block));
        }
    }
    Ok(blocks)
}

struct Downsample<'a, T> {
    plane: &'a [T],
    dimensions: [usize; 2],
    ratios: [usize; 2],
    columns: usize,
    smooth: i32,
    last_row: usize,
}

impl<'a, T: Copy + Into<i32>> Downsample<'a, T> {
    fn new(
        plane: &'a [T],
        dimensions: [usize; 2],
        ratios: [usize; 2],
        columns: usize,
        smoothing: u8,
        sample_rows: usize,
    ) -> Self {
        Self {
            plane,
            dimensions,
            ratios,
            columns,
            smooth: i32::from(smoothing),
            // With no smoothing context, repeat the last downsampled row.
            last_row: sample_rows - 1,
        }
    }

    #[inline]
    fn at(&self, col: usize, row: usize) -> i32 {
        let [width, height] = self.dimensions;
        let [h, v] = self.ratios;
        let smooth = self.smooth;
        let x = col * h;
        let y = row.min(self.last_row) * v;
        let sample =
            |x: usize, y: usize| self.plane[y.min(height - 1) * width + x.min(width - 1)].into();
        match (h, v, smooth) {
            (1, 1, 1..) => {
                let center = sample(x, y);
                let left = x.saturating_sub(1);
                let above = y.saturating_sub(1);
                let right = (x + 1).min(self.columns * 8 - 1);
                let neighbors = sample(left, above)
                    + sample(x, above)
                    + sample(right, above)
                    + sample(left, y)
                    + sample(right, y)
                    + sample(left, y + 1)
                    + sample(x, y + 1)
                    + sample(right, y + 1);
                (center * (65536 - smooth * 512) + neighbors * smooth * 64 + 32768) >> 16
            }
            (2, 2, 1..) => {
                let left = x.saturating_sub(1);
                let right = (x + 2).min(self.columns * 16 - 1);
                let above = y.saturating_sub(1);
                let below = y + 2;
                let members =
                    sample(x, y) + sample(x + 1, y) + sample(x, y + 1) + sample(x + 1, y + 1);
                let edges = sample(x, above)
                    + sample(x + 1, above)
                    + sample(x, below)
                    + sample(x + 1, below)
                    + sample(left, y)
                    + sample(right, y)
                    + sample(left, y + 1)
                    + sample(right, y + 1);
                let corners = sample(left, above)
                    + sample(right, above)
                    + sample(left, below)
                    + sample(right, below);
                (members * (16384 - smooth * 80) + (edges * 2 + corners) * smooth * 16 + 32768)
                    >> 16
            }
            (2, 1, _) => (sample(x, y) + sample(x + 1, y) + (col & 1) as i32) >> 1,
            (2, 2, _) => {
                (sample(x, y)
                    + sample(x + 1, y)
                    + sample(x, y + 1)
                    + sample(x + 1, y + 1)
                    + 1
                    + (col & 1) as i32)
                    >> 2
            }
            _ => {
                let count = (h * v) as i32;
                let mut sum = count / 2;
                for dy in 0..v {
                    for dx in 0..h {
                        sum += sample(x + dx, y + dy);
                    }
                }
                sum / count
            }
        }
    }
}
