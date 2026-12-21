// Progressive scripts and entropy passes from jcparam.c and jcphuff.c.
use crate::{marker::ZIGZAG, Block, ColorSpace, Error, ErrorKind};

use super::{
    error,
    huffman::{amplitude, Bits, Table},
    visit_mcu, Component, Scan, ScanGeometry, SentTables, Stream, COMPONENT_INDICES,
};

pub(super) fn script(color: ColorSpace, count: usize) -> Vec<Scan<'static>> {
    let all = &COMPONENT_INDICES[..count];
    let dc = |high, low| Scan {
        components: all,
        start: 0,
        end: 0,
        high,
        low,
    };
    let ac = |component, start, end, high, low| Scan {
        components: &COMPONENT_INDICES[component..component + 1],
        start,
        end,
        high,
        low,
    };
    if color == ColorSpace::YCbCr {
        vec![
            dc(0, 1),
            ac(0, 1, 5, 0, 2),
            ac(2, 1, 63, 0, 1),
            ac(1, 1, 63, 0, 1),
            ac(0, 6, 63, 0, 2),
            ac(0, 1, 63, 2, 1),
            dc(1, 0),
            ac(2, 1, 63, 1, 0),
            ac(1, 1, 63, 1, 0),
            ac(0, 1, 63, 1, 0),
        ]
    } else {
        let dc_scans = |high, low| {
            if count <= 4 {
                vec![dc(high, low)]
            } else {
                (0..count).map(|ci| ac(ci, 0, 0, high, low)).collect()
            }
        };
        let mut script = dc_scans(0, 1);
        for (start, end, high, low) in [(1, 5, 0, 2), (6, 63, 0, 2), (1, 63, 2, 1)] {
            script.extend((0..count).map(|ci| ac(ci, start, end, high, low)));
        }
        script.extend(dc_scans(1, 0));
        script.extend((0..count).map(|ci| ac(ci, 1, 63, 1, 0)));
        script
    }
}

pub(super) fn validate(script: &[Scan<'_>], components: usize, precision: u8) -> Result<(), Error> {
    let max_approximation = if precision == 12 { 13 } else { 10 };
    let mut positions = [[None; 64]; COMPONENT_INDICES.len()];
    for &Scan {
        components: selected,
        start,
        end,
        high,
        low,
    } in script
    {
        if selected.is_empty()
            || selected.iter().any(|&ci| ci >= components)
            || !selected.windows(2).all(|pair| pair[0] < pair[1])
        {
            return Err(error(ErrorKind::InvalidScan));
        }
        let invalid = || {
            error(ErrorKind::InvalidScanProgression {
                start,
                end,
                high,
                low,
            })
        };
        if end < start
            || end > 63
            || high > max_approximation
            || low > max_approximation
            || (start == 0 && end != 0)
            || (start != 0 && selected.len() != 1)
        {
            return Err(invalid());
        }
        for &ci in selected {
            if start > 0 && positions[ci][0].is_none() {
                return Err(invalid());
            }
            for previous in &mut positions[ci][usize::from(start)..=usize::from(end)] {
                match *previous {
                    None if high == 0 => {}
                    Some(bit) if high == bit && low + 1 == high => {}
                    _ => return Err(invalid()),
                }
                *previous = Some(low);
            }
        }
    }
    if positions[..components]
        .iter()
        .any(|position| position[0].is_none())
    {
        return Err(error(ErrorKind::InvalidScan));
    }
    Ok(())
}

pub(super) fn write(
    output: &mut Stream,
    components: &[Component],
    geometry: ScanGeometry,
    script: &[Scan<'_>],
    precision: u8,
    state: &mut SentTables,
) -> Result<(), Error> {
    let mut last_restart = 0;
    for &scan in script {
        let ([columns, rows], interval) = geometry.for_scan(components, scan.components);
        let mut frequencies = [[0; 257]; 8];
        let mut codes = [[(0, 0); 256]; 8];
        if scan.start != 0 || scan.high == 0 {
            events(
                components,
                scan,
                [columns, rows],
                interval,
                precision + 2,
                |event| {
                    if let Event::Symbol(table, code, _, _) = event {
                        frequencies[table][usize::from(code)] += 1;
                    }
                    Ok(())
                },
            )?;
            let mut sent = [false; 8];
            for &ci in scan.components {
                let class = usize::from(scan.start > 0);
                let index = components[ci].huffman[class] * 2 + class;
                if !sent[index] {
                    let table = Table::optimal(frequencies[index]);
                    state.huffman[index / 2][index % 2] = false;
                    state.emit_huffman(output, &table, index);
                    codes[index] = table.codes();
                    state.generated[index] = Some(table);
                    sent[index] = true;
                }
            }
        }
        if interval != last_restart {
            output.segment(0xdd, &interval.to_be_bytes());
            last_restart = interval;
        }
        let mut header = vec![scan.components.len() as u8];
        for &ci in scan.components {
            let component = &components[ci];
            let selector = if scan.start != 0 {
                component.huffman[1]
            } else if scan.high == 0 {
                component.huffman[0] << 4
            } else {
                0
            };
            header.extend_from_slice(&[component.id, selector as u8]);
        }
        header.extend_from_slice(&[scan.start, scan.end, (scan.high << 4) | scan.low]);
        output.segment(0xda, &header);

        let mut writer = Bits::new(output);
        events(
            components,
            scan,
            [columns, rows],
            interval,
            precision + 2,
            |event| {
                match event {
                    Event::Symbol(table, code, value, bits) => {
                        let (word, length) = codes[table][usize::from(code)];
                        if length == 0 {
                            return Err(error(ErrorKind::InvalidHuffmanCode));
                        }
                        writer.put((u32::from(word) << bits) | value, length + bits);
                    }
                    Event::Bit(bit) => writer.put(u32::from(bit), 1),
                    Event::Restart(index) => writer.restart(index),
                }
                Ok(())
            },
        )?;
        writer.flush();
    }
    Ok(())
}

enum Event {
    Symbol(usize, u8, u32, u8),
    Bit(u8),
    Restart(u8),
}

fn events(
    components: &[Component],
    scan: Scan<'_>,
    [columns, rows]: [usize; 2],
    interval: u16,
    max_ac_bits: u8,
    mut emit: impl FnMut(Event) -> Result<(), Error>,
) -> Result<(), Error> {
    let first = &components[scan.components[0]];
    let mut state = AcState {
        table: first.huffman[1] * 2 + 1,
        max_ac_bits,
        run: 0,
        correction: Vec::new(),
    };
    let mut predictors = [0i16; COMPONENT_INDICES.len()];
    let mut remaining = interval;
    let mut number = 0;
    for y in 0..rows {
        for x in 0..columns {
            if interval != 0 && remaining == 0 {
                state.flush(&mut emit)?;
                emit(Event::Restart(number))?;
                number = (number + 1) & 7;
                remaining = interval;
                predictors.fill(0);
            }
            remaining = remaining.saturating_sub(1);
            if scan.start != 0 {
                let block = &first.blocks[y * columns + x];
                let band = &ZIGZAG[usize::from(scan.start)..=usize::from(scan.end)];
                if scan.high == 0 {
                    state.first(block, band, scan.low, &mut emit)?;
                } else {
                    state.refine(block, band, scan.low, &mut emit)?;
                }
                continue;
            }
            visit_mcu(components, scan.components, x, y, |ci, block| {
                let dc = block[0] >> scan.low;
                if scan.high == 0 {
                    let (value, bits) = amplitude(i32::from(dc) - i32::from(predictors[ci]));
                    if bits > max_ac_bits + 1 {
                        return Err(error(ErrorKind::InvalidHuffmanCode));
                    }
                    predictors[ci] = dc;
                    emit(Event::Symbol(components[ci].huffman[0] * 2, bits, value, bits))
                } else {
                    emit(Event::Bit((dc & 1) as u8))
                }
            })?;
        }
    }
    state.flush(&mut emit)
}

struct AcState {
    table: usize,
    max_ac_bits: u8,
    run: u32,
    correction: Vec<u8>,
}

impl AcState {
    fn flush(&mut self, emit: &mut impl FnMut(Event) -> Result<(), Error>) -> Result<(), Error> {
        if self.run != 0 {
            let bits = self.run.ilog2() as u8;
            let value = self.run & ((1 << bits) - 1);
            emit(Event::Symbol(self.table, bits << 4, value, bits))?;
            self.run = 0;
            for bit in self.correction.drain(..) {
                emit(Event::Bit(bit))?;
            }
        }
        Ok(())
    }

    fn first(
        &mut self,
        block: &Block,
        band: &[usize],
        low: u8,
        emit: &mut impl FnMut(Event) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut run = 0;
        for &index in band {
            let coefficient = i32::from(block[index]);
            let magnitude = coefficient.unsigned_abs() >> low;
            if magnitude == 0 {
                run += 1;
                continue;
            }
            self.flush(emit)?;
            while run >= 16 {
                emit(Event::Symbol(self.table, 0xf0, 0, 0))?;
                run -= 16;
            }
            let (value, bits) = amplitude(magnitude as i32 * coefficient.signum());
            if bits > self.max_ac_bits {
                return Err(error(ErrorKind::InvalidHuffmanCode));
            }
            emit(Event::Symbol(self.table, (run << 4) | bits, value, bits))?;
            run = 0;
        }
        if run != 0 {
            self.run += 1;
            if self.run == 0x7fff {
                self.flush(emit)?;
            }
        }
        Ok(())
    }

    fn refine(
        &mut self,
        block: &Block,
        band: &[usize],
        low: u8,
        emit: &mut impl FnMut(Event) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let last_new = band
            .iter()
            .rposition(|&index| (block[index].unsigned_abs() >> low) == 1);
        let mut run = 0;
        let mut correction = [0; 63];
        let mut count = 0;
        for (position, &index) in band.iter().enumerate() {
            let coefficient = block[index];
            let magnitude = coefficient.unsigned_abs() >> low;
            if magnitude == 0 {
                run += 1;
                continue;
            }
            while run >= 16 && last_new.is_some_and(|last| position <= last) {
                self.flush(emit)?;
                emit(Event::Symbol(self.table, 0xf0, 0, 0))?;
                for &bit in &correction[..count] {
                    emit(Event::Bit(bit))?;
                }
                count = 0;
                run -= 16;
            }
            if magnitude > 1 {
                correction[count] = (magnitude & 1) as u8;
                count += 1;
            } else {
                self.flush(emit)?;
                emit(Event::Symbol(
                    self.table,
                    (run << 4) | 1,
                    u32::from(coefficient > 0),
                    1,
                ))?;
                for &bit in &correction[..count] {
                    emit(Event::Bit(bit))?;
                }
                count = 0;
                run = 0;
            }
        }
        if run != 0 || count != 0 {
            self.run += 1;
            self.correction.extend_from_slice(&correction[..count]);
            if self.run == 0x7fff || self.correction.len() > 937 {
                self.flush(emit)?;
            }
        }
        Ok(())
    }
}
