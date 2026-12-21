//! Offscreen compute load for tools/p532_stress.py. Uses synthetic buffers only.
use lx_pipe::gpu::Core;
use std::path::PathBuf;
use std::time::Duration;

const SOURCE: &str = r#"
@group(0) @binding(0) var<storage, read_write> values: array<f32>;

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    var value = values[id.x] + f32(id.x & 255u) * 0.001;
    for (var i = 0u; i < 192u; i += 1u) {
        value = fract(value * 1.618034 + 0.7645);
    }
    values[id.x] = value;
}
"#;

fn main() {
    let pause = PathBuf::from(std::env::args_os().nth(1).expect("path to the pause file"));
    let core = Core::headless().expect("headless GPU");
    assert_ne!(
        core.info.device_type,
        wgpu::DeviceType::Cpu,
        "load requires a hardware adapter"
    );
    let device = &core.device;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("test load"),
        source: wgpu::ShaderSource::Wgsl(SOURCE.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("test load"),
        layout: None,
        module: &shader,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let values = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test load values"),
        size: 4 * 256 * 4096,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test load values"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: values.as_entire_binding(),
        }],
    });
    let mut batches = 0u64;
    while !pause.exists() {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(4096, 1, 1);
        }
        let submitted = core.queue.submit([encoder.finish()]);
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submitted),
                timeout: Some(Duration::from_secs(60)),
            })
            .expect("test load GPU completion");
        batches += 1;
        if batches % 100 == 0 {
            eprintln!("{batches} completed synthetic GPU dispatches");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    eprintln!("{batches} completed synthetic GPU dispatches before pause");
}
