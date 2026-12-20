//! Live swap of sharpen and exposure inside darktable's pipe. Originals are
//! only read. There is one engine per process, so every test here holds
//! [`PIPE`]; the swap table and the develop are process-wide state.

use lx_dtbridge::{Engine, ImageF32, ImageId, ProcessArgs, ProcessOutcome, RenderSize};
use lx_pipe::apply_swap_spec;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

/// Serialises the tests in this file. darktable's develop, preview pipe and
/// swap table are process-wide, so two tests must never render at once.
static PIPE: Mutex<()> = Mutex::new(());

fn pipe() -> MutexGuard<'static, ()> {
    PIPE.lock().unwrap_or_else(|err| err.into_inner())
}

// The Leica M10 working copy in the shared bench corpus (same bytes as
// spikes/s3_oracle/fixtures/leica_m10.dng); the test hashes it before and after.
const LEICA: &str = concat!(env!("CARGO_MANIFEST_DIR"), r"\..\..\..\bench\work\corpus\leica.dng");
const NIKON: &str = r"C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF";

struct Raw {
    name: &'static str,
    path: &'static str,
}

const RAWS: &[Raw] = &[
    Raw { name: "nikon_d750", path: NIKON },
    Raw { name: "leica_m10", path: LEICA },
];

struct Case {
    radius: f64,
    amount: f64,
    threshold: f64,
}

const CASES: &[Case] = &[
    Case { radius: 2.0, amount: 0.5, threshold: 0.5 },
    Case { radius: 4.0, amount: 1.5, threshold: 0.0 },
    Case { radius: 0.8, amount: 0.25, threshold: 2.0 },
    Case { radius: 8.0, amount: 1.0, threshold: 0.1 },
];

fn engine() -> &'static Engine {
    static ENG: OnceLock<Engine> = OnceLock::new();
    ENG.get_or_init(|| {
        let runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
        let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        let config = scratch.join("p301").join("config");
        let cache = scratch.join("p301").join("cache");
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&cache).unwrap();
        Engine::start(&runtime, &config, &cache).unwrap_or_else(|err| panic!("Engine::start: {err}"))
    })
}

fn sha256(message: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    fn compress(state: &mut [u32; 8], chunk: &[u8]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut a = *state;
        for i in 0..64 {
            let s1 = a[4].rotate_right(6) ^ a[4].rotate_right(11) ^ a[4].rotate_right(25);
            let ch = (a[4] & a[5]) ^ (!a[4] & a[6]);
            let t1 = a[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a[0].rotate_right(2) ^ a[0].rotate_right(13) ^ a[0].rotate_right(22);
            let maj = (a[0] & a[1]) ^ (a[0] & a[2]) ^ (a[1] & a[2]);
            let t2 = s0.wrapping_add(maj);
            a[7] = a[6];
            a[6] = a[5];
            a[5] = a[4];
            a[4] = a[3].wrapping_add(t1);
            a[3] = a[2];
            a[2] = a[1];
            a[1] = a[0];
            a[0] = t1.wrapping_add(t2);
        }
        for i in 0..8 {
            state[i] = state[i].wrapping_add(a[i]);
        }
    }
    let mut state = [
        0x6a09e667u32, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (message.len() as u64).wrapping_mul(8);
    let mut offset = 0;
    while offset + 64 <= message.len() {
        compress(&mut state, &message[offset..offset + 64]);
        offset += 64;
    }
    let mut tail = [0u8; 128];
    let rest = message.len() - offset;
    tail[..rest].copy_from_slice(&message[offset..]);
    tail[rest] = 0x80;
    let tail_len = if rest + 1 <= 56 { 64 } else { 128 };
    tail[tail_len - 8..tail_len].copy_from_slice(&bit_len.to_be_bytes());
    compress(&mut state, &tail[..64]);
    if tail_len == 128 {
        compress(&mut state, &tail[64..]);
    }
    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xf) as usize] as char);
    }
    out
}

fn file_sha(path: &Path) -> (String, u64) {
    let bytes = fs::read(path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    (hex(&sha256(&bytes)), bytes.len() as u64)
}

fn dir_names(dir: &Path) -> Vec<(String, u64)> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        names.push((entry.file_name().to_string_lossy().into_owned(), entry.metadata().unwrap().len()));
    }
    names.sort();
    names
}

fn hash_image(img: &ImageF32) -> String {
    let mut bytes = Vec::with_capacity(img.data.len() * 4);
    for v in &img.data {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    hex(&sha256(&bytes))
}

struct RgbDiff {
    bits: usize,
    alpha_bits: usize,
}

fn rgb_diff(a: &ImageF32, b: &ImageF32) -> RgbDiff {
    assert_eq!((a.w, a.h, a.channels), (b.w, b.h, b.channels));
    let mut bits = 0usize;
    let mut alpha_bits = 0usize;
    let n = a.w as usize * a.h as usize;
    for i in 0..n {
        for c in 0..3 {
            if a.data[i * 4 + c].to_bits() != b.data[i * 4 + c].to_bits() {
                bits += 1;
            }
        }
        if a.data[i * 4 + 3].to_bits() != b.data[i * 4 + 3].to_bits() {
            alpha_bits += 1;
        }
    }
    RgbDiff { bits, alpha_bits }
}

fn set_sharpen(id: ImageId, case: &Case) {
    let engine = engine();
    engine.set_param(id, "sharpen", "radius", case.radius).unwrap();
    engine.set_param(id, "sharpen", "amount", case.amount).unwrap();
    engine.set_param(id, "sharpen", "threshold", case.threshold).unwrap();
}

fn render_pair(id: ImageId, size: RenderSize) -> (ImageF32, ImageF32) {
    let engine = engine();
    let preview = match size {
        RenderSize::Fit(w, h) => engine.preview_render(id, RenderSize::Fit(w, h)).unwrap(),
        RenderSize::Full => panic!("preview has no full-resolution path"),
    };
    let export = engine.render(id, size).unwrap();
    (preview, export)
}

fn render_export(id: ImageId, size: RenderSize) -> ImageF32 {
    engine().render(id, size).unwrap()
}

fn sentinel(args: ProcessArgs<'_>) -> ProcessOutcome {
    let n = args.input.len().min(args.output.len());
    args.output[..n].copy_from_slice(&args.input[..n]);
    let step = if args.channels > 0 { args.channels as usize } else { 4 };
    let mut i = 0;
    while i < n {
        args.output[i] = args.input[i] + 50.0;
        i += step;
    }
    ProcessOutcome::Done
}

/// Declines every piece, so darktable must run each module's own process.
/// The result has to be bit-identical to a stock render.
fn decline(_: ProcessArgs<'_>) -> ProcessOutcome {
    ProcessOutcome::FallBackToStock
}

/// One exposure case: EV and the manual black level, both set through
/// introspection on the committed params (non-zero black on both images).
struct ExposureCase {
    ev: f64,
    nikon_black: f64,
    leica_black: f64,
}

const EXPOSURE_CASES: &[ExposureCase] = &[
    ExposureCase { ev: -1.0, nikon_black: -0.000244140625, leica_black: -0.000244140625 },
    ExposureCase { ev: 0.7, nikon_black: -0.05, leica_black: -0.05 },
    ExposureCase { ev: 2.0, nikon_black: 0.02, leica_black: -0.2 },
];

fn set_exposure(id: ImageId, case: &ExposureCase, black: f64) {
    let engine = engine();
    engine.set_param(id, "exposure", "mode", 0.0).unwrap();
    engine.set_param(id, "exposure", "exposure", case.ev).unwrap();
    engine.set_param(id, "exposure", "black", black).unwrap();
}

fn black_for(raw: &Raw, case: &ExposureCase) -> f64 {
    if raw.name == "nikon_d750" { case.nikon_black } else { case.leica_black }
}

/// Records the originals and checks afterwards that they are untouched.
struct Originals(Vec<(String, u64, Vec<(String, u64)>, PathBuf)>);

impl Originals {
    fn take() -> Self {
        let mut v = Vec::new();
        for raw in RAWS {
            let path = Path::new(raw.path);
            assert!(path.is_file(), "missing {}", path.display());
            let (hash, len) = file_sha(path);
            let names = dir_names(path.parent().unwrap());
            eprintln!("hash before {} {hash} len {len}", raw.name);
            v.push((hash, len, names, path.to_path_buf()));
        }
        Self(v)
    }

    fn verify(&self) {
        for (hash, len, names, path) in &self.0 {
            let (after, after_len) = file_sha(path);
            assert_eq!(&after, hash, "original changed: {}", path.display());
            assert_eq!(after_len, *len);
            let xmp = {
                let mut name = path.as_os_str().to_os_string();
                name.push(".xmp");
                PathBuf::from(name)
            };
            assert!(!xmp.exists(), "sidecar appeared: {}", xmp.display());
            assert_eq!(
                dir_names(path.parent().unwrap()),
                *names,
                "directory changed: {}",
                path.parent().unwrap().display()
            );
            eprintln!("hash after {} {after}", path.file_name().unwrap().to_string_lossy());
        }
    }
}

/// Renders stock and swapped at `size` on preview and export and requires
/// 0 RGB bit diffs on both. Returns the swapped export for hashing.
fn check_pair(raw: &Raw, id: ImageId, label: &str, size: RenderSize) -> (ImageF32, ImageF32) {
    let engine = engine();
    let (stock_p, stock_e) = render_pair(id, size);
    apply_swap_spec(engine, "all").unwrap();
    let (swap_p, swap_e) = render_pair(id, size);
    for (path, stock, swapped) in [("preview", &stock_p, &swap_p), ("export", &stock_e, &swap_e)] {
        let diff = rgb_diff(stock, swapped);
        eprintln!(
            "{name} {path} {label} {w}x{h} rgb_bit_diffs={bits} alpha_bit_diffs={alpha} sha256={hash}",
            name = raw.name,
            w = swapped.w,
            h = swapped.h,
            bits = diff.bits,
            alpha = diff.alpha_bits,
            hash = hash_image(swapped),
        );
        assert_eq!(diff.bits, 0, "{name} {path} {label} channels 0-2 differ", name = raw.name);
        assert_eq!(diff.alpha_bits, 0, "{name} {path} {label} alpha differs", name = raw.name);
    }
    (stock_p, swap_e)
}

#[test]
fn live_exposure_matches_stock() {
    let _guard = pipe();
    let originals = Originals::take();
    let engine = engine();
    apply_swap_spec(engine, "off").unwrap();
    let mut ids = Vec::new();
    for raw in RAWS {
        let id = engine.load(raw.path).unwrap_or_else(|err| panic!("load {}: {err}", raw.name));
        ids.push(id);
    }

    // Exposure alone, EV -1 / +0.7 / +2 with a non-zero black on both images.
    for case in EXPOSURE_CASES {
        for (raw, id) in RAWS.iter().zip(ids.iter().copied()) {
            set_exposure(id, case, black_for(raw, case));
            apply_swap_spec(engine, "off").unwrap();
            let label = format!("exposure_ev={ev}_black={black}", ev = case.ev, black = black_for(raw, case));
            check_pair(raw, id, &label, RenderSize::Fit(1600, 1600));
        }
    }

    // Full-resolution export, +0.7 EV with black -0.05.
    for (raw, id) in RAWS.iter().zip(ids.iter().copied()) {
        set_exposure(id, &EXPOSURE_CASES[1], EXPOSURE_CASES[1].nikon_black);
        apply_swap_spec(engine, "off").unwrap();
        let stock = render_export(id, RenderSize::Full);
        apply_swap_spec(engine, "all").unwrap();
        let swapped = render_export(id, RenderSize::Full);
        let diff = rgb_diff(&stock, &swapped);
        eprintln!(
            "{name} export full exposure_ev=0.7_black=-0.05 {w}x{h} rgb_bit_diffs={bits} alpha_bit_diffs={alpha} sha256={hash}",
            name = raw.name,
            w = swapped.w,
            h = swapped.h,
            bits = diff.bits,
            alpha = diff.alpha_bits,
            hash = hash_image(&swapped),
        );
        assert_eq!(diff.bits, 0, "{} full export exposure channels 0-2 differ", raw.name);
    }

    // Exposure and sharpen swapped together.
    for (raw, id) in RAWS.iter().zip(ids.iter().copied()) {
        engine
            .add_module(id, "sharpen")
            .unwrap_or_else(|err| panic!("add sharpen {}: {err}", raw.name));
        set_exposure(id, &EXPOSURE_CASES[2], black_for(raw, &EXPOSURE_CASES[2]));
        set_sharpen(id, &CASES[0]);
        apply_swap_spec(engine, "off").unwrap();
        let stock = render_export(id, RenderSize::Fit(1600, 1600));
        apply_swap_spec(engine, "all").unwrap();
        let swapped = render_export(id, RenderSize::Fit(1600, 1600));
        let diff = rgb_diff(&stock, &swapped);
        eprintln!(
            "{name} export exposure+sharpen ev=2_black={black} {w}x{h} rgb_bit_diffs={bits} alpha_bit_diffs={alpha} sha256={hash}",
            name = raw.name,
            black = black_for(raw, &EXPOSURE_CASES[2]),
            w = swapped.w,
            h = swapped.h,
            bits = diff.bits,
            alpha = diff.alpha_bits,
            hash = hash_image(&swapped),
        );
        assert_eq!(diff.bits, 0, "{} exposure+sharpen export channels 0-2 differ", raw.name);
    }

    // Swap/unswap of exposure is observable, and unswapping restores stock.
    for (raw, id) in RAWS.iter().zip(ids.iter().copied()) {
        set_exposure(id, &EXPOSURE_CASES[1], black_for(raw, &EXPOSURE_CASES[1]));
        set_sharpen(id, &CASES[0]);
        apply_swap_spec(engine, "off").unwrap();
        let stock = render_export(id, RenderSize::Fit(800, 800));
        engine.swap_process("exposure", Box::new(sentinel)).unwrap();
        let sentinel_out = render_export(id, RenderSize::Fit(800, 800));
        assert_ne!(rgb_diff(&stock, &sentinel_out).bits, 0, "{} exposure sentinel did not change the image", raw.name);
        engine.unswap_process("exposure").unwrap();
        let again = render_export(id, RenderSize::Fit(800, 800));
        assert_eq!(rgb_diff(&stock, &again).bits, 0, "{} exposure unswap leaked the sentinel", raw.name);
        eprintln!("{name} exposure sentinel 800 changed, unswap restores stock", name = raw.name);
    }

    // A non-default EV must actually be applied by the swap (not silently inert).
    for (raw, id) in RAWS.iter().zip(ids.iter().copied()) {
        let minus_one = ExposureCase { ev: -1.0, nikon_black: -0.000244140625, leica_black: -0.000244140625 };
        let plus_two = ExposureCase { ev: 2.0, nikon_black: 0.02, leica_black: -0.2 };
        set_exposure(id, &minus_one, black_for(raw, &minus_one));
        apply_swap_spec(engine, "all").unwrap();
        let swapped = render_export(id, RenderSize::Fit(800, 800));
        set_exposure(id, &plus_two, black_for(raw, &plus_two));
        let other = render_export(id, RenderSize::Fit(800, 800));
        assert_ne!(rgb_diff(&swapped, &other).bits, 0, "{} exposure EV had no effect", raw.name);
    }

    // A declined piece must fall back to the module's own process, i.e. be
    // bit-identical to stock, on preview and export, for both swapped ops.
    for (raw, id) in RAWS.iter().zip(ids.iter().copied()) {
        set_exposure(id, &EXPOSURE_CASES[1], black_for(raw, &EXPOSURE_CASES[1]));
        apply_swap_spec(engine, "off").unwrap();
        let (stock_p, stock_e) = render_pair(id, RenderSize::Fit(800, 800));
        engine.swap_process("exposure", Box::new(decline)).unwrap();
        engine.swap_process("sharpen", Box::new(decline)).unwrap();
        let (decl_p, decl_e) = render_pair(id, RenderSize::Fit(800, 800));
        for (path, stock, swapped) in [("preview", &stock_p, &decl_p), ("export", &stock_e, &decl_e)] {
            assert_eq!(rgb_diff(stock, swapped).bits, 0, "{} {path} declined piece is not the stock process", raw.name);
        }
        eprintln!("{name} decline preview+export matches stock", name = raw.name);
    }

    apply_swap_spec(engine, "off").unwrap();
    originals.verify();
}

#[test]
fn live_sharpen_matches_stock() {
    let _guard = pipe();
    assert_eq!(
        hex(&sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let mut before = Vec::new();
    for raw in RAWS {
        let path = Path::new(raw.path);
        assert!(path.is_file(), "missing {}", path.display());
        let (hash, len) = file_sha(path);
        let names = dir_names(path.parent().unwrap());
        eprintln!("hash before {} {hash} len {len}", raw.name);
        before.push((hash, len, names, path.to_path_buf()));
    }

    let engine = engine();
    apply_swap_spec(engine, "off").unwrap();
    let mut ids = Vec::new();
    for raw in RAWS {
        let id = engine.load(raw.path).unwrap_or_else(|err| panic!("load {}: {err}", raw.name));
        engine.add_module(id, "sharpen").unwrap_or_else(|err| panic!("add sharpen {}: {err}", raw.name));
        ids.push(id);
    }

    for case in CASES {
        for (raw, id) in RAWS.iter().zip(ids.iter().copied()) {
            set_sharpen(id, case);
            engine.unswap_process("sharpen").unwrap();
            let (stock_p, stock_e) = render_pair(id, RenderSize::Fit(1600, 1600));
            lx_pipe::install(engine, "sharpen").unwrap();
            let (swap_p, swap_e) = render_pair(id, RenderSize::Fit(1600, 1600));
            for (path, stock, swapped) in [("preview", &stock_p, &swap_p), ("export", &stock_e, &swap_e)] {
                let diff = rgb_diff(stock, swapped);
                let hash = hash_image(swapped);
                eprintln!(
                    "{name} {path} 1600 r={radius} a={amount} t={threshold} {w}x{h} rgb_bit_diffs={bits} alpha_bit_diffs={alpha} sha256={hash}",
                    name = raw.name,
                    radius = case.radius,
                    amount = case.amount,
                    threshold = case.threshold,
                    w = swapped.w,
                    h = swapped.h,
                    bits = diff.bits,
                    alpha = diff.alpha_bits,
                );
                assert_eq!(diff.bits, 0, "{name} {path} channels 0-2 differ", name = raw.name);
            }
        }
    }

    for (raw, id) in RAWS.iter().zip(ids.iter().copied()) {
        set_sharpen(id, &CASES[0]);
        engine.unswap_process("sharpen").unwrap();
        let stock = render_export(id, RenderSize::Full);
        lx_pipe::install(engine, "sharpen").unwrap();
        let swapped = render_export(id, RenderSize::Full);
        let diff = rgb_diff(&stock, &swapped);
        eprintln!(
            "{name} export full r=2 a=0.5 t=0.5 {w}x{h} rgb_bit_diffs={bits} alpha_bit_diffs={alpha} sha256={hash}",
            name = raw.name,
            w = swapped.w,
            h = swapped.h,
            bits = diff.bits,
            alpha = diff.alpha_bits,
            hash = hash_image(&swapped),
        );
        assert_eq!(diff.bits, 0, "{} full export channels 0-2 differ", raw.name);
    }

    engine.unswap_process("sharpen").unwrap();
    let mut stock_small = Vec::new();
    for id in &ids {
        set_sharpen(*id, &CASES[0]);
        stock_small.push(render_pair(*id, RenderSize::Fit(800, 800)));
    }
    engine
        .swap_process("sharpen", Box::new(sentinel))
        .unwrap();
    for ((raw, id), stock) in RAWS.iter().zip(ids.iter().copied()).zip(stock_small.iter()) {
        let (swap_p, swap_e) = render_pair(id, RenderSize::Fit(800, 800));
        assert_ne!(rgb_diff(&stock.0, &swap_p).bits, 0, "{} preview sentinel did not change the image", raw.name);
        assert_ne!(rgb_diff(&stock.1, &swap_e).bits, 0, "{} export sentinel did not change the image", raw.name);
        eprintln!("{name} sentinel 800 preview+export differ from stock", name = raw.name);
    }
    engine.unswap_process("sharpen").unwrap();
    for ((raw, id), stock) in RAWS.iter().zip(ids.iter().copied()).zip(stock_small.iter()) {
        let (again_p, again_e) = render_pair(id, RenderSize::Fit(800, 800));
        assert_eq!(rgb_diff(&stock.0, &again_p).bits, 0, "{} preview leaked the sentinel", raw.name);
        assert_eq!(rgb_diff(&stock.1, &again_e).bits, 0, "{} export leaked the sentinel", raw.name);
        eprintln!("{name} unswap 800 matches stock", name = raw.name);
    }

    apply_swap_spec(engine, "off").unwrap();
    for (raw, id) in RAWS.iter().zip(ids.iter().copied()) {
        set_sharpen(id, &CASES[0]);
        let off = render_export(id, RenderSize::Fit(800, 800));
        lx_pipe::install(engine, "sharpen").unwrap();
        let on = render_export(id, RenderSize::Fit(800, 800));
        assert_eq!(rgb_diff(&off, &on).bits, 0, "{} LX_SWAP reinstall diverged", raw.name);
        engine.unswap_process("sharpen").unwrap();
    }

    for (raw, id) in RAWS.iter().zip(ids.iter().copied()) {
        set_sharpen(id, &CASES[0]);
        engine.unswap_process("sharpen").unwrap();
        let mut stock_ms = Vec::new();
        let _ = render_export(id, RenderSize::Fit(1600, 1600));
        for _ in 0..5 {
            let t = Instant::now();
            let _ = render_export(id, RenderSize::Fit(1600, 1600));
            stock_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        lx_pipe::install(engine, "sharpen").unwrap();
        let mut swap_ms = Vec::new();
        let _ = render_export(id, RenderSize::Fit(1600, 1600));
        for _ in 0..5 {
            let t = Instant::now();
            let _ = render_export(id, RenderSize::Fit(1600, 1600));
            swap_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        stock_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
        swap_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
        eprintln!(
            "{name} timing export 1600 stock_p50={stock:.1}ms swapped_p50={swapped:.1}ms n=5",
            name = raw.name,
            stock = stock_ms[2],
            swapped = swap_ms[2],
        );
    }
    engine.unswap_process("sharpen").unwrap();

    for (hash, len, names, path) in &before {
        let (after, after_len) = file_sha(path);
        assert_eq!(&after, hash, "original changed: {}", path.display());
        assert_eq!(after_len, *len);
        let xmp = {
            let mut name = path.as_os_str().to_os_string();
            name.push(".xmp");
            PathBuf::from(name)
        };
        assert!(!xmp.exists(), "sidecar appeared: {}", xmp.display());
        assert_eq!(dir_names(path.parent().unwrap()), *names, "directory changed: {}", path.parent().unwrap().display());
        eprintln!("hash after {} {after}", path.file_name().unwrap().to_string_lossy());
    }
}
