use super::*;

impl GpuPipe {
    pub(super) fn hot_pixel_buffer(
        &mut self,
        input: &wgpu::Buffer,
        w: u32,
        h: u32,
        cfa: Option<&XTrans>,
        threshold: f32,
        permissive: bool,
    ) -> wgpu::Buffer {
        let out = self.pooled_at_least("hot pixels", u64::from(w) * u64::from(h) * 4);
        let mut data = [0u32; 148];
        data[..4].copy_from_slice(&[w, h, threshold.to_bits(), if permissive { 3 } else { 4 }]);
        let offsets = lx_op_hotpixels::offsets(w as usize, cfa, [0; 2]);
        data[4..].copy_from_slice(bytemuck::cast_slice(offsets.as_flattened()));
        let params = param_buffer(
            &self.core.device,
            "hot pixel offsets",
            std::mem::size_of_val(&data) as u64,
        );
        self.core
            .queue
            .write_buffer(&params, 0, bytemuck::cast_slice(&data));
        let group = bind_n(
            &self.core.device,
            &self.hot_pipe.layout,
            &[&params, input, &out],
        );
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("hot pixels"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.hot_pipe.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(w.div_ceil(16), h.div_ceil(16), 1);
        }
        self.core.queue.submit([encoder.finish()]);
        out
    }
}

#[test]
#[ignore = "Offscreen GPU, noisy mosaic and injected defects"]
fn hot_pixels_resident_mosaic() {
    let mut pipe = GpuPipe::new().expect("offscreen GPU");
    let (w, h) = (4937u32, 3297u32);
    let mut seed = 42u32;
    let mut input: Vec<f32> = (0..w * h)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 * (0.002 / 16777216.)
        })
        .collect();
    let n = input.len();
    for i in (0..n - 2).step_by(1151) {
        input[i] = 0.035;
        input[i + 2] = 0.035;
    }
    for i in (0..n).step_by(1237) {
        input[i] = 0.9;
    }
    for i in [0, w as usize - 1, n - w as usize, n - 1] {
        input[i] = 1.;
    }
    let pattern = b"121101010212121101101121212010101121";
    let cfa: XTrans = std::array::from_fn(|y| std::array::from_fn(|x| pattern[y * 6 + x] - b'0'));
    let bytes = n as u64 * 4;
    let src = pipe.pooled("test mosaic", bytes);
    pipe.core
        .queue
        .write_buffer(&src, 0, bytemuck::cast_slice(&input));
    for phase in [None, Some(&cfa)] {
        for (threshold, permissive) in [(0.05, false), (0.02, true)] {
            let dst = pipe.hot_pixel_buffer(&src, w, h, phase, threshold, permissive);
            let gpu = read_bytes(&pipe.core, &dst, bytes).unwrap();
            let mut cpu = input.clone();
            lx_op_hotpixels::repair(&mut cpu, w as usize, phase, [0; 2], threshold, permissive);
            let changed = cpu.iter().zip(&input).filter(|(a, b)| a != b).count();
            assert!(changed > 1000);
            let expected: &[u8] = bytemuck::cast_slice(&cpu);
            assert_eq!(gpu.len(), expected.len());
            assert_eq!(gpu.iter().zip(expected).position(|(a, b)| a != b), None);
            eprintln!(
                "X-Trans={} permissive={permissive} repaired {changed} bit exact",
                phase.is_some()
            );
            let size = dst.size();
            pipe.pool.recycle(dst, size, IMAGE);
        }
    }
    pipe.pool.recycle(src, bytes, IMAGE);
}
