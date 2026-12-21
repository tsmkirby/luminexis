use super::{GpuError, GpuPipe, IMAGE, build_stage_with_rounding, rcd::standard_bayer};

const TILE: u32 = 160;
const HALO: u32 = 16;
const STEP: u32 = TILE - 2 * HALO;
const SCRATCH_BYTES: u64 = (23 * TILE as u64 * TILE as u64 + 5 + TILE as u64 * TILE as u64 / 2) * 4;

impl GpuPipe {
    pub(super) fn amaze_buffer(
        &mut self,
        src: &wgpu::Buffer,
        width: u32,
        height: u32,
        filters: u32,
        clip: f32,
    ) -> Result<wgpu::Buffer, GpuError> {
        let bytes = u64::from(width) * u64::from(height) * 16;
        if bytes == 0
            || bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size)
            || src.size() < bytes / 4
            || !standard_bayer(filters)
            || !clip.is_finite()
            || clip <= 0.0
        {
            return Err(GpuError::Message("invalid AMaZE device input".into()));
        }
        let stage = self
            .amaze
            .get_or_insert_with(|| {
                build_stage_with_rounding(
                    &self.core.device,
                    "AMaZE",
                    include_str!("../amaze.wgsl"),
                    "tile",
                    &[(0, true), (1, false), (2, false), (3, true)],
                    true,
                )
            })
            .clone();
        let output = self.pooled("AMaZE RGBA", bytes);
        let work = self.pooled("AMaZE scratch", SCRATCH_BYTES);
        let positions = (0..height + HALO).step_by(STEP as usize).flat_map(|row| {
            (0..width + HALO)
                .step_by(STEP as usize)
                .map(move |col| [col, row])
        });
        const PHASES: u32 = 17;
        let passes: Vec<_> = positions
            .flat_map(|[col, row]| {
                let sizes = [
                    (width + 2 * HALO - col).min(TILE),
                    (height + 2 * HALO - row).min(TILE),
                ];
                let grid = [sizes[0].div_ceil(16), sizes[1].div_ceil(10)];
                (0..PHASES).map(move |phase| {
                    let groups = match phase {
                        0 | 6 | 8 | 11 => [1, 1],
                        3 => [2, 1],
                        _ => grid,
                    };
                    (
                        groups,
                        [
                            width,
                            height,
                            filters,
                            clip.to_bits(),
                            col.wrapping_sub(HALO),
                            row.wrapping_sub(HALO),
                            phase,
                        ],
                    )
                })
            })
            .collect();
        self.last_twin_time = self.record_ordered_bayer_passes(
            &stage,
            src,
            &output,
            &work,
            None,
            &passes,
            32 * PHASES as usize,
        );
        self.pool.recycle(work, SCRATCH_BYTES, IMAGE);
        Ok(output)
    }
}
