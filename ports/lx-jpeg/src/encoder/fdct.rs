// Integer LL&M and integer/float AA&N transforms from jfdct{int,fst,flt}.c.
#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(target_arch = "x86_64")]
mod sse2;

use crate::{Block, DctMethod, QuantizationTable};

const AAN_INT: [u32; 64] = [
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

#[derive(Clone, Copy)]
struct Reciprocal {
    multiplier: u32,
    correction: u32,
    shift: u32,
}

impl Reciprocal {
    fn new(divisor: u32) -> Self {
        if divisor <= 1 {
            return Self {
                multiplier: 1,
                correction: 0,
                shift: 0,
            };
        }
        let mut shift = 16 + divisor.ilog2();
        let numerator = 1 << shift;
        let mut multiplier = numerator / divisor;
        let remainder = numerator % divisor;
        let mut correction = divisor / 2;
        if remainder == 0 {
            multiplier >>= 1;
            shift -= 1;
        } else if remainder <= correction {
            correction += 1;
        } else {
            multiplier += 1;
        }
        Self {
            multiplier,
            correction,
            shift,
        }
    }

    fn quantize(self, value: i32) -> i16 {
        let absolute = ((value.unsigned_abs() + self.correction) * self.multiplier) >> self.shift;
        (absolute as i32 * value.signum()) as i16
    }
}

pub(super) struct Transform {
    method: DctMethod,
    integer: [Reciprocal; 64],
    float: [f32; 64],
    #[cfg(target_arch = "x86_64")]
    simd: Option<sse2::Divisors>,
    #[cfg(target_arch = "x86_64")]
    avx2: bool,
}

impl Transform {
    pub(super) fn new(method: DctMethod, quant: &QuantizationTable) -> Self {
        let integer = std::array::from_fn(|i| {
            let divisor = integer_divisor(method, quant[i], i);
            // The 8-bit manager takes an unsigned 16-bit divisor.
            Reciprocal::new(u32::from(divisor as u16))
        });
        Self {
            method,
            integer,
            #[cfg(target_arch = "x86_64")]
            simd: (method != DctMethod::Float)
                .then(|| sse2::Divisors::new(&integer))
                .flatten(),
            #[cfg(target_arch = "x86_64")]
            avx2: is_x86_feature_detected!("avx2"),
            float: float_divisors(quant),
        }
    }

    #[cfg(target_arch = "x86_64")]
    pub(super) fn strided_block(&self, samples: &[u8], stride: usize) -> Option<Block> {
        self.simd
            .as_ref()
            .map(|divisors| self.simd_block(samples, stride, divisors))
    }

    #[cfg(target_arch = "x86_64")]
    fn simd_block(&self, samples: &[u8], stride: usize, divisors: &sse2::Divisors) -> Block {
        #[cfg(feature = "stage-profile")]
        let _stage_timer = crate::profile::Timer::start(crate::profile::Stage::Transform);
        if self.method == DctMethod::Ifast {
            sse2::block::<true>(samples, stride, divisors)
        } else if self.avx2 {
            assert!(stride >= 8 && samples.len() >= 7 * stride + 8);
            // The transform checked AVX2 support and the slice contains eight full rows.
            unsafe { avx2::block(samples, stride, divisors) }
        } else {
            sse2::block::<false>(samples, stride, divisors)
        }
    }

    pub(super) fn block(&self, samples: [u8; 64]) -> Block {
        #[cfg(target_arch = "x86_64")]
        if let Some(divisors) = &self.simd {
            return self.simd_block(&samples, 8, divisors);
        }
        #[cfg(feature = "stage-profile")]
        let _stage_timer = crate::profile::Timer::start(crate::profile::Stage::Transform);
        if self.method == DctMethod::Float {
            let data = float_transform(samples.map(|sample| f32::from(sample) - 128.0));
            return std::array::from_fn(|i| {
                let value = data[i] * self.float[i];
                if cfg!(target_arch = "x86_64") {
                    value.round_ties_even() as i16
                } else {
                    ((value + 16384.5) as i32 - 16384) as i16
                }
            });
        }

        let mut data = samples.map(|sample| i32::from(sample) - 128);
        if self.method == DctMethod::Islow {
            two_pass(&mut data, islow::<true, 2>, islow::<false, 2>);
        } else {
            let ifast = |values| {
                aan(values, |value: i32, i| {
                    let value = if cfg!(target_arch = "x86_64") {
                        // SSE2 shifts a signed word before multiplying its high half.
                        i32::from((value as i16).wrapping_shl(2)) >> 2
                    } else {
                        value
                    };
                    (value * [181, 98, 139, 334][i]) >> 8
                })
            };
            two_pass(&mut data, ifast, ifast);
        }
        std::array::from_fn(|i| self.integer[i].quantize(data[i]))
    }
}

pub(super) struct Transform12 {
    method: DctMethod,
    integer: [u32; 64],
    float: [f32; 64],
}

impl Transform12 {
    pub(super) fn new(method: DctMethod, quant: &QuantizationTable) -> Self {
        Self {
            method,
            integer: std::array::from_fn(|i| integer_divisor(method, quant[i], i)),
            float: float_divisors(quant),
        }
    }

    pub(super) fn block(&self, samples: [u16; 64]) -> Block {
        let mut data = samples.map(|sample| i32::from(sample) - 2048);
        if self.method == DctMethod::Float {
            let data = float_transform(data.map(|sample| sample as f32));
            return std::array::from_fn(|i| {
                ((data[i] * self.float[i] + 16384.5) as i32 - 16384) as i16
            });
        }
        if self.method == DctMethod::Islow {
            two_pass(&mut data, islow::<true, 1>, islow::<false, 1>);
        } else {
            let ifast = |values| aan(values, |value, i| (value * [181, 98, 139, 334][i]) >> 8);
            two_pass(&mut data, ifast, ifast);
        }
        std::array::from_fn(|i| {
            let divisor = self.integer[i];
            let magnitude = (data[i].unsigned_abs() + divisor / 2) / divisor;
            (magnitude as i32 * data[i].signum()) as i16
        })
    }
}

fn integer_divisor(method: DctMethod, quant: u16, index: usize) -> u32 {
    let q = u32::from(quant);
    if method == DctMethod::Ifast {
        (q * AAN_INT[index] + 1024) >> 11
    } else {
        q * 8
    }
}

fn float_divisors(quant: &QuantizationTable) -> [f32; 64] {
    std::array::from_fn(|i| {
        (1.0 / (f64::from(quant[i]) * AAN_FLOAT[i / 8] * AAN_FLOAT[i % 8] * 8.0)) as f32
    })
}

fn float_transform(mut data: [f32; 64]) -> [f32; 64] {
    let pass = |values| aan(values, |value, i| value * AAN_CONSTANTS[i]);
    two_pass(&mut data, pass, pass);
    data
}

fn two_pass<T: Copy>(
    data: &mut [T; 64],
    rows: impl Fn([T; 8]) -> [T; 8],
    columns: impl Fn([T; 8]) -> [T; 8],
) {
    for row in data.as_chunks_mut::<8>().0 {
        *row = rows(*row);
    }
    for x in 0..8 {
        let transformed = columns(std::array::from_fn(|y| data[y * 8 + x]));
        for (y, value) in transformed.into_iter().enumerate() {
            data[y * 8 + x] = value;
        }
    }
}

fn islow<const ROW: bool, const PASS1_BITS: i32>(x: [i32; 8]) -> [i32; 8] {
    let s0 = x[0] + x[7];
    let s1 = x[1] + x[6];
    let s2 = x[2] + x[5];
    let s3 = x[3] + x[4];
    let d0 = x[0] - x[7];
    let d1 = x[1] - x[6];
    let d2 = x[2] - x[5];
    let d3 = x[3] - x[4];

    let sum0 = s0 + s3;
    let sum1 = s1 + s2;
    let diff0 = s0 - s3;
    let diff1 = s1 - s2;
    let even = (diff0 + diff1) * 4433;
    let z1 = (d3 + d0) * -7373;
    let z2 = (d2 + d1) * -20995;
    let z3 = d3 + d1;
    let z4 = d2 + d0;
    let z5 = (z3 + z4) * 9633;
    let z3 = z3 * -16069 + z5;
    let z4 = z4 * -3196 + z5;

    let shift = if ROW {
        13 - PASS1_BITS
    } else {
        13 + PASS1_BITS
    };
    let descale = |value| (value + (1 << (shift - 1))) >> shift;
    let scale = |value| {
        if ROW {
            value << PASS1_BITS
        } else {
            (value + (1 << (PASS1_BITS - 1))) >> PASS1_BITS
        }
    };
    [
        scale(sum0 + sum1),
        descale(d0 * 12299 + z1 + z4),
        descale(even + diff0 * 6270),
        descale(d1 * 25172 + z2 + z3),
        scale(sum0 - sum1),
        descale(d2 * 16819 + z2 + z4),
        descale(even - diff1 * 15137),
        descale(d3 * 2446 + z1 + z3),
    ]
}

const AAN_CONSTANTS: [f32; 4] = [
    std::f32::consts::FRAC_1_SQRT_2,
    0.382_683_43,
    0.541_196_1,
    1.306_563,
];

fn aan<T>(x: [T; 8], multiply: impl Fn(T, usize) -> T) -> [T; 8]
where
    T: Copy + std::ops::Add<Output = T> + std::ops::Sub<Output = T>,
{
    let s0 = x[0] + x[7];
    let s1 = x[1] + x[6];
    let s2 = x[2] + x[5];
    let s3 = x[3] + x[4];
    let d0 = x[0] - x[7];
    let d1 = x[1] - x[6];
    let d2 = x[2] - x[5];
    let d3 = x[3] - x[4];

    let sum0 = s0 + s3;
    let sum1 = s1 + s2;
    let diff0 = s0 - s3;
    let diff1 = s1 - s2;
    let z1 = multiply(diff0 + diff1, 0);
    let odd0 = d3 + d2;
    let odd1 = d2 + d1;
    let odd2 = d1 + d0;
    let z5 = multiply(odd0 - odd2, 1);
    let z2 = multiply(odd0, 2) + z5;
    let z4 = multiply(odd2, 3) + z5;
    let z3 = multiply(odd1, 0);
    let z11 = d0 + z3;
    let z13 = d0 - z3;

    [
        sum0 + sum1,
        z11 + z4,
        diff0 + z1,
        z13 - z2,
        sum0 - sum1,
        z13 + z2,
        diff0 - z1,
        z11 - z4,
    ]
}
