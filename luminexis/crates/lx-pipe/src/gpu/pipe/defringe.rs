use crate::gpu::allocation::CheckedBuffer as _;
use super::{Core, GpuError, StagePipe, bind_n, build_stage_with_rounding, with_readback};
use crate::defringe::DefringeOptions;
use lx_core::ImageF32;

/// GPU neighborhood correction with exact CPU detection and RGB conversion.
pub struct DefringeGpu {
    core: Core,
    apply: StagePipe,
}

impl DefringeGpu {
    pub fn new(core: Core) -> Self {
        let apply = build_stage_with_rounding(
            &core.device,
            "defringe",
            include_str!("../defringe.wgsl"),
            "apply",
            &[(0, true), (1, true), (2, false)],
            true,
        );
        Self { core, apply }
    }

    pub fn process(&self, image: &mut ImageF32, options: &DefringeOptions) -> Result<(), GpuError> {
        if image.channels != 4 {
            return Err(GpuError::Message("defringe GPU needs packed RGBA".into()));
        }
        let area = u64::from(image.w) * u64::from(image.h);
        let limits = self.core.device.limits();
        if area.saturating_mul(16) > u64::from(limits.max_storage_buffer_binding_size)
            || image.w.div_ceil(16) > limits.max_compute_workgroups_per_dimension
            || image.h.div_ceil(8) > limits.max_compute_workgroups_per_dimension
        {
            return Err(GpuError::Message(
                "defringe frame exceeds GPU buffer or dispatch limits".into(),
            ));
        }
        let Some(prepared) =
            lx_gc_defringe::prepare::<4>(&image.data, image.w as usize, image.h as usize, options)
        else {
            return Ok(());
        };
        let device = &self.core.device;
        let upload = |label: &str, contents: &[u8]| {
            device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: wgpu::BufferUsages::STORAGE,
            })
        };
        let config = upload(
            "defringe config",
            bytemuck::cast_slice(&[image.w, image.h, options.window() as u32]),
        );
        let pixels = upload(
            "defringe packed chroma and weights",
            bytemuck::cast_slice(&prepared.gpu_pixels()),
        );
        let output = device.checked_buffer(&wgpu::BufferDescriptor {
            label: Some("defringe output chroma"),
            size: area * 8,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let bindings = bind_n(device, &self.apply.layout, &[&config, &pixels, &output]);
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.apply.pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(image.w.div_ceil(16), image.h.div_ceil(8), 1);
        }
        self.core.queue.submit([encoder.finish()]);
        with_readback(&self.core, &output, area * 8, |bytes| {
            prepared.write_gpu_chroma(&mut image.data, bytemuck::cast_slice(bytes));
        })
    }
}
