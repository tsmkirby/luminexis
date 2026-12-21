// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/decoders/pana8.cpp and src/metadata/tiff.cpp.
// Copyright 2022 Alex Tutubalin, LibRaw LLC.

use super::tag;
use crate::tiff::{Order, TiffTag};
use crate::Error::{self, InvalidRawImage};

struct Stripe<'a> {
    data: &'a [u8],
    left: usize,
    width: usize,
}

pub(super) struct Frame<'a> {
    width: usize,
    height: usize,
    stripes: Vec<Stripe<'a>>,
    initial: [u16; 4],
    maximum: u16,
    gamma: [u16; 6],
    thresholds: [u16; 6],
    prefixes: [(u8, u16); 17],
    shifts: [u8; 17],
}

impl<'a> Frame<'a> {
    pub(super) fn open(
        data: &'a [u8],
        order: Order,
        tags: &[TiffTag<'a>],
        width: usize,
        height: usize,
    ) -> Result<Self, Error> {
        let field = |id, size| {
            tag(tags, id)
                .filter(|tag| tag.kind == 7 && tag.count == size)
                .ok_or(InvalidRawImage)
        };
        let short = |id| {
            tag(tags, id)
                .and_then(|tag| tag.unsigned_short(0))
                .ok_or(InvalidRawImage)
        };
        let count = usize::from(short(0x42)?.min(5));
        let offsets = field(0x44, 50)?;
        let lefts = field(0x45, 50)?;
        let sizes = field(0x46, 50)?;
        let widths = field(0x47, 26)?;
        let heights = field(0x48, 26)?;
        let mut stripes = Vec::with_capacity(count);
        let mut full_width = 0;
        for i in 0..count {
            // The UNDEFINED vectors start with a two-byte element count.
            let read32 = |entry: TiffTag<'_>| {
                if i >= usize::from(entry.word(0).ok_or(InvalidRawImage)?) {
                    return Err(InvalidRawImage);
                }
                let offset = 2 + 4 * i;
                Ok(order.u32(&entry.bytes[offset..offset + 4]) as usize)
            };
            let offset = read32(offsets)?;
            let left = read32(lefts)?;
            let size = read32(sizes)?.div_ceil(8);
            let columns = usize::from(widths.word(i + 1).ok_or(InvalidRawImage)?);
            let rows = usize::from(heights.word(i + 1).ok_or(InvalidRawImage)?);
            if rows != height || columns < 2 || left + columns > width || size < 9 {
                return Err(InvalidRawImage);
            }
            let data = data
                .get(offset..)
                .and_then(|tail| tail.get(..size))
                .ok_or(InvalidRawImage)?;
            stripes.push(Stripe {
                data,
                left,
                width: columns,
            });
            full_width += columns;
        }
        if full_width != width || !(1..=5).contains(&count) {
            return Err(InvalidRawImage);
        }
        let mut initial = [0; 4];
        for (i, sample) in initial.iter_mut().enumerate() {
            *sample = short(0x3c + i as u16)?;
        }
        let maximum = short(0x3b)?;
        let gamma_field = field(0x39, 26)?;
        let threshold_field = field(0x3a, 26)?;
        let mut gamma = [0; 6];
        let mut thresholds = [0; 6];
        for i in 0..6 {
            if i < usize::from(gamma_field.word(0).ok_or(InvalidRawImage)?) {
                gamma[i] = order.u32(&gamma_field.bytes[2 + 4 * i..6 + 4 * i]) as u16;
            }
            if i < usize::from(threshold_field.word(0).ok_or(InvalidRawImage)?) {
                thresholds[i] = threshold_field.word(2 * i + 2).ok_or(InvalidRawImage)?;
            }
        }
        let prefixes_field = field(0x40, 70)?;
        let shifts_field = field(0x41, 36)?;
        let mut prefixes = [(0, 0); 17];
        let mut shifts = [0; 17];
        for i in 0..17 {
            if i < usize::from(prefixes_field.word(0).ok_or(InvalidRawImage)?) {
                let len = prefixes_field
                    .word(2 * i + 1)
                    .ok_or(InvalidRawImage)?
                    .min(16) as u8;
                let code = prefixes_field
                    .word(2 * i + 2)
                    .ok_or(InvalidRawImage)?
                    .min(0xfff);
                prefixes[i] = (len, code);
            }
            if i < usize::from(shifts_field.word(0).ok_or(InvalidRawImage)?) {
                shifts[i] = shifts_field.word(i + 1).ok_or(InvalidRawImage)?.min(64) as u8;
            }
        }
        Ok(Self {
            width,
            height,
            stripes,
            initial,
            maximum,
            gamma,
            thresholds,
            prefixes,
            shifts,
        })
    }

    fn gamma_value(&self, value: u16) -> u16 {
        let mut i = 0;
        while i < 5 && value >= self.thresholds[i + 1] {
            i += 1;
        }
        let shift = self.gamma[i] & 31;
        let delta = u32::from(value).wrapping_sub(u32::from(self.thresholds[i]));
        let adjusted = match shift {
            0 => delta,
            1..=14 => delta.wrapping_add(1 << (shift - 1)) >> shift,
            15 => 0,
            16..=30 => delta << (shift & 15),
            31 if i == 5 => u32::from(u16::MAX),
            31 => 0,
            _ => unreachable!(),
        };
        adjusted.min(u32::from(self.maximum)) as u16
    }

    pub(super) fn unpack(&self, workers: usize) -> Result<Vec<u16>, Error> {
        let gamma: Vec<_> = (0..=self.maximum).map(|i| self.gamma_value(i)).collect();
        const FALLBACK: i32 = 17 << 6;
        let mut lookup = vec![FALLBACK; 1 << 16];
        for (category, &(len, code)) in self.prefixes.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let suffix = 16 - len;
            let span = 1 << suffix;
            let first = usize::from(code & ((1u32 << len) - 1) as u16) << suffix;
            let shift = u32::from(self.shifts[category] & 31);
            let residual = (category as u32).saturating_sub(shift);
            for (key, entry) in (first..first + span).zip(&mut lookup[first..first + span]) {
                if *entry == FALLBACK {
                    *entry = if u32::from(suffix) >= residual.max(u32::from(category != 0))
                        && shift <= 16
                    {
                        let bits = ((key as u64) << 48) << len;
                        let delta = difference(bits, category as u32, shift, residual);
                        delta << 6 | (i32::from(len) + residual as i32)
                    } else {
                        (category as i32) << 6
                    };
                }
            }
        }
        let mut output = vec![0; self.width * self.height];
        let copy = |output: &mut [u16], stripe: &Stripe<'_>, data: &[u16]| {
            for (target, source) in output
                .chunks_exact_mut(self.width)
                .zip(data.chunks_exact(stripe.width))
            {
                target[stripe.left..stripe.left + stripe.width].copy_from_slice(source);
            }
        };
        let workers = workers.clamp(1, self.stripes.len());
        if workers == 1 {
            for stripe in &self.stripes {
                copy(
                    &mut output,
                    stripe,
                    &self.decode_stripe(stripe, &lookup, &gamma)?,
                );
            }
        } else {
            std::thread::scope(|scope| {
                let lookup = &lookup;
                let gamma = &gamma;
                let handles: Vec<_> = (0..workers)
                    .map(|worker| {
                        scope.spawn(move || {
                            self.stripes
                                .iter()
                                .skip(worker)
                                .step_by(workers)
                                .map(|stripe| {
                                    Ok((stripe, self.decode_stripe(stripe, lookup, gamma)?))
                                })
                                .collect::<Result<Vec<_>, Error>>()
                        })
                    })
                    .collect();
                for handle in handles {
                    for (stripe, pixels) in handle.join().map_err(|_| InvalidRawImage)?? {
                        copy(&mut output, stripe, &pixels);
                    }
                }
                Ok::<(), Error>(())
            })?;
        }
        Ok(output)
    }

    fn decode_stripe(
        &self,
        stripe: &Stripe<'_>,
        lookup: &[i32],
        gamma: &[u16],
    ) -> Result<Vec<u16>, Error> {
        let mut out = vec![0; stripe.width * self.height];
        let mut scan = Entropy {
            data: stripe.data,
            cache: 0,
            available: 0,
        };
        let mut line = self.initial.map(i32::from);
        for pair in out.chunks_exact_mut(stripe.width * 2) {
            let (top, bottom) = pair.split_at_mut(stripe.width);
            let mut pred = line;
            for (index, (a, b)) in top
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(bottom.as_chunks_mut::<2>().0)
                .enumerate()
            {
                let [a0, a1] = a;
                let [b0, b1] = b;
                for (channel, pixel) in [0, 2, 1, 3].into_iter().zip([a0, b0, a1, b1]) {
                    let delta = self.difference(&mut scan, lookup)?;
                    pred[channel] = (pred[channel] + delta).clamp(0, i32::from(self.maximum));
                    *pixel = gamma[pred[channel] as usize];
                }
                if index == 0 {
                    line = pred;
                }
            }
        }
        Ok(out)
    }

    #[inline]
    fn difference(&self, scan: &mut Entropy<'_>, lookup: &[i32]) -> Result<i32, Error> {
        scan.refill();
        let code = lookup[(scan.cache >> 48) as usize];
        let used = (code & 63) as u32;
        if used != 0 {
            if scan.available < used {
                return Err(InvalidRawImage);
            }
            scan.cache <<= used;
            scan.available -= used;
            return Ok(code >> 6);
        }
        let category = (code >> 6) as u32;
        let (prefix, shift) = if category < 17 {
            (
                u32::from(self.prefixes[category as usize].0),
                u32::from(self.shifts[category as usize] & 31),
            )
        } else {
            (0, 0)
        };
        let residual = category.saturating_sub(shift);
        if prefix + residual > scan.available {
            return Err(InvalidRawImage);
        }
        let suffix = scan.cache << prefix;
        scan.cache = suffix << residual;
        scan.available -= prefix + residual;
        Ok(difference(suffix, category, shift, residual))
    }
}

#[inline]
fn difference(suffix: u64, category: u32, shift: u32, residual: u32) -> i32 {
    let value = if residual == 0 {
        0
    } else {
        ((suffix >> (64 - residual)) << shift) as u16 as i32
    };
    let extended = if suffix as i64 >= 0 && category != 0 {
        value - (1 << category) + i32::from(shift == 0)
    } else {
        value
    };
    let rounding = if shift == 0 { 0 } else { 1 << (shift - 1) };
    extended + rounding
}

struct Entropy<'a> {
    data: &'a [u8],
    cache: u64,
    available: u32,
}

impl Entropy<'_> {
    #[inline]
    fn refill(&mut self) {
        if self.available > 32 {
            return;
        }
        let (word, count) = if let Some((&word, rest)) = self.data.split_first_chunk::<4>() {
            self.data = rest;
            (word, 4)
        } else {
            let mut word = [0; 4];
            let count = self.data.len();
            word[..count].copy_from_slice(self.data);
            self.data = &[];
            (word, count)
        };
        self.cache |= u64::from(u32::from_le_bytes(word).reverse_bits()) << (32 - self.available);
        self.available += count as u32 * 8;
    }
}
