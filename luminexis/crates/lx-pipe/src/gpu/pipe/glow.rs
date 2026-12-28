use super::*;
use lx_gc_effects::glow::{Plan, extended_box};

pub(super) struct Glow {
    key: u64,
    plan: Plan,
    amount: f32,
    origin: [u32; 2],
    scale: f32,
    grids: [wgpu::Buffer; 4],
    uniforms: Vec<wgpu::Buffer>,
    ready: std::cell::Cell<bool>,
}
impl GpuPipe {
    pub(crate) fn has_glow(&self, key: u64) -> bool {
        self.glow
            .as_ref()
            .is_some_and(|g| g.key == key && g.ready.get())
    }
    pub(crate) fn glow_window(
        &mut self,
        key: u64,
        amount: f32,
        long: f32,
        origin: [u32; 2],
    ) -> Result<(), String> {
        let g = self
            .glow
            .as_mut()
            .filter(|g| g.ready.get())
            .ok_or("Glow spread unavailable")?;
        g.key = key;
        g.amount = amount;
        g.origin = origin;
        g.scale = g.plan.size.0.max(g.plan.size.1) as f32 / long;
        self.plan.touch(Stage::BaseCurve);
        Ok(())
    }
    pub(crate) fn set_glow(&mut self, request: Option<(u64, Plan, f32)>) {
        if let Some((key, plan, amount)) = request.as_ref()
            && let Some(old) = self.glow.as_mut()
            && old.key == *key
        {
            if old.amount != *amount || old.origin != [0, 0] {
                old.origin = [0, 0];
                old.scale = 1.;
                old.amount = *amount;
                old.plan = plan.clone();
                self.plan.touch(Stage::BaseCurve);
            }
            return;
        }
        if let Some(old) = self.glow.take() {
            for buf in old.grids {
                let size = buf.size();
                self.pool.recycle(buf, size, IMAGE);
            }
            self.plan.touch(Stage::BaseCurve);
        }
        if let Some((key, plan, amount)) = request {
            let (w, h) = plan.parts[0].grid;
            let grids = std::array::from_fn(|_| self.pooled("glow grid", (w * h * 16) as u64));
            let uniforms = (0..26)
                .map(|_| param_buffer(&self.core.device, "glow parameters", 64))
                .collect();
            self.glow = Some(Glow {
                key,
                plan,
                amount,
                origin: [0, 0],
                scale: 1.,
                grids,
                uniforms,
                ready: std::cell::Cell::new(false),
            });
            self.plan.touch(Stage::BaseCurve);
        }
    }

    pub(super) fn encode_glow(&self, encoder: &mut wgpu::CommandEncoder, frame:&wgpu::Buffer) {
        let Some(g) = &self.glow else { return };
        let part = &g.plan.parts[0];
        let (w, h) = part.grid;
        let (fw, fh) = (self.width as usize, self.height as usize);
        let threshold = match part.kind {
            lx_gc_effects::glow::Kind::Bloom => g.plan.threshold,
            lx_gc_effects::glow::Kind::Halation => g.plan.halation_threshold,
            lx_gc_effects::glow::Kind::Diffusion => g.plan.diffusion_threshold,
        };
        let mut params = g.uniforms.iter();
        let mut run = |input: usize,
                       output: usize,
                       op: u32,
                       r: usize,
                       alpha: f32,
                       weight: f32,
                       axis: u32,
                       first: bool,
                       pre: bool| {
            let buf = params.next().unwrap();
            let data = [
                fw as u32,
                fh as u32,
                w as u32,
                h as u32,
                part.factor as u32,
                part.kind as u32,
                op,
                if op == 3 { g.scale.to_bits() } else { r as u32 },
                threshold.to_bits(),
                g.amount.to_bits(),
                alpha.to_bits(),
                weight.to_bits(),
                axis,
                self.stride,
                if op == 3 { g.origin[0] } else { first as u32 },
                if op == 3 { g.origin[1] } else { pre as u32 },
            ];
            self.core
                .queue
                .write_buffer(buf, 0, bytemuck::cast_slice(&data));
            let group = bind_n(
                &self.core.device,
                &self.glow_pipe.layout,
                &[frame, &g.grids[input], &g.grids[output], &g.grids[3], buf],
            );
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("glow"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.glow_pipe.pipeline);
            pass.set_bind_group(0, &group, &[]);
            let (x, y) = if op == 3 { (fw, fh) } else { (w, h) };
            pass.dispatch_workgroups(x.div_ceil(16) as u32, y.div_ceil(16) as u32, 1);
        };
        if !g.ready.get() {
            run(1, 0, 0, 0, 0., 0., 0, false, false);
            for (i, (sigma, weight)) in part
                .pre
                .iter()
                .map(|p| (p.sigma, 0.))
                .chain(part.sigmas.iter().copied())
                .enumerate()
            {
                let pre = weight == 0.;
                let (r, a) = extended_box(sigma * sigma / 3.);
                for j in 0..6 {
                    let input = if j == 0 { 0 } else { 2 - j % 2 };
                    let output = if pre && j == 5 { 0 } else { 1 + j % 2 };
                    run(
                        input,
                        output,
                        if j == 5 { 2 } else { 1 },
                        r,
                        a,
                        weight,
                        (j / 3) as u32,
                        i == part.pre.is_some() as usize,
                        pre,
                    );
                }
            }
            g.ready.set(true);
        }
        run(0, 1, 3, 0, 0., 0., 0, false, false);
    }
}
