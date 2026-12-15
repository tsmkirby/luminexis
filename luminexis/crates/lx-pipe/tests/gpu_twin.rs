//! GPU twins against the CPU ports.
//!
//! The asserts are the measured error plus a small margin. They are not the
//! perceptual tolerance: that proposal is in `docs/tasks/P4-14-result.md` and
//! stays out of the tests until it is approved. Every case logs max abs,
//! p99.9 and ΔE OKLab ×100 after the display transform.

use lx_core::ImageF32;
use lx_dtbridge::{Engine, RenderSize};
use lx_op_exposure::{commit_params, process as exposure_process, Data as ExposureData, ImageBias, Params as ExposureParams};
use lx_op_sigmoid::{commit_params as sigmoid_commit, process as sigmoid_process, Params as SigmoidParams};
use lx_pipe::gpu::{compare_display, compare_linear, encode_rgba8, ErrorStats, EncodeLut, GpuPipe, Stage};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Measured 2026-12-14 on the RTX 4090 (wgpu Vulkan). Exposure was bit-exact,
/// so the margin is 0.
const EXPOSURE_MAX_ABS: f32 = 0.0;
const EXPOSURE_P999: f32 = 0.0;
const EXPOSURE_DE_MAX: f32 = 0.0;
const EXPOSURE_DE_P999: f32 = 0.0;
const EXPOSURE_MARGIN_ABS: f32 = 0.0;
const EXPOSURE_MARGIN_DE: f32 = 0.0;

/// Measured 2026-12-14 on the RTX 4090 (wgpu Vulkan): worst abs on
/// `leica_m10__g06_white1600_black0`, worst ΔE×100 on the D750 Fit 1600 tap.
/// The margin is a few ulps and 0.05 ΔE×100, not the proposed gate.
const SIGMOID_MAX_ABS: f32 = 3.337_860e-6;
const SIGMOID_P999: f32 = 1.430_511e-6;
const SIGMOID_DE_MAX: f32 = 6.242_591e-1;
const SIGMOID_DE_P999: f32 = 0.0;
const SIGMOID_MARGIN_ABS: f32 = 5.0e-7;
const SIGMOID_MARGIN_DE: f32 = 0.05;

/// Measured 2026-12-14 on the RTX 4090 (wgpu Vulkan). Max abs is in 8-bit
/// codes: one code on a LUT boundary, p99.9 still 0. Worst ΔE×100 is the
/// Z6 II Fit 1600 tap. Margin on ΔE×100 is 0.05; the code error has none.
const DISPLAY_MAX_ABS: f32 = 1.0;
const DISPLAY_P999: f32 = 0.0;
const DISPLAY_DE_MAX: f32 = 2.942_272e-1;
const DISPLAY_DE_P999: f32 = 0.0;
const DISPLAY_MARGIN_ABS: f32 = 0.0;
const DISPLAY_MARGIN_DE: f32 = 0.05;

fn pipe() -> std::sync::MutexGuard<'static, GpuPipe> {
    static PIPE: OnceLock<Mutex<GpuPipe>> = OnceLock::new();
    PIPE.get_or_init(|| Mutex::new(GpuPipe::new().expect("headless wgpu device")))
        .lock()
        .unwrap_or_else(|err| err.into_inner())
}

struct Agg {
    max_abs: f32,
    p999: f32,
    de_max: f32,
    de_p999: f32,
    worst_abs: String,
    worst_de: String,
}

impl Agg {
    fn new() -> Self {
        Self {
            max_abs: 0.0,
            p999: 0.0,
            de_max: 0.0,
            de_p999: 0.0,
            worst_abs: String::new(),
            worst_de: String::new(),
        }
    }

    fn fold(&mut self, label: &str, stats: &ErrorStats) {
        stats.log(label);
        if stats.max_abs > self.max_abs {
            self.max_abs = stats.max_abs;
            self.worst_abs = label.to_string();
        }
        self.p999 = self.p999.max(stats.p999);
        if stats.de_max_x100 > self.de_max {
            self.de_max = stats.de_max_x100;
            self.worst_de = label.to_string();
        }
        self.de_p999 = self.de_p999.max(stats.de_p999_x100);
    }

    fn assert_measured(&self, module: &str, max_abs: f32, p999: f32, de_max: f32, de_p999: f32, margin_abs: f32, margin_de: f32) {
        eprintln!(
            "[lx-pipe gpu] {module} AGGREGATE max_abs={:.6e} (at {}) p99.9={:.6e} dE_max_x100={:.6e} (at {}) dE_p99.9_x100={:.6e}",
            self.max_abs, self.worst_abs, self.p999, self.de_max, self.worst_de, self.de_p999
        );
        assert!(
            self.max_abs <= max_abs + margin_abs,
            "{module} max_abs {:.6e} > measured {:.6e} + margin {margin_abs:.6e} (at {})",
            self.max_abs, max_abs, self.worst_abs
        );
        assert!(
            self.p999 <= p999 + margin_abs,
            "{module} p99.9 {:.6e} > measured {:.6e} + margin {margin_abs:.6e}",
            self.p999, p999
        );
        assert!(
            self.de_max <= de_max + margin_de,
            "{module} dE×100 max {:.6e} > measured {:.6e} + margin {margin_de:.6e} (at {})",
            self.de_max, de_max, self.worst_de
        );
        assert!(
            self.de_p999 <= de_p999 + margin_de,
            "{module} dE×100 p99.9 {:.6e} > measured {:.6e} + margin {margin_de:.6e}",
            self.de_p999, de_p999
        );
    }
}

#[test]
fn slider_reruns_from_the_edited_stage_and_keeps_the_upload() {
    let mut pipe = pipe();
    eprintln!("[lx-pipe gpu] adapter {}", pipe.adapter_line());
    let mut rgba = vec![0.0_f32; 8 * 8 * 4];
    for (i, px) in rgba.chunks_exact_mut(4).enumerate() {
        px[0] = (i as f32) * 0.01;
        px[1] = 0.2;
        px[2] = 0.05;
        px[3] = 1.0;
    }
    pipe.upload_rgba(&rgba, 8, 8).unwrap();
    let exposure = ExposureData::from_committed(0.0, 0.5, 50.0, -4.0, false);
    pipe.set_exposure(&exposure).unwrap();
    pipe.set_sigmoid(&sigmoid_commit(&SigmoidParams::default()));
    let first = pipe.run().unwrap();
    assert_eq!(first.stages, vec![Stage::Exposure, Stage::Sigmoid, Stage::Display]);
    assert_eq!(pipe.uploads(), 1);
    let kept = pipe.read_exposure().unwrap();
    let again = pipe.run().unwrap();
    assert!(again.stages.is_empty(), "unchanged params must not dispatch");
    assert_eq!(pipe.uploads(), 1);

    let mut skewed = SigmoidParams::default();
    skewed.middle_grey_contrast = 3.0;
    pipe.set_sigmoid(&sigmoid_commit(&skewed));
    let mid = pipe.run().unwrap();
    assert_eq!(mid.stages, vec![Stage::Sigmoid, Stage::Display]);
    assert_eq!(pipe.read_exposure().unwrap(), kept, "exposure intermediate stayed");
    assert_eq!(pipe.uploads(), 1);

    pipe.set_exposure(&ExposureData::from_committed(0.0, 1.0, 50.0, -4.0, false)).unwrap();
    let slider = pipe.run().unwrap();
    assert_eq!(slider.stages, vec![Stage::Exposure, Stage::Sigmoid, Stage::Display]);
    assert_eq!(pipe.uploads(), 1, "an exposure slider does not upload the working image again");
}

#[test]
fn exposure_twin_on_fixtures_and_corpus() {
    let mut agg = Agg::new();
    let mut pipe = pipe();
    synthetic_exposure(&mut pipe, &mut agg);
    for meta in jsons("exposure") {
        let v: Value = serde_json::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
        let (w, h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
        let input = read_f32(&sidecar(&meta, "in.f32"));
        let data = exposure_data(&v);
        let mut cpu = vec![0.0; input.len()];
        exposure_process(&data, &input, (w * h) as usize, 4, &mut cpu);
        let gpu = pipe.eval_exposure(&input, w, h, &data).unwrap();
        agg.fold(&format!("exposure fixture {}", meta.file_stem().unwrap().to_string_lossy()), &compare_linear(&cpu, &gpu));
    }
    corpus_exposure(&mut pipe, &mut agg);
    agg.assert_measured(
        "exposure",
        EXPOSURE_MAX_ABS,
        EXPOSURE_P999,
        EXPOSURE_DE_MAX,
        EXPOSURE_DE_P999,
        EXPOSURE_MARGIN_ABS,
        EXPOSURE_MARGIN_DE,
    );
}

#[test]
fn sigmoid_twin_on_fixtures_and_corpus() {
    let mut agg = Agg::new();
    let mut pipe = pipe();
    synthetic_sigmoid(&mut pipe, &mut agg);
    for meta in jsons("sigmoid") {
        let v: Value = serde_json::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
        if v["w"].is_null() {
            continue;
        }
        let (w, h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
        let input = read_f32(&sidecar(&meta, "in.f32"));
        let data = sigmoid_commit(&sigmoid_params(&v["params"]));
        let mut cpu = vec![0.0; input.len()];
        sigmoid_process(&data, &input, (w * h) as usize, &mut cpu);
        let gpu = pipe.eval_sigmoid(&input, w, h, &data).unwrap();
        agg.fold(&format!("sigmoid fixture {}", meta.file_stem().unwrap().to_string_lossy()), &compare_linear(&cpu, &gpu));
    }
    corpus_sigmoid(&mut pipe, &mut agg);
    agg.assert_measured(
        "sigmoid",
        SIGMOID_MAX_ABS,
        SIGMOID_P999,
        SIGMOID_DE_MAX,
        SIGMOID_DE_P999,
        SIGMOID_MARGIN_ABS,
        SIGMOID_MARGIN_DE,
    );
}

#[test]
fn display_twin_on_fixtures_and_corpus() {
    let mut agg = Agg::new();
    let mut pipe = pipe();
    let ramp: Vec<f32> = (0..64).flat_map(|i| {
        let t = i as f32 / 63.0;
        [t, t * 0.5, 1.0 - t, 0.0]
    }).collect();
    fold_display(&mut pipe, &mut agg, "display synthetic ramp", &ramp, 8, 8);
    // The display twin is measured on the same pixels the modules emit: fixture
    // inputs (scene-linear) and, below, the corpus working image.
    for module in ["exposure", "sigmoid"] {
        for meta in jsons(module) {
            let v: Value = serde_json::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
            if v["w"].is_null() {
                continue;
            }
            let (w, h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
            let input = read_f32(&sidecar(&meta, "in.f32"));
            fold_display(&mut pipe, &mut agg, &format!("display on {module} {}", meta.file_stem().unwrap().to_string_lossy()), &input, w, h);
        }
    }
    corpus_display(&mut pipe, &mut agg);
    agg.assert_measured(
        "display",
        DISPLAY_MAX_ABS,
        DISPLAY_P999,
        DISPLAY_DE_MAX,
        DISPLAY_DE_P999,
        DISPLAY_MARGIN_ABS,
        DISPLAY_MARGIN_DE,
    );
}

fn fold_display(pipe: &mut GpuPipe, agg: &mut Agg, label: &str, rgba: &[f32], w: u32, h: u32) {
    let cpu = cpu_display(rgba);
    let gpu = pipe.eval_display(rgba, w, h).unwrap();
    agg.fold(label, &compare_display(&cpu, &gpu));
}

fn synthetic_exposure(pipe: &mut GpuPipe, agg: &mut Agg) {
    let rgba = [0.18_f32, 0.18, 0.18, 1.0, 2.0, -0.25, 0.0, 0.5];
    let data = ExposureData::from_committed(-0.000244140625, 1.0, 50.0, -4.0, false);
    let mut cpu = vec![0.0; rgba.len()];
    exposure_process(&data, &rgba, 2, 4, &mut cpu);
    let gpu = pipe.eval_exposure(&rgba, 2, 1, &data).unwrap();
    agg.fold("exposure synthetic", &compare_linear(&cpu, &gpu));
}

fn synthetic_sigmoid(pipe: &mut GpuPipe, agg: &mut Agg) {
    let rgba = [0.18_f32, 0.05, 0.4, 1.0, -0.1, 0.0, 1.5, 0.25];
    for (name, params) in [
        ("per-channel", SigmoidParams::default()),
        ("rgb-ratio", SigmoidParams { color_processing: 1, ..SigmoidParams::default() }),
    ] {
        let data = sigmoid_commit(&params);
        let mut cpu = vec![0.0; rgba.len()];
        sigmoid_process(&data, &rgba, 2, &mut cpu);
        let gpu = pipe.eval_sigmoid(&rgba, 2, 1, &data).unwrap();
        agg.fold(&format!("sigmoid synthetic {name}"), &compare_linear(&cpu, &gpu));
    }
}

fn corpus_exposure(pipe: &mut GpuPipe, agg: &mut Agg) {
    let data = ExposureData::from_committed(0.0, 1.0, 50.0, -4.0, false);
    for (name, image) in corpus_taps() {
        let mut cpu = vec![0.0; image.data.len()];
        exposure_process(&data, &image.data, (image.w * image.h) as usize, 4, &mut cpu);
        let gpu = pipe.eval_exposure(&image.data, image.w, image.h, &data).unwrap();
        agg.fold(&format!("exposure corpus {name} {}x{}", image.w, image.h), &compare_linear(&cpu, &gpu));
    }
}

fn corpus_sigmoid(pipe: &mut GpuPipe, agg: &mut Agg) {
    let cases = [
        ("defaults", SigmoidParams::default()),
        ("rgb-ratio", SigmoidParams { color_processing: 1, ..SigmoidParams::default() }),
    ];
    for (name, image) in corpus_taps() {
        for (case, params) in &cases {
            let data = sigmoid_commit(params);
            let mut cpu = vec![0.0; image.data.len()];
            sigmoid_process(&data, &image.data, (image.w * image.h) as usize, &mut cpu);
            let gpu = pipe.eval_sigmoid(&image.data, image.w, image.h, &data).unwrap();
            agg.fold(&format!("sigmoid corpus {name} {case} {}x{}", image.w, image.h), &compare_linear(&cpu, &gpu));
        }
    }
}

fn corpus_display(pipe: &mut GpuPipe, agg: &mut Agg) {
    for (name, image) in corpus_taps() {
        fold_display(pipe, agg, &format!("display corpus {name} {}x{}", image.w, image.h), &image.data, image.w, image.h);
    }
}

fn corpus_taps() -> &'static [(String, ImageF32)] {
    static TAPS: OnceLock<Vec<(String, ImageF32)>> = OnceLock::new();
    TAPS.get_or_init(|| {
        let engine = engine();
        CORPUS
            .iter()
            .map(|(name, path)| {
                let path = Path::new(path);
                assert!(path.is_file(), "corpus file missing: {}", path.display());
                let id = engine.load(path).unwrap_or_else(|err| panic!("load {name}: {err}"));
                engine
                    .set_enabled(id, "exposure", false)
                    .unwrap_or_else(|err| panic!("disable exposure: {err}"));
                let image = engine
                    .render_until(id, "pre:exposure", RenderSize::Fit(1600, 1600))
                    .unwrap_or_else(|err| panic!("tap {name}: {err}"));
                eprintln!("[lx-pipe gpu] tap pre:exposure {name} {}x{} (exposure disabled)", image.w, image.h);
                ((*name).to_string(), image)
            })
            .collect()
    })
    .as_slice()
}

fn engine() -> &'static Engine {
    static ENG: OnceLock<Engine> = OnceLock::new();
    ENG.get_or_init(|| {
        let runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
        let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("p414");
        let config = scratch.join("config");
        let cache = scratch.join("cache");
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&cache).unwrap();
        Engine::start(&runtime, &config, &cache).unwrap_or_else(|err| panic!("Engine::start: {err}"))
    })
}

const CORPUS: &[(&str, &str)] = &[
    ("d750", r"C:\Dev\LUMINEXIS\bench\work\corpus\d750.nef"),
    ("z6_2", r"C:\Dev\LUMINEXIS\bench\work\corpus\z62.nef"),
    ("leica_m10", r"C:\Dev\LUMINEXIS\bench\work\corpus\leica.dng"),
    ("canon_r6", r"C:\Dev\LUMINEXIS\bench\work\corpus\canon.cr3"),
];

fn jsons(module: &str) -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../ports/fixtures").join(module);
    let mut cases: Vec<_> = fs::read_dir(&dir)
        .unwrap_or_else(|err| panic!("{}: {err}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
        .filter(|path| path.file_name().and_then(|n| n.to_str()) != Some("commit_data_sweep.json"))
        .collect();
    cases.sort();
    assert!(!cases.is_empty(), "no {module} fixtures");
    cases
}

fn sidecar(meta: &Path, ext: &str) -> PathBuf {
    let stem = meta.file_stem().unwrap().to_string_lossy();
    let base = stem.strip_suffix(".json").unwrap_or(&stem);
    meta.with_file_name(format!("{base}.{ext}"))
}

fn read_f32(path: &Path) -> Vec<f32> {
    let bytes = fs::read(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn fnum(v: &Value) -> f32 {
    if let Some(bits) = v.get("bits").and_then(Value::as_str) {
        return f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap());
    }
    v.as_f64().unwrap() as f32
}

fn exposure_data(v: &Value) -> ExposureData {
    let p = &v["params"];
    let params = ExposureParams {
        mode: fnum(&p["mode"]) as i32,
        black: fnum(&p["black"]),
        exposure: fnum(&p["exposure"]),
        deflicker_percentile: fnum(&p["deflicker_percentile"]),
        deflicker_target_level: fnum(&p["deflicker_target_level"]),
        compensate_exposure_bias: fnum(&p["compensate_exposure_bias"]) != 0.0,
        compensate_hilite_pres: fnum(&p["compensate_hilite_pres"]) != 0.0,
    };
    let bias = ImageBias {
        exposure_bias: Some(fnum(&v["image_exif_exposure_bias"])),
        highlight_preservation: fnum(&v["image_exif_highlight_preservation"]),
    };
    let data = commit_params(&params, bias, false, 4, false);
    assert!(!data.deflicker);
    data
}

fn sigmoid_params(v: &Value) -> SigmoidParams {
    SigmoidParams {
        middle_grey_contrast: fnum(&v["middle_grey_contrast"]),
        contrast_skewness: fnum(&v["contrast_skewness"]),
        display_white_target: fnum(&v["display_white_target"]),
        display_black_target: fnum(&v["display_black_target"]),
        color_processing: fnum(&v["color_processing"]) as i32,
        hue_preservation: fnum(&v["hue_preservation"]),
        red_inset: fnum(&v["red_inset"]),
        red_rotation: fnum(&v["red_rotation"]),
        green_inset: fnum(&v["green_inset"]),
        green_rotation: fnum(&v["green_rotation"]),
        blue_inset: fnum(&v["blue_inset"]),
        blue_rotation: fnum(&v["blue_rotation"]),
        purity: fnum(&v["purity"]),
        base_primaries: fnum(&v["base_primaries"]) as i32,
    }
}

fn cpu_display(rgba: &[f32]) -> Vec<u8> {
    let mut out = vec![0u8; (rgba.len() / 4) * 4];
    encode_rgba8(rgba, &EncodeLut::new(), &mut out);
    out
}
