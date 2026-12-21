// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/decoders/fuji_compressed.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::processing::BayerCfa;
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

const BLOCK_WIDTH: usize = 768;
const XTRANS_LINE_WIDTH: usize = BLOCK_WIDTH * 2 / 3;
const BAYER_LINE_WIDTH: usize = BLOCK_WIDTH / 2;
const STRIDE: usize = XTRANS_LINE_WIDTH + 2;
const RED: usize = 2;
const GREEN: usize = 7;
const BLUE: usize = 15;

pub(super) struct Frame<'a> {
    pub(super) width: usize,
    pub(super) height: usize,
    precision: u8,
    cfa: [u8; 36],
    bayer: bool,
    strips: Vec<Strip<'a>>,
}

struct Strip<'a> {
    codes: &'a [u8],
    bases: Option<&'a [u8]>,
}

impl<'a> Frame<'a> {
    pub(super) fn open(
        data: &'a [u8],
        cfa: Option<[u8; 36]>,
        bayer_cfa: Option<BayerCfa>,
    ) -> Result<Self, Error> {
        let (header, tail) = data.split_first_chunk::<16>().ok_or(InvalidRawImage)?;
        if &header[..2] != b"IS" || !matches!(header[3], 0 | 16) {
            return Err(UnsupportedFormat);
        }
        let bayer = header[3] == 0;
        let lossless = header[2] != 0;
        let precision = header[4];
        let height = usize::from(Order::Big.u16(&header[5..]));
        let rounded_width = usize::from(Order::Big.u16(&header[7..]));
        let width = usize::from(Order::Big.u16(&header[9..]));
        let block_width = usize::from(Order::Big.u16(&header[11..]));
        let blocks = usize::from(header[13]);
        let lines = usize::from(Order::Big.u16(&header[14..]));
        if header[2] > 1
            || !matches!(precision, 12 | 14 | 16)
            || !(6..=0x4002).contains(&height)
            || height != lines * 6
            || !(BLOCK_WIDTH..=0x4200).contains(&width)
            || !width.is_multiple_of(24)
            || block_width != BLOCK_WIDTH
            || !(1..=16).contains(&blocks)
            || blocks != width.div_ceil(BLOCK_WIDTH)
            || rounded_width != blocks * BLOCK_WIDTH
        {
            return Err(InvalidRawImage);
        }
        let cfa = if bayer {
            let cfa = bayer_cfa.ok_or(InvalidRawImage)?;
            std::array::from_fn(|index| cfa.channel(index / 6, index % 6) as u8)
        } else {
            cfa.ok_or(InvalidRawImage)?
        };
        let (sizes, mut tail) = tail
            .split_at_checked((4 * blocks).next_multiple_of(16))
            .ok_or(InvalidRawImage)?;
        let base_stride = lines.next_multiple_of(16);
        let bases = if lossless {
            None
        } else {
            let (bases, codes) = tail
                .split_at_checked(base_stride * blocks)
                .ok_or(InvalidRawImage)?;
            tail = codes;
            Some(bases)
        };
        let mut strips = Vec::with_capacity(blocks);
        for (index, &bytes) in sizes[..4 * blocks].as_chunks::<4>().0.iter().enumerate() {
            let size = u32::from_be_bytes(bytes) as usize;
            let (codes, next) = tail.split_at_checked(size).ok_or(InvalidRawImage)?;
            let bases = bases.map(|all| &all[index * base_stride..index * base_stride + lines]);
            strips.push(Strip { codes, bases });
            tail = next;
        }
        Ok(Self {
            width,
            height,
            precision,
            cfa,
            bayer,
            strips,
        })
    }

    pub(super) fn unpack(&self, workers: usize) -> Result<Vec<u16>, Error> {
        let workers = workers.clamp(1, self.strips.len());
        let mut output = vec![0; self.width * self.height];
        let copy_strip = |output: &mut [u16], index: usize, data: &[u16]| {
            let x = index * BLOCK_WIDTH;
            let width = (self.width - x).min(BLOCK_WIDTH);
            for (dest, source) in output
                .chunks_exact_mut(self.width)
                .zip(data.chunks_exact(width))
            {
                dest[x..x + width].copy_from_slice(source);
            }
        };
        if workers == 1 {
            for index in 0..self.strips.len() {
                copy_strip(&mut output, index, &self.decode_strip(index)?);
            }
        } else {
            std::thread::scope(|scope| {
                let handles: Vec<_> = (0..workers)
                    .map(|worker| {
                        scope.spawn(move || {
                            (worker..self.strips.len())
                                .step_by(workers)
                                .map(|index| Ok((index, self.decode_strip(index)?)))
                                .collect::<Result<Vec<_>, Error>>()
                        })
                    })
                    .collect();
                for handle in handles {
                    for (index, data) in handle.join().map_err(|_| InvalidRawImage)?? {
                        copy_strip(&mut output, index, &data);
                    }
                }
                Ok::<(), Error>(())
            })?;
        }
        Ok(output)
    }

    fn decode_strip(&self, index: usize) -> Result<Vec<u16>, Error> {
        let strip = &self.strips[index];
        let width = (self.width - index * BLOCK_WIDTH).min(BLOCK_WIDTH);
        let max = (1 << self.precision) - 1;
        let extra = strip.bases.map(|_| {
            [
                Quantizer::new(max, 0, [0x12, 0x43, 0x114], 3),
                Quantizer::new(max, 1, [0x15, 0x48, 0x11b], 3),
                Quantizer::new(max, 2, [0x18, 0x4d, 0x122], 3),
            ]
        });
        let mut quantizers: Vec<Option<Quantizer>> = (0..=255).map(|_| None).collect();
        let mut state = Block::new(strip.codes, extra.as_ref());
        let mut output = Vec::with_capacity(width * self.height);
        let mut last_base = None;
        let line_width = if self.bayer {
            BAYER_LINE_WIDTH
        } else {
            XTRANS_LINE_WIDTH
        };
        for line in 0..self.height / 6 {
            let base = strip.bases.map_or(0, |bases| bases[line]);
            let q = quantizers[usize::from(base)]
                .get_or_insert_with(|| Quantizer::main(max, i32::from(base)));
            if last_base != Some(base) {
                state.reset_main(Statistic::initial(q));
                last_base = Some(base);
            }
            state.decode_six_rows(q, extra.as_ref(), self.precision, self.bayer, line_width)?;
            for row in 0..6 {
                for col in 0..width {
                    let line = match self.cfa[row * 6 + col % 6] {
                        0 => RED + row / 2,
                        2 => BLUE + row / 2,
                        _ => GREEN + row,
                    };
                    let i = if self.bayer {
                        col >> 1
                    } else {
                        let mod3 = col % 3;
                        (((col * 2 / 3) & !1) | (mod3 & 1)) + (mod3 >> 1)
                    };
                    output.push(state.lines[line][i + 1]);
                }
            }
            state.advance(line_width);
        }
        Ok(output)
    }
}

struct Quantizer {
    base: i32,
    max: i32,
    values: i32,
    raw_bits: u32,
    multiplier: i32,
    lookup: Vec<i8>,
}

impl Quantizer {
    fn main(max: i32, base: i32) -> Self {
        let mut levels = [3 * base + 0x12, 5 * base + 0x43, 7 * base + 0x114];
        if levels[0] > max {
            levels[0] = base + 1;
        }
        for index in 1..3 {
            if levels[index] < levels[index - 1] || levels[index] > max {
                levels[index] = levels[index - 1];
            }
        }
        Self::new(max, base, levels, 9)
    }

    fn new(max: i32, base: i32, [low, middle, high]: [i32; 3], multiplier: i32) -> Self {
        let values = (max + 2 * base) / (2 * base + 1) + 1;
        let raw_bits = i32::BITS - (values - 1).leading_zeros();
        let lookup = (-max..=max)
            .map(|value| {
                if value <= -high {
                    -4
                } else if value <= -middle {
                    -3
                } else if value <= -low {
                    -2
                } else if value < -base {
                    -1
                } else if value <= base {
                    0
                } else if value < low {
                    1
                } else if value < middle {
                    2
                } else if value < high {
                    3
                } else {
                    4
                }
            })
            .collect();
        Self {
            base,
            max,
            values,
            raw_bits,
            multiplier,
            lookup,
        }
    }

    fn gradient(&self, first: i32, second: i32) -> i32 {
        self.multiplier * i32::from(self.lookup[(self.max + first) as usize])
            + i32::from(self.lookup[(self.max + second) as usize])
    }
}

#[derive(Clone, Copy, Default)]
struct Statistic {
    sum: i32,
    count: i32,
}

impl Statistic {
    fn initial(q: &Quantizer) -> Self {
        Self {
            sum: 2.max((q.values + 32) >> 6),
            count: 1,
        }
    }
}

#[derive(Clone, Copy)]
struct Gradients {
    main: [Statistic; 41],
    extra: [[Statistic; 5]; 3],
}

struct Block<'a> {
    lines: [[u16; STRIDE]; 18],
    bits: Bits<'a>,
    gradients: [[Gradients; 3]; 2],
}

#[derive(Clone, Copy)]
enum Even {
    Decode,
    Interpolate,
    DecodeAt(usize),
}

impl<'a> Block<'a> {
    fn new(data: &'a [u8], extra: Option<&[Quantizer; 3]>) -> Self {
        let mut gradients = [[Gradients {
            main: [Statistic::default(); 41],
            extra: [[Statistic::default(); 5]; 3],
        }; 3]; 2];
        if let Some(extra) = extra {
            let initial = std::array::from_fn(|i| [Statistic::initial(&extra[i]); 5]);
            for set in gradients.iter_mut().flatten() {
                set.extra = initial;
            }
        }
        Self {
            lines: [[0; STRIDE]; 18],
            bits: Bits {
                data,
                buffer: 0,
                available: 0,
                pad: true,
            },
            gradients,
        }
    }

    fn reset_main(&mut self, initial: Statistic) {
        for set in self.gradients.iter_mut().flatten() {
            set.main.fill(initial);
        }
    }

    fn decode_six_rows(
        &mut self,
        main: &Quantizer,
        extra: Option<&[Quantizer; 3]>,
        precision: u8,
        bayer: bool,
        line_width: usize,
    ) -> Result<(), Error> {
        use Even::{Decode, DecodeAt, Interpolate};
        let passes = [
            [(RED, Interpolate), (GREEN, Decode)],
            [(GREEN + 1, Decode), (BLUE, Interpolate)],
            [(RED + 1, DecodeAt(2)), (GREEN + 2, Interpolate)],
            [(GREEN + 3, Decode), (BLUE + 1, DecodeAt(0))],
            [(RED + 2, DecodeAt(0)), (GREEN + 4, Decode)],
            [(GREEN + 5, Interpolate), (BLUE + 2, DecodeAt(2))],
        ];
        let max_bits = 4 * u32::from(precision);
        for (pass, pair) in passes.into_iter().enumerate() {
            for i in 0..line_width / 2 + 4 {
                let even = 2 * i;
                if even < line_width {
                    for (line, mode) in pair {
                        let b = i32::from(self.lines[line - 1][even + 1]);
                        let c = i32::from(self.lines[line - 1][even]);
                        let d = i32::from(self.lines[line - 1][even + 2]);
                        let f = i32::from(self.lines[line - 2][even + 1]);
                        let cb = (c - b).abs();
                        let fb = (f - b).abs();
                        let db = (d - b).abs();
                        let prediction = (2 * b
                            + if cb > fb && cb > db {
                                f + d
                            } else if db > cb && db > fb {
                                f + c
                            } else {
                                d + c
                            })
                            >> 2;
                        let decode = bayer
                            || match mode {
                                Decode => true,
                                Interpolate => false,
                                DecodeAt(phase) => even & 3 == phase,
                            };
                        let value = if decode {
                            residual(
                                &mut self.bits,
                                &mut self.gradients[0][pass % 3],
                                main,
                                extra,
                                max_bits,
                                prediction,
                                [b - f, c - b],
                            )?
                        } else {
                            prediction as u16
                        };
                        self.lines[line][even + 1] = value;
                    }
                }
                if i >= 4 {
                    let odd = 2 * (i - 4) + 1;
                    for (line, _) in pair {
                        let a = i32::from(self.lines[line][odd]);
                        let b = i32::from(self.lines[line - 1][odd + 1]);
                        let c = i32::from(self.lines[line - 1][odd]);
                        let d = i32::from(self.lines[line - 1][odd + 2]);
                        let g = i32::from(self.lines[line][odd + 2]);
                        let prediction = if b > c.max(d) || b < c.min(d) {
                            (g + a + 2 * b) >> 2
                        } else {
                            (a + g) >> 1
                        };
                        self.lines[line][odd + 1] = residual(
                            &mut self.bits,
                            &mut self.gradients[1][pass % 3],
                            main,
                            extra,
                            max_bits,
                            prediction,
                            [b - c, c - a],
                        )?;
                    }
                }
            }
            for (line, _) in pair {
                let (first, count) = if line < GREEN {
                    (RED, 3)
                } else if line < BLUE {
                    (GREEN, 6)
                } else {
                    (BLUE, 3)
                };
                for row in first..first + count {
                    self.lines[row][0] = self.lines[row - 1][1];
                    self.lines[row][line_width + 1] = self.lines[row - 1][line_width];
                }
            }
        }
        Ok(())
    }

    fn advance(&mut self, line_width: usize) {
        for (first, count) in [(RED, 3), (GREEN, 6), (BLUE, 3)] {
            self.lines
                .copy_within(first + count - 2..first + count, first - 2);
            self.lines[first..first + count].fill([0; STRIDE]);
            self.lines[first][0] = self.lines[first - 1][1];
            self.lines[first][line_width + 1] = self.lines[first - 1][line_width];
        }
    }
}

#[inline]
fn residual(
    bits: &mut Bits<'_>,
    set: &mut Gradients,
    main: &Quantizer,
    extra: Option<&[Quantizer; 3]>,
    max_bits: u32,
    prediction: i32,
    [first, second]: [i32; 2],
) -> Result<u16, Error> {
    let activity = first.abs() + second.abs();
    let selected = if main.base != 0 && activity <= 7 {
        (0..main.base.min(3) as usize).find(|&index| activity <= 5 + index as i32)
    } else {
        None
    };
    let (q, statistics) = if let Some((extra, index)) = extra.zip(selected) {
        (&extra[index], &mut set.extra[index][..])
    } else {
        (main, &mut set.main[..])
    };
    let grad = q.gradient(first, second);
    let s = statistics
        .get_mut(grad.unsigned_abs() as usize)
        .ok_or(InvalidRawImage)?;
    let zeros = bits.zeros()?;
    let code = if zeros < max_bits - q.raw_bits - 1 {
        let mut len = 0;
        while len < 15 && s.count << len < s.sum {
            len += 1;
        }
        (zeros << len) + bits.read(len)?
    } else {
        bits.read(q.raw_bits)? + 1
    } as i32;
    if code >= q.values {
        return Err(InvalidRawImage);
    }
    let difference = if code & 1 == 0 {
        code / 2
    } else {
        -1 - code / 2
    };
    s.sum += difference.abs();
    if s.count == 64 {
        s.sum >>= 1;
        s.count >>= 1;
    }
    s.count += 1;
    let step = 2 * q.base + 1;
    let mut value = prediction + if grad < 0 { -difference } else { difference } * step;
    if value < -q.base {
        value += q.values * step;
    } else if value > q.base + q.max {
        value -= q.values * step;
    }
    Ok(value.clamp(0, q.max) as u16)
}

struct Bits<'a> {
    data: &'a [u8],
    buffer: u64,
    available: u32,
    pad: bool,
}

impl Bits<'_> {
    #[inline]
    fn refill(&mut self) -> Result<(), Error> {
        if self.available <= 32 {
            if let Some((word, tail)) = self.data.split_first_chunk::<4>() {
                self.buffer = (self.buffer << 32) | u64::from(u32::from_be_bytes(*word));
                self.available += 32;
                self.data = tail;
            } else if let Some((&byte, tail)) = self.data.split_first() {
                self.buffer = (self.buffer << 8) | u64::from(byte);
                self.available += 8;
                self.data = tail;
            } else if self.pad {
                self.buffer <<= 8;
                self.available += 8;
                self.pad = false;
            } else {
                return Err(InvalidRawImage);
            }
        }
        Ok(())
    }

    #[inline]
    fn read(&mut self, count: u32) -> Result<u32, Error> {
        while self.available < count {
            self.refill()?;
        }
        self.available -= count;
        Ok(((self.buffer >> self.available) as u32) & ((1 << count) - 1))
    }

    #[inline]
    fn zeros(&mut self) -> Result<u32, Error> {
        let mut total = 0;
        loop {
            if self.available == 0 {
                self.refill()?;
            }
            let zeros = (self.buffer << (64 - self.available)).leading_zeros();
            if zeros < self.available {
                self.available -= zeros + 1;
                return Ok(total + zeros);
            }
            total += self.available;
            self.available = 0;
        }
    }
}
