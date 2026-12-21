//! MCU-level suspension for Huffman scans, following jdhuff.c and jdphuff.c.

use crate::huffman::{BitState, Bits};
use crate::marker::Input;
use crate::{Block, ErrorKind, Result};

use super::{CodingTables, Frame, PreparedComponent, Scan};

#[derive(Clone, Copy, Default)]
struct EntropyState {
    bits: BitState,
    predictors: [i16; 4],
    eob_run: u16,
    restart_number: u8,
}

pub(super) struct ActiveScan {
    scan: Scan,
    columns: usize,
    rows: usize,
    per_imcu_row: usize,
    next_mcu: usize,
    entropy: EntropyState,
}

struct PendingBlock {
    component: usize,
    xy: [usize; 2],
    data: Block,
}

impl ActiveScan {
    pub(super) fn new(
        input: &mut Input<'_>,
        frame: &mut Frame,
        tables: &CodingTables,
        scan: Scan,
    ) -> Result<Self> {
        let (_, [columns, rows]) = frame.prepare_scan(input, &scan, tables)?;
        let per_imcu_row = if let [selector] = scan.components.as_slice() {
            usize::from(frame.image.components[selector.index].vertical_sampling)
        } else {
            1
        };
        if let Some(smoothing) = &mut frame.smoothing {
            smoothing.update(&scan);
        }
        Ok(Self {
            scan,
            columns,
            rows,
            per_imcu_row,
            next_mcu: 0,
            entropy: EntropyState::default(),
        })
    }

    pub(super) fn imcu_rows(&self) -> usize {
        self.next_mcu / self.columns / self.per_imcu_row
    }

    pub(super) fn is_dc(&self) -> bool {
        self.scan.start == 0
    }

    pub(super) fn advance(
        &mut self,
        input: &mut Input<'_>,
        frame: &mut Frame,
        tables: &CodingTables,
        restart_interval: usize,
        finished: bool,
    ) -> Result<bool> {
        let mut components = frame.scan_components(input, &self.scan, tables)?;
        input.suspend_entropy = !finished;
        let mut pending = std::array::from_fn::<_, 10, _>(|_| PendingBlock {
            component: 0,
            xy: [0; 2],
            data: [0; 64],
        });
        while self.next_mcu < self.columns * self.rows {
            let checkpoint = input.entropy_checkpoint();
            let mut bits = Bits::resume(input, self.entropy.bits);
            let mut entropy = self.entropy;
            match self.decode_mcu(
                frame,
                &mut bits,
                &mut components,
                restart_interval,
                &mut entropy,
                &mut pending,
            ) {
                Ok(used) => {
                    for block in &pending[..used] {
                        let [x, y] = block.xy;
                        let plane = &mut frame.image.components[block.component];
                        if x < plane.blocks_wide && y < plane.blocks_high {
                            plane.blocks[y * plane.blocks_wide + x] = block.data;
                        } else if let Some(smoothing) = &mut frame.smoothing {
                            *smoothing.components[block.component].padding(x, y) = block.data[0];
                        }
                    }
                    entropy.bits = bits.state();
                    self.entropy = entropy;
                    self.next_mcu += 1;
                }
                Err(error) if !finished && error.kind == ErrorKind::Truncated => {
                    input.restore_entropy(checkpoint);
                    input.suspend_entropy = false;
                    return Ok(false);
                }
                Err(error) => {
                    input.suspend_entropy = false;
                    return Err(error);
                }
            }
        }
        input.suspend_entropy = false;
        Ok(true)
    }

    fn decode_mcu(
        &self,
        frame: &mut Frame,
        bits: &mut Bits<'_, '_>,
        components: &mut [PreparedComponent<'_>],
        restart_interval: usize,
        entropy: &mut EntropyState,
        pending: &mut [PendingBlock; 10],
    ) -> Result<usize> {
        if restart_interval != 0
            && self.next_mcu != 0
            && self.next_mcu.is_multiple_of(restart_interval)
        {
            bits.restart(entropy.restart_number)?;
            entropy.restart_number = (entropy.restart_number + 1) & 7;
            entropy.predictors.fill(0);
            entropy.eob_run = 0;
        }
        if bits.insufficient_data() {
            return Ok(0);
        }
        let mx = self.next_mcu % self.columns;
        let my = self.next_mcu / self.columns;
        let mut used = 0;
        for (component, predictor) in components.iter_mut().zip(&mut entropy.predictors) {
            component.predictor = *predictor;
            let ci = component.selector.index;
            let [h, v] = component.sampling;
            let plane = &frame.image.components[ci];
            for y in my * v..(my + 1) * v {
                for x in mx * h..(mx + 1) * h {
                    let mut data = if x < plane.blocks_wide && y < plane.blocks_high {
                        plane.blocks[y * plane.blocks_wide + x]
                    } else {
                        let mut block = [0; 64];
                        if let Some(smoothing) = &mut frame.smoothing {
                            block[0] = *smoothing.components[ci].padding(x, y);
                        }
                        block
                    };
                    component.decode_block(
                        bits,
                        &mut data,
                        &self.scan,
                        frame.image.progressive,
                        frame.scans != 0,
                        &mut entropy.eob_run,
                    )?;
                    pending[used] = PendingBlock {
                        component: ci,
                        xy: [x, y],
                        data,
                    };
                    used += 1;
                }
            }
            *predictor = component.predictor;
        }
        Ok(used)
    }
}
