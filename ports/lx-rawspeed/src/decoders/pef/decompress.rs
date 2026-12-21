// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported from RawSpeed decompressors/PentaxDecompressor.cpp and PentaxDecompressor.h.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017 Axel Waggershauser

use std::cmp::Reverse;
use std::mem::MaybeUninit;

use crate::bitstreams::{BitOrder, BitPump};
use crate::codes::{CodeKind, DecodeMode, HuffmanLut, PrefixCode, PrefixDecoder};
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::io::ByteStream;
use crate::Result;

const LEGACY_COUNTS: [u8; 16] = [0, 2, 3, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0];
const LEGACY_VALUES: [u32; 13] = [3, 4, 2, 5, 1, 6, 0, 7, 8, 9, 10, 11, 12];

pub(super) struct PentaxDecompressor {
    decoder: PrefixDecoder,
}

impl PentaxDecompressor {
    pub(super) fn new(image: &RawImage, table: Option<ByteStream<'_>>) -> Result<Self> {
        let code = match table {
            Some(table) => modern_code(table)?,
            None => PrefixCode::huffman(CodeKind::Baseline, &LEGACY_COUNTS, &LEGACY_VALUES)?,
        };
        let mode = DecodeMode::Difference { dng_bug_16: false };
        let decoder = PrefixDecoder::huffman(code, mode)?;
        if image.cpp() != 1 || image.data_type() != RawImageType::U16 || image.bpp() != 2 {
            return Err(decoder_error("Unexpected component count / data type"));
        }
        let width = image.dimensions.x;
        let height = image.dimensions.y;
        if !(1..=8384).contains(&width) || !(1..=6208).contains(&height) || width % 2 != 0 {
            return Err(decoder_error(format!(
                "Unexpected image dimensions found: ({width}; {height})"
            )));
        }
        Ok(Self { decoder })
    }

    pub(super) fn decompress(&self, image: &mut RawImage, data: &[u8]) -> Result<()> {
        let width = image.dimensions.x as usize;
        let height = image.dimensions.y as usize;
        if image.cpp() != 1 || width % 2 != 0 {
            return Err(decoder_error("Unexpected Pentax image layout"));
        }
        // Each row loop writes all pairs across the validated sample width.
        #[allow(unsafe_code)]
        unsafe {
            image.create_u16_data_with(|pixels, stride| {
                debug_assert_eq!(pixels.len(), stride * height);
                self.decompress_pixels(pixels, stride, width, data)
            })
        }
    }

    fn decompress_pixels(
        &self,
        pixels: &mut [MaybeUninit<u16>],
        stride: usize,
        width: usize,
        data: &[u8],
    ) -> Result<()> {
        #[cfg(target_arch = "x86_64")]
        if std::is_x86_feature_detected!("bmi2") {
            // The target-feature clone can keep the Huffman and cache shifts
            // independent of the fixed x86 shift-count register.
            #[allow(unsafe_code)]
            unsafe {
                return self.decompress_bmi2(pixels, stride, width, data);
            }
        }
        self.decompress_rows(pixels, stride, width, data)
    }

    #[cfg(target_arch = "x86_64")]
    #[allow(unsafe_code)]
    #[target_feature(enable = "bmi2")]
    unsafe fn decompress_bmi2(
        &self,
        pixels: &mut [MaybeUninit<u16>],
        stride: usize,
        width: usize,
        data: &[u8],
    ) -> Result<()> {
        self.decompress_rows(pixels, stride, width, data)
    }

    #[inline(always)]
    fn decompress_rows(
        &self,
        pixels: &mut [MaybeUninit<u16>],
        stride: usize,
        width: usize,
        data: &[u8],
    ) -> Result<()> {
        let mut bits = BitPump::new(data, BitOrder::Msb)?;
        let lut = self.decoder.huffman_lut();
        let mut above = [[0; 2]; 2];
        for (y, row) in pixels.chunks_exact_mut(stride).enumerate() {
            let mut predictor = above[y & 1];
            let (pairs, tail) = row[..width].as_chunks_mut::<2>();
            debug_assert!(tail.is_empty());
            let mut pairs = pairs.iter_mut().enumerate();
            if let Some((_, first)) = pairs.next() {
                Self::decode_pair(lut, &mut bits, &mut predictor, first, 0, y)?;
                above[y & 1] = predictor;
            }
            for (x, pair) in pairs {
                Self::decode_pair(lut, &mut bits, &mut predictor, pair, x * 2, y)?;
            }
        }
        Ok(())
    }

    #[inline(always)]
    fn decode_pair(
        lut: HuffmanLut<'_>,
        bits: &mut BitPump<'_>,
        predictors: &mut [i32; 2],
        pair: &mut [MaybeUninit<u16>; 2],
        x: usize,
        y: usize,
    ) -> Result<()> {
        let first = predictors[0] + lut.decode::<false>(bits)?;
        if first as u32 > u32::from(u16::MAX) {
            return Err(out_of_bounds(x, y));
        }
        pair[0].write(first as u16);
        let second = predictors[1] + lut.decode::<false>(bits)?;
        if second as u32 > u32::from(u16::MAX) {
            return Err(out_of_bounds(x + 1, y));
        }
        *predictors = [first, second];
        pair[1].write(second as u16);
        Ok(())
    }
}

#[cold]
fn out_of_bounds(x: usize, y: usize) -> crate::Error {
    decoder_error(format!("decoded value out of bounds at {x}:{y}"))
}

fn modern_code(mut table: ByteStream<'_>) -> Result<PrefixCode> {
    let depth = usize::from(table.get::<u16>()?) + 12;
    if depth > 15 {
        return Err(decoder_error(format!(
            "Depth of huffman table is too great ({depth})."
        )));
    }
    table.skip(12)?;

    let mut words = [0; 15];
    let words = &mut words[..depth];
    for word in words.iter_mut() {
        *word = table.get::<u16>()?;
    }

    let mut counts = [0; 16];
    for word in words.iter_mut() {
        let len = table.get::<u8>()?;
        if !(1..=12).contains(&len) {
            return Err(decoder_error(format!(
                "Data corrupt: v1[{depth}]={len}, expected [1..12]"
            )));
        }
        *word >>= 12 - len;
        counts[usize::from(len - 1)] += 1;
    }

    // The vendor chooses the last index when the shifted code words tie.
    let mut values: Vec<u32> = (0..depth as u32).collect();
    values.sort_unstable_by_key(|&index| (words[index as usize], Reverse(index)));
    PrefixCode::huffman(CodeKind::Baseline, &counts, &values)
}
