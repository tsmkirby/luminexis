use super::{
    GpuError, GpuPipe, IMAGE, build_stage_with_rounding, param_buffer,
    rcd::{PpgMode, RCP},
};

const WORKERS: u32 = 32;
const SCRATCH_BYTES: u64 = 6 * 136 * 136 * 4 * WORKERS as u64;
const GAMMA_BYTES: u64 = 65536 * 4;
const STEP: u32 = 112;

fn static_range(n: usize, tid: usize) -> std::ops::Range<usize> {
    let threads = WORKERS as usize;
    if n == 0 || tid >= threads {
        return 0..0;
    }
    let q = n / threads;
    let r = n % threads;
    if tid < r {
        let start = tid * (q + 1);
        start..start + q + 1
    } else {
        let start = r * (q + 1) + (tid - r) * q;
        start..start + q
    }
}

impl GpuPipe {
    pub(super) fn lmmse_buffer(
        &mut self,
        src: &wgpu::Buffer,
        width: u32,
        height: u32,
        filters: u32,
        scaler: f32,
        refine: u32,
    ) -> Result<wgpu::Buffer, GpuError> {
        if refine > 4 || !scaler.is_finite() || scaler <= 0.0 {
            return Err(GpuError::Message(
                "invalid LMMSE scaler or refinement".into(),
            ));
        }
        let output =
            self.rcd_or_ppg_buffer(src, width, height, filters, 1.0, Some(PpgMode::LmmseBorder))?;
        let border_time = self.last_twin_time;
        let (stage, tables) = self
            .lmmse
            .get_or_insert_with(|| {
                let device = &self.core.device;
                let stage = build_stage_with_rounding(
                    device,
                    "LMMSE",
                    include_str!("../lmmse.wgsl"),
                    "tile",
                    &[(0, true), (1, false), (2, false), (3, true), (4, true)],
                    true,
                );
                let tables = param_buffer(
                    device,
                    "LMMSE gamma and reciprocal tables",
                    2 * GAMMA_BYTES + RCP.len() as u64,
                );
                let [forward, inverse] = lx_op_demosaic_rcd::lmmse_gamma_tables();
                self.core
                    .queue
                    .write_buffer(&tables, 0, bytemuck::cast_slice(forward));
                self.core
                    .queue
                    .write_buffer(&tables, GAMMA_BYTES, bytemuck::cast_slice(inverse));
                self.core.queue.write_buffer(&tables, 2 * GAMMA_BYTES, RCP);
                (stage, tables)
            })
            .clone();

        let work = self.pooled("LMMSE scratch", SCRATCH_BYTES);
        let count = |size: u32| 1 + size.saturating_sub(17) / STEP;
        let (cols, rows) = (count(width), count(height));
        let medians = if refine < 2 { refine } else { 3 };
        let refinements = refine.saturating_sub(2);
        let phases: Vec<_> = (0..7)
            .chain((0..medians).flat_map(|_| [7, 8]))
            .chain([9])
            .chain((0..refinements).flat_map(|_| [10, 11, 12]))
            .chain([13])
            .collect();
        let positions: Vec<_> = (0..rows)
            .flat_map(|row| (0..cols).map(move |col| [col * STEP, row * STEP]))
            .collect();
        let inv_scaler = scaler.recip().to_bits();
        let max_tiles = (0..WORKERS as usize)
            .map(|tid| static_range(positions.len(), tid).len())
            .max()
            .unwrap_or(0);
        let mut rounds = Vec::new();
        for step in 0..max_tiles {
            for &phase in &phases {
                let mut round = Vec::new();
                for worker in 0..WORKERS as usize {
                    let range = static_range(positions.len(), worker);
                    if step >= range.len() {
                        continue;
                    }
                    let [col, row] = positions[range.start + step];
                    let sizes = [(width - col).min(128) + 8, (height - row).min(128) + 8];
                    let groups = [sizes[0].div_ceil(16), sizes[1].div_ceil(8)];
                    round.push((
                        groups,
                        [
                            width,
                            height,
                            filters,
                            scaler.to_bits(),
                            inv_scaler,
                            col,
                            row,
                            cols,
                            rows,
                            phase,
                            worker as u32,
                        ],
                    ));
                }
                if !round.is_empty() {
                    rounds.push(round);
                }
            }
        }
        self.last_twin_time = border_time
            + self.record_worker_bayer_rounds(
                &stage,
                src,
                &output,
                &work,
                Some(&tables),
                &rounds,
                32 * phases.len(),
            );
        self.pool.recycle(work, SCRATCH_BYTES, IMAGE);
        Ok(output)
    }
}
