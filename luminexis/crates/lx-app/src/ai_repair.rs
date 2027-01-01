// SPDX-License-Identifier: GPL-3.0-or-later
// Window, network gain and regrain from GreyCard 0.14.1 (Jess Olmstead and contributors).
mod noise;
use crate::ai_denoise as cache;
use lx_ai::{Provider, Rgbf, Store, fill::Window, remove};
use lx_semantic::{
    SemanticState,
    retouch::{Fill, Method, Patch, Rect, Region},
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
#[cfg(test)]
pub static TEST_RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(test)]
pub static TEST_ENGINE: AtomicBool = AtomicBool::new(false);
pub(crate) static NETWORK: Mutex<()> = Mutex::new(());
/// Loading AI Heal takes half a second and AI Remove six, so both stay on the
/// card for the next repair while it has room.
static HEAL: Mutex<Option<(std::path::PathBuf, lx_ai::Fill)>> = Mutex::new(None);
static USES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const IDLE: std::time::Duration = std::time::Duration::from_secs(45);
/// Free card memory below which AI Remove's network goes after each repair.
const ROOM: u64 = 12 << 30;

/// Gives the card back. Call with [`NETWORK`] held.
pub(crate) fn let_go() {
    *HEAL.lock().unwrap_or_else(|e| e.into_inner()) = None;
    remove::let_go_unet();
}
fn let_go_when_idle() {
    let mine = USES.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(IDLE);
        let _guard = NETWORK.lock().unwrap_or_else(|e| e.into_inner());
        if USES.load(Ordering::Relaxed) == mine {
            let_go();
        }
    });
}
/// Reading back 5.5 GB takes three seconds: each model once a run.
fn verified(store: &Store, model: &lx_ai::Model, check: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    static SEEN: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());
    let at = store.path(model, &model.files[0]);
    if store.have(model) && SEEN.lock().unwrap_or_else(|e| e.into_inner()).contains(&at) {
        return Ok(());
    }
    check()?;
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).push(at);
    Ok(())
}
pub fn ai(p: &Patch) -> bool {
    matches!(p.method, Method::AiHeal | Method::AiRemove | Method::Fill)
}
pub fn wanted(st: &SemanticState) -> bool {
    !st.retouch().is_empty() && st.retouch().patches.iter().any(ai)
}
pub fn signature(st: &SemanticState) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    st.retouch().hash_into(&mut h);
    format!(
        "{:?}",
        (
            st.noise(),
            st.chromatic_aberration(),
            st.hot_pixels(),
            st.lens_options,
            st.lens_profile
        )
    )
    .hash(&mut h);
    h.finish()
}
pub fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        Err("AI repair cancelled".into())
    } else {
        Ok(())
    }
}
pub(crate) fn window_for(region: &Region, width: usize, height: usize) -> (Window, f32) {
    let hole: Vec<f32> = region
        .cover
        .iter()
        .map(|&c| if c > 0.0 { 1.0 } else { 0.0 })
        .collect();
    let depth = lx_ai::fill::depth(&hole, region.width, region.height);
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for y in 0..region.height {
        for x in 0..region.width {
            if region.cover[y * region.width + x] > 0.0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    let hole = if x0 < x1 {
        Window {
            x: region.x + x0,
            y: region.y + y0,
            width: x1 - x0,
            height: y1 - y0,
        }
    } else {
        Window {
            x: region.x,
            y: region.y,
            width: region.width,
            height: region.height,
        }
    };
    (lx_ai::fill::window(hole, depth, width, height), depth)
}

pub(crate) trait Engine {
    fn run(
        &mut self,
        input: &Rgbf,
        hole: &[f32],
        depth: f32,
        seed: u64,
        remove: bool,
    ) -> Result<(Rgbf, bool), String>;
}
pub struct Models<'a> {
    pub stop: &'a Arc<AtomicBool>,
    pub consent: Option<&'a str>,
    pub missing: Option<&'static lx_ai::Model>,
    /// What it is doing now, for the panel.
    pub status: &'a dyn Fn(String),
}
pub const MAKING: &str = "Making AI repair…";
fn failure(e: impl std::fmt::Display) -> String {
    format!("AI repair: {e}")
}
impl Engine for Models<'_> {
    fn run(
        &mut self,
        input: &Rgbf,
        hole: &[f32],
        depth: f32,
        seed: u64,
        remove: bool,
    ) -> Result<(Rgbf, bool), String> {
        #[cfg(test)]
        if TEST_ENGINE.load(Ordering::Relaxed) {
            TEST_RUNS.fetch_add(1, Ordering::Relaxed);
            let mut rgb = input.clone();
            for (p, &a) in rgb.data.chunks_exact_mut(3).zip(hole) {
                if a > 0. {
                    p.copy_from_slice(&[0.75, 0.1, 0.15 + (seed % 7) as f32 * 0.05]);
                }
            }
            return Ok((rgb, remove));
        }
        let model = if remove {
            &lx_ai::registry::REMOVE
        } else {
            &lx_ai::registry::FILL
        };
        let store = if let Some(dir) = std::env::var_os("LX_MASK_MODELS") {
            if !std::path::Path::new(&dir).is_dir() {
                return Err(format!("AI repair model {} is not installed", model.id));
            }
            let s = Store::read_only(dir, cache::folder().join("records")).map_err(failure)?;
            if !s.have(model) {
                return Err(format!("AI repair model {} is not installed", model.id));
            }
            verified(&s, model, || s.verify(model).map_err(failure))?;
            s
        } else {
            if let Some(note) = cache::notice(model)?
                && self.consent != Some(note.as_str())
            {
                self.missing = Some(model);
                return Err(format!(
                    "Download the model for {} in Heal and Clone first",
                    if remove { "AI Remove" } else { "AI Heal" }
                ));
            }
            let s = Store::user().map_err(failure)?;
            verified(&s, model, || {
                s.install_model_until(
                    model.id,
                    |n| Some(n) == self.consent,
                    |p| {
                        // The store counts each file by itself.
                        let before: u64 = model.files.iter()
                            .take_while(|f| f.name != p.file).map(|f| f.bytes).sum();
                        (self.status)(format!(
                            "Downloading · {} of {} MB",
                            (before + p.done) / 1_000_000, model.bytes() / 1_000_000
                        ))
                    },
                    self.stop,
                )
                .map_err(failure)
            })?;
            (self.status)(MAKING.into());
            s
        };
        let _guard = NETWORK.lock().unwrap_or_else(|e| e.into_inner());
        check(self.stop)?;
        let_go_when_idle();
        if remove {
            *HEAL.lock().unwrap_or_else(|e| e.into_inner()) = None;
            let free = lx_ai::runtime::webgpu_free_memory().map_or(0, |(b, _)| b);
            // One already held counts as free: this repair runs it.
            let held = if remove::unet_open() { remove::UNET_ON_CARD } else { 0 };
            let keep = free + held >= ROOM;
            if !keep {
                remove::let_go_unet();
            }
            let mut network = lx_ai::Remove::load(&store, &[Provider::WebGpu]).map_err(failure)?;
            network.set_steps(remove::Steps::Euler25).map_err(failure)?;
            if keep {
                network.keep_unet();
            }
            check(self.stop)?;
            let side = remove_side();
            let result = network
                .remove_window_at(input, hole, seed, side, &mut |n, of| {
                    (self.status)(format!("{MAKING} {}%", 100 * n / of.max(1)))
                })
                .map_err(failure);
            if !keep || result.is_err() {
                remove::let_go_unet();
            }
            #[cfg(test)]
            eprintln!("REAL remove times {:?}", network.times());
            Ok((result?, true))
        } else {
            let at = store.path(model, &model.files[0]);
            let mut warm = HEAL.lock().unwrap_or_else(|e| e.into_inner());
            if warm.as_ref().is_none_or(|(p, _)| *p != at) {
                *warm = Some((at, lx_ai::Fill::load(&store, cache::providers()).map_err(failure)?));
            }
            check(self.stop)?;
            let network = &mut warm.as_mut().unwrap().1;
            let answer = match network.fill_window(input, hole, depth) {
                Ok(a) => a,
                Err(e) => {
                    *warm = None;
                    return Err(failure(e));
                }
            };
            let (rgb, _) = remove::surfaced(input, hole, &answer.image);
            let (rgb, _) = remove::matched(input, hole, &rgb);
            let (rgb, _) = remove::evened(input, hole, &rgb);
            Ok((rgb, answer.scale < 1.))
        }
    }
}

fn remove_side() -> usize {
    if lx_ai::runtime::webgpu_card_memory()
        .is_some_and(|b| b < 66 * ((1u64 << 30) / 10) + remove::CARD_MARGIN)
    {
        512
    } else {
        remove::MAX
    }
}
pub fn can_remove(w: Window, depth: f32) -> bool {
    remove::takes(w.width, w.height, depth)
        && cache::providers().contains(&Provider::WebGpu)
        && !matches!(lx_ai::runtime::webgpu_shader_f16(), Some((false, _)))
        && lx_ai::runtime::webgpu_card_memory().is_none_or(|bytes| {
            let least = if w.width.max(w.height) <= 512 * remove::FACTOR {
                58
            } else {
                66
            };
            bytes >= least * ((1u64 << 30) / 10) + remove::CARD_MARGIN
        })
}

fn encode(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    }
}
fn decode(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
type Matrix = [f32; 9];
fn mul(m: Matrix, v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| m[3 * i] * v[0] + m[3 * i + 1] * v[1] + m[3 * i + 2] * v[2])
}
const ID: Matrix = [1., 0., 0., 0., 1., 0., 0., 0., 1.];
pub fn colour(src: &lx_pipe::raw_input::RawSource) -> (Matrix, Matrix) {
    let xyz = src.metadata.embedded_camera_matrix.or_else(|| {
        src.metadata
            .standard_camera_matrix
            .map(|m| m[..9].try_into().unwrap())
    });
    let Some(m) = xyz else { return (ID, ID) };
    let srgb = [
        0.4124564, 0.3575761, 0.1804375, 0.2126729, 0.7151522, 0.072175, 0.0193339, 0.119192,
        0.9503041,
    ];
    let mut camera: Matrix = std::array::from_fn(|i| {
        let col = i % 3;
        mul(m, [srgb[col], srgb[col + 3], srgb[col + 6]])[i / 3]
    });
    for row in camera.chunks_exact_mut(3) {
        let sum = row.iter().sum::<f32>();
        for x in row {
            *x /= sum;
        }
    }
    let [a, b, c, d, e, f, g, h, i] = camera;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if !det.is_finite() || det.abs() < 1e-7 {
        return (ID, ID);
    }
    (
        [
            e * i - f * h,
            c * h - b * i,
            b * f - c * e,
            f * g - d * i,
            a * i - c * g,
            c * d - a * f,
            d * h - e * g,
            b * g - a * h,
            a * e - b * d,
        ]
        .map(|x| x / det),
        camera,
    )
}

pub fn make(
    engine: &mut impl Engine,
    p: &Patch,
    r: &Region,
    w: Window,
    depth: f32,
    rgba: &[f32],
    (to, from): (Matrix, Matrix),
    remove: bool,
    folder: &std::path::Path,
    limit: u64,
) -> Result<Fill, String> {
    let rect = Rect {
        x: r.x,
        y: r.y,
        w: r.width,
        h: r.height,
    };
    let mut hash = blake3::Hasher::new();
    let model = if remove {
        lx_ai::registry::REMOVE.id
    } else {
        lx_ai::registry::FILL.id
    };
    hash.update(
        format!(
            "repair-v1/{model}/{rect:?}/{w:?}/{depth:?}/{}/{}/",
            p.id, p.seed
        )
        .as_bytes(),
    );
    for slice in [&r.cover[..], rgba, &to, &from] {
        hash.update(bytemuck::cast_slice(slice));
    }
    if remove {
        hash.update(&remove_side().to_le_bytes());
    }
    let key = *hash.finalize().as_bytes();
    if let Some(answer) = OPEN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|(_, _, answers)| answers.fills.iter().find(|(_, fill)| fill.key == key))
        .map(|(_, f)| f.clone())
    {
        return Ok(answer);
    }
    let path = folder.join(format!("{}.lxai", blake3::Hash::from(key)));
    let fill = |rgb| Fill {
        rect,
        key,
        rgb,
        gains: [1.; 3],
    };
    if let Some(data) = WRITERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find_map(|(k, p)| (*k == key).then(|| p.upgrade()).flatten())
    {
        return Ok(fill(data));
    }
    if limit > 0
        && let Some(data) = cache::read_pixels::<u16>(&path, &key, r.cover.len() * 3)
    {
        return Ok(fill(data.into()));
    }
    let n = w.width * w.height;
    if rgba.len() != 4 * n || n == 0 || r.cover.len() != r.width * r.height {
        return Err("Invalid AI repair window".into());
    }
    let mut hole = vec![0.; n];
    let mut indices = vec![None; r.cover.len()];
    for (j, &a) in r.cover.iter().enumerate() {
        let (x, y) = (r.x + j % r.width, r.y + j / r.width);
        if (w.x..w.x + w.width).contains(&x) && (w.y..w.y + w.height).contains(&y) {
            let k = (y - w.y) * w.width + x - w.x;
            indices[j] = Some(k);
            if a > 0. {
                hole[k] = 1.;
            }
        }
    }
    let mut values = Vec::with_capacity(3 * n);
    let mut sum = 0.;
    let mut count = 0;
    let mut raw = Vec::with_capacity(3 * n);
    for (px, &masked) in rgba.chunks_exact(4).zip(&hole) {
        raw.extend_from_slice(&px[..3]);
        let s = mul(to, [px[0], px[1], px[2]]).map(|x| x.max(0.));
        values.extend(s);
        if masked == 0. {
            sum += 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2];
            count += 1;
        }
    }
    let mean = if count > 0 { sum / count as f32 } else { 0.18 };
    let gain = (0.18 / mean.max(1e-4)).clamp(0.25, 16.);
    let input = Rgbf::new(
        w.width,
        w.height,
        values.into_iter().map(|x| encode(x * gain)).collect(),
    );
    let (result, grain) = engine.run(
        &input,
        &hole,
        depth,
        (p.id << 32) ^ u64::from(p.seed),
        remove,
    )?;
    if result.width != w.width
        || result.height != w.height
        || result.data.iter().any(|x| !x.is_finite())
    {
        return Err("Invalid AI repair pixels".into());
    }
    let mut out = vec![0.; 3 * r.cover.len()];
    for (j, k) in indices.iter().enumerate() {
        if let Some(i) = *k {
            let pixel = mul(
                from,
                result
                    .at(i % w.width, i / w.width)
                    .map(|x| decode(x) / gain),
            );
            out[3 * j..3 * j + 3].copy_from_slice(&pixel);
        }
    }
    if grain {
        let known = hole.iter().map(|&a| a == 0.).collect::<Vec<_>>();
        let frame = noise::estimate_picture_noise(&raw, w.width, w.height, &known);
        let inside = r.cover.iter().map(|&x| x > 0.).collect::<Vec<_>>();
        let present = noise::estimate_picture_noise(&out, r.width, r.height, &inside);
        let mask = inside
            .iter()
            .map(|&x| u8::from(x) as f32)
            .collect::<Vec<_>>();
        noise::add_picture_noise(
            &mut out,
            r.width,
            (r.x, r.y),
            &mask,
            &frame,
            &present,
            p.id ^ (u64::from(p.seed) << 40),
        );
    }
    let mut data = vec![0u16; out.len()];
    for (j, k) in indices.into_iter().enumerate() {
        if let Some(i) = k
            && r.cover[j] > 0.
        {
            for c in 0..3 {
                let delta = (out[3 * j + c] - raw[3 * i + c]) * r.cover[j];
                data[3 * j + c] = half::f16::from_f32(delta.clamp(-65504., 65504.)).to_bits();
            }
        }
    }
    let data: Arc<[u16]> = data.into();
    if limit >= 2 * data.len() as u64 + 64 {
        let saved = data.clone();
        {
            let mut writers = WRITERS.lock().unwrap_or_else(|e| e.into_inner());
            writers.push((key, Arc::downgrade(&saved)));
        }
        std::thread::spawn(move || {
            if cache::write_entry(&path, &key, &saved).is_ok() {
                cache::trim(path.parent().unwrap(), limit);
            }
            WRITERS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|(_, p)| !p.ptr_eq(&Arc::downgrade(&saved)));
        });
    }
    Ok(fill(data))
}

#[derive(Clone, Default)]
pub struct Answers {
    pub fills: Vec<(u64, Fill)>,
    pub fallback: Vec<u64>,
}
impl Answers {
    pub fn attach(&self, h: &mut lx_history::History, st: &SemanticState) {
        let base = st.temperature_baseline.gains;
        let current = st.wb_preset.temperature_gains().map_or(base, |x| x.0);
        for p in &mut h.retouch.patches {
            if ai(p)
                && let Some((_, f)) = self.fills.iter().find(|(id, _)| *id == p.id)
            {
                let mut fill = f.clone();
                fill.gains = std::array::from_fn(|i| {
                    if base[i].is_normal() {
                        (current[i] / base[i]) as f32
                    } else {
                        1.
                    }
                });
                p.fill = Some(fill);
            }
        }
    }
}
type Sensor = std::sync::Weak<lx_pipe::raw_input::RawSource>;
static WRITERS: Mutex<Vec<([u8; 32], std::sync::Weak<[u16]>)>> = Mutex::new(Vec::new());
static OPEN: Mutex<Option<(Sensor, u64, Answers)>> = Mutex::new(None);
pub fn release_previous(sensor: &Sensor) {
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    if open.as_ref().is_some_and(|(s, _, _)| !s.ptr_eq(sensor)) {
        *open = None;
    }
}
pub fn publish(sensor: Sensor, key: u64, answers: Answers) {
    *OPEN.lock().unwrap_or_else(|e| e.into_inner()) = Some((sensor, key, answers));
}
pub fn lookup(source: &Arc<lx_pipe::raw_input::RawSource>, key: Option<u64>) -> Option<Answers> {
    let guard = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    let (s, k, a) = guard.as_ref()?;
    (s.ptr_eq(&Arc::downgrade(source)) && key.is_none_or(|key| key == *k)).then(|| a.clone())
}

#[cfg(test)]
pub fn wait_for_writes() {
    for _ in 0..500 {
        if WRITERS.lock().unwrap().is_empty() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("AI repair writer stalled");
}
#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Fake(usize);
    impl Engine for Fake {
        fn run(
            &mut self,
            input: &Rgbf,
            hole: &[f32],
            depth: f32,
            seed: u64,
            remove: bool,
        ) -> Result<(Rgbf, bool), String> {
            self.0 += 1;
            assert_eq!(depth, lx_ai::fill::depth(hole, input.width, input.height));
            assert_eq!(seed, 7 << 32 | 3);
            assert!(hole.iter().all(|&v| v == 0. || v == 1.));
            let mut answer = input.clone();
            for (pixel, &mask) in answer.data.chunks_exact_mut(3).zip(hole) {
                if mask > 0. {
                    pixel.copy_from_slice(&[0.4, 0.6, 0.8]);
                }
            }
            Ok((answer, remove))
        }
    }
    #[test]
    fn ai_repair_cache_and_cover() {
        let mut p = Patch {
            id: 7,
            points: vec![[0.5, 0.4]],
            method: Method::AiHeal,
            seed: 3,
            radius: 0.09,
            ..Default::default()
        };
        let r = p.region(251, 201).unwrap();
        let (w, d) = window_for(&r, 251, 201);
        let input = vec![0.24; 4 * w.width * w.height];
        let dir = tempfile::tempdir().unwrap();
        let mut fake = Fake::default();
        let run = |engine: &mut Fake| {
            make(
                engine,
                &p,
                &r,
                w,
                d,
                &input,
                (ID, ID),
                false,
                dir.path(),
                10000000,
            )
            .unwrap()
        };
        let a = run(&mut fake);
        let path = dir
            .path()
            .join(format!("{}.lxai", blake3::Hash::from(a.key)));
        for _ in 0..200 {
            if path.is_file() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        wait_for_writes();
        assert_eq!(run(&mut fake).rgb, a.rgb);
        assert_eq!(fake.0, 1);
        std::fs::write(&path, b"damaged").unwrap();
        assert_eq!(run(&mut fake).rgb, a.rgb);
        assert_eq!(fake.0, 2);
        for _ in 0..200 {
            if std::fs::metadata(&path).unwrap().len() > 64 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        p.fill = Some(a);
        let mut edit = lx_semantic::retouch::Retouch::default();
        edit.patches.push(p);
        let mut replay = lx_semantic::retouch::Replay::default();
        let view = Rect {
            x: 0,
            y: 0,
            w: 251,
            h: 201,
        };
        let mut frame = vec![0.24f32; 251 * 201 * 4];
        replay
            .prepare(1, (251, 201), &edit, view, |_, v| {
                v.fill(0.24);
                Ok::<_, ()>(())
            })
            .unwrap();
        replay.runs(view, |i, v| frame[i..i + v.len()].copy_from_slice(v));
        for (i, px) in frame.chunks_exact(4).enumerate() {
            let (x, y) = (i % 251, i / 251);
            let inside = (r.x..r.x + r.width).contains(&x)
                && (r.y..r.y + r.height).contains(&y)
                && r.cover[(y - r.y) * r.width + x - r.x] > 0.;
            if !inside {
                assert_eq!(px, &[0.24; 4]);
            }
            assert_eq!(px[3], 0.24);
        }
        assert_ne!(frame[4 * (100 * 251 + 125)], 0.24);
    }
}
