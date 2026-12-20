// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decoders/NefDecoder.cpp and dcraw's gamma curve.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2015 Pedro Côte-Real

use crate::adt::Point;
use crate::common::RawImage;
use crate::decoders::decoder_error;
use crate::io::Buffer;
use crate::lookup::TableLookup;
use crate::tiff::{TiffEntry, TiffType};
use crate::{Error, ErrorKind, Result};

pub(super) fn decode_snef(
    image: &mut RawImage,
    dim: Point,
    file: Buffer<'_>,
    offset: u32,
    wb: Option<&TiffEntry<'_>>,
) -> Result<()> {
    if !dim.has_positive_area() || dim.x % 2 != 0 || dim.x > 3680 || dim.y > 2456 {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({}; {})",
            dim.x, dim.y
        )));
    }
    image.dimensions = dim;
    image.set_cpp(3)?;
    image.is_cfa = false;
    image.create_data()?;
    let input = file.tail(offset)?;
    if dim.x < 6 {
        return Err(Error::new(
            ErrorKind::Io,
            format!("got a {} wide sNEF, aborting", dim.x),
        ));
    }

    let wb =
        wb.ok_or_else(|| decoder_error("Unable to locate whitebalance needed for decompression"))?;
    if wb.count != 4 || wb.kind != TiffType::Rational {
        return Err(decoder_error("Whitebalance has unknown count or type"));
    }
    let red = wb.get_float(0)?;
    let blue = wb.get_float(1)?;
    let lower = (13_421_568.0_f64 / 429_496_627.0) as f32;
    if !(lower..=10.0).contains(&red) || !(lower..=10.0).contains(&blue) {
        return Err(decoder_error(format!(
            "Whitebalance has bad values ({red}, {blue})"
        )));
    }
    image.metadata.white_balance = Some([red, 1.0, blue, 0.0]);
    let inv_red = (1024.0 / red) as i32;
    let inv_blue = (1024.0 / blue) as i32;

    let lookup = TableLookup::new(&gamma_curve(), true)?;
    let row_bytes = dim.x as u32 * 3;
    let bytes = input.subview(0, row_bytes * dim.y as u32)?.bytes();
    for (row, input) in bytes.chunks_exact(row_bytes as usize).enumerate() {
        let output = image.u16_row_mut(row, false)?;
        let mut random = u32::from_le_bytes([input[0], input[1], input[2], 0]);
        let (pairs, _) = input.as_chunks::<6>();
        for (i, (pair, rgb)) in pairs.iter().zip(output.as_chunks_mut::<6>().0).enumerate() {
            let (y1, y2) = unpack_pair([pair[0], pair[1], pair[2]]);
            let (cb, cr) = unpack_pair([pair[3], pair[4], pair[5]]);
            let (cb2, cr2) = pairs.get(i + 1).map_or((cb, cr), |next| {
                let (next_cb, next_cr) = unpack_pair([next[3], next[4], next[5]]);
                ((cb + next_cb) * 0.5, (cr + next_cr) * 0.5)
            });
            for (channel, (y, cb, cr)) in [(y1, cb, cr), (y2, cb2, cr2)].into_iter().enumerate() {
                let cb = cb - 2048.0;
                let cr = cr - 2048.0;
                let r = (y + 1.370705 * cr) as i32;
                let g = (y - 0.337633 * cb - 0.698001 * cr) as i32;
                let b = (y + 1.732446 * cb) as i32;
                let r = i32::from(lookup.lookup(r.clamp(0, 4095) as u16, &mut random));
                let g = lookup.lookup(g.clamp(0, 4095) as u16, &mut random);
                let b = i32::from(lookup.lookup(b.clamp(0, 4095) as u16, &mut random));
                rgb[channel * 3] = ((inv_red * r + 512) >> 10).clamp(0, 32767) as u16;
                rgb[channel * 3 + 1] = g;
                rgb[channel * 3 + 2] = ((inv_blue * b + 512) >> 10).clamp(0, 32767) as u16;
            }
        }
    }
    Ok(())
}

fn unpack_pair([a, b, c]: [u8; 3]) -> (f64, f64) {
    let [a, b, c] = [a, b, c].map(u16::from);
    (
        f64::from(a | ((b & 15) << 8)),
        f64::from((b >> 4) | (c << 4)),
    )
}

fn gamma_curve() -> Vec<u16> {
    let power = 1.0 / 2.4;
    let slope: f64 = 12.92;
    let mut bounds = [0.0, 1.0];
    let mut transition = 0.0;
    for _ in 0..48 {
        transition = (bounds[0] + bounds[1]) / 2.0;
        let upper = (transition / slope).powf(-power);
        bounds[usize::from((upper - 1.0) / power - 1.0 / transition > -1.0)] = transition;
    }
    let offset = transition * (1.0 / power - 1.0);
    (0..4095)
        .map(|i| {
            let r = f64::from(i) / 4095.0;
            let v = if r < transition {
                r / slope
            } else {
                ((r + offset) / (1.0 + offset)).powf(1.0 / power)
            };
            ((65536.0 * v) as u32 * 4).min(65535) as u16
        })
        .collect()
}
