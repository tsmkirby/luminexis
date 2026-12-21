// Derived from libjpeg-turbo 3.2.1 jcarith.c.
// Developed 1997-2009 by Guido Vollbeding. See LICENSE.md and README.ijg.
use crate::{decoder::probability::STATES, marker::ZIGZAG, Block, Error, ErrorKind};

use super::{error, visit_mcu, ArithmeticConditioning, Component, RestartInterval, Scan, Stream};

impl ArithmeticConditioning {
    pub(super) fn validate(self) -> Result<(), Error> {
        for [low, high] in self.dc {
            if low > high || high > 15 {
                return Err(error(ErrorKind::InvalidArithmeticConditioning {
                    value: high.wrapping_shl(4) | low,
                }));
            }
        }
        for threshold in self.ac {
            if threshold > 63 {
                return Err(error(ErrorKind::InvalidArithmeticConditioning {
                    value: threshold,
                }));
            }
        }
        Ok(())
    }
}

pub(super) fn write(
    output: &mut Stream,
    components: &[Component],
    frame_columns: usize,
    frame_rows: usize,
    restart: RestartInterval,
    script: &[Scan<'_>],
    conditioning: ArithmeticConditioning,
) -> Result<(), Error> {
    let mut last_restart = 0;
    for &scan in script {
        let first = &components[scan.components[0]];
        let (columns, rows) = if scan.components.len() == 1 {
            (first.width, first.height)
        } else {
            (frame_columns, frame_rows)
        };
        let interval = match restart {
            RestartInterval::None => 0,
            RestartInterval::Mcus(mcus) => mcus,
            RestartInterval::Rows(rows) => (usize::from(rows) * columns).min(65535) as u16,
        };
        let dc = scan.start == 0 && scan.high == 0;
        let ac = scan.end != 0;
        let mut used = [false; 2];
        let mut header = vec![scan.components.len() as u8];
        for &ci in scan.components {
            let component = &components[ci];
            let index = component.huffman as u8;
            used[component.huffman] = true;
            header.extend_from_slice(&[component.id, ((u8::from(dc) << 4) | u8::from(ac)) * index]);
        }
        let mut data = Vec::with_capacity(8);
        for (index, &used) in used.iter().enumerate() {
            if !used {
                continue;
            }
            if dc {
                let [low, high] = conditioning.dc[index];
                data.extend_from_slice(&[index as u8, (high << 4) | low]);
            }
            if ac {
                data.extend_from_slice(&[0x10 | index as u8, conditioning.ac[index]]);
            }
        }
        if !data.is_empty() {
            output.segment(0xcc, &data);
        }
        if interval != last_restart {
            output.segment(0xdd, &interval.to_be_bytes());
            last_restart = interval;
        }
        header.extend_from_slice(&[scan.start, scan.end, (scan.high << 4) | scan.low]);
        output.segment(0xda, &header);

        let mut coder = Coder::new(&mut output.0);
        let mut stats = Statistics::default();
        let mut number = 0;
        let mut remaining = interval;
        for y in 0..rows {
            for x in 0..columns {
                if interval != 0 && remaining == 0 {
                    coder.finish();
                    coder.output.extend_from_slice(&[0xff, 0xd0 | number]);
                    coder = Coder::new(coder.output);
                    stats = Statistics::default();
                    number = (number + 1) & 7;
                    remaining = interval;
                }
                remaining = remaining.saturating_sub(1);
                visit_mcu(components, scan.components, x, y, |ci, block| {
                    let index = components[ci].huffman;
                    if dc {
                        let last = &mut stats.predictors[ci];
                        let coefficient = block[0] >> scan.low;
                        let difference = i32::from(coefficient) - i32::from(*last);
                        *last = coefficient;
                        coder.dc(
                            &mut stats.dc[index],
                            &mut stats.context[ci],
                            conditioning.dc[index],
                            difference,
                        );
                    } else if scan.start == 0 {
                        coder.fixed((block[0] >> scan.low) & 1 != 0);
                    }
                    if ac {
                        coder.ac(&mut stats.ac[index], conditioning.ac[index], scan, block);
                    }
                    Ok(())
                })?;
            }
        }
        coder.finish();
    }
    Ok(())
}

struct Statistics {
    dc: [[u8; 64]; 2],
    ac: [[u8; 256]; 2],
    predictors: [i16; 4],
    context: [usize; 4],
}

impl Default for Statistics {
    fn default() -> Self {
        Self {
            dc: [[0; 64]; 2],
            ac: [[0; 256]; 2],
            predictors: [0; 4],
            context: [0; 4],
        }
    }
}

struct Coder<'a> {
    output: &'a mut Vec<u8>,
    interval: u32,
    code: u32,
    bits_to_byte: u8,
    pending: Option<u8>,
    stacked_ff: usize,
    zeros: usize,
}

impl<'a> Coder<'a> {
    fn new(output: &'a mut Vec<u8>) -> Self {
        Self {
            output,
            interval: 0x10000,
            code: 0,
            bits_to_byte: 11,
            pending: None,
            stacked_ff: 0,
            zeros: 0,
        }
    }

    fn decision(&mut self, state: &mut u8, bit: bool) {
        let (qe, next_lps, next_mps) = STATES[usize::from(*state & 0x7f)];
        let mps = *state & 0x80;
        self.interval -= qe;
        if bit != (mps != 0) {
            if self.interval >= qe {
                self.code += self.interval;
                self.interval = qe;
            }
            *state = mps ^ next_lps;
        } else {
            if self.interval >= 0x8000 {
                return;
            }
            if self.interval < qe {
                self.code += self.interval;
                self.interval = qe;
            }
            *state = mps ^ next_mps;
        }
        loop {
            self.interval <<= 1;
            self.code <<= 1;
            self.bits_to_byte -= 1;
            if self.bits_to_byte == 0 {
                let byte = self.code >> 19;
                match byte {
                    0xff => self.stacked_ff += 1,
                    0x100.. => {
                        self.resolve_pending(true);
                        self.pending = Some(byte as u8);
                    }
                    _ => {
                        self.resolve_pending(false);
                        self.pending = Some(byte as u8);
                    }
                }
                self.code &= 0x7ffff;
                self.bits_to_byte = 8;
            }
            if self.interval >= 0x8000 {
                break;
            }
        }
    }

    fn fixed(&mut self, bit: bool) {
        // Probability state 113 transitions to itself for either decision.
        self.decision(&mut 113, bit);
    }

    fn emit(&mut self, byte: u8) {
        self.output.resize(self.output.len() + self.zeros, 0);
        self.zeros = 0;
        self.output.push(byte);
        if byte == 0xff {
            self.output.push(0);
        }
    }

    fn resolve_pending(&mut self, carry: bool) {
        match (self.pending.take(), carry) {
            (Some(byte), true) => self.emit(byte + 1),
            (Some(0), false) => self.zeros += 1,
            (Some(byte), false) => self.emit(byte),
            (None, _) => {}
        }
        if carry {
            self.zeros += self.stacked_ff;
        } else {
            for _ in 0..self.stacked_ff {
                self.emit(0xff);
            }
        }
        self.stacked_ff = 0;
    }

    fn finish(&mut self) {
        // Choose the value in the final interval with the most trailing zeros.
        let rounded = (self.interval - 1 + self.code) & 0xffff0000;
        let code = if rounded < self.code {
            rounded + 0x8000
        } else {
            rounded
        } << self.bits_to_byte;
        self.resolve_pending(code & 0xf8000000 != 0);
        if code & 0x07fff800 != 0 {
            self.emit((code >> 19) as u8);
            if code & 0x0007f800 != 0 {
                self.emit((code >> 11) as u8);
            }
        }
    }

    fn dc(
        &mut self,
        stats: &mut [u8; 64],
        context: &mut usize,
        [low, high]: [u8; 2],
        difference: i32,
    ) {
        let bin = *context;
        self.decision(&mut stats[bin], difference != 0);
        if difference == 0 {
            *context = 0;
            return;
        }
        let negative = difference < 0;
        self.decision(&mut stats[bin + 1], negative);
        let mut bin = bin + 2 + usize::from(negative);
        let residual = difference.unsigned_abs() - 1;
        let mut magnitude = 0;
        if residual != 0 {
            self.decision(&mut stats[bin], true);
            bin = 20;
            magnitude = self.size(stats, &mut bin, residual, 1);
        }
        self.decision(&mut stats[bin], false);
        *context = if magnitude < (1 << low) >> 1 {
            0
        } else {
            4 + 4 * usize::from(negative) + 8 * usize::from(magnitude > (1 << high) >> 1)
        };
        self.residual(&mut stats[bin + 14], residual, magnitude);
    }

    fn size(
        &mut self,
        stats: &mut [u8],
        bin: &mut usize,
        residual: u32,
        mut magnitude: u32,
    ) -> u32 {
        while magnitude * 2 <= residual {
            self.decision(&mut stats[*bin], true);
            magnitude *= 2;
            *bin += 1;
        }
        magnitude
    }

    fn residual(&mut self, state: &mut u8, residual: u32, mut magnitude: u32) {
        while magnitude > 1 {
            magnitude >>= 1;
            self.decision(state, residual & magnitude != 0);
        }
    }

    fn ac(&mut self, stats: &mut [u8; 256], threshold: u8, scan: Scan<'_>, block: &Block) {
        let start = usize::from(scan.start.max(1));
        let end = usize::from(scan.end);
        let last = (start..=end)
            .rfind(|&k| block[ZIGZAG[k]].unsigned_abs() >> scan.low != 0)
            .unwrap_or(start - 1);
        let refine = scan.high != 0;
        let previous = if refine {
            (start..=last)
                .rfind(|&k| block[ZIGZAG[k]].unsigned_abs() >> scan.high != 0)
                .unwrap_or(start - 1)
        } else {
            0
        };
        let mut eob = true;
        for k in start..=last {
            let bin = 3 * (k - 1);
            if eob && k > previous {
                self.decision(&mut stats[bin], false);
            }
            let value = block[ZIGZAG[k]];
            let magnitude = u32::from(value.unsigned_abs() >> scan.low);
            eob = magnitude != 0;
            if refine && magnitude > 1 {
                self.decision(&mut stats[bin + 2], magnitude & 1 != 0);
                continue;
            }
            self.decision(&mut stats[bin + 1], eob);
            if !eob {
                continue;
            }
            self.fixed(value < 0);
            if !refine {
                self.ac_value(stats, bin + 2, k <= usize::from(threshold), magnitude - 1);
            }
        }
        if last < end {
            self.decision(&mut stats[3 * last], true);
        }
    }

    fn ac_value(&mut self, stats: &mut [u8; 256], mut bin: usize, low_band: bool, residual: u32) {
        let mut magnitude = 0;
        if residual != 0 {
            self.decision(&mut stats[bin], true);
            magnitude = 1;
            if residual >= 2 {
                self.decision(&mut stats[bin], true);
                bin = if low_band { 189 } else { 217 };
                magnitude = self.size(stats, &mut bin, residual, 2);
            }
        }
        self.decision(&mut stats[bin], false);
        self.residual(&mut stats[bin + 14], residual, magnitude);
    }
}
