//! Local RAW AI denoise for Develop. Inference lives in `lx-ai`; the
//! native GPU pipe consumes the camera RGB this module produces.

use lx_ai::denoise::RawMosaic;
use lx_ai::{Denoiser, Provider, Store, denoiser_for};

/// WebGPU first on Windows x64 when the runtime offers it, with the CPU
/// as fallback. A macOS build inserts Core ML ahead of this list.
pub fn providers() -> &'static [Provider] {
    if cfg!(all(windows, target_arch = "x86_64")) && Provider::is_available(Provider::WebGpu) {
        &[Provider::WebGpu, Provider::Cpu]
    } else {
        &[Provider::Cpu]
    }
}

/// The registered Bayer or X-Trans network for `tier` (`fast`,
/// `balanced` or `best`).
pub fn model(tier: &str, xtrans: bool) -> Result<&'static lx_ai::Model, String> {
    denoiser_for(tier, xtrans).ok_or_else(|| format!("unknown AI denoise tier {tier}"))
}

/// Open the tier from `store` on [`providers`].
pub fn load(store: &Store, tier: &str, xtrans: bool) -> Result<Denoiser, String> {
    Denoiser::from_store(store, model(tier, xtrans)?, providers())
        .map_err(|error| error.to_string())
}

/// Demosaic and denoise a prepared mosaic. `stop` is asked before each tile.
pub fn run(
    denoiser: &mut Denoiser,
    mosaic: RawMosaic<'_>,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<f32>, String> {
    denoiser
        .run_prepared(mosaic, stop)
        .map_err(|error| error.to_string())
}

/// Replace demosaic with the loaded denoiser on a native GPU pipe.
/// Pass `None` to return to the regular demosaic.
pub fn apply_to_pipe(
    pipe: &mut lx_pipe::gpu::GpuPipe,
    setup: Option<(&mut Denoiser, RawMosaic<'_>)>,
    stop: &dyn Fn() -> bool,
) -> Result<(), String> {
    pipe.set_native_ai_denoise(setup, stop)
        .map_err(|error| error.to_string())
}

use lx_ai::raw::{CfaColor, CfaPattern};
use lx_history::{AiCamera, DenoisePair};
use lx_pipe::{raw_input::RawSource, raw_prefix};
use lx_semantic::{Noise, NoiseMode};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

static NETWORK_RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[doc(hidden)]
pub fn network_runs() -> usize {
    NETWORK_RUNS.load(Ordering::Relaxed)
}

pub(crate) fn small_card(bytes: Option<u64>) -> bool {
    bytes.is_some_and(|b| b < (8 << 30))
}

fn with_cpu_retry<T>(
    preferred: &[Provider],
    stop: &dyn Fn() -> bool,
    infer: impl Fn(&[Provider]) -> Result<T, String>,
) -> Result<T, String> {
    match infer(preferred) {
        Err(_) if !stop() && preferred.first() != Some(&Provider::Cpu) => infer(&[Provider::Cpu]),
        other => other,
    }
}

pub(crate) fn tier(i: u8) -> &'static str {
    ["fast", "balanced", "best"][i.min(2) as usize]
}

pub(crate) fn seed(iso: f32) -> u16 {
    if !iso.is_finite() || iso <= 0. {
        return 10000;
    }
    let stops =
        ((iso.max(1.).log2() - 200f32.log2()) / (3200f32.log2() - 200f32.log2())).clamp(0., 1.);
    ((0.35 + stops * 0.65) * 10000.).round() as u16
}

pub(crate) fn notice(m: &lx_ai::Model) -> Result<Option<String>, String> {
    if std::env::var_os("LX_MASK_MODELS").is_some() {
        return Ok(None);
    }
    let store = Store::user().map_err(|e| e.to_string())?;
    let note = m.license_note();
    Ok((!store.have(m)
        || !fs::read_to_string(store.dir(m).join(m.license_file())).is_ok_and(|s| s == note))
    .then_some(note))
}

fn profile(stage: &str, start: Instant) {
    if std::env::var_os("LX_NOISE_PROFILE").is_some() {
        eprintln!("AI {stage} {:?}", start.elapsed());
    }
}

// Fixed chunks keep this digest independent of the worker count.
fn checksum(bytes: &[u8]) -> [u8; 32] {
    const CHUNK: usize = 1024 * 1024;
    let hashes = lx_par::par_map_index(bytes.len().div_ceil(CHUNK), 1, |i| {
        *blake3::hash(&bytes[i * CHUNK..bytes.len().min((i + 1) * CHUNK)]).as_bytes()
    });
    *blake3::hash(bytemuck::cast_slice(&hashes)).as_bytes()
}

fn read_entry(path: &Path, key: &[u8; 32], samples: usize) -> Option<Vec<f32>> {
    read_pixels(path,key,samples)
}
pub(crate) fn read_pixels<T:bytemuck::Pod>(path:&Path,key:&[u8;32],samples:usize)->Option<Vec<T>>{
    let mut file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() != samples.checked_mul(std::mem::size_of::<T>())?.checked_add(64)? as u64 {
        return None;
    }
    let mut header = [0; 64];
    file.read_exact(&mut header).ok()?;
    if header[..32] != *key {
        return None;
    }
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(samples).ok()?;
    pixels.resize(samples, T::zeroed());
    let data = bytemuck::cast_slice_mut(&mut pixels);
    file.read_exact(data).ok()?;
    if checksum(data) != header[32..] {
        return None;
    }
    Some(pixels)
}

pub(crate) fn write_entry<T:bytemuck::Pod>(path: &Path, key: &[u8; 32], pixels: &[T]) -> std::io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        let bytes = bytemuck::cast_slice(pixels);
        file.write_all(key)?;
        file.write_all(&checksum(bytes))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(crate) fn trim(dir: &Path, limit: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let path = e.path();
            (m.is_file() && path.extension()? == "lxai").then_some((
                m.modified().ok()?,
                m.len(),
                path,
            ))
        })
        .collect();
    files.sort_by_key(|f| f.0);
    let mut size = files.iter().map(|f| f.1).sum::<u64>();
    for (_, bytes, path) in files {
        if size <= limit {
            break;
        }
        if fs::remove_file(path).is_ok() {
            size -= bytes;
        }
    }
}

pub(crate) fn folder() -> std::path::PathBuf {
    crate::default_paths().cache.join("ai-denoise")
}
pub(crate) fn limit() -> u64 {
    fs::read_to_string(folder().join("limit-gb"))
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(10)
        .min(1000)
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct PairKey {
    tier: u8,
    ca: bool,
    hot: u8,
}

impl PairKey {
    pub(crate) fn new(source: &RawSource, tier: u8, (ca,hot): (bool,u8)) -> Self {
        Self { tier, hot, ca: ca && raw_prefix::supports_bayer_ca(source) }
    }
}

impl From<u8> for PairKey {
    fn from(tier: u8) -> Self { Self { tier, hot: 0, ca: false } }
}

#[derive(Default)]
pub(crate) struct Kept(Option<(PairKey, Arc<DenoisePair>)>);

pub(crate) fn wanted(noise: Noise) -> bool {
    noise.mode == NoiseMode::Ai && (noise.ai_luma != Some(0) || noise.ai_color != 0)
}

impl Kept {
    // This path also runs for samples, detail windows and history replays.
    pub(crate) fn resolve(&mut self, source: &Arc<RawSource>, noise: Noise, ca: (bool,u8)) -> Option<AiCamera> {
        if !wanted(noise) {
            return None;
        }
        let key = PairKey::new(source, noise.tier, ca);
        if self.0.as_ref().is_none_or(|(t, _)| *t != key) {
            self.0 = lookup(source, key).map(|pair| (key, pair));
        }
        Some(AiCamera {
            pair: self.0.as_ref()?.1.clone(),
            amounts: [
                noise.ai_luma.unwrap_or_else(|| seed(source.metadata.iso)),
                100 * u16::from(noise.ai_color),
            ],
        })
    }

    // Only output jobs may block. Pin their result until the job finishes.
    pub(crate) fn require(
        &mut self,
        source: &Arc<RawSource>,
        noise: Noise,
        ca: (bool,u8),
        cancel: &Arc<AtomicBool>,
    ) -> Result<(), String> {
        if wanted(noise) && self.resolve(source, noise, ca).is_none() {
            let key = PairKey::new(source, noise.tier, ca);
            let pair = prepare(source, key, None, cancel, &|_| {})?;
            self.0 = Some((key, pair));
        }
        Ok(())
    }
}

// Only the open photo publishes here. Never hold this lock for I/O, inference,
// RAM queries or destruction of a sensor-sized allocation.
type Handoff = (std::sync::Weak<RawSource>, Vec<(PairKey, Arc<DenoisePair>)>);
static LAST: Mutex<Handoff> = Mutex::new((std::sync::Weak::new(), Vec::new()));

pub(crate) fn lookup(source: &Arc<RawSource>, tier: PairKey) -> Option<Arc<DenoisePair>> {
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if !last.0.ptr_eq(&Arc::downgrade(source)) {
        return None;
    }
    last.1
        .iter()
        .find(|(t, _)| *t == tier)
        .map(|(_, pair)| pair.clone())
}

pub(crate) fn publish(source: &Arc<RawSource>, tier: impl Into<PairKey>, pair: Arc<DenoisePair>) {
    let tier = tier.into();
    let bytes = (pair.plain.len() + pair.network.len()) as u64 * 4;
    let capacity = if lx_ai::ram::available().is_some_and(|free| free > bytes + (512 << 20)) {
        2
    } else {
        1
    };
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if !last.0.ptr_eq(&Arc::downgrade(source)) {
        return;
    }
    let mut old = std::mem::take(&mut last.1);
    if capacity == 2
        && let Some(i) = old.iter().rposition(|(t, _)| *t != tier)
    {
        last.1.push(old.remove(i));
    }
    last.1.push((tier, pair));
    drop(last);
}

pub(crate) fn release_previous(source: &std::sync::Weak<RawSource>) {
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if !last.0.ptr_eq(source) {
        let old = std::mem::replace(&mut *last, (source.clone(), Vec::new()));
        drop(last);
        drop(old);
    }
}

#[cfg(test)]
pub(crate) fn forget_pair() {
    release_previous(&std::sync::Weak::new());
}

pub(crate) const NEED_MODEL: &str = "AI denoise model is not installed. Download it in Develop.";
fn pattern(raw: &raw_prefix::RawPrefix) -> Result<CfaPattern, String> {
    let n = if raw.filters == 9 { 6 } else { 2 };
    let mut colors = Vec::new();
    for y in 0..n {
        for x in 0..n {
            let index = if raw.filters == 9 {
                raw.xtrans.ok_or("Missing X-Trans pattern")?[y][x]
            } else {
                ((raw.filters >> (2 * (2 * y + x))) & 3) as u8
            };
            colors.push(match index {
                0 => CfaColor::Red,
                1 | 3 => CfaColor::Green,
                2 => CfaColor::Blue,
                _ => return Err("Unsupported sensor".into()),
            });
        }
    }
    let p = CfaPattern::new(n, n, colors).map_err(|e| e.to_string())?;
    if !p.is_xtrans() && !lx_ai::raw::is_bayer(&p) {
        return Err("Unsupported sensor".into());
    }
    Ok(p)
}

pub(crate) fn prepare(
    source: &Arc<RawSource>,
    variant: impl Into<PairKey>,
    consent: Option<&str>,
    cancel: &Arc<AtomicBool>,
    status: &dyn Fn(String),
) -> Result<Arc<DenoisePair>, String> {
    let stop = || cancel.load(Ordering::Relaxed);
    let check = || {
        if stop() {
            Err("Cancelled".to_owned())
        } else {
            Ok(())
        }
    };
    check()?;
    if source.input.filters == 0 || source.metadata.four_bayer {
        return Err("AI needs a Bayer or X-Trans RAW".into());
    }
    let variant = variant.into();
    let t = variant.tier;
    if let Some(pair) = lookup(source, variant) {
        return Ok(pair);
    }
    let need = source.input.width as u64 * source.input.height as u64
        * if variant.ca { 60 } else { 48 } + (512 << 20);
    if lx_ai::ram::available().is_some_and(|free| free < need) {
        return Err("Not enough memory for AI denoise".into());
    }
    let started = Instant::now();
    let mut history = source
        .history(Default::default())
        .map_err(|e| e.to_string())?;
    if variant.ca {
        history.add_module("cacorrect").map_err(|e| e.to_string())?;
        history.set_enabled("cacorrect", true).map_err(|e| e.to_string())?;
    }
    if variant.hot != 0 {
        history.add_module("hotpixels").map_err(|e|e.to_string())?;
        history.set_enabled("hotpixels",true).map_err(|e|e.to_string())?;
        for (field,value) in hot_fields(variant.hot) {
            history.set_param("hotpixels",field,value).map_err(|e|e.to_string())?;
        }
    }
    let mut normalized = None;
    let raw = raw_prefix::process(source, &history, |op, r| {
        if op == "rawprepare" {
            normalized = Some(r.pixels.clone())
        }
    })?;
    let normalized = normalized.ok_or("AI needs a normalized RAW mosaic")?;
    let pattern = pattern(&raw)?;
    let [r, g, b, _] = raw.temperature.map_or([1.; 4], |v| v.coeffs);
    let gains = [r, g, b];
    let m = model(tier(t), pattern.is_xtrans())?;
    profile("preparation", started);
    let hashing = Instant::now();
    let mut hash = Sha256::new();
    hash.update(b"LX-AI-camera-v3");
    if variant.hot != 0 { hash.update(b"hotpixels-v1"); hash.update([variant.hot]); }
    if variant.ca { hash.update(b"cacorrect-v2-two-passes"); }
    hash.update(m.id);
    hash.update(format!(
        "{:?}/{:?}/{:?}",
        providers(),
        std::env::var_os("LUMINEXIS_DENOISE_TILE"),
        std::env::var_os("LUMINEXIS_DENOISE_FP32")
    ));
    for f in m.files {
        hash.update(f.sha256)
    }
    hash.update(format!("{pattern:?}"));
    hash.update(bytemuck::cast_slice(&[raw.width, raw.height]));
    hash.update(bytemuck::cast_slice(&gains));
    hash.update(checksum(bytemuck::cast_slice(&normalized)));
    hash.update(checksum(bytemuck::cast_slice(&raw.pixels)));
    let key: [u8; 32] = hash.finalize().into();
    check()?;
    // A photo reopened before its entry is on disk takes the pair from the writer.
    let saving = SAVING.lock().unwrap_or_else(|e| e.into_inner())
        .iter().find_map(|w| w.upgrade().filter(|p| p.key == key));
    if let Some(pair) = saving {
        return Ok(pair);
    }
    let path = folder().join(format!("{:x}.lxai", Sha256::digest(key)));
    profile("key hash", hashing);
    let samples = raw.pixels.len() * 3;
    let reader = if limit() > 0 && path.is_file() {
        let path = path.clone();
        Some(std::thread::spawn(move || {
            let read = Instant::now();
            let result = read_entry(&path, &key, samples);
            profile("read and verify", read);
            result
        }))
    } else {
        None
    };
    let demosaic = Instant::now();

    let size = [raw.width, raw.height];
    let maximum = raw.processed_maximum;
    // The network reads the mosaic the ordinary demosaic reads, with blown
    // samples already recovered. Raw clipped samples come out pink and green.
    let (source_width,source_cfa) = (raw.width,raw.xtrans);
    let mut recovered = if variant.ca {
        raw_prefix::corrected_ai_mosaic(source, &history, raw.clone())?
    } else { Arc::clone(&raw.pixels) };
    let rgba = raw_prefix::camera_rgb(
        source,
        &history,
        raw,
        None,
        lx_op_finalscale::Interpolator::FRESH_CONFIG,
        |r| if !variant.ca { recovered = r.pixels.clone() },
    )?
    .pixels;
    if variant.hot != 0 {
        raw_prefix::repair_hot_pixels(&history, &mut recovered, source_width, source_cfa, [0;2])?;
    }
    let mut plain = vec![0.; rgba.len() / 4 * 3];
    lx_par::par_bands_mut(&mut plain, 3, 4096, |first, band| {
        for (out, p) in band
            .chunks_exact_mut(3)
            .zip(rgba[first * 4..].chunks_exact(4))
        {
            out.copy_from_slice(&p[..3]);
        }
    });
    drop(rgba);
    let plain = Arc::new(plain);
    check()?;
    profile("recovery, demosaic and RGB packing", demosaic);
    let entry = reader.and_then(|job| job.join().ok().flatten());
    let miss = entry.is_none();
    if miss && consent.is_none() && notice(m)?.is_some() {
        return Err(NEED_MODEL.into());
    }
    let network = if let Some(rgb) = entry {
        rgb
    } else {
        let store = if let Some(root) = std::env::var_os("LX_MASK_MODELS") {
            let store =
                Store::read_only(root, folder().join("records")).map_err(|e| e.to_string())?;
            store.verify(m).map_err(|e| e.to_string())?;
            store
        } else {
            let store = Store::user().map_err(|e| e.to_string())?;
            store
                .install_model_until(
                    m.id,
                    |note| Some(note) == consent,
                    |p| status(format!("Downloading · {} MB", p.done / 1_000_000)),
                    cancel,
                )
                .map_err(|e| e.to_string())?;
            store
        };
        check()?;
        let _network=crate::ai_repair::NETWORK.lock().unwrap_or_else(|e|e.into_inner());
        check()?;
        crate::ai_repair::let_go();
        let infer = |providers: &[Provider]| {
            let loading = Instant::now();
            let mut d = Denoiser::from_store(&store, m, providers).map_err(|e| e.to_string())?;
            profile("model load", loading);
            // A photo change during the load must not start a run on the card.
            check()?;
            let gpu = d.provider() != Provider::Cpu;
            let start = Instant::now();
            let tile = std::cell::Cell::new(0usize);
            let tiling = d.tiling();
            let (step, dx, dy) = if pattern.is_xtrans() {
                let (x, y) =
                    lx_ai::denoise::xtrans_offset(&pattern).ok_or("Invalid X-Trans phase")?;
                (tiling.xtrans().0, (6 - x) % 6, (6 - y) % 6)
            } else {
                let (x, y) = lx_ai::denoise::rggb_offset(&pattern).ok_or("Invalid Bayer phase")?;
                (tiling.tile.max(32) & !1, 2 * x, 2 * y)
            };
            let total =
                (size[0] as usize + dx).div_ceil(step) * (size[1] as usize + dy).div_ceil(step);
            NETWORK_RUNS.fetch_add(1, Ordering::Relaxed);
            let rgb = run(
                &mut d,
                RawMosaic {
                    normalized: &normalized,
                    prepared: &recovered,
                    width: size[0] as usize,
                    height: size[1] as usize,
                    pattern: &pattern,
                    gains,
                },
                &|| {
                    let i = tile.get();
                    if i > 0 {
                        status(format!(
                            "Denoising \u{b7} {}%",
                            ((i - 1) * 100 / total).min(99)
                        ))
                    }
                    tile.set(i + 1);
                    stop()
                },
            )?;
            profile("network", start);
            status(if gpu {
                "Runs on the graphics card".into()
            } else {
                format!(
                    "Runs on the processor, about {:.0} seconds",
                    start.elapsed().as_secs_f64().ceil()
                )
            });
            Ok::<_, String>(rgb)
        };
        let rgb = with_cpu_retry(providers(), &stop, infer)?;
        check()?;
        if rgb.len() != recovered.len() * 3 || !rgb.iter().all(|v| v.is_finite()) {
            return Err("Invalid AI result".into());
        }
        rgb
    };
    check()?;
    let pair = Arc::new(DenoisePair {
        key,
        size,
        maximum,
        plain,
        network,
        fit: Default::default(),
        blends: Default::default(),
    });
    if miss && limit() * 1_000_000_000 >= pair.network.len() as u64 * 4 + 64 {
        let pending = pair.clone();
        {
            let mut saving = SAVING.lock().unwrap_or_else(|e| e.into_inner());
            saving.retain(|w| w.strong_count() > 0);
            saving.push(Arc::downgrade(&pair));
        }
        WRITING.fetch_add(1, Ordering::AcqRel);
        if std::thread::Builder::new()
            .name("AI cache write".into())
            .spawn(move || {
                let writing = Instant::now();
                if write_entry(&path, &key, &pending.network).is_ok() {
                    trim(&folder(), limit() * 1_000_000_000);
                }
                profile("write", writing);
                WRITING.fetch_sub(1, Ordering::Release);
            })
            .is_err()
        {
            WRITING.fetch_sub(1, Ordering::Release);
        }
    }
    Ok(pair)
}

/// Pairs whose entry was handed to the writer. The writer keeps its pair alive until the
/// file has its final name, so either this list or the disk has the result.
static SAVING: Mutex<Vec<std::sync::Weak<DenoisePair>>> = Mutex::new(Vec::new());
static WRITING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
pub(crate) fn wait_for_cache() {
    let start = Instant::now();
    while WRITING.load(Ordering::Acquire) != 0 {
        assert!(start.elapsed().as_secs() < 60);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ai_denoise_cache_integrity() {
        let tmp = crate::test_support::scratch("ai-pair-");
        let path = tmp.path().join("one.lxai");
        let key = [7; 32];
        let rgb = [-0.5, 0.31, 1.7];
        write_entry(&path, &key, &rgb).unwrap();
        assert_eq!(read_entry(&path, &key, 3).unwrap(), rgb);
        assert!(read_entry(&path, &[8; 32], 3).is_none());
        let mut data = fs::read(&path).unwrap();
        data[65] ^= 1;
        fs::write(&path, &data).unwrap();
        assert!(read_entry(&path, &key, 3).is_none());
        fs::write(&path, &data[..63]).unwrap();
        assert!(read_entry(&path, &key, 3).is_none());
        write_entry(&path, &key, &rgb).unwrap();
        assert_eq!(read_entry(&path, &key, 3).unwrap(), rgb);
        let newer = tmp.path().join("two.lxai");
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(100))
            .unwrap();
        write_entry(&newer, &key, &rgb).unwrap();
        trim(tmp.path(), 76);
        assert!(newer.exists() && !path.exists());
    }

    #[test]
    fn ai_denoise_retry() {
        let calls = std::cell::Cell::new(0);
        let retry = |providers: &[Provider]| {
            calls.set(calls.get() + 1);
            if providers[0] == Provider::Cpu {
                Ok(42)
            } else {
                Err("GPU allocation failed".to_owned())
            }
        };
        assert_eq!(
            with_cpu_retry(&[Provider::WebGpu], &|| false, retry).unwrap(),
            42
        );
        assert_eq!(calls.get(), 2);
        assert!(with_cpu_retry(&[Provider::WebGpu], &|| true, retry).is_err());
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn ai_denoise_defaults_and_small_card() {
        assert!(small_card(Some(4 << 30)));
        assert!(!small_card(Some(8 << 30)));
        use lx_ai::denoise::{SMALL_TILE, Tier, choose_tile};
        assert_eq!(
            [0., 100., 200., 800., 3200., 6400.].map(seed),
            [10000, 3500, 3500, 6750, 10000, 10000]
        );
        assert_eq!(
            choose_tile(
                Provider::WebGpu,
                None,
                Tier::Best,
                Some(4 << 30),
                None,
                None
            )
            .0,
            SMALL_TILE
        );
    }
}

pub(crate) fn hot_fields(mode: u8) -> [(&'static str,f64);2] {
    [("threshold",if mode == 2 {0.02} else {0.05}), ("permissive",f64::from(mode==2))]
}
