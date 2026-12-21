// Derived from libjpeg-turbo 3.2.1 jidctred.c, jidctint.c, and the
// x86-64 reduced IDCT SIMD kernels. See LICENSE.md and README.ijg.

use std::num::Wrapping as W;

use super::{descale, limit, scaled_kernels as kernels, Precision, CONST_BITS};
use crate::{Block, QuantizationTable};

pub(crate) fn scaled(
    block: &Block,
    table: &QuantizationTable,
    size: usize,
    precision: Precision,
    x86: bool,
) -> [[u16; 16]; 16] {
    match size {
        1 => {
            let mut output = [[0; 16]; 16];
            let dc = W(i32::from(block[0])) * W(i32::from(table[0]));
            output[0][0] = limit::<false>(descale(dc * W(precision.scale), 3), precision.bits);
            output
        }
        2 => reduced(block, table, precision, x86, reduced_2, 2),
        3 => transform(block, table, precision, kernels::column_3, kernels::row_3),
        4 => reduced(block, table, precision, x86, reduced_4, 1),
        5 => transform(block, table, precision, kernels::column_5, kernels::row_5),
        6 => transform(block, table, precision, kernels::column_6, kernels::row_6),
        7 => transform(block, table, precision, kernels::column_7, kernels::row_7),
        9 => transform(block, table, precision, kernels::column_9, kernels::row_9),
        10 => transform(block, table, precision, kernels::column_10, kernels::row_10),
        11 => transform(block, table, precision, kernels::column_11, kernels::row_11),
        12 => transform(block, table, precision, kernels::column_12, kernels::row_12),
        13 => transform(block, table, precision, kernels::column_13, kernels::row_13),
        14 => transform(block, table, precision, kernels::column_14, kernels::row_14),
        15 => transform(block, table, precision, kernels::column_15, kernels::row_15),
        16 => transform(block, table, precision, kernels::column_16, kernels::row_16),
        _ => unreachable!("full-size IDCT has a separate entry point"),
    }
}

type Kernel<const N: usize> = fn([W<i32>; 8], usize) -> [W<i32>; N];

fn transform<const N: usize>(
    block: &Block,
    table: &QuantizationTable,
    precision: Precision,
    column: Kernel<N>,
    row: Kernel<N>,
) -> [[u16; 16]; 16] {
    let pass1_bits = if precision.bits == 8 { 2 } else { 1 };
    let mut work = [[W(0); 8]; N];
    for x in 0..N.min(8) {
        let input = std::array::from_fn(|y| {
            let k = y * 8 + x;
            W(i32::from(block[k])) * W(i32::from(table[k])) * W(precision.scale)
        });
        for (out, sample) in work.iter_mut().zip(column(input, pass1_bits)) {
            out[x] = sample;
        }
    }
    let mut output = [[0; 16]; 16];
    for (out, work) in output.iter_mut().zip(work) {
        for (sample, signed) in out.iter_mut().zip(row(work, pass1_bits)) {
            *sample = limit::<false>(signed.0, precision.bits);
        }
    }
    output
}

fn reduced_2([a, b, _, d, _, f, _, h]: [W<i32>; 8]) -> [W<i32>; 2] {
    let even = a << (CONST_BITS + 2);
    let odd = b * W(29692) - d * W(10426) + f * W(6967) - h * W(5906);
    [even + odd, even - odd]
}

fn reduced_4([a, b, c, d, _, f, g, h]: [W<i32>; 8]) -> [W<i32>; 4] {
    let dc = a << (CONST_BITS + 1);
    let even = c * W(15137) - g * W(6270);
    let odd1 = b * W(8697) - d * W(17799) + f * W(11893) - h * W(1730);
    let odd2 = b * W(20995) + d * W(7373) - f * W(4926) - h * W(4176);
    [
        dc + even + odd2,
        dc - even + odd1,
        dc - even - odd1,
        dc + even - odd2,
    ]
}

fn reduced<const N: usize>(
    block: &Block,
    table: &QuantizationTable,
    precision: Precision,
    x86: bool,
    kernel: fn([W<i32>; 8]) -> [W<i32>; N],
    additional_shift: usize,
) -> [[u16; 16]; 16] {
    let narrow = precision.bits == 8 && x86;
    let pass1_bits = if precision.bits == 8 { 2 } else { 1 };
    let mut work = [[W(0); 8]; N];
    let shortcut = narrow && N == 4 && block[8..].iter().all(|&coefficient| coefficient == 0);
    for x in 0..8 {
        let input = std::array::from_fn(|y| {
            let k = y * 8 + x;
            let product = (i32::from(block[k]) * i32::from(table[k])).wrapping_mul(precision.scale);
            W(if narrow {
                i32::from(product as i16)
            } else {
                product
            })
        });
        let column = if shortcut {
            [i32::from((input[0].0 as i16) << pass1_bits); N]
        } else {
            kernel(input).map(|sample| descale(sample, CONST_BITS + additional_shift - pass1_bits))
        };
        for (out, sample) in work.iter_mut().zip(column) {
            out[x] = W(if narrow && (N == 4 || x != 0) {
                sample.clamp(i32::from(i16::MIN), i32::from(i16::MAX))
            } else {
                sample
            });
        }
    }
    let mut output = [[0; 16]; 16];
    for (out, work) in output.iter_mut().zip(work) {
        for (sample, signed) in out.iter_mut().zip(kernel(work)) {
            let signed = descale(signed, CONST_BITS + additional_shift + pass1_bits + 3);
            *sample = if narrow {
                limit::<true>(signed, 8)
            } else {
                limit::<false>(signed, precision.bits)
            };
        }
    }
    output
}
