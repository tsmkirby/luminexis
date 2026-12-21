// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed common/TableLookUp.cpp and RawImageDataU16.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use crate::decoders::decoder_error;
use crate::Result;

#[derive(Debug)]
pub struct TableLookup(Curve);

#[derive(Debug)]
enum Curve {
    Plain(Box<[u16; 65536]>),
    Dithered(Box<[u32; 65536]>),
}

impl TableLookup {
    pub fn new(table: &[u16], dither: bool) -> Result<Self> {
        if table.is_empty() || table.len() > 65536 {
            return Err(decoder_error("Unsupported lookup table size"));
        }
        if dither {
            let mut values = Vec::with_capacity(65536);
            values.extend(table.iter().enumerate().map(|(i, &center)| {
                let lower = table[i.saturating_sub(1)].min(center);
                let upper = table.get(i + 1).copied().unwrap_or(center).max(center);
                let delta = upper - lower;
                let base = center.saturating_sub(((u32::from(delta) + 2) / 4) as u16);
                u32::from(base) | (u32::from(delta) << 16)
            }));
            values.resize(65536, u32::from(*table.last().unwrap()));
            return Ok(Self(Curve::Dithered(
                values
                    .into_boxed_slice()
                    .try_into()
                    .expect("full dither table"),
            )));
        }
        let mut values = Vec::with_capacity(65536);
        values.extend_from_slice(table);
        values.resize(65536, *table.last().unwrap());
        let values = values
            .into_boxed_slice()
            .try_into()
            .expect("full value table");
        Ok(Self(Curve::Plain(values)))
    }

    #[inline]
    pub fn lookup(&self, value: u16, random: &mut u32) -> u16 {
        match &self.0 {
            Curve::Dithered(values) => {
                let result = dithered(values[usize::from(value)], *random);
                *random = next_random(*random);
                result as u16
            }
            Curve::Plain(values) => values[usize::from(value)],
        }
    }

    pub(crate) fn dither_entries(&self) -> Option<&[u32; 65536]> {
        match &self.0 {
            Curve::Dithered(values) => Some(values),
            Curve::Plain(_) => None,
        }
    }

    #[inline(always)]
    pub(crate) fn dither_sample(entries: &[u32; 65536], value: u16, random: &mut u32) -> u16 {
        let result = dithered(entries[usize::from(value)], *random);
        *random = next_random(*random);
        result as u16
    }

    pub(crate) fn lookup_image_sample(&self, value: u16, random: &mut u32) -> u16 {
        match &self.0 {
            Curve::Dithered(values) => {
                *random = next_random(*random);
                dithered(values[usize::from(value)], *random).min(65535) as u16
            }
            Curve::Plain(values) => values[usize::from(value)],
        }
    }
}

#[inline]
fn dithered(entry: u32, random: u32) -> u32 {
    let base = entry & 65535;
    let delta = entry >> 16;
    base + ((delta * (random & 2047) + 1024) >> 12)
}

#[inline(always)]
fn next_random(value: u32) -> u32 {
    15700 * (value & 65535) + (value >> 16)
}

// RawSpeed common/SimpleLUT.h.
/// A power-of-two lookup table with unsigned saturation of signed indices.
#[derive(Debug, Clone)]
pub struct SimpleLut<T> {
    values: Vec<T>,
}

impl<T> SimpleLut<T> {
    pub fn new(bit_width: u8, mut make: impl FnMut(usize, usize) -> T) -> Result<Self> {
        if bit_width > 16 {
            return Err(decoder_error("Unsupported lookup table size"));
        }
        let size = 1usize << bit_width;
        let values = (0..size).map(|i| make(i, size)).collect();
        Ok(Self { values })
    }

    pub fn get(&self, index: i32) -> &T {
        &self.values[index.clamp(0, self.values.len() as i32 - 1) as usize]
    }
}

// RawSpeed common/Spline.h, copyright 2017 Robert Bieber and 2018 Roman Lebedev.
#[derive(Debug, Default, Clone, Copy)]
pub struct SplineSegment {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
}

/// Natural cubic spline for RawSpeed's 16-bit input domain.
#[derive(Debug)]
pub struct Spline {
    positions: Vec<i32>,
    segments: Vec<SplineSegment>,
}

impl Spline {
    pub fn new(control_points: &[crate::adt::Point]) -> Result<Self> {
        if control_points.len() < 2
            || control_points[0].x != 0
            || control_points.last().unwrap().x != 65535
            || control_points.windows(2).any(|pair| pair[0].x >= pair[1].x)
        {
            return Err(decoder_error("Invalid spline control points"));
        }
        let positions: Vec<_> = control_points.iter().map(|p| p.x).collect();
        let mut segments: Vec<_> = control_points
            .iter()
            .map(|p| SplineSegment {
                a: f64::from(p.y),
                ..SplineSegment::default()
            })
            .collect();
        let count = positions.len() - 1;
        let h: Vec<_> = positions
            .windows(2)
            .map(|pair| f64::from(pair[1] - pair[0]))
            .collect();
        let mut mu = vec![0.0; count + 1];
        let mut z = vec![0.0; count + 1];

        for i in 1..count {
            let alpha = (3.0 / h[i]) * (segments[i + 1].a - segments[i].a)
                - (3.0 / h[i - 1]) * (segments[i].a - segments[i - 1].a);
            let l = f64::from(2 * (positions[i + 1] - positions[i - 1])) - h[i - 1] * mu[i - 1];
            mu[i] = h[i] / l;
            z[i] = (alpha - h[i - 1] * z[i - 1]) / l;
        }
        for i in (0..count).rev() {
            let next = segments[i + 1];
            let current = &mut segments[i];
            current.c = z[i] - mu[i] * next.c;
            current.b = (next.a - current.a) / h[i] - h[i] * (next.c + 2.0 * current.c) / 3.0;
            current.d = (next.c - current.c) / (3.0 * h[i]);
        }
        segments.pop();
        Ok(Self {
            positions,
            segments,
        })
    }

    pub fn segments(&self) -> &[SplineSegment] {
        &self.segments
    }

    pub fn curve_u16(&self) -> Vec<u16> {
        self.curve(|value| value.clamp(0.0, 65535.0) as u16)
    }

    pub fn curve_f32(&self) -> Vec<f32> {
        self.curve(|value| value as f32)
    }

    fn curve<T: Default + Clone>(&self, convert: impl Fn(f64) -> T) -> Vec<T> {
        let mut curve = vec![T::default(); 65536];
        for (i, s) in self.segments.iter().enumerate() {
            for x in self.positions[i]..=self.positions[i + 1] {
                let diff = f64::from(x - self.positions[i]);
                let diff_2 = diff * diff;
                let diff_3 = diff * diff * diff;
                curve[x as usize] = convert(s.a + s.b * diff + s.c * diff_2 + s.d * diff_3);
            }
        }
        curve
    }
}
