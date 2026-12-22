// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed's Cr2LJpegDecoder and Cr2DecompressorImpl.

use std::mem::MaybeUninit;

use crate::adt::Point;
use crate::bitstreams::{BitOrder, BitPump};
use crate::codes::{DecodeMode, HuffmanLut};
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::io::ByteStream;
use crate::ljpeg::{self, Scan};
use crate::Result;

#[derive(Clone, Copy)]
pub(super) struct Slices {
    pub count: usize,
    pub width: usize,
    pub last: usize,
}

impl Slices {
    pub(super) fn single(width: usize) -> Self {
        Self {
            count: 1,
            width: 0,
            last: width,
        }
    }
}

pub(super) fn decode(
    input: ByteStream<'_>,
    image: &mut RawImage,
    slices: Option<Slices>,
) -> Result<u8> {
    let dim = image.dimensions;
    if !dim.has_positive_area() || dim.x > 19440 || dim.y > 5920 {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({}; {})",
            dim.x, dim.y
        )));
    }
    if image.data_type() != RawImageType::U16 || image.cpp() != 1 {
        return Err(decoder_error("Unexpected CR2 image layout"));
    }
    let mut precision = 0;
    ljpeg::decode_markers(
        input,
        image,
        DecodeMode::Difference { dng_bug_16: false },
        false,
        |scan, bytes, image| {
            precision = scan.frame.precision;
            decode_scan(scan, bytes, image, slices)
        },
    )?;
    Ok(precision)
}

fn decode_scan(
    scan: Scan<'_>,
    bytes: &[u8],
    image: &mut RawImage,
    slices: Option<Slices>,
) -> Result<u32> {
    if scan.restart_mcus != 0 {
        return Err(decoder_error("Non-zero restart interval not supported."));
    }
    if scan.predictor_mode != 1 {
        return Err(decoder_error("Unsupported predictor mode."));
    }

    let unit = Point::new(1, 1);
    let components = &scan.frame.components;
    let count = components.len();
    let sampling = components[0].sampling;
    let subsampled = components
        .iter()
        .any(|component| component.sampling != unit);
    if subsampled == image.is_cfa {
        return Err(decoder_error(
            "Cannot decode subsampled image to CFA data or vice versa",
        ));
    }
    let frame = scan.frame.size;
    let mut slices = match slices {
        Some(slices) => slices,
        None if frame.x as usize * count <= image.dimensions.x as usize => {
            Slices::single(frame.x as usize * count)
        }
        None => {
            return Err(decoder_error(
                "Don't know slicing pattern, and failed to guess it.",
            ))
        }
    };
    let mut frame_height = frame.y;
    if count != 3 && frame.x * count as i32 > 2 * frame.y {
        // Canon doubles the nominal frame width. Predictor resets still use that width.
        frame_height *= 2;
    }
    if subsampled {
        if count != 3
            || !matches!((sampling.x, sampling.y), (2, 1) | (2, 2))
            || components[1..]
                .iter()
                .any(|component| component.sampling != unit)
        {
            return Err(decoder_error("Unsupported subsampling"));
        }
        if sampling.y == 1 {
            slices.width = slices.width * 3 / 2;
            slices.last = slices.last * 3 / 2;
        }
    } else if !matches!(count, 2 | 4) {
        return Err(decoder_error(format!(
            "Unsupported number of components: {count}"
        )));
    }

    let luma = sampling.area() as usize;
    let group = luma + count - 1;
    let dim = image.dimensions;
    if dim.x as usize % group != 0 {
        return Err(decoder_error("Unexpected image dimension multiplicity"));
    }
    if frame.x % sampling.x != 0 || frame_height % sampling.y != 0 {
        return Err(decoder_error(
            "Unexpected LJpeg frame dimension multiplicity",
        ));
    }
    let frame_width = (frame.x / sampling.x) as usize;
    let frame_height = (frame_height / sampling.y) as usize;
    let width = dim.x as usize / group;
    let height = dim.y as usize;
    if frame_width * frame_height < width * height {
        return Err(decoder_error("Frame area smaller than the image area"));
    }

    let slice_step = count * sampling.x as usize;
    for value in [slices.width, slices.last] {
        if value % slice_step != 0 {
            return Err(decoder_error(format!(
                "Slice width ({value}) should be multiple of pixel group size ({slice_step})"
            )));
        }
    }
    let strips = output_strips(slices, slice_step, frame_height, width, height)?;
    let mut recipes = [scan.table(0)?.huffman_lut(); 4];
    for (component, table) in recipes.iter_mut().enumerate().take(count) {
        *table = scan.table(component)?.huffman_lut();
    }

    let initial = scan.initial_predictor();
    match (count, luma) {
        (2, 1) => decode_strips::<2, 1>(image, strips, frame_width, recipes, initial, bytes),
        (4, 1) => decode_strips::<4, 1>(image, strips, frame_width, recipes, initial, bytes),
        (3, 2) => decode_strips::<4, 2>(image, strips, frame_width, recipes, initial, bytes),
        (3, 4) => decode_strips::<6, 4>(image, strips, frame_width, recipes, initial, bytes),
        _ => unreachable!("validated component count and sampling"),
    }
}

fn decode_strips<const GROUP: usize, const LUMA: usize>(
    image: &mut RawImage,
    strips: Vec<(usize, usize)>,
    frame_width: usize,
    recipes: [HuffmanLut<'_>; 4],
    initial: u16,
    bytes: &[u8],
) -> Result<u32> {
    let height = image.dimensions.y as usize;
    let width = image.dimensions.x as usize;
    // `output_strips` validates a disjoint partition of the image width.
    // Each strip spans every row, and each group writes all GROUP samples.
    #[allow(unsafe_code)]
    unsafe {
        image.create_u16_data_with(|pixels, stride| {
            debug_assert_eq!(pixels.len(), height * stride);
            debug_assert_eq!(strips.first().map(|strip| strip.0), Some(0));
            debug_assert_eq!(strips.last().map(|strip| strip.1 * GROUP), Some(width));
            debug_assert!(strips.windows(2).all(|pair| pair[0].1 == pair[1].0));
            #[cfg(target_arch = "x86_64")]
            if std::is_x86_feature_detected!("bmi2") {
                return decode_strip_bmi2::<GROUP, LUMA>(
                    pixels,
                    stride,
                    &strips,
                    frame_width,
                    recipes,
                    initial,
                    bytes,
                );
            }
            decode_strip_pixels::<GROUP, LUMA>(
                pixels,
                stride,
                &strips,
                frame_width,
                recipes,
                initial,
                bytes,
            )
        })
    }
}

#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
#[target_feature(enable = "bmi2")]
unsafe fn decode_strip_bmi2<const GROUP: usize, const LUMA: usize>(
    pixels: &mut [MaybeUninit<u16>],
    stride: usize,
    strips: &[(usize, usize)],
    frame_width: usize,
    recipes: [HuffmanLut<'_>; 4],
    initial: u16,
    bytes: &[u8],
) -> Result<u32> {
    decode_strip_pixels::<GROUP, LUMA>(pixels, stride, strips, frame_width, recipes, initial, bytes)
}

#[inline(always)]
fn decode_strip_pixels<const GROUP: usize, const LUMA: usize>(
    pixels: &mut [MaybeUninit<u16>],
    stride: usize,
    strips: &[(usize, usize)],
    frame_width: usize,
    recipes: [HuffmanLut<'_>; 4],
    initial: u16,
    bytes: &[u8],
) -> Result<u32> {
    let mut pump = BitPump::new(bytes, BitOrder::Jpeg)?;
    let mut predictors = [initial; 4];
    let mut next_predictor = predictors;

    let mut frame_col = 0;
    for &(left, right) in strips {
        for row in pixels.chunks_exact_mut(stride) {
            let mut groups = row[left * GROUP..right * GROUP].as_chunks_mut::<GROUP>().0;
            while !groups.is_empty() {
                if frame_col == frame_width {
                    predictors = next_predictor;
                    frame_col = 0;
                }
                let count = groups.len().min(frame_width - frame_col);
                let (span, rest) = groups.split_at_mut(count);
                let (head, tail) = span.split_first_mut().expect("nonempty frame row span");
                let first_luma =
                    decode_group::<GROUP, LUMA>(head, &recipes, &mut predictors, &mut pump)?;
                if frame_col == 0 {
                    // For sRAW, the luma table updates several samples per MCU.
                    // The next frame row starts from the first one.
                    next_predictor = predictors;
                    next_predictor[0] = first_luma;
                }
                for group in tail {
                    decode_group::<GROUP, LUMA>(group, &recipes, &mut predictors, &mut pump)?;
                }
                frame_col += count;
                groups = rest;
            }
        }
    }
    Ok(pump.stream_position() as u32)
}

#[inline(always)]
fn decode_group<const GROUP: usize, const LUMA: usize>(
    output: &mut [MaybeUninit<u16>; GROUP],
    recipes: &[HuffmanLut<'_>; 4],
    predictors: &mut [u16; 4],
    pump: &mut BitPump<'_>,
) -> Result<u16> {
    let first_luma = decode_sample(&mut output[0], recipes[0], &mut predictors[0], pump)?;
    if LUMA >= 2 {
        decode_sample(&mut output[1], recipes[0], &mut predictors[0], pump)?;
    }
    if LUMA == 4 {
        decode_sample(&mut output[2], recipes[0], &mut predictors[0], pump)?;
        decode_sample(&mut output[3], recipes[0], &mut predictors[0], pump)?;
    }
    decode_sample(&mut output[LUMA], recipes[1], &mut predictors[1], pump)?;
    if GROUP > LUMA + 1 {
        decode_sample(&mut output[LUMA + 1], recipes[2], &mut predictors[2], pump)?;
    }
    if GROUP > LUMA + 2 {
        decode_sample(&mut output[LUMA + 2], recipes[3], &mut predictors[3], pump)?;
    }
    Ok(first_luma)
}

#[inline(always)]
fn decode_sample(
    output: &mut MaybeUninit<u16>,
    recipe: HuffmanLut<'_>,
    predictor: &mut u16,
    pump: &mut BitPump<'_>,
) -> Result<u16> {
    pump.fill_huffman::<true>()?;
    let diff = recipe.decode_cached(pump)? as u16;
    *predictor = predictor.wrapping_add(diff);
    output.write(*predictor);
    Ok(*predictor)
}

// Slices contain frame-height rows. Output columns contain image-height rows,
// so multiple slices can form one column, or one slice can span columns.
fn output_strips(
    slices: Slices,
    step: usize,
    frame_height: usize,
    width: usize,
    height: usize,
) -> Result<Vec<(usize, usize)>> {
    let mut left = 0;
    let mut top = 0;
    let mut strips = Vec::new();
    for id in 0..slices.count {
        let samples = if id + 1 == slices.count {
            slices.last
        } else {
            slices.width
        };
        let columns = samples / step;
        if columns == 0 {
            return Err(decoder_error(format!("Bad slice width: {samples}")));
        }
        let mut rows = frame_height;
        while rows != 0 && left < width {
            let right = left + columns;
            if top != 0 && strips.last() != Some(&(left, right)) {
                return Err(decoder_error(
                    "Invalid tiling - slice width change mid-output row?",
                ));
            }
            if right > width {
                return Err(decoder_error("Output tile partially outside of image"));
            }
            if top == 0 {
                strips.push((left, right));
            }
            let consumed = rows.min(height - top);
            rows -= consumed;
            top += consumed;
            if top == height {
                top = 0;
                left = right;
            }
        }
    }
    if left != width {
        return Err(decoder_error("Tiles do not cover the entire image area."));
    }
    Ok(strips)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::{Buffer, Endianness};

    #[test]
    fn sraw_slice_boundary_uses_first_luma_as_next_frame_row_predictor() {
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xc4, 0, 21, 0, 2];
        jpeg.extend([0; 15]);
        jpeg.extend([0, 1]);
        jpeg.extend([
            0xff, 0xc3, 0, 17, 14, 0, 2, 0, 4, 3, 1, 0x21, 0, 2, 0x11, 0, 3, 0x11, 0,
        ]);
        jpeg.extend([0xff, 0xda, 0, 12, 3, 1, 0, 2, 0, 3, 0, 1, 0, 0]);
        // Four MCUs with two +1 luma differences and zero chroma differences.
        jpeg.extend([0xf3, 0xcf, 0x3c, 0xff, 0xd9]);
        jpeg.extend([0; 8]);

        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(8, 2);
        image.metadata.subsampling = Point::new(2, 1);
        image.is_cfa = false;

        let stream = ByteStream::new(Buffer::new(&jpeg).unwrap(), Endianness::Big);
        let slices = Slices {
            count: 2,
            width: 4,
            last: 4,
        };
        assert_eq!(decode(stream, &mut image, Some(slices)).unwrap(), 14);
        assert_eq!(
            image.u16_row(0, false).unwrap(),
            [8193, 8194, 8192, 8192, 8194, 8195, 8192, 8192]
        );
        assert_eq!(
            image.u16_row(1, false).unwrap(),
            [8195, 8196, 8192, 8192, 8196, 8197, 8192, 8192]
        );
    }

    #[test]
    fn slices_can_cross_output_columns_but_cannot_change_width_within_one() {
        let slices = Slices {
            count: 2,
            width: 8,
            last: 8,
        };
        assert_eq!(
            output_strips(slices, 4, 3, 6, 2).unwrap(),
            [(0, 2), (2, 4), (4, 6)]
        );
        let invalid = Slices { last: 4, ..slices };
        assert_eq!(
            output_strips(invalid, 4, 3, 6, 2).unwrap_err().message,
            "Invalid tiling - slice width change mid-output row?"
        );
    }
}
