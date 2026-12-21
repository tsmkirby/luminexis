// Derived from libjpeg-turbo 3.2.1 jddctmgr.c, jidctfst.c, jidctflt.c and
// their x86-64 SSE2 implementations. See LICENSE.md and README.ijg.

use std::num::Wrapping as W;

use super::{descale, limit, Precision};
use crate::{Block, QuantizationTable};

const AAN_FIXED: [i32; 64] = [
    16384, 22725, 21407, 19266, 16384, 12873, 8867, 4520, 22725, 31521, 29692, 26722, 22725, 17855,
    12299, 6270, 21407, 29692, 27969, 25172, 21407, 16819, 11585, 5906, 19266, 26722, 25172, 22654,
    19266, 15137, 10426, 5315, 16384, 22725, 21407, 19266, 16384, 12873, 8867, 4520, 12873, 17855,
    16819, 15137, 12873, 10114, 6967, 3552, 8867, 12299, 11585, 10426, 8867, 6967, 4799, 2446,
    4520, 6270, 5906, 5315, 4520, 3552, 2446, 1247,
];

const AAN_FLOAT: [f64; 8] = [
    1.0,
    1.387039845,
    1.306562965,
    1.175875602,
    1.0,
    0.785694958,
    0.541196100,
    0.275899379,
];

pub(super) fn fast_table(quantization: &QuantizationTable, precision: u8) -> [i32; 64] {
    std::array::from_fn(|k| {
        let product = W(i32::from(quantization[k])) * W(AAN_FIXED[k]);
        if precision == 8 {
            i32::from(descale(product, 12) as i16)
        } else {
            descale(product, 1)
        }
    })
}

pub(super) fn float_table(quantization: &QuantizationTable) -> [f32; 64] {
    std::array::from_fn(|k| {
        (f64::from(quantization[k]) * AAN_FLOAT[k / 8] * AAN_FLOAT[k % 8]) as f32
    })
}

fn fast_1d<const EIGHT: bool, const SSE2: bool>(input: [i32; 8]) -> [i32; 8] {
    let narrow = |value: W<i32>| {
        if EIGHT {
            W(i32::from(value.0 as i16))
        } else {
            value
        }
    };
    let multiply = |value: W<i32>, constant: i32| {
        if SSE2 {
            // pmulhw after a wrapping two-bit word shift.
            (narrow(value << 2) * W(constant)) >> 10
        } else {
            narrow((value * W(constant)) >> 8)
        }
    };

    let [a, b, c, d, e, f, g, h] = input.map(W);
    let even_sum = narrow(a + e);
    let even_diff = narrow(a - e);
    let even_ac = narrow(c + g);
    let even_rot = narrow(multiply(if SSE2 { narrow(c - g) } else { c - g }, 362) - even_ac);
    let even0 = narrow(even_sum + even_ac);
    let even3 = narrow(even_sum - even_ac);
    let even1 = narrow(even_diff + even_rot);
    let even2 = narrow(even_diff - even_rot);
    let z13 = narrow(f + d);
    let z10 = narrow(f - d);
    let z11 = narrow(b + h);
    let z12 = narrow(b - h);
    let odd7 = narrow(z11 + z13);
    let odd11 = multiply(if SSE2 { narrow(z11 - z13) } else { z11 - z13 }, 362);
    let z5 = multiply(z10 + z12, 473);
    let odd10 = narrow(multiply(z12, 277) - z5);
    let odd12 = if SSE2 {
        narrow(multiply(z10, -413) - z10 + z5)
    } else {
        narrow(multiply(z10, -669) + z5)
    };
    let odd6 = narrow(odd12 - odd7);
    let odd5 = narrow(odd11 - odd6);
    let odd4 = narrow(odd10 + odd5);
    [
        even0 + odd7,
        even1 + odd6,
        even2 + odd5,
        even3 - odd4,
        even3 + odd4,
        even2 - odd5,
        even1 - odd6,
        even0 - odd7,
    ]
    .map(|value| if SSE2 { narrow(value).0 } else { value.0 })
}

pub(super) fn fast<const EIGHT: bool, const SSE2: bool>(
    block: &Block,
    table: &[i32; 64],
    scale: i32,
) -> [[u16; 8]; 8] {
    let mut work = [[0; 8]; 8];
    for col in 0..8 {
        let input = std::array::from_fn(|row| {
            let index = row * 8 + col;
            let value = W(i32::from(block[index])) * W(table[index]) * W(scale);
            if EIGHT {
                i32::from(value.0 as i16)
            } else {
                (value >> 12).0
            }
        });
        let column = fast_1d::<EIGHT, SSE2>(input);
        for (row, value) in work.iter_mut().zip(column) {
            row[col] = value;
        }
    }
    let (precision, shift) = if EIGHT { (8, 5) } else { (12, 4) };
    work.map(|row| {
        fast_1d::<EIGHT, SSE2>(row).map(|value| limit::<SSE2>(value >> shift, precision))
    })
}

fn float_1d(input: [f32; 8]) -> [f32; 8] {
    let [a, b, c, d, e, f, g, h] = input;
    let even_sum = a + e;
    let even_diff = a - e;
    let even_ac = c + g;
    let even_rot = (c - g) * std::f32::consts::SQRT_2 - even_ac;
    let even0 = even_sum + even_ac;
    let even3 = even_sum - even_ac;
    let even1 = even_diff + even_rot;
    let even2 = even_diff - even_rot;
    let z13 = f + d;
    let z10 = f - d;
    let z11 = b + h;
    let z12 = b - h;
    let odd7 = z11 + z13;
    let odd11 = (z11 - z13) * std::f32::consts::SQRT_2;
    let z5 = (z10 + z12) * 1.847_759;
    let odd10 = z5 - z12 * 1.082_392_2;
    let odd12 = z5 - z10 * 2.613_126;
    let odd6 = odd12 - odd7;
    let odd5 = odd11 - odd6;
    let odd4 = odd10 - odd5;
    [
        even0 + odd7,
        even1 + odd6,
        even2 + odd5,
        even3 + odd4,
        even3 - odd4,
        even2 - odd5,
        even1 - odd6,
        even0 - odd7,
    ]
}

pub(super) fn float<const SSE2: bool>(
    block: &Block,
    table: &[f32; 64],
    precision: Precision,
) -> [[u16; 8]; 8] {
    let factor = if SSE2 { 1.0 } else { 0.125 };
    let mut work = [[0.0; 8]; 8];
    for col in 0..8 {
        let input = std::array::from_fn(|row| {
            let index = row * 8 + col;
            f32::from(block[index]) * (table[index] * factor) * precision.scale as f32
        });
        let column = float_1d(input);
        for (row, value) in work.iter_mut().zip(column) {
            row[col] = value;
        }
    }
    let levels = 1 << precision.bits;
    work.map(|mut row| {
        if !SSE2 {
            row[0] += (levels / 2) as f32 + 0.5;
        }
        float_1d(row).map(|value| {
            if SSE2 {
                // SSE2 adds 0x1.8p26 and reinterprets the low word.
                let signed = i32::from((value + 100_663_296.0).to_bits() as i16);
                limit::<true>(signed, 8)
            } else {
                let index = (value as i32) & (4 * levels - 1);
                if index >= 2 * levels + levels / 2 {
                    0
                } else {
                    index.min(levels - 1) as u16
                }
            }
        })
    })
}
