// Derived from libjpeg-turbo 3.2.1 jidctint.c and the x86-64 ISLOW
// assembly implementations. Copyright (C) 1991-1998, Thomas G. Lane;
// modification developed 2002-2018 by Guido Vollbeding.
// See LICENSE.md and README.ijg.

use std::num::Wrapping as W;

#[cfg(target_arch = "x86_64")]
use std::mem::MaybeUninit;

use crate::{Block, QuantizationTable};

const CONST_BITS: usize = 13;

fn descale(value: W<i32>, shift: usize) -> i32 {
    ((value + W(1 << (shift - 1))) >> shift).0
}

// The x86-64 implementation uses 16-bit wrapping sums at the butterflies
// before multiply-add. The 12-bit C implementation uses 32-bit sums.
fn inverse_1d<const NARROW: bool>(input: [i32; 8]) -> [W<i32>; 8] {
    let narrow = |value: W<i32>| {
        if NARROW {
            W(i32::from(value.0 as i16))
        } else {
            value
        }
    };
    let [a, b, c, d, e, f, g, h] = input.map(W);
    let even0 = narrow(a + e) << CONST_BITS;
    let even1 = narrow(a - e) << CONST_BITS;
    let even2 = c * W(4433) + g * W(4433 - 15137);
    let even3 = c * W(4433 + 6270) + g * W(4433);
    let z3 = narrow(h + d);
    let z4 = narrow(f + b);
    let odd03 = z3 * W(9633 - 16069) + z4 * W(9633);
    let odd12 = z3 * W(9633) + z4 * W(9633 - 3196);
    let odd0 = h * W(2446 - 7373) - b * W(7373) + odd03;
    let odd1 = f * W(16819 - 20995) - d * W(20995) + odd12;
    let odd2 = d * W(25172 - 20995) - f * W(20995) + odd03;
    let odd3 = b * W(12299 - 7373) - h * W(7373) + odd12;

    [
        even0 + even3 + odd3,
        even1 + even2 + odd2,
        even1 - even2 + odd1,
        even0 - even3 + odd0,
        even0 - even3 - odd0,
        even1 - even2 - odd1,
        even1 + even2 - odd2,
        even0 + even3 - odd3,
    ]
}

fn limit<const NARROW: bool>(sample: i32, precision: u8) -> u16 {
    let levels = 1 << precision;
    let signed = if NARROW {
        sample
    } else {
        // The C range-limit table masks its index, including for bogus input.
        (sample + levels * 2).rem_euclid(levels * 4) - levels * 2
    };
    (signed + levels / 2).clamp(0, levels - 1) as u16
}

#[derive(Clone, Copy)]
pub(crate) struct Precision {
    pub(crate) bits: u8,
    pub(crate) scale: i32,
}

pub(crate) fn islow<const NARROW: bool>(
    block: &Block,
    quantization: &QuantizationTable,
    precision: Precision,
) -> [[u16; 8]; 8] {
    let pass1_bits = if precision.bits == 8 { 2 } else { 1 };
    let only_first_row = NARROW && block[8..].iter().all(|&coefficient| coefficient == 0);
    let mut work = [[0; 8]; 8];
    for col in 0..8 {
        let input = std::array::from_fn(|row| {
            let k = row * 8 + col;
            if NARROW {
                i32::from(block[k].wrapping_mul(quantization[k] as i16))
            } else {
                (i32::from(block[k]) * i32::from(quantization[k])).wrapping_mul(precision.scale)
            }
        });
        let column = if only_first_row {
            [i32::from((input[0] as i16) << pass1_bits); 8]
        } else if !NARROW && (1..8).all(|row| block[row * 8 + col] == 0) {
            [input[0] << pass1_bits; 8]
        } else {
            inverse_1d::<NARROW>(input).map(|sample| {
                let value = descale(sample, CONST_BITS - pass1_bits);
                if NARROW {
                    value.clamp(i32::from(i16::MIN), i32::from(i16::MAX))
                } else {
                    value
                }
            })
        };
        for (row, sample) in work.iter_mut().zip(column) {
            row[col] = sample;
        }
    }

    work.map(|row| {
        if !NARROW && row[1..].iter().all(|&coefficient| coefficient == 0) {
            [limit::<NARROW>(descale(W(row[0]), pass1_bits + 3), precision.bits); 8]
        } else {
            inverse_1d::<NARROW>(row).map(|sample| {
                limit::<NARROW>(descale(sample, CONST_BITS + pass1_bits + 3), precision.bits)
            })
        }
    })
}

mod aan;
#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(target_arch = "x86_64")]
pub(crate) use avx2::islow_bytes;
pub(crate) mod scaled;
mod scaled_kernels;
#[cfg(target_arch = "x86_64")]
mod sse2;

enum Table {
    Slow(QuantizationTable),
    Fast([i32; 64]),
    Float([f32; 64]),
}

pub(crate) struct Inverse {
    table: Table,
    precision: Precision,
    x86: bool,
    #[cfg(target_arch = "x86_64")]
    avx2: bool,
}

impl Inverse {
    pub(crate) fn new(
        quantization: &QuantizationTable,
        precision: Precision,
        options: crate::DecodeOptions,
    ) -> Self {
        let table = match options.dct_method {
            crate::DctMethod::Islow => Table::Slow(*quantization),
            crate::DctMethod::Ifast => Table::Fast(aan::fast_table(quantization, precision.bits)),
            crate::DctMethod::Float => Table::Float(aan::float_table(quantization)),
        };
        Self {
            table,
            precision,
            x86: precision.bits == 8 && options.match_x86_idct,
            #[cfg(target_arch = "x86_64")]
            avx2: is_x86_feature_detected!("avx2"),
        }
    }

    #[cfg(target_arch = "x86_64")]
    pub(crate) fn write_full_block(
        &self,
        block: &Block,
        output: &mut [MaybeUninit<u16>],
        stride: usize,
    ) -> bool {
        match (self.x86, &self.table) {
            (true, Table::Slow(table)) => self.islow_simd(block, table, output, stride),
            (true, Table::Fast(table)) => sse2::ifast(block, table, self.precision.scale, output, stride),
            _ => return false,
        }
        true
    }

    #[cfg(target_arch = "x86_64")]
    fn islow_simd(
        &self,
        block: &Block,
        table: &QuantizationTable,
        output: &mut [MaybeUninit<u16>],
        stride: usize,
    ) {
        if self.avx2 {
            // The constructor checked AVX2 support. The kernel checks output bounds.
            unsafe { avx2::islow(block, table, output, stride) };
        } else {
            sse2::islow(block, table, output, stride);
        }
    }

    pub(crate) fn transform(&self, block: &Block) -> [[u16; 8]; 8] {
        match (&self.table, self.x86, self.precision.bits) {
            (Table::Slow(table), true, _) => {
                #[cfg(target_arch = "x86_64")]
                {
                    let mut output = [[MaybeUninit::uninit(); 8]; 8];
                    self.islow_simd(block, table, output.as_flattened_mut(), 8);
                    // The SIMD kernel writes the entire 8-by-8 block.
                    output.map(|row| row.map(|value| unsafe { value.assume_init() }))
                }
                #[cfg(not(target_arch = "x86_64"))]
                {
                    islow::<true>(block, table, self.precision)
                }
            }
            (Table::Slow(table), false, _) => islow::<false>(block, table, self.precision),
            (Table::Fast(table), true, _) => {
                #[cfg(target_arch = "x86_64")]
                {
                    let mut output = [[MaybeUninit::uninit(); 8]; 8];
                    sse2::ifast(block, table, self.precision.scale, output.as_flattened_mut(), 8);
                    // The SIMD kernel writes the entire 8-by-8 block.
                    output.map(|row| row.map(|value| unsafe { value.assume_init() }))
                }
                #[cfg(not(target_arch = "x86_64"))]
                {
                    aan::fast::<true, true>(block, table, self.precision.scale)
                }
            }
            (Table::Fast(table), false, 8) => {
                aan::fast::<true, false>(block, table, self.precision.scale)
            }
            (Table::Fast(table), false, _) => {
                aan::fast::<false, false>(block, table, self.precision.scale)
            }
            (Table::Float(table), true, _) => aan::float::<true>(block, table, self.precision),
            (Table::Float(table), false, _) => aan::float::<false>(block, table, self.precision),
        }
    }
}
