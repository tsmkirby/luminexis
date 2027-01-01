//! GPU twins against the CPU ports.
//!
//! The asserts are the measured error plus a small margin. They are not the
//! perceptual tolerance: that proposal is in `docs/tasks/P4-14-result.md` and
//! stays out of the tests until it is approved. Every case logs max abs,
//! p99.9 and ΔE OKLab ×100 after the display transform.

use lx_core::ImageF32;
use lx_dtbridge::{Engine, RenderSize};
use lx_op_agx::{commit_params as agx_commit, process as agx_process, Params as AgxParams, WORK_REC2020 as AGX_2020, WORK_REC709};
use lx_op_channelmixerrgb::{
    commit_params as cm_commit, process as cm_process, Adaptation, CommitContext, Params as CmParams, Profiles,
    Version,
};
use lx_op_toneequal::{
    commit_params as te_commit, details, method, modify_roi_in, process as te_process, Params as TeParams, Roi,
};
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

#[path = "../../../test-support/mod.rs"]
mod test_support;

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

// Serialize large GPU allocations but give each case its own graph and buffers.
struct TestPipe {
    pipe: GpuPipe,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl std::ops::Deref for TestPipe {
    type Target = GpuPipe;

    fn deref(&self) -> &GpuPipe {
        &self.pipe
    }
}

impl std::ops::DerefMut for TestPipe {
    fn deref_mut(&mut self) -> &mut GpuPipe {
        &mut self.pipe
    }
}

fn pipe() -> TestPipe {
    static DEVICE: OnceLock<lx_pipe::gpu::Core> = OnceLock::new();
    static VRAM: Mutex<()> = Mutex::new(());
    let guard = VRAM.lock().unwrap_or_else(|err| err.into_inner());
    let core = DEVICE.get_or_init(|| lx_pipe::gpu::Core::headless().expect("headless wgpu device"));
    TestPipe { pipe: GpuPipe::with_core(core.clone()).unwrap(), _guard: guard }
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
    assert_eq!(mid.stages, vec![Stage::Sigmoid, Stage::Agx, Stage::Filmic, Stage::Grade, Stage::Display]);
    assert_eq!(pipe.read_exposure().unwrap(), kept, "exposure intermediate stayed");
    assert_eq!(pipe.uploads(), 1);

    pipe.set_exposure(&ExposureData::from_committed(0.0, 1.0, 50.0, -4.0, false)).unwrap();
    let slider = pipe.run().unwrap();
    assert_eq!(
        slider.stages,
        Stage::ALL.into_iter().filter(|stage| *stage >= Stage::Exposure).collect::<Vec<_>>()
    );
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
        let scratch = test_support::scratch("gpu-taps-");
        let runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
        let engine = Engine::start(runtime, scratch.path().join("config"), scratch.path().join("cache"))
            .expect("start corpus tap oracle");
        CORPUS
            .iter()
            .map(|(name, path)| {
                let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus").join(path);
                assert!(path.is_file(), "corpus file missing: {}", path.display());
                let id = engine.load(&path).unwrap_or_else(|err| panic!("load {name}: {err}"));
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

const CORPUS: &[(&str, &str)] = &[
    ("d750", "d750.nef"),
    ("z6_2", "z62.nef"),
    ("leica_m10", "leica.dng"),
    ("canon_r6", "canon.cr3"),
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
        let stats = compare_linear(&cpu, &gpu);
        agg.fold(&format!("colorbalance {stem}"), &stats);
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
    p417_ceiling(&agg, "colorbalance", 1.0e-5, 1.0e-5, 1.0, 0.1, 0.0, 0.0);
    p417_ceiling(&vs, "colorbalance vs darktable", 1.0e-5, 1.0e-5, 1.0, 0.1, 0.0, 0.0);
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
    let mut fusion_max = 0.0f32;
    let mut fusion_ulp = 0u32;
    let mut fusion_count = 0;
    let mut fusion_worst = String::new();
    for meta in jsons("basecurve") {
        let v: Value = serde_json::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
        let params = base_params(&v["params"]);
        let (w, h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
        let input = read_f32(&sidecar(&meta, "in.f32"));
        let data = base_commit(&params);
        let mut cpu = vec![0.0; input.len()];
        let scale = fnum(&v["roi_scale"]);
        let iscale = fnum(&v["iscale"]);
        base_process(&data, &input, w as usize, h as usize, scale, iscale, Some(&lx_op_basecurve::rec2020_profile()), &mut cpu);
        let gpu = pipe.eval_basecurve_with_scale(&input, w, h, &params, scale, iscale).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        if params.exposure_fusion != 0 {
            let (mut abs, mut ulp) = (0.0f32, 0u32);
            assert_eq!(cpu.len(), gpu.len());
            for (i, (&a, &b)) in cpu.iter().zip(&gpu).enumerate() {
                if i % 4 == 3 { assert_eq!(a.to_bits(), b.to_bits(), "{stem} alpha at {i}"); }
                else {
                    assert!(a.is_finite() && b.is_finite() && a >= 0.0 && b >= 0.0, "{stem} RGB at {i}: {a} {b}");
                    abs = abs.max((a-b).abs());
                    let a_bits = if a == 0.0 { 0 } else { a.to_bits() };
                    let b_bits = if b == 0.0 { 0 } else { b.to_bits() };
                    ulp = ulp.max(a_bits.abs_diff(b_bits));
                }
            }
            eprintln!("basecurve fusion {stem}: max_abs={abs:.9e} max_ulp={ulp}");
            if abs > fusion_max {
                fusion_max = abs;
                fusion_worst = stem;
            }
            fusion_ulp = fusion_ulp.max(ulp);
            fusion_count += 1;
            continue;
        }
        let stats = compare_linear(&cpu, &gpu);
        agg.fold(&format!("basecurve {stem}"), &stats);
        if stem != "synthetic__duplicate-node-diagnostic" {
            vs.fold(&format!("basecurve vs-dt {stem}"), &compare_linear(&read_f32(&sidecar(&meta, "out.f32")), &gpu));
        }
    }
    eprintln!("basecurve fusion aggregate {fusion_count} fixtures: max_abs={fusion_max:.9e} max_ulp={fusion_ulp} (worst abs {fusion_worst})");
    assert!(fusion_count > 0);
    // Proposed fusion-only ceiling: the refined GPU quotient still leaves
    // native pow and feature-exp bit quantization errors through the pyramids.
    // Near-zero cancellation makes maximum ULP unsuitable as an absolute gate.
    assert!(fusion_max <= 1.0e-5, "basecurve fusion ceiling: {fusion_max:.9e}");
    let params = BaseParams::default();
    let data = base_commit(&params);
    for (name, image) in corpus_taps() {
        let mut cpu = vec![0.0; image.data.len()];
        base_process(&data, &image.data, image.w as usize, image.h as usize, 1.0, 1.0, Some(&lx_op_basecurve::rec2020_profile()), &mut cpu);
        let gpu = pipe.eval_basecurve(&image.data, image.w, image.h, &params).unwrap();
        agg.fold(&format!("basecurve corpus {name}"), &compare_linear(&cpu, &gpu));
    }
    p417_ceiling(&agg, "basecurve", 1.0e-5, 1.0e-5, 1.0, 0.1, 0.0, 0.0);
    p417_ceiling(&vs, "basecurve vs darktable", 1.0e-5, 1.0e-5, 1.0, 0.1, 0.0, 0.0);
}

#[test]
fn basecurve_fusion_graph_switches_and_updates() {
    let meta = jsons("basecurve").into_iter().find(|p| p.file_stem().unwrap() == "synthetic__fusion-scale-0.125").unwrap();
    let v: Value = serde_json::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
    let mut params = base_params(&v["params"]);
    let (w,h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
    let input = read_f32(&sidecar(&meta,"in.f32"));
    let mut pipe = GpuPipe::new().unwrap();
    pipe.upload_rgba(&input,w,h).unwrap();
    for (fusion, stops, bias, scale) in [
        (2,1.0,1.0,1.0), (2,0.5,1.0,1.0), (2,0.5,0.0,1.0),
        (2,0.5,0.0,0.125), (0,0.5,0.0,0.125), (1,1.0,1.0,1.0),
    ] {
        params.exposure_fusion = fusion;
        params.exposure_stops = stops;
        params.exposure_bias = bias;
        pipe.set_basecurve_with_scale(&params, scale, 1.0).unwrap();
        assert!(pipe.run().unwrap().stages.contains(&Stage::BaseCurve));
        let graph = pipe.read_basecurve().unwrap();
        let expected = pipe.eval_basecurve_with_scale(&input,w,h,&params,scale,1.0).unwrap();
        assert_same_bits("basecurve graph and standalone", &graph, &expected);
    }
}

#[test]
#[ignore = "full-resolution GPU timing harness"]
fn basecurve_fixture_timing() {
    use lx_pipe::gpu::Stage;
    for meta in jsons("basecurve") {
        let v: Value = serde_json::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
        if v["full_resolution"].as_bool() != Some(true) { continue; }
        let mut params = base_params(&v["params"]);
        assert!(params.exposure_fusion > 0);
        let (w,h) = (v["w"].as_u64().unwrap() as u32, v["h"].as_u64().unwrap() as u32);
        let input = read_f32(&sidecar(&meta,"in.f32"));
        let mut pipe = GpuPipe::new().unwrap();
        pipe.set_memory_budget(8_000_000_000);
        pipe.upload_rgba(&input,w,h).unwrap();
        for fusion in [1,2] {
            params.exposure_fusion = fusion;
            let mut runs = Vec::new();
            for run in 0..6 {
                // Dirty the stage using alternating bias by one f32 ULP.
                params.exposure_bias = f32::from_bits(1.0f32.to_bits() - (run%2));
                pipe.set_basecurve(&params).unwrap();
                let report = pipe.run().unwrap();
                let ms = report.stage_gpu.iter().find(|(s,_)| *s == Stage::BaseCurve).unwrap().1.as_secs_f64()*1000.0;
                if run != 0 { runs.push(ms); }
            }
            runs.sort_by(f64::total_cmp);
            println!("{} {w}x{h} fusion={fusion}: p50 {:.3} ms, samples {runs:?}",meta.file_stem().unwrap().to_string_lossy(),runs[2]);
        }
    }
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
    p417_ceiling(&agg, "colorequal", 6.0e-6, 6.0e-6, 1.0, 0.1, 0.0, 0.0);
    p417_ceiling(&vs, "colorequal vs darktable", 6.0e-6, 6.0e-6, 1.0, 0.1, 0.0, 0.0);
}

fn vulkan_precision_pipe() -> GpuPipe {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .expect("headless Vulkan adapter for the color precision tests");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("Vulkan color parity tests"),
        required_features: wgpu::Features::PASSTHROUGH_SHADERS | wgpu::Features::SHADER_F64,
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("Vulkan passthrough and f64 support for the color precision tests");
    let core = lx_pipe::gpu::Core::from_device(device, queue, adapter.get_info());
    GpuPipe::with_core(core).unwrap()
}

#[test]
fn colorbalance_vulkan_preserves_ucs_vibrance() {
    // Working Rec.2020 pixels from the Leica Mixer Fit checkpoint.
    let samples = [
        [0x40dcedb1, 0x4090427a, 0x3fadf442, 0],
        [0x40ea6496, 0x40877354, 0x3f24f666, 0],
        [0x40aeacda, 0x409bbefb, 0x408a8a31, 0],
        [0x3fdcfe22, 0x3fdd33d8, 0x3fdd67b4, 0],
    ];
    let rgba: Vec<f32> = samples.into_iter().flatten().map(f32::from_bits).collect();
    let params = CbrParams { vibrance: 0.12, ..CbrParams::default() };
    let profile = CbrProfile::linear_rec2020();
    let cpu = cbr_process(&rgba, 4, 1, &params, &profile);
    let mut pipe = vulkan_precision_pipe();
    let gpu = pipe.eval_colorbalance(&rgba, 4, 1, &params, &profile).unwrap();
    for (lane, (&want, &got)) in cpu.iter().zip(&gpu).enumerate() {
        if lane % 4 == 3 {
            assert_eq!(want.to_bits(), got.to_bits(), "alpha at lane {lane}");
        } else {
            assert!((want - got).abs() <= 1.0e-5, "lane {lane}: {want} vs {got}");
        }
    }
}


#[test]
fn own_vibrance_and_saturation_match_the_cpu() {
    let mut rgba = Vec::new();
    for value in [0.0, 0.002, 0.02, 0.1, 0.4, 1.0, 3.0] {
        for hue in 0..24 {
            for pale in [0.0, 0.1, 0.4, 0.8, 0.97, 1.0] {
                let angle = f32::to_radians(hue as f32 * 15.0);
                for shift in [0.0, 2.0943952, 4.1887903] {
                    rgba.push(value * (pale + (1.0 - pale) * 0.5 * (1.0 + f32::cos(angle + shift))));
                }
                rgba.push(0.5);
            }
        }
    }
    let pixels = rgba.len() as u32 / 4;
    let (params, profile) = (CbrParams::default(), CbrProfile::linear_rec2020());
    let mut pipe = vulkan_precision_pipe();
    for (vibrance, saturation) in [(0.6, 0.0), (1.0, 0.0), (-0.6, 0.0), (-1.0, 0.0), (0.0, 0.6), (0.0, 1.0), (0.0, -1.0), (0.4, -0.3), (-0.2, 0.7)] {
        let controls = lx_vibrance::Controls { vibrance, saturation };
        let mut cpu = cbr_process(&rgba, pixels as usize, 1, &params, &profile);
        controls.apply(&mut cpu);
        let gpu = pipe.eval_colorbalance_with(&rgba, pixels, 1, &params, &profile, controls).unwrap();
        for (lane, (&want, &got)) in cpu.iter().zip(&gpu).enumerate() {
            assert!((want - got).abs() <= 1.0e-5 * want.abs().max(1.0), "{controls:?}, lane {lane}: {want} vs {got}");
        }
    }
}

#[test]
fn colorequal_extreme_bands_across_gaussian_boundaries() {
    let mut pipe = vulkan_precision_pipe();
    let patches = [
        [0., 0., 0., 1.], [4., 4., 4., 0.5], [1., 0., 0., 1.],
        [0., 1., 0., 1.], [0., 0., 1., 1.], [0., 1., 1., 1.],
        [1., 0., 1., 1.], [1., 1., 0., 1.], [1., 0.25, 0., 1.],
    ];
    let mut peak = 0_f32;
    let mut peak_code = 0;
    for (w, h) in [(1, 1), (2, 3), (39, 131)] {
        let input: Vec<f32> = (0..w*h).flat_map(|i| patches[(i / 5 + i / w) % patches.len()]).collect();
        let mut cpu = vec![0.; input.len()];
        for band in 0..8 {
            for channel in 0..3 {
                for sign in [-1., 1.] {
                    let mut params = CeParams {
                        threshold: 0.1, smoothing_hue: 1., contrast: 0., white_level: 1.,
                        chroma_size: 1.5, param_size: 1., use_filter: 1,
                        saturation: [1.; 8], hue: [0.; 8], brightness: [1.; 8], hue_shift: 0.,
                    };
                    match channel {
                        0 => params.hue[band] = sign * 45.,
                        1 => params.saturation[band] += sign,
                        _ => params.brightness[band] += sign,
                    }
                    let data = lx_op_colorequal::commit_params(&params, Some(&CE_2020));
                    assert!(ce_process(&data, Some(&CE_2020), &input, &mut cpu, w as i32, h as i32, 1., false));
                    let gpu = pipe.eval_colorequal(&input, w as u32, h as u32, &params, &CE_2020, 1.).unwrap();
                    assert_eq!(gpu.len(), cpu.len());
                    for (i, (&a, &b)) in cpu.iter().zip(&gpu).enumerate() {
                        if i % 4 == 3 { assert_eq!(a.to_bits(), b.to_bits()); }
                        let delta = (a - b).abs();
                        // Blown highlights can exceed 50 in scene RGB.
                        let code = |v: f32| (v.clamp(0., 1.) * 65535.).round() as u16;
                        let codes = code(a).abs_diff(code(b));
                        peak_code = peak_code.max(codes);
                        assert!(delta.is_finite() && (delta <= 1e-5 || codes <= 1), "{w}x{h} band {band} channel {channel} sign {sign} lane {i}: {a} vs {b}");
                        peak = peak.max(delta);
                    }
                }
            }
        }
    }
    eprintln!("Mixer extreme bands peak {peak:e}, 16-bit codes {peak_code}");
}

#[test]
fn colorequal_vulkan_twin_tracks_neutral_and_hdr_pixels() {
    let mut pipe = vulkan_precision_pipe();
    let params = CeParams {
        threshold: 0.1,
        smoothing_hue: 1.0,
        contrast: 0.0,
        white_level: 1.0,
        chroma_size: 1.5,
        param_size: 1.0,
        use_filter: 1,
        saturation: [1.0; 8],
        hue: [9.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        brightness: [1.0; 8],
        hue_shift: 0.0,
    };
    // Include a near-neutral UCS cancellation and a bright round trip on
    // either side of a spatial edge. The input words come from the Leica tap.
    let samples = [
        [0x3f25ad8d, 0x3f25a1b0, 0x3f25ace0, 0x3f000000],
        [0x40921836, 0x408d9616, 0x407da0ed, 0x3e800000],
        [0x40a8cf80, 0x40983675, 0x40897308, 0x3f400000],
        [0x4093fff4, 0x408e8210, 0x407f7715, 0x3f800000],
    ];
    let width = 32;
    let height = 32;
    let input: Vec<f32> = (0..height)
        .flat_map(|y| {
            (0..width).flat_map(move |x| samples[2 * (y / 16) + (x / 16)].map(f32::from_bits))
        })
        .collect();
    let roi = (1600.0f64 / 5976.0) as f32;
    let data = lx_op_colorequal::commit_params(&params, Some(&CE_2020));
    let mut cpu = vec![0.0; input.len()];
    assert!(ce_process(
        &data, Some(&CE_2020), &input, &mut cpu, width as i32, height as i32, roi, false,
    ));
    let gpu = pipe.eval_colorequal(&input, width as u32, height as u32, &params, &CE_2020, roi).unwrap();
    for (i, (&expected, &actual)) in cpu.iter().zip(&gpu).enumerate() {
        if i % 4 == 3 {
            assert_eq!(expected.to_bits(), actual.to_bits(), "alpha at pixel {}", i / 4);
        } else {
            assert!((actual - expected).abs() <= 1.0e-5, "lane {i}: {actual} versus {expected}");
        }
    }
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

fn assert_same_bits(what: &str, gpu: &[f32], cpu: &[f32]) {
    assert_eq!(gpu.len(), cpu.len(), "{what} length");
    let mut bad = 0usize;
    for (i, (g, c)) in gpu.iter().zip(cpu).enumerate() {
        if g.to_bits() != c.to_bits() {
            if bad < 6 {
                eprintln!(
                    "{what} [{i}] gpu {g:e} ({:08x}) cpu {c:e} ({:08x})",
                    g.to_bits(),
                    c.to_bits()
                );
            }
            bad += 1;
        }
    }
    assert_eq!(bad, 0, "{what}: {bad} values are not bit-exact");
}

fn abs_stats(gpu: &[f32], cpu: &[f32]) -> (f32, f32) {
    let mut d: Vec<f32> = gpu
        .iter()
        .zip(cpu)
        .map(|(g, c)| (g - c).abs())
        .filter(|v| v.is_finite())
        .collect();
    if d.is_empty() {
        return (0.0, 0.0);
    }
    let max = d.iter().copied().fold(0.0f32, f32::max);
    d.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let at = ((d.len() - 1) as f64 * 0.999) as usize;
    (max, d[at])
}

#[test]
fn rawside_synthetics() {
    use lx_op_colorin::{commit, CommitRequest, MatrixSource, Normalize, ProfileKind};
    use lx_op_highlights::opposed::OpposedCache;
    use lx_op_highlights::{mode, process as hl_process, Ctx as HlCtx, Data as HlData, Params as HlParams, Roi};
    use lx_op_rawprepare::{
        process_f32_interleaved, process_f32_mosaic, process_u16, Call, Ctx as RpCtx, Data as RpData, GainMap,
        GainMapMeta,
    };
    use lx_op_temperature::{process_bayer, process_rgba, process_xtrans, Data as TpData};

    let mut pipe = pipe();
    let w = 40usize;
    let h = 20usize;

    let rp = RpData {
        crop: [1, 1, 0, 0],
        sub: [1.0, 2.0, 3.0, 4.0],
        div: [10.0, 20.0, 30.0, 40.0],
        black: 0,
        white: 1000,
        apply_gainmaps: false,
    };
    let call = Call {
        width: w,
        height: h,
        in_stride: w + 3,
        out_origin: [1, 0],
        read_origin: [2, 1],
        crop_origin: [1, 1],
        site_crop: [1, 1],
    };
    let src_len = call.in_stride * (h + call.read_origin[1]) + call.read_origin[0] + w;
    let src: Vec<f32> = (0..src_len).map(|i| (i % 97) as f32 + 0.25).collect();
    let mut cpu = vec![0.0f32; w * h];
    let rows = process_f32_mosaic(&rp, &call, &src, &RpCtx::plain(), &mut cpu);
    let gpu = pipe.eval_rawprepare(&rp, &call, 1, &src, &RpCtx::plain()).unwrap();
    assert_same_bits("rawprepare mosaic", &gpu, &cpu[..rows * w]);

    let div0 = RpData {
        crop: [1, 1, 0, 0],
        sub: [1.0; 4],
        div: [0.0; 4],
        black: 0,
        white: 1000,
        apply_gainmaps: false,
    };
    let zcall = Call::new(4, 2, 4, [0, 0]);
    let zsrc = vec![3.0f32; 8];
    let mut zcpu = vec![0.0f32; 8];
    process_f32_mosaic(&div0, &zcall, &zsrc, &RpCtx::plain(), &mut zcpu);
    let zgpu = pipe.eval_rawprepare(&div0, &zcall, 1, &zsrc, &RpCtx::plain()).unwrap();
    assert_same_bits("rawprepare zero divisor", &zgpu, &zcpu);

    let u16s: Vec<u16> = (0..w * h).map(|i| (i * 17) as u16).collect();
    let as_f32: Vec<f32> = u16s.iter().copied().map(|v| v as f32).collect();
    let ucall = Call::new(w, h, w, [1, 0]);
    let mut ucpu = vec![0.0f32; w * h];
    let urows = process_u16(&rp, &ucall, &u16s, &RpCtx::plain(), &mut ucpu);
    let ugpu = pipe.eval_rawprepare(&rp, &ucall, 1, &as_f32, &RpCtx::plain()).unwrap();
    assert_same_bits("rawprepare u16 as f32", &ugpu, &ucpu[..urows * w]);

    let interleaved = RpData {
        crop: [0; 4],
        sub: [0.5, 1.5, 2.5, 3.5],
        div: [2.0, 4.0, 8.0, 16.0],
        black: 0,
        white: 1000,
        apply_gainmaps: false,
    };
    let icall = Call::new(w, h, w, [0, 0]);
    let isrc: Vec<f32> = (0..w * h * 4).map(|i| (i % 13) as f32 * 0.1).collect();
    let mut icpu = vec![0.0f32; isrc.len()];
    process_f32_interleaved(&interleaved, 4, &icall, &isrc, &mut icpu);
    let igpu = pipe.eval_rawprepare(&interleaved, &icall, 4, &isrc, &RpCtx::plain()).unwrap();
    assert_same_bits("rawprepare interleaved", &igpu, &icpu);

    let sensor = [8u32, 8];
    let phases = [[0u32, 0], [0, 1], [1, 0], [1, 1]];
    let blocks: [[f32; 4]; 4] = [
        [1.0, 2.0, 3.0, 4.0],
        [2.0, 3.0, 4.0, 5.0],
        [3.0, 4.0, 5.0, 6.0],
        [4.0, 5.0, 6.0, 7.0],
    ];
    let metas: Vec<GainMapMeta> = phases
        .iter()
        .map(|phase| GainMapMeta::for_phase(sensor, *phase, [2, 2], [0.25, 0.25], [0.25, 0.25]))
        .collect();
    let maps = [
        GainMap { width: 2, height: 2, values: &blocks[0], meta: metas[0] },
        GainMap { width: 2, height: 2, values: &blocks[1], meta: metas[1] },
        GainMap { width: 2, height: 2, values: &blocks[2], meta: metas[2] },
        GainMap { width: 2, height: 2, values: &blocks[3], meta: metas[3] },
    ];
    let gained = RpData {
        crop: [1, 1, 0, 0],
        sub: [1.0, 2.0, 3.0, 4.0],
        div: [10.0, 20.0, 30.0, 40.0],
        black: 0,
        white: 1000,
        apply_gainmaps: true,
    };
    let gcall = Call::new(8, 8, 8, [0, 0]);
    let gsrc: Vec<f32> = (0..64).map(|i| i as f32 + 10.0).collect();
    let mut gcpu = vec![0.0f32; 64];
    let gctx = RpCtx::with_maps([8.0, 8.0], &maps);
    process_f32_mosaic(&gained, &gcall, &gsrc, &gctx, &mut gcpu);
    let ggpu = pipe.eval_rawprepare(&gained, &gcall, 1, &gsrc, &gctx).unwrap();
    assert_same_bits("rawprepare gain", &ggpu, &gcpu);

    let tp = TpData { coeffs: [1.25, 0.5, 2.0, 4.0], preset: 0 };
    let filters = 0x0000_00b4u32;
    let tsrc: Vec<f32> = (0..w * h).map(|i| (i as f32) * 0.01 + 0.1).collect();
    let mut tcpu = vec![0.0f32; w * h];
    process_bayer(&tp, filters, w, &tsrc, &mut tcpu);
    let xt0 = [0u8; 36];
    let tgpu = pipe
        .eval_temperature(&tsrc, w as u32, h as u32, &tp, filters, &xt0, [0, 0])
        .unwrap();
    assert_same_bits("temperature bayer origin 0", &tgpu, &tcpu);

    let origin = [3u32, 5];
    let mut manual = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let site = lx_op_temperature::fc(filters, y + origin[1] as usize, x + origin[0] as usize);
            manual[y * w + x] = tsrc[y * w + x] * tp.coeffs[site];
        }
    }
    let ogpu = pipe
        .eval_temperature(&tsrc, w as u32, h as u32, &tp, filters, &xt0, origin)
        .unwrap();
    assert_same_bits("temperature bayer origin", &ogpu, &manual);

    let mut xt = [0u8; 36];
    for (i, v) in xt.iter_mut().enumerate() {
        *v = (i % 3) as u8;
    }
    let mut xcpu = vec![0.0f32; w * h];
    process_xtrans(&tp, &xt, w, &tsrc, &mut xcpu);
    let xgpu = pipe
        .eval_temperature(&tsrc, w as u32, h as u32, &tp, 9, &xt, [0, 0])
        .unwrap();
    assert_same_bits("temperature xtrans", &xgpu, &xcpu);

    let rgba: Vec<f32> = (0..w * h * 4).map(|i| (i % 9) as f32 * 0.2 + 0.05).collect();
    let mut rcpu = vec![0.0f32; rgba.len()];
    process_rgba(&tp, &rgba, &mut rcpu);
    let rgpu = pipe
        .eval_temperature(&rgba, w as u32, h as u32, &tp, 0, &xt0, [7, 9])
        .unwrap();
    assert_same_bits("temperature rgba", &rgpu, &rcpu);

    let clip = HlData { params: HlParams { mode: mode::CLIP, clip: 0.75, ..HlParams::default() } };
    let mut hctx = HlCtx::mosaic(0);
    let rin = Roi::new(0, 0, 3, 2);
    let rgba_in = vec![0.2f32, 2.0, 0.4, 9.0, 0.1, 0.1, 0.1, 0.1, 1.0, 1.0, 1.0, 3.0, 0.0, 0.5, 2.0, 0.25, 0.8, 0.2, 0.2, 4.0, 0.3, 0.3, 0.3, 0.9];
    let mut hcpu = vec![0.0f32; rgba_in.len()];
    hl_process(&clip, &hctx, &mut OpposedCache::cold(), &rin, &rgba_in, &rin, &mut hcpu).unwrap();
    let hgpu = pipe.eval_highlights(&rgba_in, &clip, &hctx, &rin, &rin).unwrap();
    assert_same_bits("highlights clip rgba", &hgpu, &hcpu);

    hctx = HlCtx::mosaic(filters);
    hctx.late_correction = true;
    hctx.d65 = [2.0, 1.0, 1.0, 1.0];
    hctx.as_shot = [1.0, 1.0, 2.0, 1.0];
    let mw = 40i64;
    let mh = 20i64;
    let min = Roi::new(0, 0, mw, mh);
    let mosaic_in = vec![5.0f32; (mw * mh) as usize];
    let mout = Roi { x: -2, y: 1, width: mw, height: mh, scale: 1.0 };
    let mut mcpu = vec![7.0f32; (mw * mh) as usize];
    hl_process(&clip, &hctx, &mut OpposedCache::cold(), &min, &mosaic_in, &mout, &mut mcpu).unwrap();
    let mgpu = pipe.eval_highlights(&mosaic_in, &clip, &hctx, &min, &mout).unwrap();
    assert_same_bits("highlights clip mosaic", &mgpu, &mcpu);

    let opposed = HlData { params: HlParams { mode: mode::OPPOSED, clip: 1.0, ..HlParams::default() } };
    let octx = HlCtx::mosaic(filters);
    let ow = 48usize;
    let oh = 36usize;
    let mut flat = vec![0.4f32; ow * oh];
    let oroi = Roi::new(0, 0, ow as i64, oh as i64);
    let mut ocpu = vec![0.0f32; flat.len()];
    hl_process(&opposed, &octx, &mut OpposedCache::cold(), &oroi, &flat, &oroi, &mut ocpu).unwrap();
    let og = pipe.eval_highlights(&flat, &opposed, &octx, &oroi, &oroi).unwrap();
    assert_same_bits("highlights unclipped opposed", &og, &ocpu);

    flat[10] = 4.0;
    flat[ow + 11] = 6.0;
    flat[3 * ow + 20] = 5.0;
    flat[20 * ow + 30] = 8.0;
    let mut ocpu = vec![0.0f32; flat.len()];
    hl_process(&opposed, &octx, &mut OpposedCache::cold(), &oroi, &flat, &oroi, &mut ocpu).unwrap();
    let og = pipe.eval_highlights(&flat, &opposed, &octx, &oroi, &oroi).unwrap();
    let (mx, p999) = abs_stats(&og, &ocpu);
    let bits = og.iter().zip(&ocpu).all(|(a, b)| a.to_bits() == b.to_bits());
    eprintln!("highlights opposed max abs {mx:e} p99.9 {p999:e} bit-exact {bits}");
    assert!(mx <= 1.0e-6, "highlights opposed max abs {mx:e}");

    let bw = 256usize;
    let bh = 192usize;
    let mut broad = vec![0.2f32; bw * bh];
    for (i, px) in broad.iter_mut().enumerate() {
        if i % 4 == 0 {
            *px = 1.5;
        }
    }
    let broi = Roi::new(0, 0, bw as i64, bh as i64);
    let mut bcpu = vec![0.0f32; broad.len()];
    hl_process(&opposed, &octx, &mut OpposedCache::cold(), &broi, &broad, &broi, &mut bcpu).unwrap();
    let bgpu = pipe.eval_highlights(&broad, &opposed, &octx, &broi, &broi).unwrap();
    let (bmx, bp999) = abs_stats(&bgpu, &bcpu);
    let bbits = bgpu.iter().zip(&bcpu).all(|(a, b)| a.to_bits() == b.to_bits());
    eprintln!("highlights opposed 12-tile max abs {bmx:e} p99.9 {bp999:e} bit-exact {bbits}");
    assert!(bmx <= 1.0e-6, "highlights opposed multi-tile max abs {bmx:e}");

    let mut low = octx;
    low.high_quality = false;
    let mut lcpu = vec![0.0f32; flat.len()];
    hl_process(&opposed, &low, &mut OpposedCache::cold(), &oroi, &flat, &oroi, &mut lcpu).unwrap();
    let lg = pipe.eval_highlights(&flat, &opposed, &low, &oroi, &oroi).unwrap();
    assert_same_bits("highlights opposed quality off", &lg, &lcpu);

    let mut lin_ctx = HlCtx::mosaic(0);
    lin_ctx.high_quality = true;
    let lw = 40usize;
    let lh = 20usize;
    let mut lsrc = vec![0.3f32; lw * lh * 4];
    lsrc[4 * (3 * lw + 4)] = 5.0;
    lsrc[4 * (8 * lw + 10) + 1] = 4.0;
    lsrc[4 * (12 * lw + 15) + 2] = 6.0;
    let lroi = Roi::new(0, 0, lw as i64, lh as i64);
    let mut lincpu = vec![0.0f32; lsrc.len()];
    hl_process(&opposed, &lin_ctx, &mut OpposedCache::cold(), &lroi, &lsrc, &lroi, &mut lincpu).unwrap();
    let lingpu = pipe.eval_highlights(&lsrc, &opposed, &lin_ctx, &lroi, &lroi).unwrap();
    let (mx, p999) = abs_stats(&lingpu, &lincpu);
    let bits = lingpu.iter().zip(&lincpu).all(|(a, b)| a.to_bits() == b.to_bits());
    eprintln!("highlights linear opposed max abs {mx:e} p99.9 {p999:e} bit-exact {bits}");
    assert!(mx <= 1.0e-6, "highlights linear opposed max abs {mx:e}");

    let inpaint = HlData { params: HlParams { mode: mode::INPAINT, ..HlParams::default() } };
    let invalid_out = Roi::new(0, 0, oroi.width + 1, oroi.height);
    let err = pipe.eval_highlights(&flat, &inpaint, &octx, &oroi, &invalid_out);
    assert!(err.is_err(), "inpaint rejects an output outside the input mosaic");
    let mut inpaint_cpu = vec![0.0; oroi.samples()];
    hl_process(&inpaint, &octx, &mut OpposedCache::cold(), &oroi, &flat, &oroi, &mut inpaint_cpu).unwrap();
    let inpaint_gpu = pipe.eval_highlights(&flat, &inpaint, &octx, &oroi, &oroi).unwrap();
    assert_eq!(inpaint_gpu.len(), inpaint_cpu.len());
    for (gpu, cpu) in inpaint_gpu.iter().zip(&inpaint_cpu) {
        assert!((gpu - cpu).abs() <= 1e-6);
    }

    let matrix = commit(&CommitRequest {
        source: MatrixSource::Builtin(ProfileKind::LinRec2020),
        work: ProfileKind::LinRec2020,
        normalize: Normalize::Off,
        blue_mapping: false,
        matrix_correction_supported: true,
    });
    let cin: Vec<f32> = (0..16 * 12 * 4).map(|i| ((i % 17) as f32) * 0.05 - 0.1).collect();
    let mut ccpu = vec![0.0f32; cin.len()];
    assert!(matrix.process(&cin, &mut ccpu, [1.1, 0.9, 1.3, 1.0]));
    let cgpu = pipe
        .eval_colorin(&cin, 16, 12, &matrix, [1.1, 0.9, 1.3, 1.0], None)
        .unwrap();
    let (mx, p999) = abs_stats(&cgpu, &ccpu);
    eprintln!("colorin matrix max abs {mx:e} p99.9 {p999:e}");
    assert!(mx <= 1.0e-6, "colorin matrix max abs {mx:e}");

    let lab = commit(&CommitRequest {
        source: MatrixSource::Builtin(ProfileKind::Lab),
        work: ProfileKind::Lab,
        normalize: Normalize::Off,
        blue_mapping: false,
        matrix_correction_supported: false,
    });
    let mut lccpu = vec![0.0f32; cin.len()];
    assert!(lab.process(&cin, &mut lccpu, [1.0; 4]));
    let lggpu = pipe.eval_colorin(&cin, 16, 12, &lab, [1.0; 4], None).unwrap();
    assert_same_bits("colorin lab copy", &lggpu, &lccpu);

    let mut invalid = matrix.clone();
    invalid.matrix_valid = false;
    invalid.lab_copy = false;
    let z = pipe.eval_colorin(&cin, 16, 12, &invalid, [1.0; 4], None).unwrap();
    assert!(z.iter().all(|v| *v == 0.0), "invalid matrix is zeros");

    let srgb = commit(&CommitRequest {
        source: MatrixSource::Builtin(ProfileKind::Srgb),
        work: ProfileKind::LinRec2020,
        normalize: Normalize::Srgb,
        blue_mapping: false,
        matrix_correction_supported: true,
    });
    let curve = [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045];
    let mut scpu = vec![0.0f32; cin.len()];
    assert!(srgb.process(&cin, &mut scpu, [1.0; 4]));
    let sgpu = pipe.eval_colorin(&cin, 16, 12, &srgb, [1.0; 4], Some(curve)).unwrap();
    let (mx, p999) = abs_stats(&sgpu, &scpu);
    eprintln!("colorin srgb lut max abs {mx:e} p99.9 {p999:e}");
    assert!(mx <= 1.0e-6, "colorin srgb lut max abs {mx:e}");

    let cam = [1.2f32, -0.1, 0.02, 0.03, 0.9, 0.04, -0.02, 0.1, 1.1];
    let blue_px = vec![
        0.05f32, 0.05, 0.90, 1.0, 0.20, 0.10, 0.70, 1.0, 0.40, 0.20, 0.10, 1.0, 0.00, 0.00, 0.00, 1.0,
    ];
    for (label, norm) in [("colorin blue", Normalize::Off), ("colorin blue clip", Normalize::Srgb)] {
        let piece = commit(&CommitRequest {
            source: MatrixSource::XyzToCam(cam),
            work: ProfileKind::LinRec2020,
            normalize: norm,
            blue_mapping: true,
            matrix_correction_supported: true,
        });
        let mut bcpu = vec![0.0f32; blue_px.len()];
        assert!(piece.process(&blue_px, &mut bcpu, [1.2, 0.8, 1.1, 1.0]), "{label}");
        let curve = (norm == Normalize::Srgb).then_some(curve);
        let bgpu = pipe.eval_colorin(&blue_px, 2, 2, &piece, [1.2, 0.8, 1.1, 1.0], curve).unwrap();
        let (mx, p999) = abs_stats(&bgpu, &bcpu);
        eprintln!("{label} max abs {mx:e} p99.9 {p999:e}");
        assert!(mx <= 1.0e-6, "{label} max abs {mx:e}");
    }

    let cam_m = [1.2f32, -0.1, 0.02, 0.03, 0.9, 0.04, -0.02, 0.1, 1.1];
    let srgb_curve = [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045];
    let fixture_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../ports/fixtures/colorin");
    for (file, piece, curve_opt) in [
        (
            "synthetic__matrix-fastpath-extremes_late0_norm0",
            commit(&CommitRequest {
                source: MatrixSource::XyzToCam(cam_m),
                work: ProfileKind::LinRec2020,
                normalize: Normalize::Off,
                blue_mapping: false,
                matrix_correction_supported: true,
            }),
            None,
        ),
        (
            "synthetic__blue-mapping-gamut_late0_norm0",
            commit(&CommitRequest {
                source: MatrixSource::XyzToCam(cam_m),
                work: ProfileKind::LinRec2020,
                normalize: Normalize::Off,
                blue_mapping: true,
                matrix_correction_supported: true,
            }),
            None,
        ),
        (
            "synthetic__proper-nonlinear-lut_late0_norm0",
            commit(&CommitRequest {
                source: MatrixSource::Builtin(ProfileKind::Srgb),
                work: ProfileKind::LinRec2020,
                normalize: Normalize::Off,
                blue_mapping: false,
                matrix_correction_supported: true,
            }),
            Some(srgb_curve),
        ),
    ] {
        let meta = fixture_dir.join(format!("{file}.json"));
        let input = read_f32(&sidecar(&meta, "in.f32"));
        let expected = read_f32(&sidecar(&meta, "out.f32"));
        let w = (input.len() / 4) as u32;
        let mut cpu = vec![0.0f32; input.len()];
        assert!(piece.process(&input, &mut cpu, [1.0; 4]), "{file} cpu");
        let gpu = pipe.eval_colorin(&input, w, 1, &piece, [1.0; 4], curve_opt).unwrap();
        let (mx, p999) = abs_stats(&gpu, &expected);
        let (gx, gp) = abs_stats(&gpu, &cpu);
        eprintln!("colorin fixture {file} gpu-vs-file {mx:e} p99.9 {p999:e} gpu-vs-cpu {gx:e} p99.9 {gp:e}");
        // Matrix fixtures are bit-exact. The sRGB file's v>=1 samples take UCRT
        // powf in the unbounded shaper; Lab then multiplies that residual by 500.
        let limit = if curve_opt.is_some() { 6.2e-5 } else { 0.0 };
        assert!(mx <= limit, "colorin fixture {file} max abs {mx:e}");
    }

    drop(pipe);
    let mut owned = GpuPipe::new().unwrap();
    let frame = vec![0.25f32; 8 * 8 * 4];
    owned.upload_rgba(&frame, 8, 8).unwrap();
    owned.run().unwrap();
    let before = owned.read_exposure().unwrap();
    owned.set_temperature(&tp, 0).unwrap();
    owned.run().unwrap();
    let after = owned.read_exposure().unwrap();
    assert_ne!(before, after, "four-channel temperature changes the exposure input");
}

fn rec2020_profiles() -> Profiles {
    // The linear Rec.2020 pair recorded by the channelmixerrgb bench.
    Profiles {
        rgb_to_xyz: [
            [0.673_474_8, 0.165_675_46, 0.125_049_73, 0.0],
            [0.279_040_55, 0.675_347_3, 0.045_612_1, 0.0],
            [-0.001_932_709_7, 0.029_981_442, 0.796_851_3, 0.0],
            [0.0, 0.0, 0.0, 0.0],
        ],
        xyz_to_rgb: [
            [1.647_250_3, -0.393_625_86, -0.235_971_38, 0.0],
            [-0.682_616_65, 1.647_609_6, 0.012_813_048, 0.0],
            [0.029_678_674, -0.062_945_84, 1.253_884_9, 0.0],
            [0.0, 0.0, 0.0, 0.0],
        ],
    }
}

fn cm_frame(w: u32, h: u32) -> Vec<f32> {
    let mut rgba = vec![0.0f32; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            rgba[i] = 0.04 + 1.3 * u;
            rgba[i + 1] = 0.02 + 0.9 * v;
            rgba[i + 2] = 0.15 * (1.0 - u) + 0.01;
            rgba[i + 3] = 0.35 + 0.4 * v;
            if (x + y) % 11 == 0 {
                rgba[i] = 0.0;
            }
            if (x * 3 + y) % 13 == 0 {
                rgba[i + 2] = -0.04;
            }
        }
    }
    rgba
}

fn cm_varied() -> CmParams {
    let mut params = CmParams::default();
    params.red = [0.9, 0.06, 0.04, 0.0];
    params.green = [0.05, 0.9, 0.05, 0.0];
    params.blue = [0.03, 0.07, 0.9, 0.0];
    params.saturation = [0.2, -0.1, 0.15, 0.0];
    params.lightness = [0.1, 0.0, -0.05, 0.0];
    params
}

fn expect_cm(pipe: &mut GpuPipe, label: &str, params: &CmParams, rgba: &[f32], w: u32, h: u32) {
    let ctx = CommitContext::synthetic();
    let profiles = rec2020_profiles();
    let piece = cm_commit(params, &ctx);
    let mut cpu = vec![0.0f32; rgba.len()];
    cm_process(&piece, &ctx, &profiles, rgba, &mut cpu).expect(label);
    let gpu = pipe.eval_channelmixerrgb(rgba, w, h, params, &ctx, &profiles).expect(label);
    let (mx, p999) = abs_stats(&gpu, &cpu);
    let bits = gpu.iter().zip(&cpu).all(|(a, b)| a.to_bits() == b.to_bits());
    eprintln!("channelmixerrgb {label} max abs {mx:e} p99.9 {p999:e} bit-exact {bits}");
    assert_same_bits(&format!("channelmixerrgb {label}"), &gpu, &cpu);
}

#[test]
fn channelmixerrgb_twin_matches_the_port() {
    let mut pipe = pipe();
    let rgba = cm_frame(32, 24);
    let (w, h) = (32, 24);
    expect_cm(&mut pipe, "identity", &CmParams::default(), &rgba, w, h);
    expect_cm(&mut pipe, "cat16 v3", &cm_varied(), &rgba, w, h);

    let mut bradford = cm_varied();
    bradford.adaptation = Adaptation::LinearBradford;
    expect_cm(&mut pipe, "linear bradford", &bradford, &rgba, w, h);

    let mut xyz = cm_varied();
    xyz.adaptation = Adaptation::Xyz;
    expect_cm(&mut pipe, "xyz", &xyz, &rgba, w, h);

    let mut rgb = cm_varied();
    rgb.adaptation = Adaptation::Rgb;
    expect_cm(&mut pipe, "rgb", &rgb, &rgba, w, h);

    for (name, version) in [("v1", Version::V1), ("v2", Version::V2)] {
        let mut params = cm_varied();
        params.version = version;
        expect_cm(&mut pipe, name, &params, &rgba, w, h);
    }

    let mut open = cm_varied();
    open.clip = false;
    expect_cm(&mut pipe, "clip off", &open, &rgba, w, h);

    let mut grey = cm_varied();
    grey.grey = [0.2, 0.5, 0.3, 0.0];
    expect_cm(&mut pipe, "grey", &grey, &rgba, w, h);

    let mut flat = cm_varied();
    flat.gamut = 0.0;
    expect_cm(&mut pipe, "gamut 0", &flat, &rgba, w, h);

    let mut compressed = cm_varied();
    compressed.gamut = 2.5;
    expect_cm(&mut pipe, "gamut 2.5", &compressed, &rgba, w, h);

    let ctx = CommitContext::synthetic();
    let profiles = rec2020_profiles();
    let mut full = cm_varied();
    full.adaptation = Adaptation::FullBradford;
    assert!(pipe.eval_channelmixerrgb(&rgba, w, h, &full, &ctx, &profiles).is_err());
    let mut last = cm_varied();
    last.adaptation = Adaptation::Last;
    assert!(pipe.eval_channelmixerrgb(&rgba, w, h, &last, &ctx, &profiles).is_err());
}

fn tone_frame(w: u32, h: u32) -> Vec<f32> {
    let mut rgba = vec![0.0f32; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let u = (x as f32 + 0.5) / w as f32;
            let v = (y as f32 + 0.5) / h as f32;
            rgba[i] = 0.002 + 0.9 * u * u;
            rgba[i + 1] = 0.004 + 0.5 * v;
            rgba[i + 2] = 0.01 + 0.3 * (1.0 - u) * v;
            rgba[i + 3] = 0.8;
            if (x + 2 * y) % 9 == 0 {
                rgba[i] = 0.0;
                rgba[i + 1] = 0.0;
                rgba[i + 2] = 0.0;
            }
        }
    }
    rgba
}

fn tone_gains(params: &mut TeParams) {
    params.shadows = 0.4;
    params.midtones = -0.2;
    params.highlights = 0.15;
}

fn tone_ref(params: &TeParams, rgba: &[f32], w: u32, h: u32, scale: f32) -> Vec<f32> {
    let mut data = te_commit(params);
    let roi = Roi::new(0, 0, w as i64, h as i64, scale);
    modify_roi_in(&mut data, (w as i64, h as i64), &roi);
    let mut out = vec![0.0f32; rgba.len()];
    te_process(&data, rgba, &mut out, &roi).expect("toneequal cpu");
    out
}

fn expect_tone_bits(pipe: &mut GpuPipe, label: &str, params: &TeParams, rgba: &[f32], w: u32, h: u32) {
    let cpu = tone_ref(params, rgba, w, h, 1.0);
    let gpu = pipe.eval_toneequal(rgba, w, h, params, 1.0).expect(label);
    let (mx, p999) = abs_stats(&gpu, &cpu);
    let bits = gpu.iter().zip(&cpu).all(|(a, b)| a.to_bits() == b.to_bits());
    eprintln!("toneequal {label} max abs {mx:e} p99.9 {p999:e} bit-exact {bits}");
    assert_same_bits(&format!("toneequal {label}"), &gpu, &cpu);
}

#[test]
fn toneequal_lut_apply_matches_the_port() {
    let mut pipe = pipe();
    let rgba = tone_frame(24, 16);
    let (w, h) = (24, 16);
    for (name, which) in [
        ("norm2", method::NORM_2),
        ("mean", method::MEAN),
        ("lightness", method::LIGHTNESS),
        ("value", method::VALUE),
        ("norm1", method::NORM_1),
        ("norm power", method::NORM_POWER),
        ("geomean", method::GEOMEAN),
    ] {
        let mut params = TeParams::default();
        params.details = details::NONE;
        params.method = which;
        tone_gains(&mut params);
        expect_tone_bits(&mut pipe, name, &params, &rgba, w, h);
    }
}

/// Guided and EIGF divide `a` with the CPU's rcpps reciprocal. Measured
/// 2026-12-15 on the RTX 4090, 64×48, blending 40, two iterations: worst guided
/// (the geomean blend) 1.6868114e-5, worst EIGF 1.4483929e-5. The margin is
/// about 3e-6. The LUT apply itself is the bit-exact test above.
const TONE_GUIDED_MAX_ABS: f32 = 1.686_811_4e-5;
const TONE_GUIDED_MARGIN: f32 = 3.0e-6;
const TONE_EIGF_MAX_ABS: f32 = 1.448_392_9e-5;
const TONE_EIGF_MARGIN: f32 = 3.0e-6;

#[test]
fn toneequal_filters_stay_inside_the_measured_ceiling() {
    let mut pipe = pipe();
    let rgba = tone_frame(64, 48);
    let (w, h) = (64, 48);
    let mut cases = Vec::new();
    let mut guided = TeParams::default();
    guided.details = details::GUIDED;
    guided.blending = 40.0;
    guided.iterations = 2;
    tone_gains(&mut guided);
    cases.push(("guided", guided, TONE_GUIDED_MAX_ABS + TONE_GUIDED_MARGIN));
    let mut avg = guided;
    avg.details = details::AVG_GUIDED;
    cases.push(("avg guided", avg, TONE_GUIDED_MAX_ABS + TONE_GUIDED_MARGIN));
    let mut quant = guided;
    quant.details = details::GUIDED;
    quant.iterations = 1;
    quant.quantization = 1.0;
    cases.push(("guided quant", quant, TONE_GUIDED_MAX_ABS + TONE_GUIDED_MARGIN));
    let mut eigf = TeParams::default();
    eigf.details = details::EIGF;
    eigf.blending = 40.0;
    eigf.iterations = 2;
    tone_gains(&mut eigf);
    cases.push(("eigf", eigf, TONE_EIGF_MAX_ABS + TONE_EIGF_MARGIN));
    let mut avg_eigf = eigf;
    avg_eigf.details = details::AVG_EIGF;
    cases.push(("avg eigf", avg_eigf, TONE_EIGF_MAX_ABS + TONE_EIGF_MARGIN));
    eigf.quantization = 1.0;
    cases.push(("eigf quant", eigf, TONE_EIGF_MAX_ABS + TONE_EIGF_MARGIN));

    for (label, params, ceiling) in cases {
        let cpu = tone_ref(&params, &rgba, w, h, 1.0);
        let gpu = pipe.eval_toneequal(&rgba, w, h, &params, 1.0).expect(label);
        let (mx, p999) = abs_stats(&gpu, &cpu);
        eprintln!("toneequal {label} max abs {mx:e} p99.9 {p999:e} ceiling {ceiling:e}");
        assert!(mx <= ceiling, "toneequal {label} max abs {mx:e} > measured ceiling {ceiling:e}");
        assert!(p999 <= ceiling, "toneequal {label} p99.9 {p999:e} > measured ceiling {ceiling:e}");
    }
}

#[test]
fn toneequal_and_channelmixerrgb_join_the_pipe() {
    use lx_op_colorin::{commit, CommitRequest, MatrixSource, Normalize, ProfileKind};

    let mut owned = GpuPipe::new().unwrap();
    let rgba = tone_frame(32, 24);
    owned.upload_rgba(&rgba, 32, 24).unwrap();
    owned.set_exposure(&ExposureData::from_committed(0.0, 0.0, 50.0, -4.0, false)).unwrap();
    owned.run().unwrap();
    let exposure = owned.read_exposure().unwrap();
    assert_same_bits("untouched toneequal and channelmixerrgb", &owned.read_basecurve().unwrap(), &exposure);
    let mut tone = TeParams::default();
    tone.details = details::NONE;
    tone_gains(&mut tone);
    owned.set_toneequal(&tone, 1.0).unwrap();
    let cm = cm_varied();
    let ctx = CommitContext::synthetic();
    let profiles = rec2020_profiles();
    let colorin = commit(&CommitRequest {
        source: MatrixSource::Builtin(ProfileKind::LinRec2020),
        work: ProfileKind::LinRec2020,
        normalize: Normalize::Off,
        blue_mapping: false,
        matrix_correction_supported: true,
    });
    let correction = [1.1, 0.9, 1.3, 1.0];
    owned.set_colorin(&colorin, correction, None).unwrap();
    owned.set_channelmixerrgb(&cm, &ctx, &profiles).unwrap();
    let first = owned.run().unwrap();
    assert!(first.stages.contains(&Stage::ToneEqual));
    assert!(first.stages.contains(&Stage::ChannelMixerRgb));
    assert!(Stage::ToneEqual < Stage::ColorIn && Stage::ColorIn < Stage::ChannelMixerRgb);
    let again = owned.run().unwrap();
    assert!(again.stages.is_empty(), "unchanged toneequal and channelmixerrgb must not dispatch");
    tone.midtones = 0.3;
    owned.set_toneequal(&tone, 1.0).unwrap();
    let edited = owned.run().unwrap();
    assert_eq!(edited.stages.first(), Some(&Stage::ToneEqual));
    let tone_pixels = tone_ref(&tone, &exposure, 32, 24, 1.0);
    let mut working = vec![0.0; rgba.len()];
    assert!(colorin.process(&tone_pixels, &mut working, correction));
    let mut expected = vec![0.0; rgba.len()];
    cm_process(&cm_commit(&cm, &ctx), &ctx, &profiles, &working, &mut expected).unwrap();
    assert_same_bits("toneequal edit through colorin and channelmixerrgb", &owned.read_basecurve().unwrap(), &expected);
}

fn cpu_display(rgba: &[f32]) -> Vec<u8> {
    let mut out = vec![0u8; (rgba.len() / 4) * 4];
    encode_rgba8(rgba, &EncodeLut::new(), &mut out);
    out
}
