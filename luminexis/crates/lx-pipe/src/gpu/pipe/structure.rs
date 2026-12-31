//! Structure consumes ColorIn's linear Rec.2020 output before the mixer.
use super::*;
use lx_gc_structure as gc;

pub(super) struct Work {
    planes: [wgpu::Buffer; 3],
    passes: Vec<(wgpu::Buffer, u32, u32, usize)>,
}

pub(super) struct Guidance {
    key: u64,
    whole: [u32; 2],
    grids: [wgpu::Buffer; 2],
    encoded: std::sync::atomic::AtomicBool,
}
impl GpuPipe {
    pub(crate) fn structure_ready(&self, key: u64) -> bool {
        self.guidance
            .iter()
            .any(|g| g.key == key && g.encoded.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Keep the `n` guides used last.
    pub(super) fn drop_structure_guides(&mut self, n: usize) {
        while self.guidance.len() > n {
            for grid in self.guidance.pop().unwrap().grids {
                let size = grid.size();
                self.pool.recycle(grid, size, IMAGE);
            }
        }
    }

    /// `exposure` is what the result is multiplied by and what the input
    /// already contains.
    pub(crate) fn set_structure(
        &mut self,
        amount: f32,
        exposure: [f32; 2],
        key: u64,
        whole: [u32; 2],
        origin: [u32; 2],
        long: usize,
    ) {
        self.structure = amount;
        [self.structure_gain, self.structure_input] = exposure;
        self.structure_frame = (key, whole, origin, long);
        if amount == 0. {
            self.drop_structure_guides(0);
        } else if let Some(i) = self
            .guidance
            .iter()
            .position(|g| g.key == key && g.whole == whole)
        {
            self.guidance[..=i].rotate_right(1);
        } else {
            self.drop_structure_guides(1);
        }
    }

    pub(super) fn prepare_structure(&mut self, work: &[Stage]) -> Result<(), GpuError> {
        self.finish_structure();
        if self.structure == 0. || !work.contains(&Stage::ColorIn) {
            return Ok(());
        }
        let (w, h) = (self.width, self.height);
        let (key, whole, [x, y], long) = self.structure_frame;
        let [fw, fh] = whole;
        let (fine, c) = gc::radii(long, 0);
        let r = gc::structure_radius(long, 0);
        let step = gc::clarity_step(c) as u32;
        let size = |s: u32| 16 * u64::from(fw.div_ceil(s)) * u64::from(fh.div_ceil(s));
        let grid = size(step);
        let hit = self.structure_ready(key);
        if !hit && [w, h] != whole {
            // The guides were released after this window was planned.
            return Err(GpuError::Message(
                "Structure window needs whole-photo guidance".into(),
            ));
        }
        if self.guidance.first().is_none_or(|g| g.key != key || g.whole != whole) {
            let grids = [grid, size(gc::structure_step(r) as u32)]
                .map(|n| self.pooled_at_least("Structure guidance", n));
            self.guidance.insert(
                0,
                Guidance {
                    key,
                    whole,
                    grids,
                    encoded: false.into(),
                },
            );
        }
        let bytes = 4 * u64::from(w) * u64::from(h);
        let planes = [bytes, bytes, if hit { 16 } else { grid }]
            .map(|size| self.pooled_at_least("Structure", size));
        let mut passes = Vec::new();
        let mut pass = |op: u32, step: u32, radius: usize, eps: f32, index: usize| {
            let (cw, ch) = (fw.div_ceil(step), fh.div_ceil(step));
            let params = [
                w,
                h,
                self.stride,
                op,
                step,
                radius as u32,
                cw,
                ch,
                eps.to_bits(),
                self.structure.to_bits(),
                self.structure_gain.to_bits(),
                fw,
                fh,
                x,
                y,
                self.structure_input.to_bits(),
            ];
            let buf = param_buffer(&self.core.device, "Structure parameters", 64);
            self.core
                .queue
                .write_buffer(&buf, 0, bytemuck::cast_slice(&params));
            let (nx, ny) = if (3..=8).contains(&op) {
                (cw, ch)
            } else {
                (w, h)
            };
            passes.push((buf, nx.div_ceil(16), ny.div_ceil(16), index));
        };
        for op in [0, 1, 2, 1, 2] {
            pass(op, 1, fine, 0., 0);
        }
        for (radius, step, eps, end) in [
            (c, gc::clarity_step(c), gc::CLARITY_EPSILON, 9),
            (r, gc::structure_step(r), gc::STRUCTURE_EPSILON, 10),
        ] {
            for op in [3, 4, 5, 6, 7, 8, end] {
                if !hit || op == end {
                    pass(
                        op,
                        step as u32,
                        gc::coarse_radius(radius, step),
                        eps,
                        usize::from(end == 10),
                    );
                }
            }
        }
        self.structure_work = Some(Work { planes, passes });
        Ok(())
    }

    pub(super) fn encode_structure(&self, encoder: &mut wgpu::CommandEncoder, dst: &wgpu::Buffer) {
        let Some(work) = &self.structure_work else {
            return;
        };
        let [log, tmp, b] = &work.planes;
        let Some(g) = self.guidance.first() else { return };
        for (params, nx, ny, index) in &work.passes {
            let a = &g.grids[*index];
            let group = bind_n(
                &self.core.device,
                &self.structure_pipe.layout,
                &[params, dst, log, tmp, a, b],
            );
            self.record(
                encoder,
                &self.structure_pipe.pipeline,
                &group,
                *nx,
                *ny,
                None,
                None,
            );
        }
        g.encoded.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub(super) fn finish_structure(&mut self) {
        if let Some(work) = self.structure_work.take() {
            for plane in work.planes {
                let size = plane.size();
                self.pool.recycle(plane, size, IMAGE);
            }
        }
    }
}
