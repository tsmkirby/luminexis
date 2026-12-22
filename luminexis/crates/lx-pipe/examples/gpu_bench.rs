//! One cached GPU frame of the nine-stage pipe, at Fit 1600 and full resolution,
//! then the same frame after an exposure slider and a sigmoid slider.
//!
//! The working image is the bridge tap `pre:exposure` with exposure disabled:
//! linear Rec.2020 after colorin and channelmixerrgb, before exposure.
//! Headless wgpu. Originals are not opened; these are the bench copies.

use lx_core::ImageF32;
use lx_dtbridge::{Engine, RenderSize};
use lx_op_colorequal::{Params as CeParams, WORK_REC2020};
use lx_op_exposure::{process as exposure_process, Data as ExposureData};
use lx_op_sigmoid::{commit_params, process as sigmoid_process, Params as SigmoidParams};
use lx_pipe::gpu::{GpuPipe, RunReport, Stage, XTransMode};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn corpus_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/corpus")
        .join(name)
}

mod highlights_timing;
mod lab_timing;
mod lens_raw;
mod xtrans_raw;

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    if let Some(index) = args.iter().position(|arg| arg == "--lens") {
        if let Some(case) = args.get(index + 1) {
            lens_raw::benchmark(case.to_str().expect("lens benchmark name"));
        } else {
            for case in lens_raw::CASES {
                lens_raw::benchmark(case);
            }
        }
        return;
    }
    if args.iter().any(|arg| arg == "--soft-proof") {
        lab_timing::soft_proof();
        return;
    }
    if args.iter().any(|arg| arg == "--shadhi-gaussian") {
        lab_timing::shadhi(lx_op_shadhi::GAUSSIAN);
        return;
    }
    if args.iter().any(|arg| arg == "--shadhi-bilateral") {
        lab_timing::shadhi(lx_op_shadhi::BILATERAL);
        return;
    }
    if args.iter().any(|arg| arg == "--local-laplacian") {
        lab_timing::local_contrast(false);
        return;
    }
    if args.iter().any(|arg| arg == "--local-bilateral") {
        lab_timing::local_contrast(true);
        return;
    }
    if let Some(index) = args.iter().position(|arg| arg == "--xtrans") {
        let raw = args.get(index + 1).cloned().unwrap_or_else(|| xtrans_raw::XT5.into());
        let (input, width, height, cfa) = xtrans_raw::decode(std::path::Path::new(&raw));
        let mut pipe = GpuPipe::new().expect("headless wgpu device");
        println!("{} {width}x{height} {}", raw.to_string_lossy(), pipe.adapter_line());
        for mode in XTransMode::ALL {
            pipe.bench_xtrans(&input, width, height, &cfa, mode, 1).unwrap();
            let start = Instant::now();
            let mut times = pipe.bench_xtrans(&input, width, height, &cfa, mode, 5).unwrap();
            let average_wall = start.elapsed() / times.len() as u32;
            times.sort_unstable();
            println!("{mode:?} GPU p50 {:.3} ms, wall mean {:.3} ms (n={})",
                ms(times[times.len() / 2]), ms(average_wall), times.len());
        }
        return;
    }
    // Standalone raw-mosaic timing avoids the darktable bridge and requires
    // explicit opt-in after the small parity and submission safety gates.
    if std::env::args().any(|arg| arg == "--highlights") {
        highlights_timing::run();
        return;
    }
    let runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
    let scratch = std::env::temp_dir().join("lx-pipe-p414-bench");
    let config = scratch.join("config");
    let cache = scratch.join("cache");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&cache).unwrap();
    let engine = Engine::start(&runtime, &config, &cache).unwrap();
    let mut pipe = GpuPipe::new().unwrap();
    // One full frame fits. A second copy, or idle readback scratch on top of it, does not.
    pipe.set_memory_budget(8_000_000_000);
    // The suffix leaves these as copies until a setter turns them on. This bench
    // times the real twins, so install the module defaults before the first run.
    engage_defaults(&mut pipe);
    println!("adapter {}", pipe.adapter_line());

    let corpus = [
        ("d750", corpus_file("d750.nef")),
        ("z6_2", corpus_file("z62.nef")),
        ("leica_m10", corpus_file("leica.dng")),
        ("canon_r6", corpus_file("canon.cr3")),
        (
            "sony_a7r5",
            PathBuf::from(
                r"C:\Dev\LUMINEXIS_data\corpus\sony\Sony_-_ILCE-7RM5_-_14bit_14bit_compressed_(3_2).ARW",
            ),
        ),
    ];
    for (name, path) in &corpus {
        let id = engine.load(path.as_path()).unwrap();
        if *name == "d750" {
            println!("history:\n{}", engine.history(id).unwrap());
        }
        engine.set_enabled(id, "exposure", false).unwrap();
        for (label, size) in [("fit1600", RenderSize::Fit(1600, 1600)), ("full", RenderSize::Full)] {
            let t = Instant::now();
            let image = engine.render_until(id, "pre:exposure", size).unwrap();
            let tap_ms = ms(t.elapsed());
            let before = pipe.uploads();
            let t = Instant::now();
            pipe.upload_image(&image).unwrap();
            let upload_ms = ms(t.elapsed());
            pipe.reset_memory_peak();
            pipe.set_exposure(&exposure(0.50)).unwrap();
            pipe.set_sigmoid(&sigmoid(1.5));
            let warm = pipe.run().unwrap();
            assert_eq!(warm.stages, Stage::ALL.to_vec(), "{name} {label} warmup");
            let warmup_ms = ms(warm.wall);
            let exposure_runs = time_exposure(&mut pipe);
            let sigmoid_runs = time_sigmoid(&mut pipe);
            let colour_runs = time_colorequal(&mut pipe);
            assert_eq!(pipe.uploads(), before + 1, "{name} {label} re-uploaded");
            println!(
                "{name} {label} {w}x{h} tap {tap_ms:.1} ms  upload {upload_ms:.2} ms",
                w = image.w,
                h = image.h
            );
            print_runs("  exposure slider (full chain from exposure)", &exposure_runs);
            print_runs("  sigmoid slider  (sigmoid+agx+display)", &sigmoid_runs);
            print_runs("  colour touch (colorequal through display)", &colour_runs);
            println!(
                "  first frame wall {warmup_ms:.3} ms (not in the p50)"
            );
            // After the timed runs: exposure is at +0.75 EV, sigmoid contrast is 2.5.
            // Readback is not part of the frame time.
            let exp_err = max_abs_exposure(&mut pipe, &image, 0.75);
            let sig_err = max_abs_sigmoid(&mut pipe, &image, 0.75, 2.5);
            let profile = &lx_op_filmicrgb::color::LIN_REC2020;
            for reconstruction in [0,1] {
                let filmic=lx_op_filmicrgb::commit_params(&lx_op_filmicrgb::Params {
                    enable_highlight_reconstruction:reconstruction,reconstruct_threshold:-3.0,
                    ..lx_op_filmicrgb::Params::default()
                });
                pipe.set_filmic(&filmic,Some(profile),Some(profile)).unwrap();
                pipe.run().unwrap();
                let mut filmic_ms=Vec::new();
                for _ in 0..5 {
                    pipe.set_filmic(&filmic,Some(profile),Some(profile)).unwrap();
                    let report=pipe.run().unwrap();
                    filmic_ms.push(ms(report.stage_gpu.iter().find(|(s,_)|*s==Stage::Filmic).unwrap().1));
                }
                filmic_ms.sort_by(f64::total_cmp);
                println!("  filmic recon={reconstruction} p50 {:.3} ms",filmic_ms[2]);
            }
            pipe.disable_filmic();
            let mut base = lx_op_basecurve::Params::default();
            // Match the nonidentity neutral preset in P4-66-dt-timing.md.
            base.basecurve_nodes[0] = 6;
            for (node, (x,y)) in base.basecurve[0].iter_mut().zip([
                (0.0,0.0),(0.005,0.0025),(0.15,0.3),(0.4,0.7),(0.75,0.95),(1.0,1.0),
            ]) { *node = lx_op_basecurve::Node { x,y }; }
            base.exposure_fusion = 2;
            base.exposure_stops = 1.0;
            let mut base_ms = Vec::new();
            for run in 0..6 {
                base.exposure_bias = f32::from_bits(1.0f32.to_bits() - (run%2));
                pipe.set_basecurve(&base).unwrap();
                let report = pipe.run().unwrap();
                let elapsed = ms(report.stage_gpu.iter().find(|(s,_)| *s == Stage::BaseCurve).unwrap().1);
                if run != 0 { base_ms.push(elapsed); }
            }
            base_ms.sort_by(f64::total_cmp);
            println!("  basecurve fusion=2 p50 {:.3} ms",base_ms[2]);
            pipe.set_basecurve(&lx_op_basecurve::Params::default()).unwrap();
            for details in [lx_op_toneequal::details::EIGF, lx_op_toneequal::details::GUIDED, lx_op_toneequal::details::AVG_GUIDED] {
                let mut tone = lx_op_toneequal::Params { details, deep_blacks: 1.0, blacks: 1.0, shadows: 1.0, ..Default::default() };
                let mut tone_ms = Vec::new();
                for run in 0..6 {
                    tone.shadows = f32::from_bits(1.0f32.to_bits() - (run % 2));
                    pipe.set_toneequal(&tone, 1.0).unwrap();
                    let report = pipe.run().unwrap();
                    let elapsed = ms(report.stage_gpu.iter().find(|(s,_)| *s == Stage::ToneEqual).unwrap().1);
                    if run != 0 { tone_ms.push(elapsed); }
                }
                tone_ms.sort_by(f64::total_cmp);
                println!("  toneequal details={details} p50 {:.3} ms", tone_ms[2]);
            }
            pipe.disable_toneequal();
            pipe.run().unwrap();
            if label == "full" && matches!(*name, "leica_m10" | "sony_a7r5") { bench_p471(&mut pipe, &image); }
            let peak = pipe.memory();
            pipe.reclaim_idle();
            let steady = pipe.memory();
            println!(
                "  gpu memory image {:.1} MB  auxiliary {:.2} MB  steady {:.1} MB  resident {:.1} MB  peak {:.1} MB  budget {:.1} MB  allocator {}",
                steady.image_bytes as f64 / 1.0e6,
                steady.auxiliary_bytes as f64 / 1.0e6,
                steady.steady_bytes as f64 / 1.0e6,
                steady.pool_bytes as f64 / 1.0e6,
                peak.peak_pool_bytes as f64 / 1.0e6,
                steady.budget_bytes as f64 / 1.0e6,
                steady.allocator_bytes.map(|b| format!("{:.1} MB", b as f64 / 1.0e6)).unwrap_or_else(|| "n/a".into())
            );
            println!(
                "  untimed max abs  exposure {exp_err:.3e}  sigmoid {sig_err:.3e}"
            );
        }
    }
    println!("bench done");
}

fn max_abs_exposure(pipe: &mut GpuPipe, image: &ImageF32, ev: f32) -> f32 {
    let data = exposure(ev);
    let gpu = pipe.read_exposure().unwrap();
    let mut cpu = vec![0.0; gpu.len()];
    exposure_process(&data, &image.data, (image.w * image.h) as usize, 4, &mut cpu);
    max_abs(&cpu, &gpu)
}

fn max_abs_sigmoid(pipe: &mut GpuPipe, image: &ImageF32, ev: f32, contrast: f32) -> f32 {
    // The graph sigmoid reads the exposure output, not the working image.
    let exp = exposure(ev);
    let pixels = (image.w * image.h) as usize;
    let mut mid = vec![0.0; image.data.len()];
    exposure_process(&exp, &image.data, pixels, 4, &mut mid);
    let data = sigmoid(contrast);
    let mut cpu = vec![0.0; mid.len()];
    sigmoid_process(&data, &mid, pixels, &mut cpu);
    let gpu = pipe.eval_sigmoid(&mid, image.w, image.h, &data).unwrap();
    max_abs(&cpu, &gpu)
}

fn max_abs(cpu: &[f32], gpu: &[f32]) -> f32 {
    cpu.iter().zip(gpu).fold(0.0_f32, |max, (a, b)| max.max((a - b).abs()))
}

fn time_exposure(pipe: &mut GpuPipe) -> Vec<RunReport> {
    let mut out = Vec::new();
    for ev in [0.55_f32, 0.60, 0.65, 0.70, 0.75] {
        pipe.set_exposure(&exposure(ev)).unwrap();
        let report = pipe.run().unwrap();
        assert_eq!(
            report.stages,
            Stage::ALL.into_iter().filter(|stage| *stage >= Stage::Exposure).collect::<Vec<_>>()
        );
        out.push(report);
    }
    out
}

fn time_colorequal(pipe: &mut GpuPipe) -> Vec<RunReport> {
    let mut out = Vec::new();
    for sat in [1.05_f32, 1.10, 1.15, 1.20, 1.25] {
        pipe.set_colorequal(&colorequal(sat), &WORK_REC2020, 1.0);
        let report = pipe.run().unwrap();
        assert_eq!(
            report.stages,
            vec![
                Stage::ColorEqual,
                Stage::ColorBalanceRgb,
                Stage::RgbCurve,
                Stage::BaseCurve,
                Stage::Sigmoid,
                Stage::Agx,
                Stage::Filmic,
                Stage::Grade,
                Stage::Display,
            ]
        );
        out.push(report);
    }
    out
}

fn colorequal(sat0: f32) -> CeParams {
    let mut saturation = [1.0_f32; 8];
    saturation[0] = sat0;
    CeParams {
        threshold: 0.1,
        smoothing_hue: 1.0,
        contrast: 0.0,
        white_level: 1.0,
        chroma_size: 1.5,
        param_size: 1.0,
        use_filter: 1,
        saturation,
        hue: [0.0; 8],
        brightness: [1.0; 8],
        hue_shift: 0.0,
    }
}

fn time_sigmoid(pipe: &mut GpuPipe) -> Vec<RunReport> {
    let mut out = Vec::new();
    for contrast in [1.7_f32, 1.9, 2.1, 2.3, 2.5] {
        pipe.set_sigmoid(&sigmoid(contrast));
        let report = pipe.run().unwrap();
        assert_eq!(report.stages, vec![Stage::Sigmoid, Stage::Agx, Stage::Filmic, Stage::Grade, Stage::Display]);
        out.push(report);
    }
    out
}

fn print_runs(label: &str, runs: &[RunReport]) {
    let mut wall: Vec<Duration> = runs.iter().map(|r| r.wall).collect();
    let (p50, min) = rank(&mut wall);
    let gpu = p50_gpu(runs);
    println!("{label}  wall p50/min {p50:.3}/{min:.3} ms  gpu p50/min {gpu}");
    if runs.first().is_some_and(|run| run.stages.contains(&Stage::Exposure)) {
        println!("    highlights off (outside this pre:exposure GPU suffix)");
    }
    let stages: Vec<Stage> = runs.first().map(|r| r.stages.clone()).unwrap_or_default();
    for stage in stages {
        let mut samples = Vec::new();
        for run in runs {
            if let Some(time) = run.stage_gpu.iter().find(|(s, _)| *s == stage).map(|(_, d)| *d) {
                samples.push(time);
            }
        }
        if samples.is_empty() {
            continue;
        }
        // A timestamp-floor no-op is not a stage timing. The suffix runs below
        // intentionally leave these stages disabled; don't turn the timestamp
        // query's ~1 us floor into a plausible-looking GPU measurement.
        if samples.iter().all(|time| time.as_nanos() <= 1_500) {
            println!("    {} off", stage.name());
            continue;
        }
        let (p50, min) = rank(&mut samples);
        println!("    {} gpu p50/min {p50:.3}/{min:.3} ms", stage.name());
    }
}

fn p50_gpu(runs: &[RunReport]) -> String {
    let mut samples: Vec<Duration> = runs.iter().filter_map(|r| r.gpu_total).collect();
    if samples.is_empty() {
        return "n/a".into();
    }
    let (p50, min) = rank(&mut samples);
    format!("{p50:.3}/{min:.3} ms")
}

/// Nearest-rank p50 and the minimum. `n` is 5, so p50 is the middle sample.
fn rank(samples: &mut [Duration]) -> (f64, f64) {
    samples.sort();
    let n = samples.len();
    let index = ((0.5 * n as f64).ceil() as usize).saturating_sub(1).min(n - 1);
    (ms(samples[index]), ms(samples[0]))
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1.0e3
}

fn engage_defaults(pipe: &mut GpuPipe) {
    let cbr = lx_op_colorbalancergb::WorkProfile::linear_rec2020();
    let rgb = lx_op_rgbcurve::WorkProfile::default();
    pipe.set_sharpen(&lx_op_sharpen::Params::default(), 1.0, 1.0);
    pipe.set_colorbalance(&lx_op_colorbalancergb::Params::default(), &cbr);
    pipe.set_rgbcurve(&lx_op_rgbcurve::Params::default(), &rgb);
    pipe.set_basecurve(&lx_op_basecurve::Params::default()).unwrap();
    pipe.set_agx(&lx_op_agx::Params::default(), &lx_op_agx::WORK_REC2020);
    pipe.set_colorequal(&colorequal(1.0), &WORK_REC2020, 1.0);
}

fn exposure(ev: f32) -> ExposureData {
    ExposureData::from_committed(0.0, ev, 50.0, -4.0, false)
}

fn sigmoid(contrast: f32) -> lx_op_sigmoid::Data {
    commit_params(&SigmoidParams { middle_grey_contrast: contrast, ..SigmoidParams::default() })
}

// P4-71 timestamps exclude uploads and readback. RCD uses a deterministic
// CFA field at the same resolution; the actual RAW gate is geometry_twin.rs.
fn bench_p471(pipe: &mut GpuPipe, image: &ImageF32) {
    use lx_op_finalscale::{Interpolator,Roi};
    let (w,h)=(image.w,image.h);
    let time=|pipe: &mut GpuPipe, label:&str, f:&mut dyn FnMut(&mut GpuPipe)| {
        let mut samples=Vec::new();
        for run in 0..4 {
            f(pipe);
            if run!=0 { samples.push(ms(pipe.last_twin_time())); }
        }
        samples.sort_by(f64::total_cmp);
        println!("  {label} p50 {:.3} ms",samples[1]);
        pipe.reclaim_idle();
    };
    time(pipe,"flip o5",&mut |p| { p.eval_flip(&image.data,w,h,4,5).unwrap(); });
    let ri=lx_op_crop::Roi::new(0,0,w as i32,h as i32);
    let ro=lx_op_crop::Roi::new(0,0,(w*3/4) as i32,(h*3/4) as i32);
    time(pipe,"crop .75 axes",&mut |p| { p.eval_crop(&image.data,ri,ro,4).unwrap(); });
    let report_resident = |label: &str, samples: Vec<std::time::Duration>| {
        let mut ms_samples: Vec<_> = samples.into_iter().skip(1).map(ms).collect();
        ms_samples.sort_by(f64::total_cmp);
        println!("  {label} p50 {:.3} ms", ms_samples[ms_samples.len()/2]);
    };
    report_resident("gamma", pipe.bench_gamma(&image.data,w,h,6).unwrap());
    pipe.reclaim_idle();
    let ri=Roi::new(0,0,w as i32,h as i32,1.0);
    let ro=Roi::new(0,0,(w/2) as i32,(h/2) as i32,0.5);
    for k in Interpolator::ALL {
        report_resident(&format!("finalscale {}",k.name()),pipe.bench_finalscale(&image.data,ri,ro,k,6).unwrap());
        pipe.reclaim_idle();
    }
    let scale = 2048.0/w as f32;
    let ro = Roi::new(0,0,2048,(h as f32*scale) as i32,scale);
    for k in Interpolator::ALL {
        report_resident(&format!("finalscale {} 2048px",k.name()),pipe.bench_finalscale(&image.data,ri,ro,k,6).unwrap());
        pipe.reclaim_idle();
    }
    let mosaic:Vec<f32>=(0..u64::from(w)*u64::from(h)).map(|i|((i*2654435761)%10007) as f32/10007.0).collect();
    time(pipe,"demosaic RCD",&mut |p| { p.eval_rcd(&mosaic,w,h,0x94949494,1.0).unwrap(); });
}
