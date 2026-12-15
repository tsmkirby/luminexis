//! Headless wgpu device. No surface: nothing is presented to a window.
//! The same [`Core`] is what a later Slint femtovg-wgpu shell would share.

use std::sync::Arc;

use super::GpuError;

pub struct Core {
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
    pub info: wgpu::AdapterInfo,
    pub timestamps: bool,
    /// Nanoseconds per timestamp tick. Zero when the device has no timestamp queries.
    pub timestamp_period: f32,
}

impl Core {
    pub fn headless() -> Result<Self, GpuError> {
        pollster::block_on(Self::open())
    }

    pub(super) async fn open() -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let adapter = pick_adapter(&instance).ok_or(GpuError::NoAdapter)?;
        let info = adapter.get_info();
        let timestamps = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let mut features = wgpu::Features::empty();
        if timestamps {
            features |= wgpu::Features::TIMESTAMP_QUERY;
        }
        let limits = adapter.limits();
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("lx-pipe"),
                    required_features: features,
                    required_limits: limits,
                    memory_hints: wgpu::MemoryHints::Performance,
                },
                None,
            )
            .await
            .map_err(|err| GpuError::Message(err.to_string()))?;
        let timestamp_period = if timestamps { queue.get_timestamp_period() } else { 0.0 };
        eprintln!(
            "[lx-pipe gpu] {} {:?} backend={:?} timestamps={timestamps} period_ns={timestamp_period}",
            info.name, info.device_type, info.backend
        );
        Ok(Self {
            device: Arc::new(device),
            queue: Arc::new(queue),
            info,
            timestamps,
            timestamp_period,
        })
    }

    pub fn wait(&self) {
        self.device.poll(wgpu::Maintain::Wait);
    }
}

fn pick_adapter(instance: &wgpu::Instance) -> Option<wgpu::Adapter> {
    let adapters: Vec<wgpu::Adapter> = instance
        .enumerate_adapters(wgpu::Backends::DX12 | wgpu::Backends::VULKAN)
        .into_iter()
        .collect();
    let discrete = adapters.iter().find(|adapter| adapter.get_info().device_type == wgpu::DeviceType::DiscreteGpu);
    discrete.cloned().or_else(|| {
        adapters.into_iter().find(|adapter| adapter.get_info().device_type != wgpu::DeviceType::Cpu)
    })
}
