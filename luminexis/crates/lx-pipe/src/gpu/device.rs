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
    poll_fault: Option<Arc<std::sync::Mutex<Option<String>>>>,
}

/// The budget where the card's memory is unknown or shared with the system.
pub const SMALL_BUDGET: u64 = 3 << 30;

#[cfg(feature = "gpu-memory-test")]
pub(super) fn test_card() -> Option<u64> {
    match std::env::var("LX_TEST_CARD_GIB").ok()?.as_str() {
        "real" => None,
        s @ ("4" | "6" | "8" | "12") => Some(s.parse::<u64>().unwrap() << 30),
        _ => panic!("LX_TEST_CARD_GIB must be real, 4, 6, 8 or 12"),
    }
}

fn budget_for(memory: Option<u64>) -> u64 {
    // 45 MP with Clarity works on 4 GB at 100 %. A 6 GB card (they report a
    // little less) has room for it; with 3 GB it made 40 buffers per step.
    let least = |bytes| if bytes >= 11 << 29 { 4 << 30 } else { SMALL_BUDGET };
    memory.map_or(SMALL_BUDGET, |bytes| (bytes / 2).clamp(least(bytes), 8 << 30))
}

#[test]
fn frame_budget_follows_the_card() {
    for (memory, budget) in [(None, 3), (Some(4), 3), (Some(6), 4), (Some(8), 4), (Some(12), 6), (Some(24), 8)] {
        assert_eq!(budget_for(memory.map(|gb: u64| gb << 30)), budget << 30);
    }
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
        if adapter.features().contains(wgpu::Features::PASSTHROUGH_SHADERS)
            && matches!(info.backend, wgpu::Backend::Vulkan | wgpu::Backend::Dx12)
        {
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
            poll_fault: None,
        }
    }

    /// Submission failure can precede the device-lost callback. Notify the job
    /// owner so the current frame can be replayed before another GPU attempt.
    pub fn with_poll_fault(mut self, fault: Arc<std::sync::Mutex<Option<String>>>) -> Self {
        self.poll_fault = Some(fault);
        self
    }

    /// Bytes a frame may keep in pooled buffers before idle ones are dropped:
    /// half of a discrete card, from 3 (4 on a 6 GB card) to 8 GB. A 45 MP photo with Clarity at
    /// 100 % needs over 3 GB, and dropping buffers of 700 MB and making them
    /// again on every step took four times as long as the work itself.
    pub fn frame_budget(&self) -> u64 {
        #[cfg(feature = "gpu-memory-test")]
        if let Some(card) = test_card() {
            return budget_for(Some(card));
        }
        budget_for(self.discrete_memory())
    }

    /// Memory of a discrete card. Vulkan only; `None` where it is not known.
    fn discrete_memory(&self) -> Option<u64> {
        if self.info.device_type != wgpu::DeviceType::DiscreteGpu { return None; }
        // SAFETY: a read-only query on handles the live wgpu device owns.
        unsafe {
            let device = self.device.as_hal::<wgpu::hal::api::Vulkan>()?;
            let heaps = device.shared_instance().raw_instance()
                .get_physical_device_memory_properties(device.raw_physical_device());
            // Bit 0 is DEVICE_LOCAL.
            heaps.memory_heaps[..heaps.memory_heap_count as usize].iter()
                .filter(|heap| heap.flags.as_raw() & 1 != 0).map(|heap| heap.size).max()
        }
    }

    pub fn wait(&self) {
        // Allocation/retirement barriers have no result channel. The active
        // job will discard its result on a failed poll.
        if let Err(error) = self.try_wait(None) {
            if self.poll_fault.is_none() { panic!("{error}"); }
        }
    }

    pub(super) fn try_wait(&self, submission_index: Option<wgpu::SubmissionIndex>) -> Result<(), GpuError> {
        self.device.poll(wgpu::PollType::Wait {
            submission_index,
            timeout: Some(std::time::Duration::from_secs(5)),
        }).map(|_| ()).map_err(|error| {
            let message = format!("GPU poll failed: {error}");
            // A timeout alone does not establish device loss.
            super::allocation::poll_failed();
            eprintln!("{message}");
            GpuError::Message(message)
        })
    }
}

#[cfg(test)]
mod pow_gpu {
    use super::Core;

    const SRC: &str = concat!(
        include_str!("ieee32.wgsl"),
        r#"
@group(0) @binding(0) var<storage, read_write> data: array<f32>;
@compute @workgroup_size(64)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>,
      @builtin(local_invocation_index) lid: u32) {
    ieee_lane = lid;
    let i = gid.x;
    let x = data[i];
    let y = data[64u + i];
    if (i == 0u) {
        let lg = df_mul(df_ln(x), vec2<f32>(bitcast<f32>(0x3fb8aa3bu), bitcast<f32>(0x32a57060u)));
        data[128] = lg.x;
        data[129] = lg.y;
        data[130] = df_pow(x, y);
    }
    data[i] = df_pow(x, y);
}
"#
    );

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
