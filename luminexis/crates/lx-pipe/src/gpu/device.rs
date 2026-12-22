//! Headless wgpu device. No surface: nothing is presented to a window.
//! The same [`Core`] is what a later Slint femtovg-wgpu shell would share.

use std::sync::Arc;

use super::GpuError;

#[derive(Clone)]
pub struct Core {
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
    pub info: wgpu::AdapterInfo,
    pub pipeline_cache: Option<wgpu::PipelineCache>,
    pub timestamps: bool,
    /// Nanoseconds per timestamp tick. Zero when the device has no timestamp queries.
    pub timestamp_period: f32,
}

impl Core {
    pub fn headless() -> Result<Self, GpuError> {
        pollster::block_on(Self::open())
    }

    pub fn headless_vulkan() -> Result<Self, GpuError> {
        pollster::block_on(Self::open_with(wgpu::Backends::VULKAN, false))
    }

    pub(super) async fn open() -> Result<Self, GpuError> {
        let warp = std::env::var_os("LX_GPU_ADAPTER").is_some_and(|v| v.eq_ignore_ascii_case("warp"));
        if warp {
            return Self::open_with(wgpu::Backends::DX12, true).await;
        }
        let requested = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::DX12 | wgpu::Backends::VULKAN);
        let mut last = GpuError::NoAdapter;
        if requested.contains(wgpu::Backends::VULKAN) {
            match Self::open_with(wgpu::Backends::VULKAN, false).await {
                Ok(core) => return Ok(core),
                Err(error) => last = error,
            }
        }
        if requested.contains(wgpu::Backends::DX12) {
            match Self::open_with(wgpu::Backends::DX12, false).await {
                Ok(core) => return Ok(core),
                Err(error) => last = error,
            }
        }
        #[cfg(target_os = "macos")]
        if requested.contains(wgpu::Backends::METAL) {
            match Self::open_with(wgpu::Backends::METAL, false).await {
                Ok(core) => return Ok(core),
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    async fn open_with(backends: wgpu::Backends, warp: bool) -> Result<Self, GpuError> {
        let start = std::time::Instant::now();
        quiet_crashes_if_requested();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            flags: (if warp { wgpu::InstanceFlags::VALIDATION } else { wgpu::InstanceFlags::default() })
                - wgpu::InstanceFlags::AUTOMATIC_TIMESTAMP_NORMALIZATION,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        }.with_env());
        let adapter = pick_adapter(&instance, backends, warp).await.ok_or(GpuError::NoAdapter)?;
        let info = adapter.get_info();
        let timestamps = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let shader_f64 = adapter.features().contains(wgpu::Features::SHADER_F64);
        let mut features = wgpu::Features::empty();
        if info.backend == wgpu::Backend::Vulkan {
            features |= adapter.features() & wgpu::Features::PIPELINE_CACHE;
        }
        if timestamps {
            features |= wgpu::Features::TIMESTAMP_QUERY;
        }
        if info.backend == wgpu::Backend::Vulkan && adapter.features().contains(wgpu::Features::PASSTHROUGH_SHADERS) {
            features |= wgpu::Features::PASSTHROUGH_SHADERS;
        }
        if shader_f64 {
            features |= wgpu::Features::SHADER_F64;
        }
        let limits = adapter.limits();
        let adapter_time = start.elapsed();
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("lx-pipe"),
                    required_features: features,
                    required_limits: limits,
                    memory_hints: wgpu::MemoryHints::Performance,
                    ..Default::default()
                },
            )
            .await
            .map_err(|err| GpuError::Message(err.to_string()))?;
        if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
            eprintln!("native device adapter={adapter_time:?} request={:?}", start.elapsed() - adapter_time);
        }
        Ok(Self::from_device(device, queue, info))
    }

    /// Borrow the renderer's device and queue, with the same timestamp convention.
    pub fn from_device(device: wgpu::Device, queue: wgpu::Queue, info: wgpu::AdapterInfo) -> Self {
        let timestamps = device.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let shader_f64 = device.features().contains(wgpu::Features::SHADER_F64);
        let timestamp_period = if timestamps { queue.get_timestamp_period() } else { 0.0 };
        let pipeline_cache = (info.backend == wgpu::Backend::Vulkan
            && device.features().contains(wgpu::Features::PIPELINE_CACHE))
        .then(|| {
            // An empty cache passes no external driver data to wgpu.
            unsafe {
                device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                    label: Some("lx-pipe Vulkan pipelines"),
                    data: None,
                    fallback: true,
                })
            }
        });
        eprintln!(
            "[lx-pipe gpu] {} {:?} backend={:?} timestamps={timestamps} shader_f64={shader_f64} period_ns={timestamp_period}",
            info.name, info.device_type, info.backend
        );
        Self {
            device: Arc::new(device),
            queue: Arc::new(queue),
            info,
            pipeline_cache,
            timestamps,
            timestamp_period,
        }
    }

    pub fn wait(&self) {
        self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(5)),
        }).expect("GPU poll failed");
    }

    pub(super) fn wait_submission(&self, submission: wgpu::SubmissionIndex) {
        self.device.poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(5)),
        }).expect("GPU poll failed");
    }
}

#[cfg(test)]
mod pow_gpu {
    use super::Core;

    const SRC: &str = r#"
fn split_f(a: f32) -> vec2<f32> {
    let c = 4097.0 * a;
    let hi = c - (c - a);
    return vec2<f32>(hi, a - hi);
}
fn two_prod(a: f32, b: f32) -> vec2<f32> {
    let p = a * b;
    let as_ = split_f(a);
    let bs = split_f(b);
    var t = -p + as_.x * bs.x;
    t = t + as_.x * bs.y;
    t = t + as_.y * bs.x;
    return vec2<f32>(p, t + as_.y * bs.y);
}
fn two_sum(a: f32, b: f32) -> vec2<f32> {
    let s = a + b;
    let bb = s - a;
    return vec2<f32>(s, (a - (s - bb)) + (b - bb));
}
fn df_add(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let s = two_sum(a.x, b.x);
    return two_sum(s.x, (s.y + a.y) + b.y);
}
fn df_mul_f(a: vec2<f32>, b: f32) -> vec2<f32> {
    let p = two_prod(a.x, b);
    return two_sum(p.x, p.y + a.y * b);
}
fn df_mul(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let p = two_prod(a.x, b.x);
    return two_sum(p.x, (p.y + a.x * b.y) + a.y * b.x);
}
fn ln_df(x: f32) -> vec2<f32> {
    let bits = bitcast<u32>(x);
    var e = i32((bits >> 23u) & 0xffu) - 127;
    var f = bitcast<f32>((bits & 0x007fffffu) | 0x3f800000u);
    if (f > bitcast<f32>(0x3fb504f3u)) { f = f * 0.5; e = e + 1; }
    let s = f - 1.0;
    var term = vec2<f32>(s, 0.0);
    var sum = term;
    var sign = -1.0;
    for (var n = 2; n < 16; n = n + 1) {
        term = df_mul(term, vec2<f32>(s, 0.0));
        sum = df_add(sum, df_mul_f(term, sign / f32(n)));
        sign = -sign;
    }
    return df_add(df_mul_f(vec2<f32>(bitcast<f32>(0x3f317218u), bitcast<f32>(0xb102e308u)), f32(e)), sum);
}
fn pow_df(x: f32, y: f32) -> f32 {
    let lg = df_mul(ln_df(x), vec2<f32>(bitcast<f32>(0x3fb8aa3bu), bitcast<f32>(0x32a57060u)));
    let prod = df_mul_f(lg, y);
    let ln2 = bitcast<f32>(0x3f317218u);
    let a = df_mul(prod, vec2<f32>(ln2, bitcast<f32>(0xb102e308u)));
    let q = a.x * (1.0 / ln2);
    let nf = select(ceil(q - 0.5), floor(q + 0.5), q >= 0.0);
    let nh = two_prod(nf, ln2);
    var r = df_add(a, vec2<f32>(-nh.x, -nh.y));
    r = df_add(r, vec2<f32>(-nf * bitcast<f32>(0xb102e308u), 0.0));
    var term = r;
    var sum = df_add(vec2<f32>(1.0, 0.0), r);
    for (var k = 2; k < 12; k = k + 1) {
        term = df_mul_f(df_mul(term, r), 1.0 / f32(k));
        sum = df_add(sum, term);
    }
    let n = i32(nf);
    let scale = bitcast<f32>(u32(n + 127) << 23u);
    return fma(sum.x, scale, sum.y * scale);
}
@group(0) @binding(0) var<storage, read_write> data: array<f32>;
@compute @workgroup_size(64)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    let x = data[i];
    let y = data[64u + i];
    if (i == 0u) {
        let lg = df_mul(ln_df(x), vec2<f32>(bitcast<f32>(0x3fb8aa3bu), bitcast<f32>(0x32a57060u)));
        data[128] = lg.x;
        data[129] = lg.y;
        data[130] = pow_df(x, y);
    }
    data[i] = pow_df(x, y);
}
"#;

    #[test]
    fn gpu_pow_matches_ucrt() {
        let core = Core::headless().expect("device");
        let device = core.device.as_ref();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pow-probe"),
            source: wgpu::ShaderSource::Wgsl(SRC.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("pow-probe"),
            layout: Some(&pipe_layout),
            module: &module,
            entry_point: Some("cs"),
            compilation_options: Default::default(),
            cache: None,
        });
        let mut input = vec![0.0f32; 132];
        let mut x = 1.0e-3f32;
        for i in 0..63 {
            input[i] = x;
            input[64 + i] = 0.01;
            x *= 1.15;
        }
        input[0] = 1.0e-4;
        input[64] = 0.01;
        input[63] = f32::from_bits(0x40fc_90de);
        input[127] = f32::from_bits(0xbf2a_aaab);
        let mut tiny = 1.0e-4f32;
        for i in 50..63 {
            input[i] = tiny;
            input[64 + i] = 0.01;
            tiny *= 0.01;
        }
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (input.len() * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        core.queue.write_buffer(&buf, 0, bytemuck::cast_slice(&input));
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buf.as_entire_binding(),
            }],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (input.len() * 4) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&buf, 0, &staging, 0, (input.len() * 4) as u64);
        core.queue.submit([encoder.finish()]);
        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| { let _ = tx.send(r); });
        core.wait();
        rx.recv().unwrap().unwrap();
        let view = slice.get_mapped_range().unwrap();
        let out: Vec<f32> = bytemuck::cast_slice(&view).to_vec();
        drop(view);
        let mut worst = 0.0f32;
        for i in 0..63 {
            let truth = super::super::native_lut::powf_ucrt(input[i], 0.01);
            worst = worst.max((out[i] - truth).abs());
        }
        for i in 50..63 {
            let truth = super::super::native_lut::powf_ucrt(input[i], 0.01);
            eprintln!("tiny x {:.3e} gpu {:.6e} ucrt {:.6e} d {:.3e}", input[i], out[i], truth, (out[i] - truth).abs());
        }
        eprintln!(
            "gpu log2 {:08x} {:08x} pow {:08x}",
            out[128].to_bits(), out[129].to_bits(), out[130].to_bits()
        );
        eprintln!("gpu dekker pow worst {worst:.3e} special {:08x}", out[63].to_bits());
        assert!(worst < 1.0e-6, "gpu pow {worst}");
        assert_eq!(out[63].to_bits(), 0x3e81_285c, "sigmoid pow not bit-exact");
    }
}

async fn pick_adapter(instance: &wgpu::Instance, backends: wgpu::Backends, warp: bool) -> Option<wgpu::Adapter> {
    let adapters = instance.enumerate_adapters(backends).await;
    // LX_GPU_ADAPTER=warp selects a CPU (software) adapter such as DX12 WARP, so new
    // shaders can be tested without any risk of hanging or resetting the real GPU.
    if warp {
        return adapters.into_iter().find(|adapter| adapter.get_info().device_type == wgpu::DeviceType::Cpu);
    }
    let discrete = adapters.iter().find(|adapter| adapter.get_info().device_type == wgpu::DeviceType::DiscreteGpu);
    discrete.cloned().or_else(|| {
        adapters.into_iter().find(|adapter| adapter.get_info().device_type != wgpu::DeviceType::Cpu)
    })
}

/// With `LX_QUIET_CRASH=1`, a crash in this process (for example a GPU driver fault
/// during a twin test) terminates it without a Windows error dialog or WER prompt.
/// Headless test and agent runs set it; the app leaves it unset. Child processes
/// inherit the error mode.
fn quiet_crashes_if_requested() {
    #[cfg(windows)]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        if std::env::var_os("LX_QUIET_CRASH").is_some_and(|v| v == "1") {
            ONCE.call_once(|| {
                #[link(name = "kernel32")]
                unsafe extern "system" {
                    fn SetErrorMode(mode: u32) -> u32;
                    fn WerSetFlags(flags: u32) -> i32;
                }
                const SEM_FAILCRITICALERRORS: u32 = 0x0001;
                const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;
                const SEM_NOOPENFILEERRORBOX: u32 = 0x8000;
                const WER_FAULT_REPORTING_NO_UI: u32 = 0x0020;
                // SAFETY: both calls only change this process's error-reporting flags.
                unsafe {
                    let old = SetErrorMode(0);
                    SetErrorMode(old | SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
                    WerSetFlags(WER_FAULT_REPORTING_NO_UI);
                }
            });
        }
    }
}
