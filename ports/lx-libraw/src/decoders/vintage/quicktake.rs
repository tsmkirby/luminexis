// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/identify.cpp and src/decoders/decoders_dcraw.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::decoders::dng::lossless_jpeg::Bits;
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage};

pub(super) fn identify(data: &[u8]) -> Result<[usize; 3], Error> {
    let header = data.get(544..554).ok_or(InvalidRawImage)?;
    let height = usize::from(Order::Big.u16(header));
    let width = usize::from(Order::Big.u16(&header[2..]));
    let offset = if Order::Big.u16(&header[8..]) == 30 {
        738
    } else {
        736
    };
    Ok([width.max(height), height.min(width), offset])
}

pub(super) fn unpack(data: &[u8], width: usize, height: usize) -> Result<Vec<u16>, Error> {
    const STRIDE: usize = 644;
    const G_STEP: [i32; 16] = [
        -89, -60, -44, -32, -22, -15, -8, -2, 2, 8, 15, 22, 32, 44, 60, 89,
    ];
    const RB_STEP: [[i32; 4]; 6] = [
        [-3, -1, 1, 3],
        [-5, -1, 1, 5],
        [-8, -2, 2, 8],
        [-13, -3, 3, 13],
        [-19, -4, 4, 19],
        [-28, -6, 6, 28],
    ];
    if width > 640 || height > 480 {
        return Err(InvalidRawImage);
    }
    let mut bits = Bits::new_unstuffed(data);
    let mut pixels = vec![128u8; STRIDE * 484];
    for row in 2..height + 2 {
        let first = 2 + (row & 1);
        let mut value = 0;
        let mut col = first;
        while col < width + 2 {
            let i = row * STRIDE + col;
            let prediction = (i32::from(pixels[i - STRIDE - 1])
                + 2 * i32::from(pixels[i - STRIDE + 1])
                + i32::from(pixels[i - 2]))
                >> 2;
            value = (prediction + G_STEP[bits.read(4)? as usize]).clamp(0, 255) as u8;
            pixels[i] = value;
            if col < 4 {
                pixels[i - 2] = value;
                pixels[(row + 1) * STRIDE + (!row & 1)] = value;
            }
            if row == 2 {
                pixels[i - STRIDE + 1] = value;
                pixels[i - STRIDE + 3] = value;
            }
            col += 2;
        }
        pixels[row * STRIDE + col] = value;
    }
    for phase in 0..2 {
        for row in (2 + phase..height + 2).step_by(2) {
            for col in (3 - (row & 1)..width + 2).step_by(2) {
                let i = row * STRIDE + col;
                let upper = i32::from(pixels[i - 2 * STRIDE]);
                let left = i32::from(pixels[i - 2]);
                let sharp = if row < 4 || col < 4 {
                    2
                } else {
                    let diagonal = i32::from(pixels[i - 2 * STRIDE - 2]);
                    match (upper - left).abs() + (upper - diagonal).abs() + (left - diagonal).abs()
                    {
                        0..=3 => 0,
                        4..=7 => 1,
                        8..=15 => 2,
                        16..=31 => 3,
                        32..=47 => 4,
                        _ => 5,
                    }
                };
                let delta = RB_STEP[sharp][bits.read(2)? as usize];
                let value = (((upper + left) >> 1) + delta).clamp(0, 255) as u8;
                pixels[i] = value;
                if row < 4 {
                    pixels[i - 2 * STRIDE + 2] = value;
                }
                if col < 4 {
                    pixels[i + 2 * STRIDE - 2] = value;
                }
            }
        }
    }
    let mut output = Vec::with_capacity(width * height);
    for row in 2..height + 2 {
        for col in (3 - (row & 1)..width + 2).step_by(2) {
            let i = row * STRIDE + col;
            let value =
                ((i32::from(pixels[i - 1]) + 4 * i32::from(pixels[i]) + i32::from(pixels[i + 1]))
                    >> 1)
                    - 256;
            pixels[i] = value.clamp(0, 255) as u8;
        }
        output.extend(
            pixels[row * STRIDE + 2..row * STRIDE + 2 + width]
                .iter()
                .map(|&p| CURVE[p as usize]),
        );
    }
    Ok(output)
}

const CURVE: [u16; 256] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51,
    53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 74, 75, 76, 77,
    78, 79, 80, 81, 82, 83, 84, 86, 88, 90, 92, 94, 97, 99, 101, 103, 105, 107, 110, 112, 114, 116,
    118, 120, 123, 125, 127, 129, 131, 134, 136, 138, 140, 142, 144, 147, 149, 151, 153, 155, 158,
    160, 162, 164, 166, 168, 171, 173, 175, 177, 179, 181, 184, 186, 188, 190, 192, 195, 197, 199,
    201, 203, 205, 208, 210, 212, 214, 216, 218, 221, 223, 226, 230, 235, 239, 244, 248, 252, 257,
    261, 265, 270, 274, 278, 283, 287, 291, 296, 300, 305, 309, 313, 318, 322, 326, 331, 335, 339,
    344, 348, 352, 357, 361, 365, 370, 374, 379, 383, 387, 392, 396, 400, 405, 409, 413, 418, 422,
    426, 431, 435, 440, 444, 448, 453, 457, 461, 466, 470, 474, 479, 483, 487, 492, 496, 500, 508,
    519, 531, 542, 553, 564, 575, 587, 598, 609, 620, 631, 643, 654, 665, 676, 687, 698, 710, 721,
    732, 743, 754, 766, 777, 788, 799, 810, 822, 833, 844, 855, 866, 878, 889, 900, 911, 922, 933,
    945, 956, 967, 978, 989, 1001, 1012, 1023,
];
