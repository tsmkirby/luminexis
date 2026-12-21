// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed's CrwDecoder and CrwDecompressor.

#[path = "crw_tables.rs"]
mod crw_tables;

use crate::adt::{Point, Rectangle};
use crate::bitstreams::{BitOrder, BitPump};
use crate::ciff::{CiffIfd, CiffTag, CiffType};
use crate::codes::{CodeKind, DecodeMode, PrefixCode, PrefixDecoder};
use crate::common::RawImage;
use crate::decoders::{
    decoder_error, DecoderInput, DecoderState, Family, RawDecoder, Registration,
};
use crate::metadata::{CameraMetadata, CfaColor, ColorFilterArray};
use crate::{Error, Result};

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Crw,
    check_tiff: None,
    construct,
};

fn construct<'a>(input: DecoderInput<'a>) -> Result<Box<dyn RawDecoder + 'a>> {
    match input {
        DecoderInput::Ciff(root, _) => Ok(Box::new(CrwDecoder {
            root,
            state: DecoderState::default(),
        })),
        _ => Err(decoder_error("CRW decoder requires CIFF input")),
    }
}

struct CrwDecoder<'a> {
    root: CiffIfd<'a>,
    state: DecoderState,
}

impl CrwDecoder<'_> {
    fn camera_id(&self) -> Result<(String, String)> {
        let entry = self
            .root
            .entry_recursive(CiffTag::MAKEMODEL)
            .ok_or_else(|| decoder_error("Model name not found"))?;
        let values = entry.get_strings()?;
        let [make, model, ..] = values.as_slice() else {
            return Err(decoder_error("wrong number of strings for make/model"));
        };
        Ok((
            String::from_utf8_lossy(make).into_owned(),
            String::from_utf8_lossy(model).into_owned(),
        ))
    }

    fn read_white_balance(&self, balance: &mut Option<[f32; 4]>) -> Result<()> {
        if let Some(wb) = self
            .root
            .entry_recursive(CiffTag(0x0032))
            .filter(|entry| entry.kind == CiffType::Byte)
        {
            if wb.count == 768 {
                let gains = [
                    wb.get_u16(36)?,
                    wb.get_u16(37)?,
                    wb.get_u16(38)?,
                    wb.get_u16(39)?,
                ];
                if gains.contains(&0) {
                    return Err(white_balance_error(194, "WB coefficient is zero!"));
                }
                let [r, g1, g2, b] = gains.map(|gain| 1024.0 / f64::from(gain));
                *balance = Some([r as f32, (g1 + g2) as f32 / 2.0, b as f32, 0.0]);
            } else if wb.count > 768 {
                let offset = (self.state.hints.int("wb_offset", 120) / 2) as u32;
                let (a, b) = if self.state.hints.get("wb_mangle").is_some() {
                    (0x410, 0x45f3)
                } else {
                    (0, 0)
                };
                *balance = Some([
                    f32::from(wb.get_u16(offset.wrapping_add(1))? ^ b),
                    f32::from(wb.get_u16(offset)? ^ a),
                    f32::from(wb.get_u16(offset.wrapping_add(2))? ^ a),
                    0.0,
                ]);
            }
        }

        if let Some(wb) = self
            .root
            .entry_recursive(CiffTag(0x102c))
            .filter(|entry| entry.kind == CiffType::Short)
        {
            match wb.get_u16(0)? {
                513.. => {
                    *balance = Some([
                        f32::from(wb.get_u16(62)?),
                        f32::from(wb.get_u16(63)?),
                        f32::from(wb.get_u16(60)?),
                        f32::from(wb.get_u16(61)?),
                    ])
                }
                276 => {}
                _ => {
                    *balance = Some([
                        f32::from(wb.get_u16(51)?),
                        (f32::from(wb.get_u16(50)?) + f32::from(wb.get_u16(53)?)) / 2.0,
                        f32::from(wb.get_u16(52)?),
                        0.0,
                    ])
                }
            }
        }

        if let (Some(shot), Some(wb)) = (
            self.root.entry_recursive(CiffTag::SHOTINFO),
            self.root.entry_recursive(CiffTag::WHITEBALANCE),
        ) {
            let index = usize::from(shot.get_u16(7)?);
            let index = b"0134567028"
                .get(index)
                .ok_or_else(|| white_balance_error(252, "Invalid white balance index"))?;
            let offset = 1 + 4 * u32::from(index - b'0');
            *balance = Some([
                f32::from(wb.get_u16(offset)?),
                f32::from(wb.get_u16(offset + 1)?),
                f32::from(wb.get_u16(offset + 3)?),
                0.0,
            ]);
        }
        Ok(())
    }
}

impl RawDecoder for CrwDecoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.camera_id()?;
        self.state
            .check_camera_supported(db, &make, &model, "", 0)?;
        Ok(())
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        let raw = self.root.entry(CiffTag::RAWDATA)?;
        let sensor = self
            .root
            .entry_recursive(CiffTag::SENSORINFO)
            .filter(|entry| entry.kind == CiffType::Short && entry.count >= 6)
            .ok_or_else(|| decoder_error("Couldn't find image sensor info"))?;
        let width = u32::from(sensor.get_u16(1)?);
        let height = u32::from(sensor.get_u16(2)?);
        if width == 0
            || height == 0
            || width % 4 != 0
            || width > 4104
            || height > 3048
            || (width * height) % 64 != 0
        {
            return Err(decoder_error(format!(
                "Unexpected image dimensions found: ({width}; {height})"
            )));
        }
        let table = self
            .root
            .entry_recursive(CiffTag::DECODERTABLE)
            .filter(|entry| entry.kind == CiffType::Long)
            .ok_or_else(|| decoder_error("Couldn't find decoder table"))?
            .get_u32(0)?;
        let mut data = raw.data;
        let low_bits = if self.state.hints.get("no_decompressed_lowbits").is_none() {
            Some(data.get_stream(width * height / 4)?.remaining_bytes())
        } else {
            None
        };
        data.skip(514)?;
        self.state.image.dimensions = Point::new(width as i32, height as i32);
        decode(
            &mut self.state.image,
            table,
            data.remaining_bytes(),
            low_bits,
        )
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.camera_id()?;
        self.state.image.cfa = ColorFilterArray::with_colors(
            Point::new(2, 2),
            &[
                CfaColor::Red,
                CfaColor::Green,
                CfaColor::Green,
                CfaColor::Blue,
            ],
        )?;
        let iso = self
            .root
            .entry_recursive(CiffTag::SHOTINFO)
            .filter(|entry| entry.kind == CiffType::Short && entry.count >= 2)
            .map(|entry| entry.get_u16(2).map(canon_iso))
            .transpose()?
            .unwrap_or(0);

        let mut balance = None;
        if let Err(error) = self.read_white_balance(&mut balance) {
            self.state.image.errors.push(error.message);
        }
        self.state.image.metadata.white_balance = balance;
        let crop = Rectangle::new(Point::default(), self.state.image.dimensions);
        self.state.set_metadata(db, &make, &model, "", iso, crop)
    }
}

fn white_balance_error(line: u32, message: &str) -> Error {
    // These recoverable CRW warnings are part of the archive's image metadata.
    // RawSpeed serializes the source location from its vendored CrwDecoder.cpp.
    decoder_error(format!(
        "virtual void rawspeed::CrwDecoder::decodeMetaDataInternal(const rawspeed::CameraMetaData*), line {line}: {message}"
    ))
}

fn canon_iso(code: u16) -> i32 {
    let fraction = match code & 31 {
        12 => 10,
        20 => 21,
        fraction => fraction,
    };
    let ev = f32::from((code & !31) + fraction) / 32.0;
    ((ev * std::f32::consts::LN_2).exp() * 100.0 / 32.0) as i32
}

fn decode(
    image: &mut RawImage,
    table: u32,
    compressed: &[u8],
    low_bits: Option<&[u8]>,
) -> Result<()> {
    if table > 2 {
        return Err(decoder_error(format!("Wrong table number: {table}")));
    }
    let table = table as usize;
    let first = make_table(
        &crw_tables::FIRST_COUNTS[table],
        &crw_tables::FIRST_VALUES[table],
    )?;
    let second = make_table(
        &crw_tables::SECOND_COUNTS[table],
        &crw_tables::SECOND_VALUES[table],
    )?;
    let width = image.dimensions.x as usize;
    let height = image.dimensions.y as usize;
    let mut pump = BitPump::new(compressed, BitOrder::Jpeg)?;
    image.create_data()?;

    let mut carry = 0i16;
    let mut base = [512; 2];
    let stride = image.pitch() / 2;
    let mut rows = image.u16_storage_mut()?.chunks_exact_mut(stride);
    let mut output = &mut [][..];
    for _ in 0..width * height / 64 {
        let mut diffs = read_block(&mut pump, &first, &second)?;
        diffs[0] = diffs[0].wrapping_add(carry);
        carry = diffs[0];
        let mut pending = &diffs[..];
        while !pending.is_empty() {
            if output.is_empty() {
                output = &mut rows.next().expect("validated CRW height")[..width];
                base = [512; 2];
            }
            // Row widths and blocks are even, so a span always starts on
            // the same predictor lane as the beginning of a block.
            let count = output.len().min(pending.len());
            let (ready, next) = pending.split_at(count);
            let (dest, rest) = output.split_at_mut(count);
            reconstruct_span(dest, ready, &mut base)?;
            pending = next;
            output = rest;
        }
    }
    if let Some(low_bits) = low_bits {
        for (y, packed) in low_bits.chunks_exact(width / 4).enumerate() {
            let line = image.u16_row_mut(y, false)?;
            for (group, &byte) in line.chunks_exact_mut(4).zip(packed) {
                for (index, sample) in group.iter_mut().enumerate() {
                    let value = (*sample << 2) | u16::from((byte >> (2 * index)) & 3);
                    *sample = value + if width == 2672 && value < 512 { 2 } else { 0 };
                }
            }
        }
    }
    Ok(())
}

fn reconstruct_span(mut output: &mut [u16], mut diffs: &[i16], base: &mut [i32; 2]) -> Result<()> {
    #[cfg(target_arch = "x86_64")]
    {
        // Eight samples have two independent four-sample prefix sums.
        while let (Some(pixels), Some(values)) =
            (output.first_chunk_mut::<8>(), diffs.first_chunk::<8>())
        {
            if !reconstruct_eight(pixels, values, base) {
                break;
            }
            output = &mut output[8..];
            diffs = &diffs[8..];
        }
    }
    for (pixels, diffs) in output
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(diffs.as_chunks::<2>().0)
    {
        for ((pixel, &diff), value) in pixels.iter_mut().zip(diffs).zip(&mut *base) {
            *value += i32::from(diff);
            if !(0..1024).contains(value) {
                return Err(decoder_error("Error decompressing"));
            }
            *pixel = *value as u16;
        }
    }
    Ok(())
}

#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
#[inline]
fn reconstruct_eight(output: &mut [u16; 8], diffs: &[i16; 8], base: &mut [i32; 2]) -> bool {
    use core::arch::x86_64::*;

    // SSE2 is baseline on x86-64. Both arrays cover the full unaligned access.
    unsafe {
        let diff = _mm_loadu_si128(diffs.as_ptr().cast());
        let pairs = _mm_add_epi16(diff, _mm_slli_si128::<4>(diff));
        let sum = _mm_add_epi16(pairs, _mm_slli_si128::<8>(pairs));
        let packed_base = base[0] | (base[1] << 16);
        let values = _mm_add_epi16(sum, _mm_set1_epi32(packed_base));
        let high = _mm_srli_epi16::<10>(values);
        if _mm_movemask_epi8(_mm_cmpeq_epi16(high, _mm_setzero_si128())) != 0xffff {
            // Replay this group scalar to keep the first failing sample and
            // all earlier writes. From a valid predictor, one i16 difference
            // cannot wrap an out-of-range sum back into the valid 10 bits.
            return false;
        }
        _mm_storeu_si128(output.as_mut_ptr().cast(), values);
        *base = [output[6] as i32, output[7] as i32];
        true
    }
}

fn read_block(
    pump: &mut BitPump<'_>,
    first: &PrefixDecoder,
    second: &PrefixDecoder,
) -> Result<[i16; 64]> {
    let mut diffs = [0; 64];
    let mut index = 0;
    while index < diffs.len() {
        let code = if index == 0 { first } else { second }.decode_msb(pump)? as u8;
        if code == 0 && index > 0 {
            break;
        }
        if code == 255 {
            index += 1;
            continue;
        }
        let length = code & 15;
        index += usize::from(code >> 4);
        if length != 0 {
            let bits = pump.get_filled_msb(length) as i32;
            let Some(diff) = diffs.get_mut(index) else {
                break;
            };
            *diff = if bits < 1 << (length - 1) {
                (bits + 1 - (1 << length)) as i16
            } else {
                bits as i16
            };
        }
        index += 1;
    }
    Ok(diffs)
}

fn make_table(counts: &[u8], values: &[u8]) -> Result<PrefixDecoder> {
    let count = PrefixCode::huffman_count(CodeKind::Baseline, counts)?;
    let symbols: Vec<_> = values[..count].iter().copied().map(u32::from).collect();
    PrefixDecoder::huffman(
        PrefixCode::huffman(CodeKind::Baseline, counts, &symbols)?,
        DecodeMode::Value,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::RawImageType;

    #[test]
    fn crw_table_pairs_preserve_carry_and_merge_low_bits_in_pixel_order() {
        // For each table, the stream encodes +1 then EOB in block one,
        // and 0 then EOB in block two. Rows are half a block wide.
        for (table, bytes) in [
            [0xdf, 0xef, 0xdf, 0xb0],
            [0xbf, 0xd6, 0xfe, 0x80],
            [0xfb, 0xf9, 0xef, 0xc8],
        ]
        .into_iter()
        .enumerate()
        {
            let mut entropy = bytes.to_vec();
            entropy.extend([0; 16]);
            let low = [0xe4; 32];
            for low_bits in [None, Some(low.as_slice())] {
                let mut image = RawImage::new(RawImageType::U16);
                image.dimensions = Point::new(32, 4);
                decode(&mut image, table as u32, &entropy, low_bits).unwrap();
                for y in 0..4 {
                    let predicted = if y % 2 == 0 { 513 } else { 512 };
                    let mut expected = [predicted, 512, predicted, 512];
                    if low_bits.is_some() {
                        expected = std::array::from_fn(|i| (expected[i] << 2) | i as u16);
                    }
                    assert_eq!(&image.u16_row(y, false).unwrap()[..4], &expected);
                }
            }
        }
    }
}
