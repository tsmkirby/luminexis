// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/decoders/crx.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

pub(super) mod quantization;

use super::{be16, be32, Media};
use crate::Error;
use Error::InvalidCrxMedia;

pub use quantization::QuantizationStep;

#[derive(Debug)]
pub struct Tile<'a> {
    pub column: u32,
    pub row: u32,
    pub width: u32,
    pub height: u32,
    pub qp_data: &'a [u8],
    pub extra_data: &'a [u8],
    pub quantization: Vec<QuantizationStep>,
    pub components: Vec<Component<'a>>,
}

#[derive(Debug)]
pub struct Component<'a> {
    pub supports_partial: bool,
    pub rounded_bits_mask: u8,
    pub subbands: Vec<Subband<'a>>,
}

#[derive(Debug)]
pub struct Subband<'a> {
    pub data: &'a [u8],
    pub supports_partial: bool,
    pub q_param: u8,
    pub q_step_base: i32,
    pub q_step_multiplier: u16,
}

pub(super) fn parse_tiles<'a>(media: &Media<'a>) -> Result<Vec<Tile<'a>>, Error> {
    let hdr = media.compression;
    if hdr.levels > 3 || !matches!(hdr.planes, 1 | 4) {
        return Err(InvalidCrxMedia);
    }
    let header_size = hdr.media_header_size as usize;
    let mut headers = media.sample.get(..header_size).ok_or(InvalidCrxMedia)?;
    let mut payload = &media.sample[header_size..];

    let divisor = if hdr.planes == 4 { 2 } else { 1 };
    let plane_width = hdr.width / divisor;
    let plane_height = hdr.height / divisor;
    let tile_width = hdr.tile_width / divisor;
    let tile_height = hdr.tile_height / divisor;
    if tile_width < 22
        || tile_height < 22
        || plane_width > 32767
        || plane_height > 32767
        || plane_width < tile_width
        || plane_height < tile_height
    {
        return Err(InvalidCrxMedia);
    }
    let columns = plane_width.div_ceil(tile_width);
    let rows = plane_height.div_ceil(tile_height);
    let last_width = plane_width - tile_width * (columns - 1);
    let last_height = plane_height - tile_height * (rows - 1);
    if columns > 255 || rows > 255 || last_width < 22 || last_height < 22 {
        return Err(InvalidCrxMedia);
    }

    let mut tiles = Vec::new();
    for row in 0..rows {
        for column in 0..columns {
            let (marker, header) = record(&mut headers)?;
            if !matches!(header.len(), 8 | 16) {
                return Err(InvalidCrxMedia);
            }
            let index = row * columns + column;
            if u32::from(be16(&header[4..])) != index {
                return Err(InvalidCrxMedia);
            }
            let (has_qp, qp_size, extra_size) = match (marker, header.len(), be16(&header[6..])) {
                (0xff01 | 0xff11, 8, 0) => (false, 0, 0),
                (0xff11, 16, 0x4000) if be16(&header[14..]) == 0 => (
                    true,
                    be32(&header[8..]) as usize,
                    be16(&header[12..]) as usize,
                ),
                _ => return Err(InvalidCrxMedia),
            };
            let mut tile_data = take(&mut payload, be32(header) as usize)?;
            let qp_data = take(&mut tile_data, qp_size)?;
            let extra_data = take(&mut tile_data, extra_size)?;
            let mut components = Vec::with_capacity(usize::from(hdr.planes));
            for plane in 0..hdr.planes {
                let (marker, header) = record(&mut headers)?;
                if !matches!(marker, 0xff02 | 0xff12)
                    || header.len() != 8
                    || header[4] >> 4 != plane
                    || header[5..8] != [0; 3]
                {
                    return Err(InvalidCrxMedia);
                }
                let rounded = (header[4] >> 1) & 3;
                let supports_partial = header[4] & 8 != 0;
                if rounded != 0 && (hdr.levels != 0 || !supports_partial) {
                    return Err(InvalidCrxMedia);
                }
                let mut component_data = take(&mut tile_data, be32(header) as usize)?;
                let band_count = 3 * hdr.levels + 1;
                let mut subbands = Vec::with_capacity(usize::from(band_count));
                for band_index in 0..band_count {
                    subbands.push(parse_band(&mut headers, &mut component_data, band_index)?);
                }
                components.push(Component {
                    supports_partial,
                    rounded_bits_mask: if rounded == 0 { 0 } else { 1 << (rounded - 1) },
                    subbands,
                });
            }
            let width = if column + 1 == columns {
                last_width
            } else {
                tile_width
            };
            let height = if row + 1 == rows {
                last_height
            } else {
                tile_height
            };
            let quantization = if hdr.version == 0x200 && has_qp {
                quantization::decode(qp_data, width, height, hdr.levels)?
            } else {
                Vec::new()
            };
            tiles.push(Tile {
                column,
                row,
                width,
                height,
                qp_data,
                extra_data,
                quantization,
                components,
            });
        }
    }
    Ok(tiles)
}

fn parse_band<'a>(
    headers: &mut &[u8],
    component_data: &mut &'a [u8],
    index: u8,
) -> Result<Subband<'a>, Error> {
    let (marker, header) = record(headers)?;
    let (padding, supports_partial, q_param, q_step_base, q_step_multiplier) =
        match (marker, header.len()) {
            (0xff03, 8) => {
                let bits = be32(&header[4..]);
                (
                    (bits & 0x7ffff) as usize,
                    bits & 0x0800_0000 != 0,
                    (bits >> 19) as u8,
                    0,
                    0,
                )
            }
            (0xff13, 16) if be16(&header[4..]) & 0x0fff == 0 && be16(&header[14..]) == 0 => (
                be16(&header[12..]) as usize,
                false,
                0,
                be32(&header[8..]) as i32,
                be16(&header[6..]),
            ),
            _ => return Err(InvalidCrxMedia),
        };
    if header[4] >> 4 != index {
        return Err(InvalidCrxMedia);
    }
    let stored = take(component_data, be32(header) as usize)?;
    let size = stored.len().checked_sub(padding).ok_or(InvalidCrxMedia)?;
    Ok(Subband {
        data: &stored[..size],
        supports_partial,
        q_param,
        q_step_base,
        q_step_multiplier,
    })
}

fn record<'a>(headers: &mut &'a [u8]) -> Result<(u16, &'a [u8]), Error> {
    let prefix = take(headers, 4)?;
    Ok((be16(prefix), take(headers, be16(&prefix[2..]) as usize)?))
}

fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Result<&'a [u8], Error> {
    let (prefix, remainder) = bytes.split_at_checked(count).ok_or(InvalidCrxMedia)?;
    *bytes = remainder;
    Ok(prefix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoders::cr3::Compression;

    #[test]
    fn rejects_tile_record_shorter_than_its_fixed_fields() {
        let media = Media {
            track_index: 0,
            raw_count: 1,
            offset: 0,
            sample: &[0xff, 1, 0, 0],
            compression: Compression {
                version: 0x100,
                width: 22,
                height: 22,
                tile_width: 22,
                tile_height: 22,
                bits: 8,
                planes: 1,
                cfa_layout: 0,
                encoding: 0,
                levels: 0,
                has_tile_columns: false,
                has_tile_rows: false,
                media_header_size: 4,
                median_bits: 8,
            },
        };
        assert!(matches!(media.tiles(), Err(InvalidCrxMedia)));
    }
}
