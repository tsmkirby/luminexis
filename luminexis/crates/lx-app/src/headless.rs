//! Offscreen mode: the whole window is rendered by Slint's software renderer
//! into a memory buffer. No OS window is ever created.

use crate::controller::Controller;
use crate::menu_input::AltTap;
use crate::worker::RenderPath;
use crate::{default_paths, data_dir, MainWindow};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PhysicalSize};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Row index of Exposure (position in lx_semantic::ALL).
pub const EXPO: usize = 2;
pub const W: u32 = 1920;
pub const H: u32 = 1080;

fn bench_scale() -> f32 {
    std::env::var("LX_BENCH_SCALE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0).max(0.5)
}

fn bench_logical() -> (u32, u32) {
    let width = std::env::var("LX_BENCH_W").ok().and_then(|v| v.parse().ok()).unwrap_or(W);
    let height = std::env::var("LX_BENCH_H").ok().and_then(|v| v.parse().ok()).unwrap_or(H);
    (width.max(32), height.max(32))
}

fn bench_window() -> (u32, u32) {
    let (width, height) = bench_logical();
    let scale = bench_scale();
    (
        ((width as f32) * scale).round().max(32.0) as u32,
        ((height as f32) * scale).round().max(32.0) as u32,
    )
}

fn apply_bench_scale(ui: &MainWindow) {
    let scale = bench_scale();
    if (scale - 1.0).abs() > f32::EPSILON {
        ui.window().dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
        ui.set_device_scale(scale);
    }
}

struct HeadlessPlatform {
    window: Rc<MinimalSoftwareWindow>,
    start: Instant,
}

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }
}

pub struct Headless {
    pub ui: MainWindow,
    pub ctrl: Rc<Controller>,
    window: Rc<MinimalSoftwareWindow>,
    buf: Vec<slint::Rgb8Pixel>,
    size: (u32, u32),
    menu_alt: RefCell<AltTap<slint::SharedString, PointerEventButton>>,
}

// Slint retains a shown component. Its callbacks own the controller, so
// release that reference before dropping our handles to let Worker::drop
// join the renderer and shut down darktable before the test process exits.
impl Drop for Headless {
    fn drop(&mut self) {
        let _ = self.ui.hide();
    }
}

impl Headless {
    /// Must be called once per process, on the thread that will drive the UI.
    pub fn new() -> Result<Self, String> {
        let (logical_w, logical_h) = bench_logical();
        let mut headless = Self::new_at(logical_w, logical_h)?;
        apply_bench_scale(&headless.ui);
        let (width, height) = bench_window();
        if (width, height) != (logical_w, logical_h) {
            headless.resize(width, height);
        }
        Ok(headless)
    }

    pub fn new_at(width: u32, height: u32) -> Result<Self, String> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(HeadlessPlatform { window: window.clone(), start: Instant::now() }))
            .map_err(|e| format!("set_platform: {e}"))?;
        let paths = default_paths();
        let worker = crate::worker::Worker::spawn_offscreen(paths.clone());
        worker.prepare_grade();
        let ui = MainWindow::new().map_err(|e| e.to_string())?;
        window.set_size(PhysicalSize::new(width, height));
        ui.show().map_err(|e| e.to_string())?;
        let log = data_dir().join("latency.log");
        let ctrl = Controller::new_offscreen(&ui, paths, worker, Some(log));
        ui.invoke_focus_keys();
        let buf = vec![slint::Rgb8Pixel::default(); (width * height) as usize];
        Ok(Self { ui, ctrl, window, buf, size: (width, height), menu_alt: RefCell::new(AltTap::new()) })
    }

    pub fn load_and_wait(&mut self, raw: &Path, timeout: Duration) -> Result<(), String> {
        self.ctrl.load(raw);
        self.wait(timeout, |h| !h.ctrl.loading_photo()
            && (h.ctrl.is_loaded() || h.ui.get_render_state() == "Error"))?;
        if self.ui.get_render_state() == "Error" {
            return Err(format!("loading {}: {}", raw.display(), self.ui.get_message()));
        }
        Ok(())
    }

    /// Pump worker messages until `done` is true.
    pub fn wait(&mut self, timeout: Duration, done: impl Fn(&Self) -> bool) -> Result<(), String> {
        let t = Instant::now();
        loop {
            self.ctrl.pump();
            if done(self) {
                return Ok(());
            }
            if t.elapsed() > timeout {
                return Err(format!("timed out after {timeout:?} waiting for the engine ({}: {}; {})",
                    self.ui.get_render_state(), self.ui.get_message(), self.ctrl.settle_debug()));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.window.set_size(PhysicalSize::new(width, height));
        self.size = (width, height);
        self.buf.resize((width * height) as usize, slint::Rgb8Pixel::default());
        slint::platform::update_timers_and_animations();
        self.ctrl.pump();
    }

    /// Render the full window into RGB8 bytes.
    pub fn render(&mut self) -> Vec<u8> {
        self.repaint();
        let mut out = Vec::with_capacity(self.buf.len() * 3);
        for p in &self.buf {
            out.extend_from_slice(&[p.r, p.g, p.b]);
        }
        out
    }

    /// Present into the headless window's existing buffer without exporting it.
    pub fn repaint(&mut self) {
        slint::platform::update_timers_and_animations();
        self.ui.window().request_redraw();
        let (w, buf) = (self.size.0 as usize, &mut self.buf);
        self.window.draw_if_needed(|r| {
            r.render(buf, w);
        });
    }

    pub fn key(&self, text: &str, down: bool) {
        let t: slint::SharedString = text.into();
        self.dispatch_input(if down {
            WindowEvent::KeyPressed { text: t }
        } else {
            WindowEvent::KeyReleased { text: t }
        });
    }
}

/// GPU offscreen presentation harness. The engine, Library and Slint share
/// the same device and the final window is rendered into a texture.
pub struct GpuHeadless {
    pub ui: MainWindow,
    pub ctrl: Rc<Controller>,
    pub core: lx_pipe::gpu::Core,
    window: Rc<GpuWindow>,
    software: RefCell<crate::software_present::SoftwarePaint>,
    output: slint::wgpu_30::wgpu::Texture,
    menu_alt: RefCell<AltTap<slint::SharedString, PointerEventButton>>,
}

/// CPU time spent preparing/submitting the Slint frame and the additional
/// completion wait imposed by the offscreen benchmark. No pixels are captured.
#[derive(Debug)]
pub struct GpuPaintTiming {
    pub timers: Duration,
    pub layout_probe: Duration,
    pub render_and_submit: Duration,
    pub completion_wait: Duration,
}

struct GpuWindow {
    window: slint::Window,
    renderer: slint::platform::femtovg_renderer::FemtoVGWGPURenderer,
    size: Cell<(u32, u32)>,
}
impl WindowAdapter for GpuWindow {
    fn window(&self) -> &slint::Window { &self.window }
    fn size(&self) -> PhysicalSize {
        let (width, height) = self.size.get();
        PhysicalSize::new(width, height)
    }
    fn renderer(&self) -> &dyn slint::platform::Renderer { &self.renderer }
}
struct GpuPlatform(Rc<GpuWindow>);
impl Platform for GpuPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}
impl Drop for GpuHeadless {
    fn drop(&mut self) {
        let _ = self.ui.hide();
    }
}

impl GpuHeadless {
    /// Drive slideshow playback with a deterministic offscreen clock.
    pub fn set_slideshow_time(&self, time: Duration) {
        self.ctrl.slideshow_mock_time(time);
    }

    /// Explicit benchmark harness. Like Headless, this creates no OS window.
    pub fn new() -> Result<Self, String> {
        use slint::platform::femtovg_renderer::FemtoVGWGPURenderer;
        use slint::wgpu_30::wgpu;
        let paths = default_paths();
        let (instance, core) = crate::library_viewport::offscreen_core()?;
        let worker = crate::worker::Worker::spawn_offscreen(paths.clone());
        let renderer = FemtoVGWGPURenderer::new(instance, (*core.device).clone(), (*core.queue).clone())
            .map_err(|e| e.to_string())?;
        let (logical_w, logical_h) = bench_logical();
        let (bench_w, bench_h) = bench_window();
        let window = Rc::new_cyclic(|weak| GpuWindow {
            window: slint::Window::new(weak.clone() as _), renderer,
            size: Cell::new((logical_w, logical_h)),
        });
        slint::platform::set_platform(Box::new(GpuPlatform(window.clone()))).map_err(|e| e.to_string())?;
        let ui = MainWindow::new().map_err(|e| e.to_string())?;
        ui.show().map_err(|e| e.to_string())?;
        ui.window().set_size(slint::PhysicalSize::new(logical_w, logical_h));
        apply_bench_scale(&ui);
        worker.prepare_grade();
        let ctrl = Controller::new_offscreen(&ui, paths, worker, Some(data_dir().join("gpu-latency.log")));
        ui.invoke_focus_keys();
        ui.window().set_size(slint::PhysicalSize::new(bench_w, bench_h));
        window.size.set((bench_w, bench_h));
        let output = core.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen Slint presentation"),
            size: wgpu::Extent3d { width: bench_w, height: bench_h, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        Ok(Self { ui, ctrl, core, window, output, software: Default::default(), menu_alt: RefCell::new(AltTap::new()) })
    }

    pub fn load_and_wait(&self, raw: &Path, timeout: Duration) -> Result<(), String> {
        self.ctrl.load(raw);
        self.wait(timeout, |h| !h.ctrl.loading_photo()
            && (h.ctrl.is_loaded() || h.ui.get_render_state() == "Error"))?;
        if self.ui.get_render_state() == "Error" {
            return Err(format!("loading {}: {}", raw.display(), self.ui.get_message()));
        }
        Ok(())
    }

    pub fn wait(&self, timeout: Duration, done: impl Fn(&Self) -> bool) -> Result<(), String> {
        let start = Instant::now();
        loop {
            self.ctrl.pump();
            crate::library_viewport::check_shared_device()?;
            if done(self) { return Ok(()); }
            if start.elapsed() >= timeout {
                return Err(format!("timed out after {timeout:?} waiting for GPU frame ({}: {}; {})",
                    self.ui.get_render_state(), self.ui.get_message(), self.ctrl.settle_debug()));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub fn repaint(&self) -> Result<(), String> {
        self.repaint_timed().map(|_| ())
    }

    pub fn repaint_timed(&self) -> Result<GpuPaintTiming, String> {
        self.repaint_timed_with_layout(|| {})
    }

    /// Evaluate the caller's layout probes after animation ticks and before
    /// rendering. Any remaining lazy Slint layout work is part of render/submit.
    pub fn repaint_timed_with_layout(&self, probe: impl FnOnce()) -> Result<GpuPaintTiming, String> {
        let start = Instant::now();
        slint::platform::update_timers_and_animations();
        let timers = start.elapsed();
        let start = Instant::now();
        probe();
        let layout_probe = start.elapsed();
        let start = Instant::now();
        let mut completion_wait = Duration::ZERO;
        if !crate::software_present::lost() {
            // The patched FemtoVG renderer catches a lost-device panic and
            // returns. Poll afterwards so this frame can fall through to CPU.
            let painted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.window.renderer.render_to_texture(&self.output)
            }));
            let lost_now = crate::library_viewport::poll_shared_device().is_err();
            match painted {
                Ok(Ok(())) if !lost_now => {
                    let wait = Instant::now();
                    self.core.wait();
                    completion_wait = wait.elapsed();
                }
                Ok(Err(error)) if !lost_now => return Err(error.to_string()),
                Ok(_) => {}
                Err(payload) if lost_now || crate::software_present::lost() => {
                    let _ = payload;
                }
                Err(payload) => std::panic::resume_unwind(payload),
            }
        }
        if crate::library_viewport::check_shared_device().is_err()
            || crate::software_present::lost()
        {
            let (w, h) = self.window.size.get();
            self.software.borrow_mut().draw(&self.ui, w as usize, h as usize);
        }
        let render_and_submit = start.elapsed().saturating_sub(completion_wait);
        Ok(GpuPaintTiming { timers, layout_probe, render_and_submit, completion_wait })
    }
}

/// Capture only the offscreen final Slint texture. Normal loupe presentation
/// never uses this readback.
impl GpuHeadless {
    pub fn screenshot(&self, path: &Path) -> Result<(), String> {
        write_png(path, &self.capture_rgb()?)
    }

    /// Capture a completed frame so callers can save it without repainting.
    pub fn capture_rgb(&self) -> Result<Vec<u8>, String> {
        self.repaint()?;
        if crate::library_viewport::check_shared_device().is_err() {
            return Ok(self.software.borrow().pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect());
        }
        let rgba = crate::loupe::readback(&self.core, &self.output)?;
        Ok(rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect())
    }

    pub fn dispatch_input(&self, event: WindowEvent) {
        dispatch_input(&self.ui, &self.menu_alt, event);
    }
}

/// Deterministic masks shared by the offscreen drag and window parity tests.
pub(crate) fn zoom_mask(edit: &str) -> Option<lx_semantic::masks::Layer> {
    use lx_semantic::masks::{AiKind, Component, Layer, Raster, Source};
    let mut layer = Layer::new(1);
    layer.adjustments.exposure = 0.5;
    let source = match edit {
        "ai" => Source::Ai {
            kind: AiKind::Subject, depth: Default::default(),
            map: Raster { width: 1024, height: 768,
                values: (0..1024*768).map(|i| ((i % 1024 + i / 1024) * 37) as u16).collect() },
        },
        "path" => Source::Path {
            points: vec![[0.1, 0.2], [0.8, 0.1], [0.9, 0.8], [0.3, 0.9]], feather: 0.04,
        },
        "range" => Source::Parametric { channel: 0, points: [0.1, 0.3, 0.6, 0.8] },
        "refine" | "local-sharpen" | "radial" => {
            if edit == "refine" { layer.refine = 1.; }
            else if edit == "local-sharpen" { layer.adjustments.sharpening = 50.; }
            Source::Geometry { shape: lx_mask::Shape::Radial {
                center: [0.5; 2], radius: [0.32, 0.25], angle: 0.3, feather: 0.5,
            }}
        }
        _ => return None,
    };
    layer.components.push(Component::new(source));
    Some(layer)
}

/// Global slider or blue Mixer luminance drags, from input to painted frame.
pub fn run_zoom_drag_bench(raw: &Path) -> Result<String, String> {
    use crate::controller::control_index;
    use lx_semantic::ControlId;
    let h = GpuHeadless::new()?;
    h.ui.set_reduce_motion(true);
    let timeout = Duration::from_secs(120);
    h.load_and_wait(raw, timeout)?;
    h.repaint()?;
    // `LX_ZOOM_PROFILE`, `LX_ZOOM_LENS_PROFILE` and `LX_ZOOM_LOOK` name a .dcp, a .lcp and an .xmp or .cube file.
    // They go through the library's own store. Needs LX_LIBRARY_STORE.
    let put = |name: &str, kind| -> Result<Option<[u8; 32]>, String> {
        let Some(path) = std::env::var_os(name) else { return Ok(None) };
        let root = std::env::var_os("LX_LIBRARY_STORE").ok_or("profiles need LX_LIBRARY_STORE")?;
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        lx_profiles::ProfileStore::open(Path::new(&root).join("profiles"))
            .and_then(|store| store.put(kind, &bytes)).map_err(|e| e.to_string())?;
        Ok(Some(if matches!(kind, lx_profiles::ProfileKind::CameraDcp | lx_profiles::ProfileKind::LensLcp) {
            lx_profiles::hash_bytes(&bytes)
        } else {
            lx_profiles::look_hash(&bytes)
        }))
    };
    let camera = put("LX_ZOOM_PROFILE", lx_profiles::ProfileKind::CameraDcp)?;
    let lens = put("LX_ZOOM_LENS_PROFILE", lx_profiles::ProfileKind::LensLcp)?;
    let cube = std::env::var("LX_ZOOM_LOOK").is_ok_and(|path| path.to_ascii_lowercase().ends_with(".cube"));
    let kind = if cube { lx_profiles::ProfileKind::Cube } else { lx_profiles::ProfileKind::LookXmp };
    let look = put("LX_ZOOM_LOOK", kind)?.map(|hash| lx_semantic::LookEdit { hash, cube, amount: None, base: None });
    if camera.is_some() || lens.is_some() || look.is_some() {
        h.ctrl.set_bench_profiles(camera, lens, look);
        h.wait(timeout, |h| h.ctrl.settled())?;
    }
    let drag = std::env::var("LX_ZOOM_DRAG").unwrap_or_else(|_| "exposure".into());
    let control = match drag.as_str() {
        "mixer" => None,
        "exposure" => Some(ControlId::Exposure),
        "dehaze" => Some(ControlId::Dehaze),
        "clarity" => Some(ControlId::Clarity),
        "structure" => Some(ControlId::Structure),
        "vibrance" => Some(ControlId::Vibrance),
        "saturation" => Some(ControlId::Saturation),
        _ => return Err(format!("unknown LX_ZOOM_DRAG {drag}")),
    }.map(control_index);
    let centre = [h.ui.get_loupe_stage_w() * 0.5, h.ui.get_loupe_stage_h() * 0.5];
    let fit = h.ui.get_fit_scale();
    let mut out = String::new();
    // `LX_ZOOM_EDITS` picks a subset. `a+b` sets both, for example `crop+clarity`.
    let chosen = std::env::var("LX_ZOOM_EDITS").unwrap_or_else(|_| "plain mixer clarity mask".into());
    let mut extra = false;
    for edit in chosen.split_whitespace() {
        let has = |name: &str| edit.split('+').any(|part| part == name);
        let enabled = crate::controller::BENCH_EDITS.iter().any(|name| has(name));
        if extra || enabled {
            h.ctrl.set_bench_memory_edit(edit);
            h.wait(timeout, |h| h.ctrl.settled())?;
        }
        extra = enabled;
        if !h.ctrl.state().mask_layers.is_empty() {
            h.ctrl.set_bench_masks(Vec::new());
            h.wait(timeout, |h| h.ctrl.settled())?;
        }
        if let Some(layer) = edit.split('+').find_map(zoom_mask) {
            h.ctrl.set_bench_masks(vec![layer]);
            h.wait(timeout, |h| h.ctrl.settled())?;
            if !crate::masks::active(&h.ctrl.state().mask_layers) {
                return Err(format!("inactive {edit} mask"));
            }
        }
        let blue = lx_semantic::mixer::index(lx_semantic::mixer::MixerId::new(
            lx_semantic::mixer::Band::Blue, lx_semantic::mixer::MixerChannel::Lum));
        h.ctrl.mixer_commit(blue, if has("mixer") { -20.0 } else { 0.0 });
        h.wait(timeout, |h| h.ctrl.settled())?;
        // "presence" sets all four. "trio" leaves Structure off.
        for (id, name) in [(ControlId::Texture, "texture"), (ControlId::Clarity, "clarity"), (ControlId::Structure, "structure"), (ControlId::Dehaze, "dehaze")] {
            let enabled = has(name) || has("presence") || (has("trio") && name != "structure");
            h.ctrl.control_commit(control_index(id), if enabled { 30.0 } else { 0.0 });
        }
        h.wait(timeout, |h| h.ctrl.settled())?;
        if edit == "mask" {
            h.ui.invoke_zoom_to(0.0, centre[0], centre[1]);
            h.ui.invoke_mask_action("new".into(), 0);
            h.ui.invoke_mask_action("add".into(), 1);
            for (phase, at) in [(0, 0.44), (1, 0.67), (2, 0.67)] { h.ui.invoke_mask_pointer(phase, at, at); }
            h.ui.invoke_mask_value("exposure".into(), 0.5, true);
            h.wait(timeout, |h| h.ctrl.settled())?;
            if !crate::masks::active(&h.ctrl.state().mask_layers) { return Err("no active mask in the zoomed drag".into()); }
        }
        for (label, zoom) in [("fit", fit), ("1.2x-fit", fit * 1.2), ("2x-fit", fit * 2.0), ("100%", 1.0)] {
            h.ui.invoke_zoom_to(if label == "fit" { 0.0 } else { zoom }, centre[0], centre[1]);
            let ready = |h: &GpuHeadless| h.ctrl.settled() && (!h.ui.get_zoomed() || h.ui.get_zoom_ready());
            h.repaint()?;
            h.wait(timeout, ready)?;
            let mut steps = Vec::new();
            let trace = std::env::var_os("LX_PIPE_MEMORY").is_some();
            let count = std::env::var("LX_ZOOM_STEPS").ok().and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(9).max(2);
            for i in 0..count {
                if trace { eprintln!("lx-step {edit} {label} {i}"); }
                let start = Instant::now();
                let value = if drag == "exposure" { 0.1 + 0.05 * f64::from(i % 9) } else { 31. + f64::from(i % 9) };
                if let Some(control) = control {
                    h.ctrl.control_live(control, value);
                } else {
                    h.ctrl.mixer_live(blue, -value);
                }
                h.wait(timeout, ready)?;
                h.repaint()?;
                if i > 0 { steps.push(start.elapsed().as_secs_f64() * 1e3); }
            }
            if trace { eprintln!("lx-step end"); }
            let restore = if drag != "exposure" && (has(&drag) || has("presence")
                || (has("trio") && matches!(drag.as_str(), "texture" | "clarity" | "dehaze"))) { 30. } else { 0. };
            if let Some(control) = control {
                h.ctrl.control_commit(control, restore);
            } else {
                h.ctrl.mixer_commit(blue, if has("mixer") { -20.0 } else { 0.0 });
            }
            h.wait(timeout, ready)?;
            out.push_str(&format!("zoom-drag {edit} {label} zoomed={} {} drag={drag}\n", h.ui.get_zoomed(), stats(&steps)));
        }
    }
    Ok(out)
}

/// Measure complete offscreen UI presentation with a resident full-size photo.
pub fn run_zoom_bench(raw: &Path, shots: Option<&Path>) -> Result<String, String> {
    use slint::platform::PointerEventButton;
    let h = GpuHeadless::new()?;
    h.ui.set_reduce_motion(true);
    let timeout = Duration::from_secs(180);
    h.load_and_wait(raw, timeout)?;
    h.repaint()?;
    let pos = slint::LogicalPosition::new(h.ui.get_stage_left() + h.ui.get_loupe_stage_w() * 0.45,
        h.ui.get_stage_top() + h.ui.get_loupe_stage_h() * 0.45);
    let stage = [pos.x - h.ui.get_stage_left(), pos.y - h.ui.get_stage_top()];
    h.ui.window().dispatch_event(WindowEvent::PointerMoved { position: pos });
    let start = Instant::now();
    h.ui.invoke_zoom_to(1., stage[0], stage[1]);
    h.wait(timeout, |h| h.ui.get_zoom_ready())?;
    h.repaint()?;
    let first = start.elapsed().as_secs_f64() * 1000.;
    if let Some(dir) = shots {
        for (name, zoom) in [("100", 1.), ("400", 4.), ("mid", (1. + h.ui.get_fit_scale()) / 2.)] {
            h.ui.invoke_zoom_to(zoom, stage[0], stage[1]);
            h.wait(timeout, |h| h.ui.get_zoom_ready())?;
            h.screenshot(&dir.join(format!("zoom-{name}.png")))?;
        }
    }
    h.ui.invoke_zoom_to(1., stage[0], stage[1]);
    h.repaint()?;
    let mut wheel_reports = Vec::new();
    for (label, zoom) in [("100%", 1.), ("near Fit", h.ui.get_fit_scale() * 1.2)] {
        h.ui.invoke_zoom_to(zoom, stage[0], stage[1]);
        h.repaint()?;
        let mut wheel = Vec::new();
        for i in 0..60 {
            let old_zoom = h.ui.get_actual_zoom();
            let start = Instant::now();
            h.ui.window().dispatch_event(WindowEvent::PointerScrolled { position: pos, delta_x: 0., delta_y: if i % 2 == 0 { 60. } else { -60. } });
            h.wait(timeout, |h| h.ui.get_zoom_ready())?;
            h.repaint()?;
            wheel.push(start.elapsed().as_secs_f64() * 1000.);
            if h.ui.get_actual_zoom() == old_zoom || !h.ui.get_zoom_ready() { return Err(format!("wheel step {i} at {label} did not present a changed zoom")); }
        }
        wheel_reports.push(format!("{label}: {}", stats(&wheel)));
    }
    h.ui.invoke_zoom_to(1., stage[0], stage[1]);
    h.wait(timeout, |h| h.ui.get_zoom_ready() && (h.ui.get_actual_zoom() - 1.).abs() < 1e-5)?;
    h.repaint()?;
    h.ui.window().dispatch_event(WindowEvent::KeyPressed { text: " ".into() });
    h.ui.window().dispatch_event(WindowEvent::PointerPressed { position: pos, button: PointerEventButton::Left });
    let mut pan = Vec::new();
    for i in 0..60 {
        let old_x = h.ui.get_photo_x();
        let start = Instant::now();
        h.ui.window().dispatch_event(WindowEvent::PointerMoved { position: slint::LogicalPosition::new(pos.x + if i % 2 == 0 { 8. } else { 0. }, pos.y) });
        h.wait(timeout, |h| h.ui.get_zoom_ready())?;
        h.repaint()?;
        pan.push(start.elapsed().as_secs_f64() * 1000.);
        if h.ui.get_photo_x() == old_x || !h.ui.get_zoom_ready() { return Err(format!("pan step {i} did not present a changed position")); }
    }
    h.ui.window().dispatch_event(WindowEvent::PointerReleased { position: pos, button: PointerEventButton::Left });
    h.ui.window().dispatch_event(WindowEvent::KeyReleased { text: " ".into() });
    h.ui.invoke_zoom_to(1., stage[0], stage[1]);
    h.wait(timeout, |h| h.ui.get_zoom_ready())?;
    let edit = Instant::now();
    h.ctrl.control_live(EXPO, 0.35);
    h.wait(timeout, |h| h.ui.get_zoom_ready() && h.ctrl.settled())?;
    h.repaint()?;
    let zoomed_edit = edit.elapsed().as_secs_f64() * 1000.;
    Ok(format!("{} {}x{} first 100% {:.2} ms; zoomed exposure {:.2} ms; wheel to presented (n=60): {}; pan at 100% to presented (n=60): {}\n", raw.display(), h.ui.get_detail_width(), h.ui.get_detail_height(), first, zoomed_edit, wheel_reports.join("; "), stats(&pan)))
}

pub fn run_loupe_bench(raw: &Path, shots: Option<&Path>) -> Result<String, String> {
    let h = GpuHeadless::new()?;
    h.ui.set_reduce_motion(true);
    h.load_and_wait(raw, Duration::from_secs(180))?;
    h.repaint()?;
    let x = h.ui.get_photo_x();
    let y = h.ui.get_photo_y();
    let w = h.ui.get_photo_w();
    let height = h.ui.get_photo_h();
    let pointer = |u: f32, v: f32| h.ui.window().dispatch_event(WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(x + w * u, y + height * v),
    });
    let key = |down| h.ui.window().dispatch_event(if down {
        WindowEvent::KeyPressed { text: "z".into() }
    } else { WindowEvent::KeyReleased { text: "z".into() } });
    pointer(0.48, 0.45);
    let start = Instant::now();
    key(true);
    h.wait(Duration::from_secs(180), |h| h.ui.get_loupe_ready())?;
    h.repaint()?;
    let first = start.elapsed().as_secs_f64() * 1000.;
    let mut samples = Vec::new();
    for i in 0..60 {
        let t = Instant::now();
        pointer(0.32 + (i % 30) as f32 * 0.01, 0.4 + (i % 5) as f32 * 0.025);
        h.wait(Duration::from_secs(180), |h| h.ui.get_loupe_ready())?;
        h.repaint()?;
        samples.push(t.elapsed().as_secs_f64() * 1000.);
    }
    samples.sort_by(f64::total_cmp);
    if let Some(dir) = shots {
        for (name, u, v) in [("middle", 0.48, 0.45), ("right", 0.98, 0.45), ("corner", 0.98, 0.98)] {
            pointer(u, v);
            h.screenshot(&dir.join(format!("loupe-{name}.png")))?;
        }
    }
    key(false);
    let reopened = Instant::now();
    key(true);
    h.repaint()?;
    if !h.ui.get_loupe_ready() { return Err("Cached full resolution loupe failed to reopen".into()); }
    let warm = reopened.elapsed().as_secs_f64() * 1000.;
    key(false);
    Ok(format!("{} first Z to offscreen presentation {:.2} ms; cached reopen {:.2} ms; pointer to completed offscreen presentation min/p50/p95/max {:.2}/{:.2}/{:.2}/{:.2} ms (n=60)\n",
        raw.display(), first, warm, samples[0], samples[30], samples[56], samples[59]))
}

fn dispatch_input(
    ui: &MainWindow,
    menu_alt: &RefCell<AltTap<slint::SharedString, PointerEventButton>>,
    event: WindowEvent,
) {
        {
            let mut alt = menu_alt.borrow_mut();
            match &event {
                WindowEvent::KeyPressed { text } => {
                    alt.key(ui, text.clone(), true, *text == slint::SharedString::from(Key::Alt));
                }
                WindowEvent::KeyReleased { text } => alt.key(ui, text.clone(), false, false),
                WindowEvent::PointerPressed { button, .. } => alt.pointer(*button, true),
                WindowEvent::PointerReleased { button, .. } => alt.pointer(*button, false),
                WindowEvent::PointerScrolled { .. } => alt.cancel(),
                WindowEvent::WindowActiveChanged(false) => alt.focus_lost(),
                _ => {}
            }
        }
        ui.window().dispatch_event(event);
}

/// Synthetic input for tests (Slint's testing path: events go to the window).
impl Headless {
    fn dispatch_input(&self, event: WindowEvent) {
        dispatch_input(&self.ui, &self.menu_alt, event);
    }

    fn pos(x: f32, y: f32) -> slint::LogicalPosition {
        slint::LogicalPosition::new(x, y)
    }
    pub fn pointer_down(&self, x: f32, y: f32) {
        self.dispatch_input(WindowEvent::PointerPressed {
            position: Self::pos(x, y),
            button: PointerEventButton::Left,
        });
    }
    pub fn pointer_move(&self, x: f32, y: f32) {
        self.dispatch_input(WindowEvent::PointerMoved { position: Self::pos(x, y) });
    }
    pub fn pointer_up(&self, x: f32, y: f32) {
        self.dispatch_input(WindowEvent::PointerReleased {
            position: Self::pos(x, y),
            button: PointerEventButton::Left,
        });
    }
    pub fn scroll(&self, x: f32, y: f32, delta_y: f32) {
        self.dispatch_input(WindowEvent::PointerScrolled { position: Self::pos(x, y), delta_x: 0.0, delta_y });
    }
    pub fn key_special(&self, k: slint::platform::Key, down: bool) {
        let t: slint::SharedString = k.into();
        self.dispatch_input(if down {
            WindowEvent::KeyPressed { text: t }
        } else {
            WindowEvent::KeyReleased { text: t }
        });
    }
    /// (x, y, width) of the Exposure slider track in window coordinates.
    pub fn exposure_slider(&self) -> (f32, f32, f32) {
        (self.ui.get_exposure_slider_x(), self.ui.get_exposure_slider_y(), self.ui.get_exposure_slider_w())
    }
}

pub fn write_png(path: &Path, rgb: &[u8]) -> Result<(), String> {
    write_png_at(path, rgb, (W, H))
}

fn write_png_at(path: &Path, rgb: &[u8], (width, height): (u32, u32)) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    encode_png(std::io::BufWriter::new(f), rgb, (width, height)).map_err(|e| e.to_string())
}

/// Encode an offscreen frame to a caller-owned writer.
pub fn encode_png(
    mut output: impl std::io::Write,
    rgb: &[u8],
    (width, height): (u32, u32),
) -> Result<(), png::EncodingError> {
    let mut enc = png::Encoder::new(&mut output, width, height);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header()?;
    w.write_image_data(rgb)?;
    w.finish()?;
    output.flush()?;
    Ok(())
}

fn suffixed(out: &Path, suffix: &str) -> PathBuf {
    let stem = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "shot".into());
    out.with_file_name(format!("{stem}{suffix}.png"))
}

pub struct Shots {
    pub loaded: PathBuf,
    pub plus_one: PathBuf,
    pub before: PathBuf,
    pub loaded_rgb: Vec<u8>,
    pub plus_one_rgb: Vec<u8>,
    pub before_rgb: Vec<u8>,
}

/// After load; after exposure +1 EV (relative to the loaded value); with `\` held.
pub fn run_screenshots(out: &Path, raw: &Path) -> Result<Shots, String> {
    run_screenshots_with(out, raw, Duration::from_secs(180), Duration::from_secs(60), write_png)
}

/// Use the same capture sequence with caller-supplied deadlines and output.
pub fn run_screenshots_with(
    out: &Path,
    raw: &Path,
    load_timeout: Duration,
    settle_timeout: Duration,
    write: impl Fn(&Path, &[u8]) -> Result<(), String>,
) -> Result<Shots, String> {
    let mut h = Headless::new()?;
    h.load_and_wait(raw, load_timeout)?;
    let loaded_rgb = h.render();
    let loaded = suffixed(out, "");
    write(&loaded, &loaded_rgb)?;

    let target = 1.0;
    h.ctrl.control_live(EXPO, target);
    h.ctrl.control_commit(EXPO, target);
    h.wait(settle_timeout, |h| h.ctrl.settled())?;
    let plus_one_rgb = h.render();
    let plus_one = suffixed(out, "-ev+1");
    write(&plus_one, &plus_one_rgb)?;

    h.key("\\", true);
    let before_rgb = h.render();
    let before = suffixed(out, "-before");
    write(&before, &before_rgb)?;
    h.key("\\", false);
    Ok(Shots { loaded, plus_one, before, loaded_rgb, plus_one_rgb, before_rgb })
}

/// Timing of complete full-fit instruments, including a resize at 2x DPI.
pub fn run_strip_bench(raw: &Path) -> Result<String, String> {
    let timeout = Duration::from_secs(180);
    let mut h = Headless::new()?;
    h.load_and_wait(raw, timeout)?;
    h.wait(timeout, |h| h.ctrl.settled() && h.ctrl.live_instruments_current())?;
    let (w, height) = h.ctrl.last_frame_px();
    let mut report = format!("Measured frame: {w}x{height}\n");
    // The scale event stays inside the minimal software window. Keep the
    // logical geometry constant while doubling its physical pixel dimensions.
    h.ui.window().dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    h.resize(W * 2, H * 2);
    h.wait(timeout, |h| h.ctrl.settled() && h.ctrl.live_instruments_current())?;
    let tone = h.ui.get_tone_density().size();
    let hue = h.ui.get_hue_density().size();
    report.push_str(&format!("2x device plots: {}x{}, {}x{}\n",
        tone.width, tone.height, hue.width, hue.height));
    Ok(report)
}

fn band_point(h: &Headless, tone: bool, index: usize, count: usize) -> (f32, f32) {
    let (x, y, w, height) = if tone {
        (h.ui.get_tone_plot_x(), h.ui.get_tone_plot_y(), h.ui.get_tone_plot_w(), h.ui.get_tone_plot_h())
    } else {
        (h.ui.get_hue_plot_x(), h.ui.get_hue_plot_y(), h.ui.get_hue_plot_w(), h.ui.get_hue_plot_h())
    };
    (x + (index as f32 + 0.5) / count as f32 * w, y + height * 0.5)
}

/// A press reads a 3x3 patch. A lone coloured pixel gives "No colour here".
fn press_finds_colour(frame: &lx_core::ImageF32, at: (u32, u32)) -> bool {
    crate::photo::TouchSample::Three
        .read(at, (frame.w, frame.h), 0.0, |p| {
            let rgb = crate::photo::pixel(frame, p);
            [rgb[0], rgb[1], rgb[2]]
        })
        .colour
        .is_some()
}

fn colour_touch_point(h: &Headless) -> Result<(f32, f32), String> {
    use crate::photo::pixel;
    use lx_semantic::mixer::has_colour;
    let frame = h.ctrl.last_float().ok_or("no frame for colour-touch bench")?;
    let mut pick: Option<(f32, u32, u32)> = None;
    for y in (16..frame.h.saturating_sub(16)).step_by(8) {
        for x in (16..frame.w.saturating_sub(16)).step_by(8) {
            let rgb = pixel(&frame, (x, y));
            if !has_colour(rgb) || !press_finds_colour(&frame, (x, y)) {
                continue;
            }
            let chroma = lx_semantic::mixer::oklab_chroma(rgb);
            if pick.as_ref().map(|(best, _, _)| chroma > *best).unwrap_or(true) {
                pick = Some((chroma, x, y));
            }
        }
    }
    let (_, px, py) = pick.ok_or("no coloured pixel for the colour-touch bench")?;
    Ok((
        h.ui.get_photo_x() + (px as f32 + 0.5) * h.ui.get_photo_w() / frame.w as f32,
        h.ui.get_photo_y() + (py as f32 + 0.5) * h.ui.get_photo_h() / frame.h as f32,
    ))
}

fn pointer_drag_samples(
    h: &mut Headless,
    n: usize,
    press: (f32, f32),
    mut at: impl FnMut(usize) -> (f32, f32),
) -> Result<(Vec<f64>, Vec<f64>, crate::worker::FrameInfo), String> {
    let timeout = Duration::from_secs(60);
    h.pointer_move(press.0, press.1);
    h.pointer_down(press.0, press.1);
    let mut visible = Vec::with_capacity(n);
    let mut redraw = Vec::with_capacity(n);
    let mut last = h.ctrl.last_frame_info();
    for i in 1..=n {
        let (x, y) = at(i);
        let n0 = h.ctrl.live_frame_count();
        let t0 = Instant::now();
        h.pointer_move(x, y);
        h.wait(timeout, |h| h.ctrl.live_frame_count() > n0)?;
        h.repaint();
        visible.push(t0.elapsed().as_secs_f64() * 1e3);
        last = h.ctrl.last_frame_info();
    }
    let (x, y) = at(n);
    h.pointer_up(x, y);
    h.wait(timeout, |h| h.ctrl.settled())?;
    // Strip/plot refresh is measured after release so histogram analysis does
    // not sit between pointer-move samples or delay the commit.
    let t1 = Instant::now();
    h.wait(Duration::from_secs(5), |h| h.ctrl.live_instruments_current())?;
    h.repaint();
    redraw.push(t1.elapsed().as_secs_f64() * 1e3);
    h.ctrl.undo();
    h.wait(timeout, |h| h.ctrl.settled())?;
    Ok((visible, redraw, last))
}

fn row(label: &str, visible: &[f64], redraw: &[f64], info: crate::worker::FrameInfo) -> String {
    format!(
        "{label}\tgpu={}\tpath={}\treadback={}\trender_ms={:.1}\tvisible {}\tstrip_redraw {}",
        info.gpu,
        info.path.label(),
        info.readback_bytes,
        info.render_ms,
        stats(visible),
        stats(redraw),
    )
}

/// Pointer-move to frame-visible latency for sliders, strips and touch edits.
pub fn run_interaction_bench(raw: &Path) -> Result<String, String> {
    use crate::controller::control_index;
    use lx_semantic::ControlId;
    let timeout = Duration::from_secs(180);
    let mut h = Headless::new()?;
    h.load_and_wait(raw, timeout)?;
    h.wait(timeout, |h| h.ctrl.settled() && h.ui.get_instruments_ready())?;
    h.render();
    let px = h.ctrl.last_frame_px();
    let mut report = format!(
        "interaction bench Fit {}x{} window {}x{} engine_gpu_default_offscreen\n",
        px.0, px.1, W, H
    );

    let expo = control_index(ControlId::Exposure);
    let (slider, slider_info) = drag_visible_samples(&mut h, 12, |h, i| {
        h.ctrl.control_live(expo, (i as f64 - 6.0) * 0.05);
    })?;
    h.ctrl.control_commit(expo, 0.0);
    h.wait(timeout, |h| h.ctrl.settled())?;
    report.push_str(&format!(
        "exposure-slider\tgpu={}\tpath={}\treadback={}\trender_ms={:.1}\tvisible {}\n",
        slider_info.gpu, slider_info.path.label(), slider_info.readback_bytes, slider_info.render_ms, stats(&slider)
    ));
    let mixer = lx_semantic::mixer::index(lx_semantic::mixer::MixerId::new(
        lx_semantic::mixer::Band::Blue,
        lx_semantic::mixer::MixerChannel::Lum,
    ));
    let (mixer_s, mixer_info) = drag_visible_samples(&mut h, 12, |h, i| {
        h.ctrl.mixer_live(mixer, (i as f64 - 6.0) * 4.0);
    })?;
    h.ctrl.mixer_commit(mixer, 0.0);
    h.wait(timeout, |h| h.ctrl.settled())?;
    h.ctrl.undo();
    h.wait(timeout, |h| h.ctrl.settled())?;
    report.push_str(&format!(
        "mixer-blue-lum-slider\tgpu={}\tpath={}\treadback={}\trender_ms={:.1}\tvisible {}\n",
        mixer_info.gpu, mixer_info.path.label(), mixer_info.readback_bytes, mixer_info.render_ms, stats(&mixer_s)
    ));

    let (tx, ty) = band_point(&h, true, 2, 5);
    let (tone_v, tone_r, tone_info) = pointer_drag_samples(&mut h, 12, (tx, ty), |i| (tx, ty - 8.0 * i as f32))?;
    report.push_str(&row("tone-strip", &tone_v, &tone_r, tone_info));
    report.push('\n');

    for band in 0..8 {
        let (x, y) = band_point(&h, false, band, 8);
        let (vis, red, info) = pointer_drag_samples(&mut h, 8, (x, y), |i| (x, y - 8.0 * i as f32))?;
        report.push_str(&row(&format!("colour-strip-lum-{band}"), &vis, &red, info));
        report.push('\n');
        let (x, y) = band_point(&h, false, band, 8);
        let (vis, red, info) = pointer_drag_samples(&mut h, 8, (x, y), |i| (x + 8.0 * i as f32, y))?;
        report.push_str(&row(&format!("colour-strip-hue-{band}"), &vis, &red, info));
        report.push('\n');
    }

    h.ui.set_photo_mode(2);
    let photo = h.ctrl.last_float().ok_or("no frame")?;
    let (cx, cy) = (
        h.ui.get_photo_x() + 0.45 * h.ui.get_photo_w(),
        h.ui.get_photo_y() + 0.45 * h.ui.get_photo_h(),
    );
    let _ = photo;
    let (tone_touch_v, tone_touch_r, tone_touch_info) =
        pointer_drag_samples(&mut h, 12, (cx, cy), |i| (cx, cy - 8.0 * i as f32))?;
    report.push_str(&row("tone-touch", &tone_touch_v, &tone_touch_r, tone_touch_info));
    report.push('\n');

    h.ui.set_photo_mode(3);
    let (sx, sy) = colour_touch_point(&h)?;
    let (col_touch_v, col_touch_r, col_touch_info) =
        pointer_drag_samples(&mut h, 12, (sx, sy), |i| (sx + 8.0 * i as f32, sy))?;
    report.push_str(&row("colour-touch", &col_touch_v, &col_touch_r, col_touch_info));
    report.push('\n');
    h.ui.set_photo_mode(0);
    Ok(report)
}

/// Capture the accepted shell at three sizes plus the two requested interactions.
pub fn run_v2_screenshots(dir: &Path, raw: &Path) -> Result<String, String> {
    use crate::photo::{TouchSample, pixel};
    use slint::{Model, platform::Key};

    if std::env::var_os("LX_FIT_PX").is_some() {
        return Err("clear LX_FIT_PX so the screenshot renders use the viewport Fit".into());
    }
    let timeout = Duration::from_secs(180);
    let mut h = Headless::new_at(W, H)?;
    h.load_and_wait(raw, timeout)?;
    h.ctrl.control_commit(EXPO, 0.35);
    h.wait(timeout, |h| h.ctrl.settled())?;
    h.ctrl.control_commit(crate::controller::control_index(lx_semantic::ControlId::Shadows), 12.0);
    h.wait(timeout, |h| h.ctrl.settled())?;
    h.ui.invoke_river_pin();
    h.ui.invoke_undo();
    h.wait(timeout, |h| h.ctrl.settled())?;
    h.ctrl.control_commit(crate::controller::control_index(lx_semantic::ControlId::Vibrance), 12.0);
    h.wait(timeout, |h| h.ctrl.settled())?;
    h.ui.invoke_river_pin();

    let mut report = String::new();
    for (w, height, expect_wide) in [(W, H, false), (2560, 1080, true), (3440, 1440, true)] {
        h.resize(w, height);
        h.wait(timeout, |h| h.ctrl.settled() && h.ctrl.live_instruments_current())?;
        let rgb = h.render();
        let (pw, ph) = (h.ui.get_photo_w(), h.ui.get_photo_h());
        let (fw, fh) = h.ctrl.last_frame_px();
        if h.ui.get_wide() != expect_wide || (pw - fw as f32).abs() > 2.0 || (ph - fh as f32).abs() > 2.0 {
            return Err(format!("unexpected layout/Fit at {w}x{height}: display {pw:.1}x{ph:.1}, frame {fw}x{fh}"));
        }
        let photo_percent = 100.0 * pw * ph / (w * height) as f32;
        report.push_str(&format!("{w}x{height}: photo {pw:.1}x{ph:.1} ({photo_percent:.2}%), render {fw}x{fh}\n"));
        write_png_at(&dir.join(format!("p5-05-{w}x{height}.png")), &rgb, h.size)?;
    }

    h.resize(W, H);
    h.wait(timeout, |h| h.ctrl.settled())?;
    h.ui.invoke_focus_keys();
    h.key_special(slint::platform::Key::Shift, true);
    h.key("R", true); h.key("R", false);
    h.key_special(slint::platform::Key::Shift, false);
    h.wait(timeout, |h| h.ctrl.compare_hashes().iter().all(Option::is_some))?;
    let fit = h.ctrl.last_frame_px();
    if h.ui.get_compare_tiles().iter().any(|tile| {
        let size = tile.image.size();
        (size.width, size.height) != fit
    }) {
        return Err("Compare renders differ from the main Fit size".into());
    }
    let rgb = h.render();
    write_png_at(&dir.join("p5-05-compare.png"), &rgb, h.size)?;
    h.key_special(slint::platform::Key::Escape, true);
    h.key_special(slint::platform::Key::Escape, false);
    if h.ui.get_compare_open() { return Err("Escape did not close Compare".into()); }

    let photo = h.ctrl.last_float().ok_or("missing screenshot frame")?;
    let (x0, y0, w, height) = (h.ui.get_photo_x(), h.ui.get_photo_y(), h.ui.get_photo_w(), h.ui.get_photo_h());
    let sample = TouchSample::from_size(h.ui.get_touch_sample()).unwrap_or_default();
    let shift = h.ctrl.state().hue_shift();
    let mut position = None;
    'find: for y in [0.32, 0.21, 0.46, 0.65, 0.78] {
        for x in [0.43, 0.32, 0.54, 0.21, 0.65, 0.76] {
            let p = ((x * photo.w as f32) as u32, (y * photo.h as f32) as u32);
            if sample.read(p, (photo.w, photo.h), shift, |at| pixel(&photo, at).try_into().unwrap()).colour.is_some() {
                position = Some((x, y));
                break 'find;
            }
        }
    }
    let (x, y) = position.ok_or("no chromatic pixel for the colour-touch shot")?;
    let (x, y) = (x0 + x * w, y0 + y * height);
    h.pointer_move(x, y);
    let rgb = h.render();
    write_png_at(&dir.join("p5-05-hover.png"), &rgb, h.size)?;
    h.pointer_down(x, y);
    h.pointer_move(x + 64.0, y);
    h.wait(timeout, |h| h.ctrl.settled() && h.ctrl.live_instruments_current() && h.ui.get_colour_dragging())?;
    let rgb = h.render();
    write_png_at(&dir.join("p5-05-colourtouch.png"), &rgb, h.size)?;
    h.key_special(Key::Escape, true);
    h.key_special(Key::Escape, false);
    h.pointer_up(x + 64.0, y);
    h.wait(timeout, |h| h.ctrl.settled())?;

    // P5-11: edited strips (tone and colour), then a colour-touch and a tone-touch drag on the edited photo.
    {
        use lx_semantic::mixer::{self, Band, MixerChannel, MixerId};
        use lx_semantic::ControlId;
        let mixer_at = |band, channel| mixer::index(MixerId::new(band, channel));
        h.ctrl.control_commit(crate::controller::control_index(ControlId::Shadows), 30.0);
        h.wait(timeout, |h| h.ctrl.settled())?;
        h.ctrl.control_commit(crate::controller::control_index(ControlId::Highlights), -25.0);
        h.wait(timeout, |h| h.ctrl.settled())?;
        for (band, channel, value) in [
            (Band::Red, MixerChannel::Hue, 40.0),
            (Band::Yellow, MixerChannel::Hue, -30.0),
            (Band::Yellow, MixerChannel::Lum, -20.0),
            (Band::Green, MixerChannel::Lum, 50.0),
            (Band::Blue, MixerChannel::Sat, 60.0),
            (Band::Blue, MixerChannel::Hue, 25.0),
            (Band::Magenta, MixerChannel::Sat, -45.0),
            (Band::Orange, MixerChannel::Sat, 20.0),
            (Band::Cyan, MixerChannel::Lum, -35.0),
        ] {
            h.ctrl.mixer_commit(mixer_at(band, channel), value);
            h.wait(timeout, |h| h.ctrl.settled())?;
        }
        h.wait(timeout, |h| h.ctrl.settled() && h.ctrl.live_instruments_current())?;
        let rgb = h.render();
        write_png_at(&dir.join("p5-11-strip-edits.png"), &rgb, h.size)?;

        // Saturation adjustment in progress (wheel on Blue, before the idle commit): the ring shows on the dot and block.
        h.ctrl.band_wheel(Band::Blue as i32, 1.0, false);
        h.wait(timeout, |h| h.ctrl.settled() && h.ctrl.live_instruments_current())?;
        let rgb = h.render();
        write_png_at(&dir.join("p5-11-sat-adjust.png"), &rgb, h.size)?;
        h.ctrl.wheel_flush();
        h.wait(timeout, |h| h.ctrl.settled())?;

        h.pointer_move(x, y);
        h.pointer_down(x, y);
        h.pointer_move(x + 64.0, y);
        h.wait(timeout, |h| h.ctrl.settled() && h.ctrl.live_instruments_current() && h.ui.get_colour_dragging())?;
        let rgb = h.render();
        write_png_at(&dir.join("p5-11-colourtouch.png"), &rgb, h.size)?;
        h.key_special(Key::Escape, true);
        h.key_special(Key::Escape, false);
        h.pointer_up(x + 64.0, y);
        h.wait(timeout, |h| h.ctrl.settled())?;

        h.pointer_move(x, y);
        h.pointer_down(x, y);
        h.pointer_move(x, y - 48.0);
        h.wait(timeout, |h| h.ctrl.settled() && h.ctrl.live_instruments_current() && h.ui.get_tone_dragging())?;
        let rgb = h.render();
        write_png_at(&dir.join("p5-11-tonetouch.png"), &rgb, h.size)?;
        h.key_special(Key::Escape, true);
        h.key_special(Key::Escape, false);
        h.pointer_up(x, y - 48.0);
        h.wait(timeout, |h| h.ctrl.settled())?;
    }

    // P5-12: collapsed cards show only the header, one-line summary and count badge (the chevron turns down when open).
    {
        h.ui.set_light_open(false);
        h.ui.set_colour_open(true);
        h.ui.set_rendering_open(false);
        std::thread::sleep(std::time::Duration::from_millis(400));
        h.render();
        let rgb = h.render();
        write_png_at(&dir.join("p5-12-panel-collapsed.png"), &rgb, h.size)?;
        h.ui.set_colour_open(false);
        std::thread::sleep(std::time::Duration::from_millis(400));
        h.render();
        let rgb = h.render();
        write_png_at(&dir.join("p5-12-panel-all-collapsed.png"), &rgb, h.size)?;
        h.ui.set_light_open(true);
        h.ui.set_colour_open(true);
        std::thread::sleep(std::time::Duration::from_millis(400));
        h.render();
    }
    h.pointer_move(0.0, 0.0);
    h.wait(timeout, |h| h.ctrl.live_instruments_current())?;
    let rgb = h.render();
    write_png_at(&dir.join("p5-09-harmony-auto.png"), &rgb, h.size)?;
    // Use a fitted relationship with a previewable move when the input has one.
    for relation in [3, 1, 2, 4, 5, 6] {
        h.ui.invoke_harmony_select(relation);
        h.wait(timeout, |h| h.ui.get_harmony_advice() != "Verifying advice…")?;
        if !h.ui.get_harmony_can_apply() { continue; }
        let rgb = h.render();
        write_png_at(&dir.join("p5-09-harmony-pinned.png"), &rgb, h.size)?;
        h.pointer_move(h.ui.get_harmony_x(), h.ui.get_harmony_y());
        h.wait(timeout, |h| h.ui.get_harmony_previewing())?;
        let rgb = h.render();
        write_png_at(&dir.join("p5-09-harmony-preview.png"), &rgb, h.size)?;
        report.push_str(&format!("Harmony: {}\nAdvice: {}\n", h.ui.get_harmony_summary(), h.ui.get_harmony_advice()));
        break;
    }
    Ok(report)
}

fn pct(sorted: &[f64], p: f64) -> f64 {
    sorted[((p * (sorted.len() as f64 - 1.0)).round() as usize).min(sorted.len() - 1)]
}

fn stats(v: &[f64]) -> String {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    format!("p50={:.1} ms p95={:.1} ms min={:.1} max={:.1}", pct(&s, 0.5), pct(&s, 0.95), s[0], s[s.len() - 1])
}

/// Time each pointer move through software presentation, including the repaint.
fn colour_touch_line(h: &mut Headless) -> Result<String, String> {
    use crate::photo::pixel;
    use lx_semantic::mixer::has_colour;
    let frame = h.ctrl.last_float().ok_or("no frame for colour-touch bench")?;
    let mut pick: Option<(f32, u32, u32)> = None;
    for y in (16..frame.h.saturating_sub(16)).step_by(8) {
        for x in (16..frame.w.saturating_sub(400)).step_by(8) {
            let rgb = pixel(&frame, (x, y));
            if !has_colour(rgb) || !press_finds_colour(&frame, (x, y)) {
                continue;
            }
            let chroma = lx_semantic::mixer::oklab_chroma(rgb);
            if pick.as_ref().map(|(best, _, _)| chroma > *best).unwrap_or(true) {
                pick = Some((chroma, x, y));
            }
        }
    }
    let (_, px, py) = pick.ok_or("no coloured pixel for the colour-touch bench")?;
    let x = h.ui.get_photo_x() + (px as f32 + 0.5) * h.ui.get_photo_w() / frame.w as f32;
    let y = h.ui.get_photo_y() + (py as f32 + 0.5) * h.ui.get_photo_h() / frame.h as f32;
    h.pointer_move(x, y);
    h.pointer_down(x, y);
    let mut fresh = Vec::with_capacity(8);
    for step in 1..=8 {
        let before = h.ctrl.live_frame_count();
        let start = Instant::now();
        h.pointer_move(x + 16.0 * step as f32, y);
        h.wait(Duration::from_secs(60), |h| h.ctrl.live_frame_count() > before && h.ctrl.settled())?;
        h.repaint();
        fresh.push(start.elapsed().as_secs_f64() * 1e3);
    }
    let size = h.ctrl.last_frame_px();
    h.pointer_up(x + 128.0, y);
    h.ctrl.undo();
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    let build = if cfg!(debug_assertions) { "debug" } else { "release" };
    Ok(format!(
        "colour-touch drag input -> shown frame ({}x{}, n={}, {}, swaps={}): {}",
        size.0,
        size.1,
        fresh.len(),
        build,
        "native",
        stats(&fresh)
    ))
}

fn drag_visible_samples(
    h: &mut Headless,
    n: usize,
    mut apply: impl FnMut(&mut Headless, usize),
) -> Result<(Vec<f64>, crate::worker::FrameInfo), String> {
    apply(h, 0);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    h.repaint();
    let mut samples = Vec::with_capacity(n);
    let mut last = h.ctrl.last_frame_info();
    for i in 1..=n {
        let n0 = h.ctrl.live_frame_count();
        let t0 = Instant::now();
        apply(h, i);
        h.wait(Duration::from_secs(60), |h| h.ctrl.live_frame_count() > n0)?;
        let ready = t0.elapsed();
        h.repaint();
        let visible = t0.elapsed();
        samples.push(visible.as_secs_f64() * 1e3);
        last = h.ctrl.last_frame_info();
        if std::env::var_os("LX_FIT_TIMELINE").is_some() {
            eprintln!("fit-paint sample={i} ready_ms={:.3} paint_ms={:.3} visible_ms={:.3}",
                ready.as_secs_f64() * 1e3, (visible - ready).as_secs_f64() * 1e3, visible.as_secs_f64() * 1e3);
        }
    }
    Ok((samples, last))
}

// P8-32 sweep. Catch up input ticks after a blocking software paint, but
// count only completed repaints, never queued or coalesced revisions.
fn continuous_exposure(h: &mut Headless, expo: usize) -> Result<String, String> {
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    let mut seen = h.ctrl.live_frame_count();
    let mut gaps = Vec::new();
    let mut previous = Duration::ZERO;
    let mut tick = 0u64;
    let mut value = -1.0;
    let duration = Duration::from_secs(10);
    let start = Instant::now();
    loop {
        let elapsed = start.elapsed();
        while tick < 1250 && Duration::from_millis(tick * 8) <= elapsed {
            value = -1.0 + 2.0 * tick as f64 / 1249.0;
            h.ctrl.control_live(expo, value);
            tick += 1;
        }
        if elapsed >= duration { break; }
        h.ctrl.pump();
        let current = h.ctrl.live_frame_count();
        if current != seen {
            seen = current;
            h.repaint();
            let shown = start.elapsed();
            if shown <= duration {
                gaps.push((shown - previous).as_secs_f64() * 1e3);
                previous = shown;
            }
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let release = Instant::now();
    h.ctrl.control_commit(expo, value);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    h.repaint();
    let final_ms = release.elapsed().as_secs_f64() * 1e3;
    if gaps.is_empty() { return Err("no live exposure paints during sweep".into()); }
    let max_gap = gaps.iter().copied().fold((duration - previous).as_secs_f64() * 1e3, f64::max);
    Ok(format!("Fit {:?} inputs={tick} paints={} fps={:.1} max_gap_ms={max_gap:.2} release_ms={final_ms:.2} gaps {}",
        h.ctrl.last_frame_px(), gaps.len(), gaps.len() as f64 / duration.as_secs_f64(), stats(&gaps)))
}

/// Fit drag timings for the P7-09 controls, using the same input-to-visible
/// boundary as `--bench-latency`.
pub fn run_fit_drag_bench(raw: &Path) -> Result<String, String> {
    use crate::controller::control_index;
    use lx_semantic::ControlId;
    let mut h = Headless::new()?;
    h.load_and_wait(raw, Duration::from_secs(180))?;
    h.repaint();
    let first = h.ctrl.last_frame_info();
    let px = h.ctrl.last_frame_px();
    let expo = control_index(ControlId::Exposure);
    if std::env::var_os("LX_BENCH_CONTINUOUS").is_some() {
        return continuous_exposure(&mut h, expo);
    }
    let contrast = control_index(ControlId::Contrast);
    let colour = control_index(ControlId::Saturation);
    let tone = control_index(ControlId::Highlights);
    let (exposure, exposure_info) = drag_visible_samples(&mut h, 20, |h, i| {
        h.ctrl.control_live(expo, (i as f64 - 10.0) * 0.1);
    })?;
    h.ctrl.control_commit(expo, 0.0);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    let (contrast_s, contrast_info) = drag_visible_samples(&mut h, 20, |h, i| {
        h.ctrl.control_live(contrast, (i as f64 - 10.0) * 2.0);
    })?;
    h.ctrl.control_commit(contrast, 0.0);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    let (colour_s, colour_info) = drag_visible_samples(&mut h, 20, |h, i| {
        h.ctrl.control_live(colour, (i as f64 - 10.0) * 2.0);
    })?;
    h.ctrl.control_commit(colour, 0.0);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    let (tone_s, tone_info) = drag_visible_samples(&mut h, 20, |h, i| {
        h.ctrl.control_live(tone, (i as f64 - 10.0) * 2.0);
    })?;
    h.ctrl.control_commit(tone, 0.0);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    let (sharpen_s, sharpen_info) = drag_visible_samples(&mut h, 20, |h, i| {
        h.ui.invoke_sharpening_live(0, 20.0 + i as f32);
    })?;
    let row = |label: &str, times: &[f64], info: crate::worker::FrameInfo| {
        format!(
            "{label}\t{}x{}\t{}\t{}\tuploads={}\trenders={}",
            px.0, px.1, times.len(), stats(times), info.prefix_uploads, info.prefix_renders
        )
    };
    Ok(format!(
        "control\tfit\tn\tslider input -> visible\n{}\n{}\n{}\n{}\n{}\nfirst_uploads={} first_renders={}",
        row("exposure", &exposure, exposure_info),
        row("contrast", &contrast_s, contrast_info),
        row("saturation", &colour_s, colour_info),
        row("highlights", &tone_s, tone_info),
        row("sharpen-amount", &sharpen_s, sharpen_info),
        first.prefix_uploads,
        first.prefix_renders,
    ))
}

/// Same Fit-drag script as [`run_fit_drag_bench`], on the shared-device
/// offscreen path that presents resident GPU textures.
pub fn run_fit_drag_gpu_bench(raw: &Path) -> Result<String, String> {
    use crate::controller::control_index;
    use lx_semantic::ControlId;
    let h = GpuHeadless::new()?;
    let timeout = Duration::from_secs(180);
    h.load_and_wait(raw, timeout)?;
    h.wait(timeout, |h| h.ctrl.settled())?;
    h.repaint()?;
    let first = h.ctrl.last_frame_info();
    let px = h.ctrl.last_frame_px();
    let sample = |h: &GpuHeadless, n: usize, mut apply: Box<dyn FnMut(&GpuHeadless, usize)>| -> Result<(Vec<f64>, Vec<f64>, crate::worker::FrameInfo), String> {
        apply(h, 0);
        h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
        h.repaint()?;
        let mut samples = Vec::with_capacity(n);
        let mut paints = Vec::with_capacity(n);
        let mut last = h.ctrl.last_frame_info();
        for i in 1..=n {
            let n0 = h.ctrl.live_frame_count();
            let t0 = Instant::now();
            apply(h, i);
            h.wait(Duration::from_secs(60), |h| h.ctrl.live_frame_count() > n0)?;
            let ready = t0.elapsed();
            let timing = h.repaint_timed()?;
            paints.push((t0.elapsed() - ready).as_secs_f64() * 1e3);
            let _ = timing;
            samples.push(t0.elapsed().as_secs_f64() * 1e3);
            last = h.ctrl.last_frame_info();
        }
        Ok((samples, paints, last))
    };
    let expo = control_index(ControlId::Exposure);
    let contrast = control_index(ControlId::Contrast);
    let colour = control_index(ControlId::Saturation);
    let tone = control_index(ControlId::Highlights);
    let (exposure, exposure_paint, exposure_info) = sample(&h, 20, Box::new(move |h, i| {
        h.ctrl.control_live(expo, (i as f64 - 10.0) * 0.1);
    }))?;
    h.ctrl.control_commit(expo, 0.0);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    let (contrast_s, contrast_paint, contrast_info) = sample(&h, 20, Box::new(move |h, i| {
        h.ctrl.control_live(contrast, (i as f64 - 10.0) * 2.0);
    }))?;
    h.ctrl.control_commit(contrast, 0.0);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    let (colour_s, colour_paint, colour_info) = sample(&h, 20, Box::new(move |h, i| {
        h.ctrl.control_live(colour, (i as f64 - 10.0) * 2.0);
    }))?;
    h.ctrl.control_commit(colour, 0.0);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    let (tone_s, tone_paint, tone_info) = sample(&h, 20, Box::new(move |h, i| {
        h.ctrl.control_live(tone, (i as f64 - 10.0) * 2.0);
    }))?;
    h.ctrl.control_commit(tone, 0.0);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    let (sharpen_s, sharpen_paint, sharpen_info) = sample(&h, 20, Box::new(|h, i| {
        h.ui.invoke_sharpening_live(0, 20.0 + i as f32);
    }))?;
    let row = |label: &str, times: &[f64], paint: &[f64], info: crate::worker::FrameInfo| {
        format!(
            "{label}\t{}x{}\t{}\t{}\tpaint {}\treadback={}\tgpu={}\thash_readback_bytes={}\tlinear_snapshot_bytes={}",
            px.0, px.1, times.len(), stats(times), stats(paint), info.readback_bytes, info.gpu,
            info.hash_readback_bytes, info.linear_snapshot_bytes
        )
    };
    Ok(format!(
        "control\tfit\tn\tslider input -> visible\n{}\n{}\n{}\n{}\n{}\nfirst_readback={} first_gpu={}",
        row("exposure", &exposure, &exposure_paint, exposure_info),
        row("contrast", &contrast_s, &contrast_paint, contrast_info),
        row("saturation", &colour_s, &colour_paint, colour_info),
        row("highlights", &tone_s, &tone_paint, tone_info),
        row("sharpen-amount", &sharpen_s, &sharpen_paint, sharpen_info),
        first.readback_bytes,
        first.gpu,
    ))
}

/// Measure full-window drag presentation, reuse at release, and the
/// first and fifth full-fit variation crops reaching the offscreen UI.
pub fn run_bench(raw: &Path) -> Result<String, String> {
    let mut h = Headless::new()?;
    let first_start = Instant::now();
    h.load_and_wait(raw, Duration::from_secs(180))?;
    h.repaint();
    let first_visible = first_start.elapsed().as_secs_f64() * 1e3;
    let first = h.ctrl.last_frame_info();
    let (init_ms, load_ms, render_ms) = h.ctrl.first_frame_times();
    let first_px = h.ctrl.last_frame_px();
    let colour_touch = colour_touch_line(&mut h)?;
    let base = 0.0;
    // Untimed warm-up of both paths.
    h.ctrl.control_live(EXPO, base + 0.05);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    h.ctrl.control_commit(EXPO, base + 0.05);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    h.repaint();
    let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
    let mut int_px = (0, 0);
    let mut full_px = (0, 0);
    let mut gpu_drag = Vec::new();
    let mut bridge_drag = Vec::new();
    let mut native_drag = Vec::new();
    let mut memory = first;
    for i in 0..20 {
        let ev = base + (i as f64 - 10.0) * 0.2 + 0.07;
        let n0 = h.ctrl.live_frame_count();
        let t0 = Instant::now();
        h.ctrl.control_live(EXPO, ev);
        h.wait(Duration::from_secs(60), |h| h.ctrl.live_frame_count() > n0)?;
        h.repaint();
        let visible_ms = t0.elapsed().as_secs_f64() * 1e3;
        a.push(visible_ms);
        let info = h.ctrl.last_frame_info();
        let samples = if info.gpu {
            &mut gpu_drag
        } else {
            match info.path {
                RenderPath::Bridge => &mut bridge_drag,
                RenderPath::Native => &mut native_drag,
            }
        };
        samples.push(visible_ms);
        if info.gpu_peak_bytes >= memory.gpu_peak_bytes {
            memory = info;
        }
        int_px = h.ctrl.last_frame_px();
        let t1 = Instant::now();
        h.ctrl.control_commit(EXPO, ev); // release
        h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
        // The same visible frame becomes the committed frame without a repaint.
        b.push(t0.elapsed().as_secs_f64() * 1e3);
        c.push(t1.elapsed().as_secs_f64() * 1e3);
        full_px = h.ctrl.last_frame_px();
    }
    let mut first_tile = Vec::new();
    let mut all_tiles = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        h.ui.invoke_focus_row(EXPO as i32);
        h.key("v", true);
        h.key("v", false);
        h.wait(Duration::from_secs(60), |h| h.ctrl.variation_hashes()[0].is_some())?;
        h.repaint();
        first_tile.push(start.elapsed().as_secs_f64() * 1e3);
        h.wait(Duration::from_secs(60), |h| h.ctrl.variation_hashes().iter().all(Option::is_some))?;
        h.repaint();
        all_tiles.push(start.elapsed().as_secs_f64() * 1e3);
        h.key_special(slint::platform::Key::Escape, true);
        h.key_special(slint::platform::Key::Escape, false);
    }
    let mut compare_first = Vec::new();
    let mut compare_all = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        h.key_special(slint::platform::Key::Shift, true);
        h.key("R", true);
        h.key("R", false);
        h.key_special(slint::platform::Key::Shift, false);
        h.wait(Duration::from_secs(60), |h| h.ctrl.compare_hashes().iter().any(Option::is_some))?;
        h.repaint();
        compare_first.push(start.elapsed().as_secs_f64() * 1e3);
        h.wait(Duration::from_secs(60), |h| h.ctrl.compare_hashes().iter().all(Option::is_some))?;
        h.repaint();
        compare_all.push(start.elapsed().as_secs_f64() * 1e3);
        h.key_special(slint::platform::Key::Escape, true);
        h.key_special(slint::platform::Key::Escape, false);
    }
    let row = |label: &str, times: &[f64]| {
        let timings = if times.is_empty() { "unavailable".into() } else { stats(times) };
        format!("{}\t{}x{}\t{}\t{timings}", label, int_px.0, int_px.1, times.len())
    };
    Ok(format!(
        "path\tfit\tn\tslider input -> visible
{}
{}
{}
first_frame path={} fit={}x{} input_to_visible_ms={first_visible:.1} engine_init_ms={init_ms:.1} load_and_render_ms={load_ms:.1} render_ms={render_ms:.1} prefix_taps={} prefix_uploads={}
gpu_resident_bytes={} gpu_peak_bytes={} pixel_readback_bytes={}
slider input -> first visible frame (live drag frame {}x{}, full-window software render, n=20): {}
         slider input -> committed frame ({}x{}, drag held until the live frame shows, then release): {}
         release -> committed visible frame: {}
         variation open -> first visible tile (n=5): {}
         variation open -> all five visible tiles (n=5): {}
         compare open -> first tile (n=5): {}
         compare open -> all four tiles (n=5): {}
         {}",
        row("gpu", &gpu_drag), row("bridge", &bridge_drag), row("native", &native_drag),
        first.path.label(), first_px.0, first_px.1, first.prefix_taps, first.prefix_uploads,
        memory.gpu_resident_bytes, memory.gpu_peak_bytes, memory.readback_bytes,
        int_px.0, int_px.1, stats(&a), full_px.0, full_px.1, stats(&b), stats(&c),
        stats(&first_tile), stats(&all_tiles), stats(&compare_first), stats(&compare_all), colour_touch
    ))
}


/// Prepare the matching sharpening-off darktable history for the JPEG benchmark.
#[doc(hidden)]
pub fn p863_jpeg_plan(raw: &Path, xmp: &Path) -> crate::export::Result<()> {
    crate::worker::jpeg_bench_plan(raw, xmp)
}

/// Same-process, RAW-to-file replay of two complete export queue batches.
#[doc(hidden)]
pub fn p863_jpeg_export(
    warm: &Path, raw: &Path, destination: &Path, size: crate::export::Size, sharpen: bool,
) -> crate::export::Result<()> {
    use crate::export::queue::{Queue, Source};
    use crate::export::{Format, Intent, JpegSubsampling, Settings, TiffCompression, TiffDepth};
    let format = if std::env::var_os("P863_TIFF16").is_some() {
        // The untimed picture proof before JPEG quantization.
        Format::Tiff { depth: TiffDepth::Sixteen, compression: TiffCompression::None }
    } else {
        Format::Jpeg { quality: 95, subsampling: JpegSubsampling::S444 }
    };
    let settings = Settings {
        destination: destination.to_owned(),
        format,
        intent: Intent::Relative,
        size,
        open_folder: false,
        add_to_library: false,
        ..Settings::default()
    };
    let source = |path: &Path| -> crate::export::Result<Source> {
        if sharpen {
            return Ok(Source::Photo(path.to_owned()));
        }
        let mut state = crate::worker::native_edit_root(path)?;
        state.set_sharpening(lx_semantic::sharpening::Control::Amount, 0.0);
        Ok(Source::Edited(path.to_owned(), Box::new(state)))
    };
    let warm_source = source(warm)?;
    let source = source(raw)?;
    let worker = crate::worker::Worker::spawn_offscreen(default_paths());
    let queue = Queue::new(worker.tx.clone());
    println!("P863_WARM_BEGIN");
    export_bench_one(&queue, warm_source, settings.clone())?;
    println!("P863_SAMPLE_BEGIN");
    let (total, render, encode, w, h, output) = export_bench_one(&queue, source, settings)?;
    println!("P863_LX_JPEG\t{}\t{}\t{}\t{w}\t{h}\t{}",
        total.as_nanos(), render.as_nanos(), encode.as_nanos(), output.display());
    Ok(())
}

/// Submit a fresh photo through the normal queue without opening it in Develop.
/// The timer includes RAW decode, processing, encoding, sync and publication.
/// LX_BENCH_EXPORT_TIFF writes a 16-bit TIFF instead of a JPEG. LX_BENCH_EXPORT_EDIT selects a single edit. By default capture sharpening is on and the export
/// takes the linear route. `LX_BENCH_EXPORT_SHARPENING=0` measures the Lab route.
/// It reads the default edit from the RAW first, outside the timer.
pub fn run_export_bench(raw: &Path, destination: &Path) -> crate::export::Result<String> {
    use crate::export::queue::{Queue, Source};
    use crate::export::{Format, Settings, Size, TiffCompression, TiffDepth};
    let size = match std::env::var("LX_BENCH_EXPORT_PERCENT") {
        Ok(percent) => Size::Percent(percent.parse()?),
        Err(std::env::VarError::NotPresent) => Size::Original,
        Err(error) => return Err(error.into()),
    };
    let source = match std::env::var("LX_BENCH_EXPORT_SHARPENING") {
        Ok(amount) => {
            let mut state = crate::worker::native_edit_root(raw)?;
            state.set_sharpening(lx_semantic::sharpening::Control::Amount, amount.parse()?);
            Source::Edited(raw.to_owned(), Box::new(state))
        }
        Err(std::env::VarError::NotPresent) => Source::Photo(raw.to_owned()),
        Err(error) => return Err(error.into()),
    };
    let source = if let Ok(edit) = std::env::var("LX_BENCH_EXPORT_EDIT") {
        use lx_semantic::ControlId::{Clarity, Dehaze, Texture};
        let mut state = match source {
            Source::Edited(_, state) => *state,
            _ => crate::worker::native_edit_root(raw)?,
        };
        match edit.as_str() {
            "texture" => state.set(Texture, 30.),
            "clarity" => state.set(Clarity, 30.),
            "structure" => state.set(lx_semantic::ControlId::Structure, 30.),
            "dehaze" => state.set(Dehaze, 30.),
            "defringe" => state.set_defringe(lx_semantic::defringe::Control::PurpleAmount, 70.),
            "local" => {
                use lx_semantic::masks::{Component, Layer, Source};
                let mut layer = Layer::new(1);
                layer.components.push(Component::new(Source::Parametric {
                    channel: 0, points: [0.05, 0.2, 0.8, 0.95],
                }));
                layer.adjustments.exposure = 0.35;
                state.mask_layers.push(layer);
            }
            // `vibrance=60`, `saturation=-30`
            other => match other.split_once('=') {
                Some(("look", value)) => {
                    let (path,amount)=lx_profiles::bench_look(value);
                    let bytes=std::fs::read(path)?;
                    let cube=std::path::Path::new(path).extension().is_some_and(|s|s.eq_ignore_ascii_case("cube"));
                    lx_profiles::PreparedLook::parse(&bytes,cube)?;
                    state.set_look(Some(lx_semantic::LookEdit{hash:lx_profiles::look_hash(&bytes),cube,amount,base:None}));
                }
                Some(("lens-profile", path)) => {
                    let bytes = std::fs::read(path)?;
                    let profile = lx_profiles::parse_lcp(&bytes)?;
                    if !profile.rectilinear_raw() || profile.samples.is_empty() {
                        return Err("Unsupported lens profile".into());
                    }
                    state.set_lens_profile(Some(lx_profiles::hash_bytes(&bytes)));
                }
                Some((kind @ ("profile" | "profile-curve"), path)) => {
                    let bytes = std::fs::read(path)?;
                    lx_profiles::parse_dcp(&bytes)?;
                    state.set_camera_profile(Some(lx_profiles::hash_bytes(&bytes)));
                    state.set_camera_profile_curve(kind == "profile-curve");
                }
                Some(("vibrance", amount)) => state.set(lx_semantic::ControlId::Vibrance, amount.parse()?),
                Some(("saturation", amount)) => state.set(lx_semantic::ControlId::Saturation, amount.parse()?),
                _ => return Err(format!("Unknown export edit: {edit}").into()),
            },
        }
        Source::Edited(raw.to_owned(), Box::new(state))
    } else { source };
    let worker = crate::worker::Worker::spawn_offscreen(default_paths());
    let queue = Queue::new(worker.tx.clone());
    // 16-bit TIFF for comparisons: JPEG turns a rounding difference into a changed block.
    let (format, label) = if std::env::var_os("LX_BENCH_EXPORT_TIFF").is_some() {
        (Format::Tiff { depth: TiffDepth::Sixteen, compression: TiffCompression::None }, "TIFF 16-bit")
    } else {
        (Format::Jpeg { quality: 95, subsampling: Default::default() }, "JPEG q95")
    };
    let settings = Settings {
        destination: destination.to_owned(),
        format,
        size,
        open_folder: false,
        add_to_library: false,
        ..Default::default()
    };
    let (elapsed, _, _, w, h, path) = export_bench_one(&queue, source, settings)?;
    Ok(format!("export_ms={:.2} {w}x{h} {label} sRGB threads={} {}",
        elapsed.as_secs_f64() * 1000.0, lx_par::threads(), path.display()))
}

fn export_bench_one(
    queue: &crate::export::queue::Queue, source: crate::export::queue::Source,
    settings: crate::export::Settings,
) -> crate::export::Result<(Duration, Duration, Duration, u32, u32, std::path::PathBuf)> {
    use crate::export::queue::{Batch, PhotoJob, Status};
    let (ready, fence) = std::sync::mpsc::channel();
    ready.send(())?;
    let batch = Batch {
        store: None,
        fence,
        settings,
        preferences: Default::default(),
        photos: vec![PhotoJob {
            id: 0, source, cancelled: Default::default(),
        }],
    };
    let start = Instant::now();
    queue.submit.as_ref().ok_or("export queue closed")?.send(batch)
        .map_err(|_| "export queue stopped")?;
    let mut size = None;
    let mut render_start = start;
    let mut render_done = start;
    let mut encode_start = start;
    loop {
        match queue.events.recv_timeout(Duration::from_secs(540))?.1 {
            Status::Finishing(_, w, h) => {
                size = Some((w, h));
                render_done = Instant::now();
            }
            Status::Finished(path, _) => {
                let end = Instant::now();
                let (w, h) = size.ok_or("missing output dimensions")?;
                return Ok((end - start, render_done - render_start, end - encode_start, w, h, path));
            }
            Status::Cancelled => return Err("export cancelled".into()),
            Status::Failed(reason) => return Err(reason.into()),
            Status::Rendering => render_start = Instant::now(),
            Status::Encoding => encode_start = Instant::now(),
        }
    }
}
