// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed common/TableLookUp.cpp and RawImageDataU16.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use crate::decoders::decoder_error;
use crate::Result;

#[derive(Debug)]
pub struct TableLookup {
    values: Vec<u16>,
    deltas: Option<Vec<u16>>,
}

impl TableLookup {
    pub fn new(table: &[u16], dither: bool) -> Result<Self> {
        if table.is_empty() || table.len() > 65536 {
            return Err(decoder_error("Unsupported lookup table size"));
        }
        let mut values = table.to_vec();
        let deltas = if dither {
            let mut deltas = vec![0; 65536];
            for (i, &center) in table.iter().enumerate() {
                let lower = table[i.saturating_sub(1)].min(center);
                let upper = table.get(i + 1).copied().unwrap_or(center).max(center);
                let delta = upper - lower;
                values[i] = center.saturating_sub(((u32::from(delta) + 2) / 4) as u16);
                deltas[i] = delta;
            }
            Some(deltas)
        } else {
            None
        };
        values.resize(65536, *table.last().unwrap());
        Ok(Self { values, deltas })
    }

    pub fn lookup(&self, value: u16, random: &mut u32) -> u16 {
        if let Some(deltas) = &self.deltas {
            let result = self.dithered(value, deltas, *random);
            *random = next_random(*random);
            return result as u16;
        }
        self.values[usize::from(value)]
    }

    pub(crate) fn lookup_image_sample(&self, value: u16, random: &mut u32) -> u16 {
        if let Some(deltas) = &self.deltas {
            *random = next_random(*random);
            return self.dithered(value, deltas, *random).min(65535) as u16;
        }
        self.values[usize::from(value)]
    }

    fn dithered(&self, value: u16, deltas: &[u16], random: u32) -> u32 {
        let index = usize::from(value);
        let base = u32::from(self.values[index]);
        let delta = u32::from(deltas[index]);
        base + ((delta * (random & 2047) + 1024) >> 12)
    }
}

fn next_random(value: u32) -> u32 {
    15700 * (value & 65535) + (value >> 16)
}
