// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported from RawSpeed decompressors/PentaxDecompressor.cpp and PentaxDecompressor.h.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017 Axel Waggershauser

use std::cmp::Reverse;

use crate::bitstreams::{BitOrder, BitPump};
use crate::codes::{CodeKind, DecodeMode, PrefixCode, PrefixDecoder};
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::io::ByteStream;
use crate::Result;

const LEGACY_COUNTS: [u8; 16] = [0, 2, 3, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0];
const LEGACY_VALUES: [u32; 13] = [3, 4, 2, 5, 1, 6, 0, 7, 8, 9, 10, 11, 12];

pub(super) struct PentaxDecompressor(PrefixDecoder);

impl PentaxDecompressor {
    pub(super) fn new(image: &RawImage, table: Option<ByteStream<'_>>) -> Result<Self> {
        let code = match table {
            Some(table) => modern_code(table)?,
            None => PrefixCode::huffman(CodeKind::Baseline, &LEGACY_COUNTS, &LEGACY_VALUES)?,
        };
        let decoder = PrefixDecoder::huffman(code, DecodeMode::Difference { dng_bug_16: false })?;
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
        Ok(Self(decoder))
    }

    pub(super) fn decompress(&self, image: &mut RawImage, data: &[u8]) -> Result<()> {
        let mut bits = BitPump::new(data, BitOrder::Msb)?;
        let mut above = [[0; 2]; 2];
        for y in 0..image.dimensions.y as usize {
            let mut predictor = above[y & 1];
            let (pairs, tail) = image.u16_row_mut(y, false)?.as_chunks_mut::<2>();
            debug_assert!(tail.is_empty());
            let mut pairs = pairs.iter_mut().enumerate();
            if let Some((_, first)) = pairs.next() {
                self.decode_pair(&mut bits, &mut predictor, first, 0, y)?;
                above[y & 1] = predictor;
            }
            for (x, pair) in pairs {
                self.decode_pair(&mut bits, &mut predictor, pair, x * 2, y)?;
            }
        }
        Ok(())
    }

    #[inline(always)]
    fn decode_pair(
        &self,
        bits: &mut BitPump<'_>,
        predictors: &mut [i32; 2],
        pair: &mut [u16; 2],
        x: usize,
        y: usize,
    ) -> Result<()> {
        for (lane, (value, pixel)) in predictors.iter_mut().zip(pair).enumerate() {
            *value += self.0.decode_msb(bits)?;
            *pixel = u16::try_from(*value).map_err(|_| out_of_bounds(x + lane, y))?;
        }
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
