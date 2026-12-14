//! Offscreen mode: the whole window is rendered by Slint's software renderer
//! into a memory buffer. No OS window is ever created.

use crate::controller::Controller;
use crate::{default_paths, data_dir, MainWindow};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, PlatformError, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PhysicalSize};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Row index of Exposure (position in lx_semantic::ALL).
pub const EXPO: usize = 2;
pub const W: u32 = 1920;
pub const H: u32 = 1080;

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
}

impl Headless {
    /// Must be called once per process, on the thread that will drive the UI.
    pub fn new() -> Result<Self, String> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(HeadlessPlatform { window: window.clone(), start: Instant::now() }))
            .map_err(|e| format!("set_platform: {e}"))?;
        let ui = MainWindow::new().map_err(|e| e.to_string())?;
        window.set_size(PhysicalSize::new(W, H));
        ui.show().map_err(|e| e.to_string())?;
        let log = data_dir().join("latency.log");
        let ctrl = Controller::new(&ui, default_paths(), Some(log));
        ui.invoke_focus_keys();
        let buf = vec![slint::Rgb8Pixel::default(); (W * H) as usize];
        Ok(Self { ui, ctrl, window, buf })
    }

    pub fn load_and_wait(&mut self, raw: &Path, timeout: Duration) -> Result<(), String> {
        self.ctrl.load(raw);
        self.wait(timeout, |h| h.ctrl.is_loaded())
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
                return Err("timed out waiting for the engine".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Render the full window; returns RGB8 bytes (W*H*3).
    pub fn render(&mut self) -> Vec<u8> {
        slint::platform::update_timers_and_animations();
        self.ui.window().request_redraw();
        let (w, buf) = (W as usize, &mut self.buf);
        self.window.draw_if_needed(|r| {
            r.render(buf, w);
        });
        let mut out = Vec::with_capacity(self.buf.len() * 3);
        for p in &self.buf {
            out.extend_from_slice(&[p.r, p.g, p.b]);
        }
        out
    }

    pub fn key(&self, text: &str, down: bool) {
        let t: slint::SharedString = text.into();
        self.ui.window().dispatch_event(if down {
            WindowEvent::KeyPressed { text: t }
        } else {
            WindowEvent::KeyReleased { text: t }
        });
    }
}

/// Synthetic input for tests (Slint's testing path: events go to the window).
impl Headless {
    fn pos(x: f32, y: f32) -> slint::LogicalPosition {
        slint::LogicalPosition::new(x, y)
    }
    pub fn pointer_down(&self, x: f32, y: f32) {
        self.ui.window().dispatch_event(WindowEvent::PointerPressed {
            position: Self::pos(x, y),
            button: slint::platform::PointerEventButton::Left,
        });
    }
    pub fn pointer_move(&self, x: f32, y: f32) {
        self.ui.window().dispatch_event(WindowEvent::PointerMoved { position: Self::pos(x, y) });
    }
    pub fn pointer_up(&self, x: f32, y: f32) {
        self.ui.window().dispatch_event(WindowEvent::PointerReleased {
            position: Self::pos(x, y),
            button: slint::platform::PointerEventButton::Left,
        });
    }
    pub fn scroll(&self, x: f32, y: f32, delta_y: f32) {
        self.ui
            .window()
            .dispatch_event(WindowEvent::PointerScrolled { position: Self::pos(x, y), delta_x: 0.0, delta_y });
    }
    pub fn key_special(&self, k: slint::platform::Key, down: bool) {
        let t: slint::SharedString = k.into();
        self.ui.window().dispatch_event(if down {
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
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), W, H);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(rgb).map_err(|e| e.to_string())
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
    let mut h = Headless::new()?;
    h.load_and_wait(raw, Duration::from_secs(180))?;
    let loaded_rgb = h.render();
    let loaded = suffixed(out, "");
    write_png(&loaded, &loaded_rgb)?;

    let target = 1.0;
    h.ctrl.control_live(EXPO, target);
    h.ctrl.control_commit(EXPO, target);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    let plus_one_rgb = h.render();
    let plus_one = suffixed(out, "-ev+1");
    write_png(&plus_one, &plus_one_rgb)?;

    h.key("\\", true);
    let before_rgb = h.render();
    let before = suffixed(out, "-before");
    write_png(&before, &before_rgb)?;
    h.key("\\", false);
    Ok(Shots { loaded, plus_one, before, loaded_rgb, plus_one_rgb, before_rgb })
}

fn pct(sorted: &[f64], p: f64) -> f64 {
    sorted[((p * (sorted.len() as f64 - 1.0)).round() as usize).min(sorted.len() - 1)]
}

fn stats(v: &[f64]) -> String {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    format!("p50={:.1} ms p95={:.1} ms min={:.1} max={:.1}", pct(&s, 0.5), pct(&s, 0.95), s[0], s[s.len() - 1])
}

/// Eight colour-touch steps on a saturated pixel, each waited until the frame
/// is shown. The samples are the controller's input-to-image times (the same
/// metric as the P4-08 debug line). One undo restores the loaded grade before
/// the slider timings run.
fn colour_touch_line(h: &mut Headless) -> Result<String, String> {
    use crate::photo::pixel;
    use lx_semantic::mixer::has_colour;
    let frame = h.ctrl.last_float().ok_or("no frame for colour-touch bench")?;
    let mut pick: Option<(f32, u32, u32)> = None;
    for y in (16..frame.h.saturating_sub(16)).step_by(8) {
        for x in (16..frame.w.saturating_sub(400)).step_by(8) {
            let rgb = pixel(&frame, (x, y));
            if !has_colour(rgb) {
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
    let logged = h.ctrl.latencies_split().0.len();
    h.pointer_move(x, y);
    h.pointer_down(x, y);
    for step in 1..=8 {
        h.pointer_move(x + 16.0 * step as f32, y);
        let need = logged + step;
        h.wait(Duration::from_secs(60), |h| h.ctrl.latencies_split().0.len() >= need && h.ctrl.settled())?;
    }
    let samples = h.ctrl.latencies_split().0;
    let fresh = samples.get(logged..).ok_or("colour-touch latency samples missing")?.to_vec();
    if fresh.len() < 8 {
        return Err(format!("colour-touch frames: {}", fresh.len()));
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
        lx_pipe::swap_report(),
        stats(&fresh)
    ))
}

/// Measure full-window drag presentation, reuse at release, and the
/// first and fifth full-fit variation crops reaching the offscreen UI.
pub fn run_bench(raw: &Path) -> Result<String, String> {
    let mut h = Headless::new()?;
    h.load_and_wait(raw, Duration::from_secs(180))?;
    h.render();
    let colour_touch = colour_touch_line(&mut h)?;
    let base = 0.0;
    // Untimed warm-up of both paths.
    h.ctrl.control_live(EXPO, base + 0.05);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    h.ctrl.control_commit(EXPO, base + 0.05);
    h.wait(Duration::from_secs(60), |h| h.ctrl.settled())?;
    h.render();
    let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
    let mut int_px = (0, 0);
    let mut full_px = (0, 0);
    for i in 0..20 {
        let ev = base + (i as f64 - 10.0) * 0.2 + 0.07;
        let t0 = Instant::now();
        let n0 = h.ctrl.latencies_split().0.len();
        h.ctrl.control_live(EXPO, ev);
        h.wait(Duration::from_secs(60), |h| h.ctrl.latencies_split().0.len() > n0)?;
        h.render();
        a.push(t0.elapsed().as_secs_f64() * 1e3);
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
        h.render();
        first_tile.push(start.elapsed().as_secs_f64() * 1e3);
        h.wait(Duration::from_secs(60), |h| h.ctrl.variation_hashes().iter().all(Option::is_some))?;
        h.render();
        all_tiles.push(start.elapsed().as_secs_f64() * 1e3);
        h.key_special(slint::platform::Key::Escape, true);
        h.key_special(slint::platform::Key::Escape, false);
    }
    let mut compare_first = Vec::new();
    let mut compare_all = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        h.key("r", true);
        h.key("r", false);
        h.wait(Duration::from_secs(60), |h| h.ctrl.compare_hashes().iter().any(Option::is_some))?;
        h.render();
        compare_first.push(start.elapsed().as_secs_f64() * 1e3);
        h.wait(Duration::from_secs(60), |h| h.ctrl.compare_hashes().iter().all(Option::is_some))?;
        h.render();
        compare_all.push(start.elapsed().as_secs_f64() * 1e3);
        h.key_special(slint::platform::Key::Escape, true);
        h.key_special(slint::platform::Key::Escape, false);
    }
    Ok(format!(
        "slider input -> first visible frame (live drag frame {}x{}, full-window software render, n=20): {}
         slider input -> committed frame ({}x{}, drag held until the live frame shows, then release): {}
         release -> committed visible frame: {}
         variation open -> first visible tile (n=5): {}
         variation open -> all five visible tiles (n=5): {}
         compare open -> first tile (n=5): {}
         compare open -> all four tiles (n=5): {}
         {}",
        int_px.0, int_px.1, stats(&a), full_px.0, full_px.1, stats(&b), stats(&c),
        stats(&first_tile), stats(&all_tiles), stats(&compare_first), stats(&compare_all), colour_touch
    ))
}
