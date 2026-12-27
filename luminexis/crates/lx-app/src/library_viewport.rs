use lx_pipe::gpu::allocation::CheckedBuffer as _;
use slint::wgpu_30::{WGPUConfiguration, wgpu};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, OnceLock, mpsc},
    time::Instant,
};

#[derive(Clone)]
struct Device {
    device: wgpu::Device,
    queue: wgpu::Queue,
    fault: Arc<Mutex<Option<String>>>,
    info: wgpu::AdapterInfo,
}
fn lock_fault(fault: &Mutex<Option<String>>) -> std::sync::MutexGuard<'_, Option<String>> {
    // A panic on another GPU thread can poison this std Mutex. Recover the
    // guard so later paints and worker jobs still see the latched loss.
    fault.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Device {
    fn check(&self) -> Result<(), String> {
        match lock_fault(&self.fault).as_ref() {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }
}
static GUI_DEVICE: OnceLock<Device> = OnceLock::new();
static ENGINE_CORE: OnceLock<lx_pipe::gpu::Core> = OnceLock::new();

#[derive(Clone, Debug)]
pub struct RenderBackend {
    pub name: &'static str,
    pub reason: String,
    pub message: String,
}

static RENDER_BACKEND: OnceLock<RenderBackend> = OnceLock::new();

pub fn render_backend() -> Option<RenderBackend> {
    RENDER_BACKEND.get().cloned()
}

fn requested_backends() -> wgpu::Backends {
    wgpu::Backends::from_env().unwrap_or(wgpu::Backends::VULKAN | wgpu::Backends::DX12)
}

fn request_adapter(backends: wgpu::Backends) -> Result<(wgpu::Instance, wgpu::Adapter), String> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    desc.flags.remove(wgpu::InstanceFlags::AUTOMATIC_TIMESTAMP_NORMALIZATION);
    let instance = wgpu::Instance::new(desc);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .map_err(|e| e.to_string())?;
    Ok((instance, adapter))
}

fn open_named_backend(backends: wgpu::Backends, name: &str) -> Result<(wgpu::Instance, wgpu::Adapter, Device), String> {
    let (instance, adapter) = request_adapter(backends)?;
    open_adapter(instance, adapter).map_err(|error| format!("{name}: {error}"))
}

fn open_adapter(
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
) -> Result<(wgpu::Instance, wgpu::Adapter, Device), String> {
    let start = Instant::now();
    let info = adapter.get_info();
    let mut requested = wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS | wgpu::Features::SHADER_F64;
    if info.backend == wgpu::Backend::Vulkan {
        requested |= wgpu::Features::PASSTHROUGH_SHADERS | wgpu::Features::PIPELINE_CACHE;
    }
    let features = adapter.features() & requested;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("Library viewport"),
        required_features: features,
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .map_err(|e| crate::errors::readable_gpu(e.to_string()))?;
    crate::crash::note_gpu(&format!("{} {:?} {:?}", info.name, info.device_type, info.backend));
    if std::env::var_os("LX_ADVICE_PROFILE").is_some() {
        eprintln!("P522 shared GPU device={:?}", start.elapsed());
    }
    let fault = Arc::new(Mutex::new(None));
    device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
        eprintln!("Library GPU fault: {error}");
        lx_pipe::gpu::allocation::report(&error);
        i_slint_renderer_femtovg::invalidate_gpu_draw();
    }));
    let lost = fault.clone();
    device.set_device_lost_callback(move |reason, message| {
        // Destroyed is also reported for an explicitly invalidated live
        // device. During normal teardown the flag simply dies with Device.
        let error = format!("Device lost: {reason:?}: {message}");
        eprintln!("{error}");
        lock_fault(&lost).get_or_insert(error);
    });
    eprintln!("Library GPU: {:?}, {:?}", adapter.get_info(), features);
    Ok((
        instance,
        adapter,
        Device {
            device,
            queue,
            fault,
            info,
        },
    ))
}

fn open_device() -> Result<(wgpu::Instance, wgpu::Adapter, Device), String> {
    let allowed = requested_backends();
    let mut reasons = Vec::new();
    if allowed.contains(wgpu::Backends::VULKAN) {
        match open_named_backend(wgpu::Backends::VULKAN, "Vulkan") {
            Ok(opened) => {
                remember_backend("Vulkan", "Vulkan adapter and device opened".into());
                return Ok(opened);
            }
            Err(error) => reasons.push(error),
        }
    } else {
        reasons.push("Vulkan was turned off".into());
    }
    if allowed.contains(wgpu::Backends::DX12) {
        match open_named_backend(wgpu::Backends::DX12, "DX12") {
            Ok(opened) => {
                remember_backend("DX12", reasons.join("; "));
                return Ok(opened);
            }
            Err(error) => reasons.push(error),
        }
    } else if !allowed.contains(wgpu::Backends::VULKAN) {
        reasons.push("DX12 was turned off".into());
    } else {
        reasons.push("DX12 was turned off".into());
    }
    #[cfg(target_os = "macos")]
    if allowed.contains(wgpu::Backends::METAL) {
        match open_named_backend(wgpu::Backends::METAL, "Metal") {
            Ok(opened) => {
                remember_backend("Metal", format!("earlier backends failed ({})", reasons.join("; ")));
                return Ok(opened);
            }
            Err(error) => reasons.push(error),
        }
    }
    let reason = if reasons.is_empty() {
        "no GPU backend was enabled".into()
    } else {
        reasons.join("; ")
    };
    remember_backend("CPU", reason.clone());
    Err(reason)
}

fn remember_backend(name: &'static str, reason: String) {
    let message = match name {
        "Vulkan" => "Using the Vulkan GPU backend.".into(),
        "DX12" => format!("Using the Direct3D 12 GPU backend because {reason}."),
        "Metal" => format!("Using the Metal GPU backend because {reason}."),
        _ => format!("Using CPU rendering because {reason}."),
    };
    let _ = RENDER_BACKEND.set(RenderBackend { name, reason, message: message.clone() });
    crate::crash::log(&message);
}

/// Probe the same Vulkan → DX12 → CPU order used at GUI start, without opening a window.
pub fn probe_render_backend() -> RenderBackend {
    match open_device() {
        Ok(_) => render_backend().unwrap_or(RenderBackend {
            name: "GPU",
            reason: "adapter opened".into(),
            message: "Using a GPU backend.".into(),
        }),
        Err(_) => render_backend().unwrap_or(RenderBackend {
            name: "CPU",
            reason: "no working GPU".into(),
            message: "Using CPU rendering because no working GPU was found.".into(),
        }),
    }
}

pub(crate) fn offscreen_core() -> Result<(wgpu::Instance, lx_pipe::gpu::Core), String> {
    let (instance, _, gpu) = open_device()?;
    let core = lx_pipe::gpu::Core::from_device(gpu.device.clone(), gpu.queue.clone(), gpu.info.clone()).with_poll_fault(gpu.fault.clone());
    GUI_DEVICE.set(gpu).map_err(|_| "shared device already installed".to_owned())?;
    Ok((instance, core))
}

/// Drain ready loss callbacks before submitting a new graph. Never wait
/// for a healthy queue or hold the fault mutex while wgpu runs callbacks.
pub(crate) fn poll_shared_device() -> Result<(), String> {
    if let Some(gpu) = GUI_DEVICE.get() {
        gpu.check()?;
        if let Err(error) = gpu.device.poll(wgpu::PollType::Poll) {
            eprintln!("GPU poll: {error}");
        }
        gpu.check()?;
        // The device-lost callback waits for work in flight, but the device is
        // unusable from the moment it is lost. Slint uploads glyphs through a
        // mapped buffer and panics when that fails, so try the same thing here.
        for attempt in 0..2 {
            let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
            let probe = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("device loss probe"),
                size: 4,
                usage: wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: true,
            });
            if let Some(error) = pollster::block_on(scope.pop()) {
                lx_pipe::gpu::allocation::report(&error);
                return Err("GPU memory exhausted during paint probe".into());
            }
            let Err(error) = probe.get_mapped_range_mut(..) else { break };
            gpu.check()?;
            if attempt == 1 {
                let message = format!("GPU mapped upload failed twice: {error}");
                eprintln!("{message}");
                lock_fault(&gpu.fault).get_or_insert(message);
            }
        }
        gpu.check()?;
    }
    Ok(())
}

pub(crate) fn check_shared_device() -> Result<(), String> {
    GUI_DEVICE.get().map_or(Ok(()), Device::check)
}

pub(crate) fn has_shared_device() -> bool {
    GUI_DEVICE.get().is_some_and(|gpu| gpu.check().is_ok())
}

/// Run GPU work that may panic after the shared device is lost. A panic with
/// an unusable device latches the loss and returns that error. A panic with a
/// healthy device is resumed, so a real bug is still reported.
pub(crate) fn catch_shared_gpu<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    match lx_pipe::gpu::allocation::attempt(work) {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(reason)) => {
            i_slint_renderer_femtovg::invalidate_gpu_draw();
            Err(format!("GPU job discarded: {reason:?}"))
        }
        Err(payload) => {
            if let Err(error) = poll_shared_device() {
                Err(error)
            } else {
                std::panic::resume_unwind(payload)
            }
        }
    }
}

fn lock_mailbox<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn engine_core() -> Option<lx_pipe::gpu::Core> {
    GUI_DEVICE.get()?;
    Some(
        ENGINE_CORE
            .get_or_init(|| {
                let gpu = GUI_DEVICE.get().expect("shared GPU device");
                lx_pipe::gpu::Core::from_device(gpu.device.clone(), gpu.queue.clone(), gpu.info.clone()).with_poll_fault(gpu.fault.clone())
            })
            .clone(),
    )
}

pub fn select_gui_backend() -> Result<(), String> {
    match open_device() {
        Ok((instance, adapter, gpu)) => {
            slint::BackendSelector::new()
                .require_wgpu_30(WGPUConfiguration::Manual {
                    instance,
                    adapter,
                    device: gpu.device.clone(),
                    queue: gpu.queue.clone(),
                })
                .select()
                .map_err(|e| e.to_string())?;
            GUI_DEVICE
                .set(gpu)
                .map_err(|_| "Library device already installed".to_owned())
        }
        Err(_) => slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("software".into())
            .select()
            .map_err(|e| e.to_string()),
    }
}

#[derive(Clone)]
pub(crate) struct Card {
    pub rect: [f32; 4],
    pub tint: [f32; 4],
    pub thumbnail: Option<(PathBuf, Arc<Vec<u8>>)>,
    pub count: usize,
    pub stacked: bool,
    pub selected: bool,
    pub rejected: bool,
}

pub(crate) struct Scene {
    pub size: [u32; 2],
    pub cards: Vec<Card>,
    pub river: bool,
    pub generation: i32,
    pub started: Instant,
}

pub(crate) enum Pixels {
    Texture(wgpu::Texture),
    Rgba(Vec<u8>, [u32; 2]),
}

pub(crate) struct Frame {
    pub generation: i32,
    pub pixels: Pixels,
    pub gpu_ms: Option<f64>,
    pub gpu_readback_ms: Option<f64>,
    pub cards: usize,
    pub instances: usize,
    pub size: [u32; 2],
    pub elapsed: std::time::Duration,
}

type Mailbox = (Mutex<Option<Scene>>, Condvar);

pub(crate) struct Viewport {
    pending: Arc<Mailbox>,
    pub results: mpsc::Receiver<Result<Frame, String>>,
    stopped: Arc<std::sync::atomic::AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Viewport {
    pub fn new() -> Self {
        let pending = Arc::new((Mutex::new(None), Condvar::new()));
        let stopped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, results) = mpsc::channel();
        let (input, stop) = (pending.clone(), stopped.clone());
        let worker = std::thread::spawn(move || {
            let result = (|| -> Result<(), String> {
                let shared = GUI_DEVICE.get().cloned();
                let readback = shared.is_none();
                let gpu = match shared {
                    Some(gpu) => gpu,
                    None => open_device()?.2,
                };
                let mut renderer = catch_shared_gpu(|| Renderer::new(gpu))?;
                renderer.gpu.check()?;
                loop {
                    let mut next = lock_mailbox(&input.0);
                    while next.is_none() && !stop.load(std::sync::atomic::Ordering::Acquire) {
                        next = input.1.wait(next).unwrap_or_else(|poisoned| poisoned.into_inner());
                    }
                    if stop.load(std::sync::atomic::Ordering::Acquire) {
                        return Ok(());
                    }
                    let scene = next.take().unwrap();
                    drop(next);
                    let frame = match catch_shared_gpu(|| renderer.render(&scene, readback)) {
                        Ok(frame) => frame?,
                        Err(error) => {
                            renderer.gpu.check()?;
                            eprintln!("Library frame failed ({error}), dropping atlas and retrying");
                            let device = renderer.gpu.clone();
                            drop(renderer);
                            renderer = catch_shared_gpu(|| Renderer::new(device))?;
                            match catch_shared_gpu(|| renderer.render(&scene, readback)) {
                                Ok(frame) => frame?,
                                Err(error) => {
                                    renderer.gpu.check()?;
                                    eprintln!("Keeping previous library frame: {error}");
                                    continue;
                                }
                            }
                        }
                    };
                    if tx.send(Ok(frame)).is_err() {
                        return Ok(());
                    }
                }
            })();
            if let Err(error) = result {
                let _ = tx.send(Err(error));
            }
        });
        Self {
            pending,
            results,
            stopped,
            worker: Some(worker),
        }
    }
    pub fn submit(&self, scene: Scene) {
        *lock_mailbox(&self.pending.0) = Some(scene);
        self.pending.1.notify_one();
    }
}
impl Drop for Viewport {
    fn drop(&mut self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::Release);
        {
            let _guard = lock_mailbox(&self.pending.0);
            self.pending.1.notify_one();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(crate) fn decode_thumbnail(path: &std::path::Path) -> Option<Arc<Vec<u8>>> {
    let image = image::open(path).ok()?;
    Some(thumbnail_pixels(image))
}

pub(crate) fn thumbnail_pixels(image: image::DynamicImage) -> Arc<Vec<u8>> {
    Arc::new(
        image
            .resize_to_fill(CELL_W, CELL_H, image::imageops::FilterType::Triangle)
            .to_rgba8()
            .into_raw(),
    )
}

const CELL_W: u32 = 128;
const CELL_H: u32 = 96;
const COLS: u32 = 16;
const SLOTS: u32 = 128;
const ATLAS_W: u32 = CELL_W * COLS;
const ATLAS_H: u32 = CELL_H * (SLOTS / COLS);

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Quad {
    rect: [f32; 4],
    uv: [f32; 4],
    colour: [f32; 4],
    sample: [f32; 4],
}

struct Renderer {
    gpu: Device,
    atlas: wgpu::Texture,
    slots: HashMap<PathBuf, u32>,
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
}
impl Renderer {
    fn new(gpu: Device) -> Self {
        let d = &gpu.device;
        let atlas = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("Library thumbnail atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_W,
                height: ATLAS_H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Library instances"),
            source: wgpu::ShaderSource::Wgsl(include_str!("library_viewport.wgsl").into()),
        });
        let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Library instanced quads"), layout: None,
            vertex: wgpu::VertexState {
                module: &shader, entry_point: Some("vs"), compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Quad>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x4, 1=>Float32x4, 2=>Float32x4, 3=>Float32x4],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader, entry_point: Some("fs"), compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm, blend: None, write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(), depth_stencil: None, multisample: Default::default(),
            multiview_mask: None, cache: None,
        });
        let view = atlas.create_view(&Default::default());
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self {
            gpu,
            atlas,
            slots: HashMap::new(),
            pipeline,
            bind,
        }
    }

    fn render(&mut self, scene: &Scene, readback: bool) -> Result<Frame, String> {
        self.gpu.check()?;
        let size = scene.size;
        let [w, h] = size;
        let current: std::collections::HashSet<_> = scene
            .cards
            .iter()
            .filter_map(|c| c.thumbnail.as_ref().map(|(path, _)| path))
            .collect();

        let mut used = [false; SLOTS as usize];
        for slot in self.slots.values() {
            used[*slot as usize] = true;
        }
        for (path, pixels) in scene.cards.iter().filter_map(|c| c.thumbnail.as_ref()) {
            if self.slots.contains_key(path) {
                continue;
            }
            let slot = if let Some(slot) = used.iter().position(|x| !x) {
                slot as u32
            } else {
                let Some((evicted, slot)) = self
                    .slots
                    .iter()
                    .find(|(path, _)| !current.contains(path))
                    .map(|(path, slot)| (path.clone(), *slot))
                else {
                    break;
                };
                self.slots.remove(&evicted);
                slot
            };
            self.gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: slot % COLS * CELL_W,
                        y: slot / COLS * CELL_H,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(CELL_W * 4),
                    rows_per_image: Some(CELL_H),
                },
                wgpu::Extent3d {
                    width: CELL_W,
                    height: CELL_H,
                    depth_or_array_layers: 1,
                },
            );
            self.slots.insert(path.clone(), slot);
            used[slot as usize] = true;
        }
        let mut quads = Vec::new();
        let mut quad = |rect: [f32; 4], colour, slot: Option<u32>, brightness: f32| {
            let uv = slot
                .map(|s| {
                    [
                        (s % COLS * CELL_W) as f32 / ATLAS_W as f32,
                        (s / COLS * CELL_H) as f32 / ATLAS_H as f32,
                        CELL_W as f32 / ATLAS_W as f32,
                        CELL_H as f32 / ATLAS_H as f32,
                    ]
                })
                .unwrap_or_default();
            quads.push(Quad {
                rect: [
                    rect[0] / w as f32,
                    rect[1] / h as f32,
                    rect[2] / w as f32,
                    rect[3] / h as f32,
                ],
                uv,
                colour,
                sample: [if slot.is_some() { 1. } else { 0. }, brightness, 0., 0.],
            });
        };
        if scene.river {
            quad(
                [0., h as f32 * 0.62, w as f32, 1.],
                [0.16, 0.19, 0.22, 1.],
                None,
                1.,
            );
        }
        for card in scene
            .cards
            .iter()
            .filter(|c| !c.selected)
            .chain(scene.cards.iter().filter(|c| c.selected))
        {
            let [x, y, cw, ch] = card.rect;
            let slot = card
                .thumbnail
                .as_ref()
                .and_then(|(path, _)| self.slots.get(path))
                .copied();
            let brightness = if card.rejected { 0.24 } else { 1. };
            let copies = if card.stacked { card.count.min(7) } else { 1 };
            for i in (1..copies).rev() {
                let offset = i as f32 * 6.;
                quad(
                    [x - offset * 0.45, y - offset, cw, ch],
                    [0.25, 0.27, 0.29, 1.],
                    None,
                    1.,
                );
                quad(
                    [x - offset * 0.45 + 1., y - offset + 1., cw - 2., ch - 2.],
                    card.tint,
                    slot,
                    brightness * 0.83,
                );
            }
            let border = if card.selected {
                [0.88, 0.70, 0.36, 1.]
            } else {
                [0.20, 0.23, 0.27, 1.]
            };
            quad(card.rect, border, None, 1.);
            quad(
                [x + 1., y + 1., cw - 2., ch - 2.],
                card.tint,
                slot,
                brightness,
            );
        }
        let d = &self.gpu.device;
        let q = &self.gpu.queue;
        let texture = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("Library stage"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let data = if quads.is_empty() {
            vec![Quad {
                rect: [0.; 4],
                uv: [0.; 4],
                colour: [0.; 4],
                sample: [0.; 4],
            }]
        } else {
            quads
        };
        let buffer = d.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&data),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let timestamps = d.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let encoder_timestamps = timestamps
            && d.features()
                .contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);
        let query_count = if encoder_timestamps && readback { 3 } else { 2 };
        let query_bytes = u64::from(query_count) * 8;
        let query = timestamps.then(|| {
            d.create_query_set(&wgpu::QuerySetDescriptor {
                label: None,
                ty: wgpu::QueryType::Timestamp,
                count: query_count,
            })
        });
        let resolve = timestamps.then(|| {
            d.checked_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: query_bytes,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            })
        });
        let stride = (w * 4).div_ceil(256) * 256;
        let bytes = if readback { u64::from(stride) * u64::from(h) } else { 0 };
        let out = (readback || timestamps).then(|| {
            d.checked_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: bytes + query_bytes,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        });
        let mut encoder = d.create_command_encoder(&Default::default());
        if encoder_timestamps {
            encoder.write_timestamp(query.as_ref().unwrap(), 0);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 13. / 255.,
                            g: 15. / 255.,
                            b: 18. / 255.,
                            a: 1.,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: query
                    .as_ref()
                    .filter(|_| !encoder_timestamps)
                    .map(|query_set| wgpu::RenderPassTimestampWrites {
                        query_set,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..data.len() as u32);
        }
        if encoder_timestamps {
            encoder.write_timestamp(query.as_ref().unwrap(), 1);
        }
        if let Some(out) = &out {
            if readback {
                encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: out,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(stride),
                        rows_per_image: Some(h),
                    },
                },
                texture.size(),
                );
            }
            if let (Some(query), Some(resolve)) = (&query, &resolve) {
                if encoder_timestamps && readback {
                    encoder.write_timestamp(query, 2);
                }
                encoder.resolve_query_set(query, 0..query_count, resolve, 0);
                encoder.copy_buffer_to_buffer(resolve, 0, out, bytes, query_bytes);
            }
        }
        self.gpu.check()?;
        let submission = q.submit([encoder.finish()]);
        let mut gpu_ms = None;
        let mut gpu_readback_ms = None;
        let pixels = if let Some(out) = out {
            let (tx, rx) = mpsc::channel();
            out.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            d.poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(5)),
            })
            .map_err(|e| e.to_string())?;
            rx.recv()
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
            let mapped = out
                .slice(..)
                .get_mapped_range()
                .map_err(|e| e.to_string())?;
            if timestamps {
                let t = bytemuck::cast_slice::<u8, u64>(&mapped[bytes as usize..]);
                let period = f64::from(q.get_timestamp_period());
                if !(period.is_finite() && period > 0.) || t[1] < t[0] {
                    return Err(format!("Invalid GPU timestamps: {t:?}, period {period}"));
                }
                gpu_ms = Some((t[1] - t[0]) as f64 * period / 1e6);
                if encoder_timestamps && readback {
                    if t[2] < t[1] {
                        return Err(format!("Invalid GPU readback timestamps: {t:?}"));
                    }
                    gpu_readback_ms = Some((t[2] - t[0]) as f64 * period / 1e6);
                }
            }
            if readback {
                let mut pixels = Vec::with_capacity((w * h * 4) as usize);
                for row in mapped[..bytes as usize].chunks_exact(stride as usize) {
                    pixels.extend_from_slice(&row[..(w * 4) as usize]);
                }
                Pixels::Rgba(pixels, size)
            } else {
                Pixels::Texture(texture)
            }
        } else {
            d.poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(5)),
            })
            .map_err(|e| e.to_string())?;
            Pixels::Texture(texture)
        };
        self.gpu.check()?;
        Ok(Frame {
            generation: scene.generation,
            pixels,
            gpu_ms,
            gpu_readback_ms,
            cards: scene.cards.len(),
            instances: data.len(),
            size,
            elapsed: scene.started.elapsed(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_offscreen_viewport() {
        let _quiet = crate::heavy_test();
        let mut renderer = Renderer::new(open_device().unwrap().2);
        let frame = renderer
            .render(
                &Scene {
                    size: [128, 96],
                    cards: vec![Card {
                        rect: [12., 12., 64., 48.],
                        tint: [0.8, 0.3, 0.2, 1.],
                        thumbnail: None,
                        count: 4,
                        stacked: true,
                        selected: true,
                        rejected: false,
                    }],
                    river: true,
                    generation: 1,
                    started: Instant::now(),
                },
                true,
            )
            .unwrap();
        eprintln!(
            "small GPU {:?}, end to end {:?}",
            frame.gpu_ms, frame.elapsed
        );
        let Pixels::Rgba(bytes, _) = frame.pixels else {
            panic!("expected readback")
        };
        assert!(bytes.chunks_exact(4).any(|p| p[0] > 150));
        // Verify the very same offscreen renderer's texture can be imported
        // by Slint's wgpu 30 API, without opening a surface or OS window.
        let frame = renderer
            .render(
                &Scene {
                    size: [128, 96],
                    cards: vec![],
                    river: true,
                    generation: 2,
                    started: Instant::now(),
                },
                false,
            )
            .unwrap();
        let Pixels::Texture(texture) = frame.pixels else {
            panic!("expected GPU texture")
        };
        let image = slint::Image::try_from(texture).unwrap();
        assert_eq!(image.size().width, 128);
        assert_eq!(image.size().height, 96);
    }
}
