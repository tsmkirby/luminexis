//! Full-resolution GPU composite for overlay masks on Native Export.
//! Coverage matches the CPU compositor; exposure blend runs on the export pipe.

use lx_pipe::gpu::allocation::CheckedBuffer as _;
use super::{active, Coverage};
use lx_core::ImageF32;
use lx_op_finalscale::Roi;
use lx_pipe::gpu::{Core, GpuPipe};
use lx_semantic::masks::{Layer, tree_order};
use slint::wgpu_30::wgpu;

const SHADER: &str = r#"
@group(0) @binding(0) var<storage, read> p: array<u32>;
@group(0) @binding(1) var<storage, read> coverage: array<f32>;
@group(0) @binding(2) var<storage, read> input: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> output: array<vec4<f32>>;

@compute @workgroup_size(16, 16)
fn expose(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p[0] || id.y >= p[1] { return; }
    let i = id.y * p[0] + id.x;
    let w = coverage[i];
    let a = input[i];
    let b = a.rgb * bitcast<f32>(p[2]);
    output[i] = vec4<f32>(a.rgb * (1.0 - w) + b * w, a.a);
}
"#;

/// Composite the layers, then finalscale to `output` before the readback if the
/// device can do that. The flag says whether the result has the output size.
pub(crate) fn apply(
    pipe: &mut GpuPipe,
    source: &ImageF32,
    layers: &[Layer],
    output: Option<Roi>,
) -> Result<(ImageF32, bool), String> {
    let Some(composite) = compose(pipe.core(), source, layers)? else {
        return Ok((source.clone(), false));
    };
    let input = Roi::new(0, 0, source.w as i32, source.h as i32, 1.0);
    if let Some(output) = output.filter(|output| output.scale != 1.0 && pipe.finalscale_fits(input, *output, 4)) {
        let image = pipe.resize_linear_buffer(&composite, input, output).map_err(|error| error.to_string())?;
        return Ok((image, true));
    }
    let data = readback(pipe.core(), &composite, composite.size())?;
    ImageF32::new(source.w, source.h, 4, data).map(|image| (image, false)).map_err(|error| error.to_string())
}

/// The full-size composite on the device, or `None` if no layer changes a pixel.
fn compose(core: &Core, source: &ImageF32, layers: &[Layer]) -> Result<Option<wgpu::Buffer>, String> {
    if !active(layers) {
        return Ok(None);
    }
    if layers.iter().any(|layer| layer.enabled && layer.adjustments.sharpening != 0.0) {
        return Err("local sharpening stays on the CPU mask compositor".into());
    }
    let bytes = source.data.len() as u64 * 4;
    let limit = u64::from(core.device.limits().max_storage_buffer_binding_size);
    if bytes == 0 || bytes > limit {
        return Err("masked export exceeds the GPU storage binding limit".into());
    }
    let device = core.device.as_ref();
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("export overlay masks"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("export overlay expose"),
        layout: None,
        module: &shader,
        entry_point: Some("expose"),
        compilation_options: Default::default(),
        cache: core.pipeline_cache.as_ref(),
    });
    let mut input = upload(device, bytemuck::cast_slice(&source.data));
    let mut coverage = Coverage::new(source);
    let mut encoder = device.create_command_encoder(&Default::default());
    let mut wrote = false;
    for (index, _, enabled) in tree_order(layers) {
        let layer = &layers[index];
        if !enabled || !layer.has_coverage() || layer.adjustments.exposure == 0.0 {
            continue;
        }
        let weights = coverage.layer(layers, layer.id)?;
        let plane = upload(device, bytemuck::cast_slice(&weights));
        let output = buffer(device, bytes);
        let exposure = lx_op_exposure::Data::from_committed(
            0.0,
            layer.adjustments.exposure,
            0.0,
            0.0,
            false,
        );
        let (_, scale) = lx_op_exposure::black_scale(&exposure);
        dispatch(
            device,
            &mut encoder,
            &pipeline,
            [source.w, source.h],
            &[source.w, source.h, scale.to_bits()],
            &[
                (1, plane.as_entire_binding()),
                (2, input.as_entire_binding()),
                (3, output.as_entire_binding()),
            ],
        );
        input = output;
        wrote = true;
    }
    if !wrote {
        return Ok(None);
    }
    core.queue.submit([encoder.finish()]);
    Ok(Some(input))
}

fn upload(device: &wgpu::Device, contents: &[u8]) -> wgpu::Buffer {
    device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("export mask data"),
        contents,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    })
}

fn buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.checked_buffer(&wgpu::BufferDescriptor {
        label: Some("export mask work"),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

fn dispatch(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    [w, h]: [u32; 2],
    params: &[u32],
    resources: &[(u32, wgpu::BindingResource<'_>)],
) {
    let params = upload(device, bytemuck::cast_slice(params));
    let mut entries = vec![wgpu::BindGroupEntry {
        binding: 0,
        resource: params.as_entire_binding(),
    }];
    entries.extend(resources.iter().map(|(binding, resource)| wgpu::BindGroupEntry {
        binding: *binding,
        resource: resource.clone(),
    }));
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("export mask stage"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    let mut pass = encoder.begin_compute_pass(&Default::default());
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.dispatch_workgroups(w.div_ceil(16), h.div_ceil(16), 1);
}

fn readback(core: &Core, source: &wgpu::Buffer, bytes: u64) -> Result<Vec<f32>, String> {
    let staging = core.device.checked_buffer(&wgpu::BufferDescriptor {
        label: Some("export mask readback"),
        size: bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = core.device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(source, 0, &staging, 0, bytes);
    core.queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    staging.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    core.wait();
    rx.recv_timeout(std::time::Duration::from_secs(30))
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    let mapped = staging.slice(..).get_mapped_range().map_err(|error| error.to_string())?;
    Ok(bytemuck::cast_slice(&mapped).to_vec())
}
