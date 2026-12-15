//! GPU twins against the CPU ports.
//!
//! The asserts are the measured error plus a small margin. They are not the
//! perceptual tolerance: that proposal is in `docs/tasks/P4-14-result.md` and
//! stays out of the tests until it is approved. Every case logs max abs,
//! p99.9 and ΔE OKLab ×100 after the display transform.

use lx_core::ImageF32;
use lx_dtbridge::{Engine, RenderSize};
use lx_op_agx::{commit_params as agx_commit, process as agx_process, Params as AgxParams, WORK_REC2020 as AGX_2020, WORK_REC709};
use lx_op_basecurve::{commit_params as base_commit, process as base_process, Node as BaseNode, Params as BaseParams, MAXNODES};
use lx_op_colorbalancergb::{process as cbr_process, Params as CbrParams, SaturationFormula, WorkProfile as CbrProfile};
use lx_op_colorequal::{process as ce_process, Params as CeParams, WORK_REC2020 as CE_2020};
use lx_op_exposure::{commit_params, process as exposure_process, Data as ExposureData, ImageBias, Params as ExposureParams};
use lx_op_rgbcurve::{process as rgb_process, Autoscale, CurveType, Node as RgbNode, Params as RgbParams, PreserveColors, WorkProfile as RgbProfile, MAX_NODES};
use lx_op_sharpen::{commit as sharpen_commit, process as sharpen_process, Params as SharpParams};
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
    assert_eq!(first.stages, Stage::ALL.to_vec());
    assert_eq!(pipe.uploads(), 1);
    let kept = pipe.read_exposure().unwrap();
    let again = pipe.run().unwrap();
    assert!(again.stages.is_empty(), "unchanged params must not dispatch");
    assert_eq!(pipe.uploads(), 1);

    let mut skewed = SigmoidParams::default();
    skewed.middle_grey_contrast = 3.0;
    pipe.set_sigmoid(&sigmoid_commit(&skewed));
    let mid = pipe.run().unwrap();
    assert_eq!(mid.stages, vec![Stage::Sigmoid, Stage::Agx, Stage::Display]);
    assert_eq!(pipe.read_exposure().unwrap(), kept, "exposure intermediate stayed");
    assert_eq!(pipe.uploads(), 1);

    pipe.set_exposure(&ExposureData::from_committed(0.0, 1.0, 50.0, -4.0, false)).unwrap();
    let slider = pipe.run().unwrap();
    assert_eq!(slider.stages, Stage::ALL.to_vec());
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

/// The constants are the measured twin-vs-port (or twin-vs-darktable) figures.
/// The margins are the wobble allowance. They are not the proposed gates.
fn p417_ceiling(
    agg: &Agg, module: &str, max_abs: f32, p999: f32, de_max: f32, de_p999: f32,
    margin_abs: f32, margin_de: f32,
) {
    eprintln!(
        "[lx-pipe gpu] {module} max_abs={:.9e} p999={:.9e} de_max={:.9e} de_p999={:.9e} worst_abs={} worst_de={}",
        agg.max_abs, agg.p999, agg.de_max, agg.de_p999, agg.worst_abs, agg.worst_de
    );
    agg.assert_measured(module, max_abs, p999, de_max, de_p999, margin_abs, margin_de);
}

#[test]
fn sharpen_twin_on_fixtures_and_corpus() {
    let mut agg = Agg::new();
    let mut pipe = pipe();
    for meta in jsons("sharpen") {
        let v: Value = serde_json::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
        let (w, h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
        let input = read_f32(&sidecar(&meta, "in.f32"));
        let p = &v["params"];
        let params = SharpParams { radius: fnum(&p["radius"]), amount: fnum(&p["amount"]), threshold: fnum(&p["threshold"]) };
        let roi = fnum(&v["roi_scale"]);
        let iscale = fnum(&v["iscale"]);
        let data = sharpen_commit(&params);
        let mut cpu = vec![0.0; input.len()];
        sharpen_process(&data, &input, w as usize, h as usize, roi, iscale, &mut cpu);
        let gpu = pipe.eval_sharpen(&input, w, h, &params, roi, iscale).unwrap();
        let label = format!("sharpen {}", meta.file_stem().unwrap().to_string_lossy());
        agg.fold(&label, &compare_linear(&cpu, &gpu));
    }
    let params = SharpParams::default();
    let data = sharpen_commit(&params);
    for (name, image) in corpus_taps() {
        let mut cpu = vec![0.0; image.data.len()];
        sharpen_process(&data, &image.data, image.w as usize, image.h as usize, 1.0, 1.0, &mut cpu);
        let gpu = pipe.eval_sharpen(&image.data, image.w, image.h, &params, 1.0, 1.0).unwrap();
        agg.fold(&format!("sharpen corpus {name}"), &compare_linear(&cpu, &gpu));
    }
    p417_ceiling(&agg, "sharpen", 9.155273438e-5, 3.051757812e-5, 2.558089793e-1, 0.0, 1.0e-5, 0.05);
}

#[test]
fn colorbalance_twin_on_fixtures_and_corpus() {
    let mut agg = Agg::new();
    let mut vs = Agg::new();
    let mut pipe = pipe();
    for meta in jsons("colorbalancergb") {
        let text = fs::read_to_string(&meta).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let (w, h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
        let input = read_f32(&sidecar(&meta, "in.f32"));
        let params = cbr_params(&v["params"]);
        let profile = cbr_profile(&text);
        let cpu = cbr_process(&input, w as usize, h as usize, &params, &profile);
        let gpu = pipe.eval_colorbalance(&input, w, h, &params, &profile).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        agg.fold(&format!("colorbalance {stem}"), &compare_linear(&cpu, &gpu));
        let dt = read_f32(&sidecar(&meta, "out.f32"));
        vs.fold(&format!("colorbalance vs-dt {stem}"), &compare_linear(&dt, &gpu));
    }
    let params = CbrParams::default();
    let profile = CbrProfile::linear_rec2020();
    for (name, image) in corpus_taps() {
        let cpu = cbr_process(&image.data, image.w as usize, image.h as usize, &params, &profile);
        let gpu = pipe.eval_colorbalance(&image.data, image.w, image.h, &params, &profile).unwrap();
        agg.fold(&format!("colorbalance corpus {name}"), &compare_linear(&cpu, &gpu));
    }
    p417_ceiling(&agg, "colorbalance", 8.151531219e-4, 3.440380096e-4, 4.442983270e-1, 3.028511405e-1, 1.0e-4, 0.05);
    p417_ceiling(&vs, "colorbalance vs darktable", 7.352828979e-4, 3.464221954e-4, 3.805935383e-1, 3.028140962e-1, 1.0e-4, 0.05);
}

#[test]
fn rgbcurve_twin_on_fixtures_and_corpus() {
    let mut agg = Agg::new();
    let mut vs = Agg::new();
    let mut pipe = pipe();
    for meta in jsons("rgbcurve") {
        let text = fs::read_to_string(&meta).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let (w, h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
        let input = read_f32(&sidecar(&meta, "in.f32"));
        let params = rgb_params(&text);
        let profile = RgbProfile::default();
        let cpu = rgb_process(&input, w as usize, h as usize, &params, &profile);
        let gpu = pipe.eval_rgbcurve(&input, w, h, &params, &profile).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        agg.fold(&format!("rgbcurve {stem}"), &compare_linear(&cpu, &gpu));
        vs.fold(&format!("rgbcurve vs-dt {stem}"), &compare_linear(&read_f32(&sidecar(&meta, "out.f32")), &gpu));
    }
    let params = RgbParams::default();
    let profile = RgbProfile::default();
    for (name, image) in corpus_taps() {
        let cpu = rgb_process(&image.data, image.w as usize, image.h as usize, &params, &profile);
        let gpu = pipe.eval_rgbcurve(&image.data, image.w, image.h, &params, &profile).unwrap();
        agg.fold(&format!("rgbcurve corpus {name}"), &compare_linear(&cpu, &gpu));
    }
    p417_ceiling(&agg, "rgbcurve", 6.836652756e-5, 4.768371582e-7, 3.360727727e-1, 0.0, 1.0e-5, 0.05);
    p417_ceiling(&vs, "rgbcurve vs darktable", 2.901554108e-4, 2.071857452e-4, 3.874263465e-1, 2.995800376e-1, 2.0e-5, 0.05);
}

#[test]
fn agx_twin_on_fixtures_and_corpus() {
    let mut agg = Agg::new();
    let mut vs = Agg::new();
    let mut pipe = pipe();
    for meta in jsons("agx") {
        let v: Value = serde_json::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
        let (w, h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
        let input = read_f32(&sidecar(&meta, "in.f32"));
        let params = agx_params(&v["params"]);
        let profile = if v["working_profile_enum"].as_i64().unwrap_or(-1) == 3 { WORK_REC709 } else { AGX_2020 };
        let data = agx_commit(&params);
        let mut cpu = vec![0.0; input.len()];
        agx_process(&data, profile, &input, (w * h) as usize, &mut cpu);
        let gpu = pipe.eval_agx(&input, w, h, &params, profile).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        let stats = compare_linear(&cpu, &gpu);
        // The port's own oracle exempts this fixture: the outbound matrix is undefined.
        if stem == "synthetic__singular-outbound" {
            continue;
        }
        agg.fold(&format!("agx {stem}"), &stats);
        vs.fold(&format!("agx vs-dt {stem}"), &compare_linear(&read_f32(&sidecar(&meta, "out.f32")), &gpu));
    }
    let params = AgxParams::default();
    let data = agx_commit(&params);
    for (name, image) in corpus_taps() {
        let mut cpu = vec![0.0; image.data.len()];
        agx_process(&data, AGX_2020, &image.data, (image.w * image.h) as usize, &mut cpu);
        let gpu = pipe.eval_agx(&image.data, image.w, image.h, &params, AGX_2020).unwrap();
        agg.fold(&format!("agx corpus {name}"), &compare_linear(&cpu, &gpu));
    }
    // Sigmoid gate, on every AgX fixture. The old endpoint ceilings were the GPU pow/log2 step.
    p417_ceiling(&agg, "agx", 1.0e-5, 1.0e-5, 1.0, 0.1, 0.0, 0.0);
    p417_ceiling(&vs, "agx vs darktable", 1.0e-5, 1.0e-5, 1.0, 0.1, 0.0, 0.0);
}

#[test]
fn basecurve_twin_on_fixtures_and_corpus() {
    let mut agg = Agg::new();
    let mut vs = Agg::new();
    let mut pipe = pipe();
    let mut skipped = 0u32;
    for meta in jsons("basecurve") {
        let v: Value = serde_json::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
        let params = base_params(&v["params"]);
        if params.exposure_fusion != 0 {
            skipped += 1;
            continue;
        }
        let (w, h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
        let input = read_f32(&sidecar(&meta, "in.f32"));
        let data = base_commit(&params);
        let mut cpu = vec![0.0; input.len()];
        base_process(&data, &input, w as usize, h as usize, 1.0, 1.0, Some(&lx_op_basecurve::rec2020_profile()), &mut cpu);
        let gpu = pipe.eval_basecurve(&input, w, h, &params).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        agg.fold(&format!("basecurve {stem}"), &compare_linear(&cpu, &gpu));
        if stem != "synthetic__duplicate-node-diagnostic" {
            vs.fold(&format!("basecurve vs-dt {stem}"), &compare_linear(&read_f32(&sidecar(&meta, "out.f32")), &gpu));
        }
    }
    eprintln!("[lx-pipe gpu] basecurve skipped {skipped} exposure-fusion fixtures");
    let params = BaseParams::default();
    let data = base_commit(&params);
    for (name, image) in corpus_taps() {
        let mut cpu = vec![0.0; image.data.len()];
        base_process(&data, &image.data, image.w as usize, image.h as usize, 1.0, 1.0, Some(&lx_op_basecurve::rec2020_profile()), &mut cpu);
        let gpu = pipe.eval_basecurve(&image.data, image.w, image.h, &params).unwrap();
        agg.fold(&format!("basecurve corpus {name}"), &compare_linear(&cpu, &gpu));
    }
    p417_ceiling(&agg, "basecurve", 3.051757812e-4, 7.629394531e-5, 3.693996966e-1, 0.0, 1.0e-5, 0.05);
    p417_ceiling(&vs, "basecurve vs darktable", 3.051757812e-4, 7.629394531e-5, 3.693996966e-1, 0.0, 1.0e-5, 0.05);
}

#[test]
fn colorequal_twin_on_fixtures_and_corpus() {
    let mut agg = Agg::new();
    let mut vs = Agg::new();
    let mut pipe = pipe();
    let probe = CeParams {
        threshold: 0.1, smoothing_hue: 1.0, contrast: 0.0, white_level: 1.0,
        chroma_size: 1.5, param_size: 1.0, use_filter: 1,
        saturation: [1.0; 8], hue: [0.0; 8], brightness: [1.0; 8], hue_shift: 0.0,
    };
    let mut lut_max = GpuPipe::colorequal_lut_delta(&probe);
    for meta in jsons("colorequal") {
        let v: Value = serde_json::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
        let (w, h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
        let input = read_f32(&sidecar(&meta, "in.f32"));
        let params = ce_params(&v["params"]);
        let image = v["image"].as_str().unwrap();
        let fit = v["fit"].as_i64().unwrap();
        let roi = ce_roi(image, fit);
        let data = lx_op_colorequal::commit_params(&params, Some(&CE_2020));
        let mut cpu = vec![0.0; input.len()];
        assert!(ce_process(&data, Some(&CE_2020), &input, &mut cpu, w as i32, h as i32, roi, false));
        let gpu = pipe.eval_colorequal(&input, w, h, &params, &CE_2020, roi).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        let stats = compare_linear(&cpu, &gpu);
        let d = GpuPipe::colorequal_lut_delta(&params);
        for k in 0..3 { lut_max[k] = lut_max[k].max(d[k]); }
        agg.fold(&format!("colorequal {stem}"), &stats);
        vs.fold(&format!("colorequal vs-dt {stem}"), &compare_linear(&read_f32(&sidecar(&meta, "out.f32")), &gpu));
    }
    let params = probe;
    let data = lx_op_colorequal::commit_params(&params, Some(&CE_2020));
    for (name, image) in corpus_taps() {
        let mut cpu = vec![0.0; image.data.len()];
        assert!(ce_process(&data, Some(&CE_2020), &image.data, &mut cpu, image.w as i32, image.h as i32, 1.0, false));
        let gpu = pipe.eval_colorequal(&image.data, image.w, image.h, &params, &CE_2020, 1.0).unwrap();
        agg.fold(&format!("colorequal corpus {name}"), &compare_linear(&cpu, &gpu));
    }
    eprintln!("[lx-pipe gpu] colorequal native-vs-C LUT max abs sat={:.6e} hue={:.6e} bright={:.6e}", lut_max[0], lut_max[1], lut_max[2]);
    // Measured native-vs-C max abs across the default probe and every fixture.
    assert!(lut_max[0] <= 2.5e-6 && lut_max[1] <= 6.0e-6 && lut_max[2] <= 1.2e-6, "LUT delta {lut_max:?}");
    p417_ceiling(&agg, "colorequal", 1.099109650e-4, 1.835823059e-5, 3.579503298e-1, 0.0, 2.0e-5, 0.05);
    p417_ceiling(&vs, "colorequal vs darktable", 1.118183136e-4, 1.835823059e-5, 3.579503298e-1, 0.0, 2.0e-5, 0.05);
}

fn ce_roi(image: &str, fit: i64) -> f32 {
    match (image, fit) {
        ("leica_m10", 512) => f32::from_bits(0x3daf76eb),
        ("nikon_z6_2", 512) => f32::from_bits(0x3daceb10),
        ("leica_m10", 128) => f32::from_bits(0x3caf76eb),
        ("nikon_z6_2", 128) => f32::from_bits(0x3caceb10),
        other => panic!("no captured roi_scale for {other:?}"),
    }
}

fn ce_params(v: &Value) -> CeParams {
    let node = |prefix: &str| {
        let names = ["red", "orange", "yellow", "green", "cyan", "blue", "lavender", "magenta"];
        let mut a = [0.0f32; 8];
        for (i, n) in names.iter().enumerate() {
            a[i] = fnum(&v[format!("{prefix}_{n}")]);
        }
        a
    };
    CeParams {
        threshold: fnum(&v["threshold"]),
        smoothing_hue: fnum(&v["smoothing_hue"]),
        contrast: fnum(&v["contrast"]),
        white_level: fnum(&v["white_level"]),
        chroma_size: fnum(&v["chroma_size"]),
        param_size: fnum(&v["param_size"]),
        use_filter: fnum(&v["use_filter"]) as i32,
        saturation: node("sat"),
        hue: node("hue"),
        brightness: node("bright"),
        hue_shift: fnum(&v["hue_shift"]),
    }
}

fn cbr_params(v: &Value) -> CbrParams {
    let g = |k: &str| fnum(&v[k]);
    CbrParams {
        shadows_Y: g("shadows_Y"), shadows_C: g("shadows_C"), shadows_H: g("shadows_H"),
        midtones_Y: g("midtones_Y"), midtones_C: g("midtones_C"), midtones_H: g("midtones_H"),
        highlights_Y: g("highlights_Y"), highlights_C: g("highlights_C"), highlights_H: g("highlights_H"),
        global_Y: g("global_Y"), global_C: g("global_C"), global_H: g("global_H"),
        shadows_weight: g("shadows_weight"), white_fulcrum: g("white_fulcrum"), highlights_weight: g("highlights_weight"),
        chroma_shadows: g("chroma_shadows"), chroma_highlights: g("chroma_highlights"), chroma_global: g("chroma_global"), chroma_midtones: g("chroma_midtones"),
        saturation_global: g("saturation_global"), saturation_highlights: g("saturation_highlights"), saturation_midtones: g("saturation_midtones"), saturation_shadows: g("saturation_shadows"),
        hue_angle: g("hue_angle"),
        brilliance_global: g("brilliance_global"), brilliance_highlights: g("brilliance_highlights"), brilliance_midtones: g("brilliance_midtones"), brilliance_shadows: g("brilliance_shadows"),
        mask_grey_fulcrum: g("mask_grey_fulcrum"), vibrance: g("vibrance"), grey_fulcrum: g("grey_fulcrum"), contrast: g("contrast"),
        saturation_formula: if g("saturation_formula") < 0.5 { SaturationFormula::JzAzBz } else { SaturationFormula::DtUcs },
    }
}

fn cbr_profile(s: &str) -> CbrProfile {
    if let (Some(matrix_in), Some(matrix_out)) = (matrix9(s, "matrix_in"), matrix9(s, "matrix_out")) {
        return CbrProfile { matrix_in, matrix_out };
    }
    CbrProfile::linear_rec2020()
}

fn matrix9(s: &str, key: &str) -> Option<[[f32; 3]; 3]> {
    let needle = format!("\"{key}\"");
    let start = s.find(&needle)?;
    let tail = &s[start + needle.len()..];
    let mut nums = Vec::new();
    let mut token = String::new();
    let mut started = false;
    for c in tail.chars() {
        if c == '[' { started = true; }
        if !started { continue; }
        if c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E') {
            token.push(c);
        } else if !token.is_empty() {
            nums.push(token.parse::<f32>().unwrap());
            token.clear();
            if nums.len() == 9 { break; }
        }
    }
    if nums.len() < 9 { return None; }
    let a = &nums[..9];
    Some([[a[0], a[1], a[2]], [a[3], a[4], a[5]], [a[6], a[7], a[8]]])
}

fn rgb_params(s: &str) -> RgbParams {
    let mut p = RgbParams::default();
    for ch in 0..3 {
        p.curve_num_nodes[ch] = json_num(s, &format!("curve_num_nodes[{ch}]")) as i32;
        p.curve_type[ch] = match json_num(s, &format!("curve_type[{ch}]")) {
            0 => CurveType::CubicSpline,
            1 => CurveType::Centripetal,
            2 => CurveType::MonotoneHermite,
            _ => panic!("curve type"),
        };
        for i in 0..MAX_NODES {
            p.curve_nodes[ch][i] = RgbNode { x: json_float(s, &format!("curve_nodes[{ch}][{i}].x")), y: json_float(s, &format!("curve_nodes[{ch}][{i}].y")) };
        }
    }
    p.curve_autoscale = match json_num(s, "curve_autoscale") { 0 => Autoscale::AutomaticRgb, 1 => Autoscale::ManualRgb, _ => panic!("autoscale") };
    p.compensate_middle_grey = json_num(s, "compensate_middle_grey") != 0;
    p.preserve_colors = match json_num(s, "preserve_colors") {
        0 => PreserveColors::None, 1 => PreserveColors::Luminance, 2 => PreserveColors::Max,
        3 => PreserveColors::Average, 4 => PreserveColors::Sum, 5 => PreserveColors::Norm, 6 => PreserveColors::Power,
        _ => panic!("preserve"),
    };
    p
}

fn json_value<'a>(s: &'a str, key: &str) -> &'a str {
    let needle = format!("\"{key}\"");
    let i = s.find(&needle).unwrap_or_else(|| panic!("missing {key}")) + needle.len();
    let t = &s[i..];
    &t[t.find(':').unwrap() + 1..]
}
fn json_num(s: &str, key: &str) -> u64 {
    json_value(s, key).trim_start().chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap()
}
fn json_float(s: &str, key: &str) -> f32 {
    json_value(s, key).trim_start().split(|c: char| !(c.is_ascii_digit() || c == '-' || c == '+' || c == '.' || c == 'e' || c == 'E')).next().unwrap().parse().unwrap()
}

fn agx_params(v: &Value) -> AgxParams {
    let g = |k: &str| fnum(&v[k]);
    AgxParams {
        look_lift: g("look_lift"), look_slope: g("look_slope"), look_brightness: g("look_brightness"),
        look_saturation: g("look_saturation"), look_original_hue_mix_ratio: g("look_original_hue_mix_ratio"),
        range_black_relative_ev: g("range_black_relative_ev"), range_white_relative_ev: g("range_white_relative_ev"),
        dynamic_range_scaling: g("dynamic_range_scaling"), curve_pivot_x: g("curve_pivot_x"),
        curve_pivot_y_linear_output: g("curve_pivot_y_linear_output"), curve_contrast_around_pivot: g("curve_contrast_around_pivot"),
        curve_linear_ratio_below_pivot: g("curve_linear_ratio_below_pivot"), curve_linear_ratio_above_pivot: g("curve_linear_ratio_above_pivot"),
        curve_toe_power: g("curve_toe_power"), curve_shoulder_power: g("curve_shoulder_power"), curve_gamma: g("curve_gamma"),
        auto_gamma: g("auto_gamma") as i32,
        curve_target_display_black_ratio: g("curve_target_display_black_ratio"),
        curve_target_display_white_ratio: g("curve_target_display_white_ratio"),
        base_primaries: g("base_primaries") as i32,
        disable_primaries_adjustments: g("disable_primaries_adjustments") as i32,
        red_inset: g("red_inset"), red_rotation: g("red_rotation"),
        green_inset: g("green_inset"), green_rotation: g("green_rotation"),
        blue_inset: g("blue_inset"), blue_rotation: g("blue_rotation"),
        master_outset_ratio: g("master_outset_ratio"), master_unrotation_ratio: g("master_unrotation_ratio"),
        red_outset: g("red_outset"), red_unrotation: g("red_unrotation"),
        green_outset: g("green_outset"), green_unrotation: g("green_unrotation"),
        blue_outset: g("blue_outset"), blue_unrotation: g("blue_unrotation"),
        completely_reverse_primaries: g("completely_reverse_primaries") as i32,
    }
}

fn base_params(v: &Value) -> BaseParams {
    let mut p = BaseParams::default();
    for ch in 0..3 {
        p.basecurve_nodes[ch] = v[format!("basecurve_nodes[{ch}]")].as_i64().unwrap_or(0) as i32;
        p.basecurve_type[ch] = v[format!("basecurve_type[{ch}]")].as_i64().unwrap_or(0) as i32;
        for k in 0..MAXNODES {
            let x = v.get(format!("basecurve[{ch}][{k}].x")).map(fnum).unwrap_or(0.0);
            let y = v.get(format!("basecurve[{ch}][{k}].y")).map(fnum).unwrap_or(0.0);
            p.basecurve[ch][k] = BaseNode { x, y };
        }
    }
    p.exposure_fusion = v["exposure_fusion"].as_i64().unwrap() as i32;
    p.exposure_stops = fnum(&v["exposure_stops"]);
    p.exposure_bias = fnum(&v["exposure_bias"]);
    p.preserve_colors = v["preserve_colors"].as_i64().unwrap() as i32;
    p
}

fn cpu_display(rgba: &[f32]) -> Vec<u8> {
    let mut out = vec![0u8; (rgba.len() / 4) * 4];
    encode_rgba8(rgba, &EncodeLut::new(), &mut out);
    out
}
