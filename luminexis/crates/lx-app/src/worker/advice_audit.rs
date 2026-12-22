//! Compare a real pre-colour Fit checkpoint with the legacy verification path.
use super::*;
use lx_chroma::harmony::{Harmony, ORDER, fit_relationship, normalized_wheel};
use lx_dtbridge::{Engine, ImageId, ProcessOutcome};
use lx_pipe::gpu::{AnalysisGpu, AnalysisMixerEdit, Core};
use lx_semantic::mixer::{Band, MixerChannel, MixerId};
use std::sync::Mutex;

fn capture_before_sigmoid(
    engine: &Engine,
    id: ImageId,
    state: &SemanticState,
    worker: &mut Hybrid,
    fit: FitBounds,
) -> (Frame, ImageF32, f32) {
    assert_eq!(state.character(), RenderingCharacter::Sigmoid);
    assert!(!state.required_modules().contains(&"colorequal"));
    let capture = Arc::new(Mutex::new(None));
    let slot = capture.clone();
    engine
        .swap_process(
            "sigmoid",
            Box::new(move |args| {
                if args.channels == 4 && args.roi_in == args.roi_out && !args.input.is_empty() {
                    *slot.lock().unwrap() = Some((
                        ImageF32::new(
                            args.roi_in.width as u32,
                            args.roi_in.height as u32,
                            4,
                            args.input.to_vec(),
                        )
                        .expect("packed sigmoid input"),
                        args.roi_in.scale / args.iscale,
                    ));
                }
                ProcessOutcome::FallBackToStock
            }),
        )
        .unwrap();
    let frame = worker.render_canvas(
        engine,
        id,
        state,
        RenderReq { rev: 0, full: true },
        &EncodeLut::new(),
        fit,
    );
    engine.unswap_process("sigmoid").unwrap();
    let frame = frame.unwrap();
    let (source, roi) = capture.lock().unwrap().take().expect("sigmoid checkpoint");
    assert_eq!(frame.px, (source.w, source.h));
    (frame, source, roi)
}

#[test]
#[ignore = "explicit offscreen GPU and darktable corpus oracle"]
fn mixer_auto_corpus() {
    if crate::test_support::run_isolated() {
        return;
    }
    use crate::mixer_auto::MixerAutoRequest;

    let paths = crate::default_paths();
    let data = crate::data_dir();
    std::fs::create_dir_all(&data).unwrap();
    let scratch = tempfile::tempdir_in(&data).unwrap();
    let engine = Engine::start(paths.runtime, scratch.path().join("config"), scratch.path().join("cache")).unwrap();
    let mut worker = Hybrid::new();
    let mut gpu = AnalysisGpu::new(Core::headless().unwrap()).unwrap();
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus");
    let lut = EncodeLut::new();
    let fit = (256, 192);
    for (name, relationship) in [
        ("d750.nef", Harmony::Square),
        ("z62.nef", Harmony::Triadic),
        ("leica.dng", Harmony::Square),
        ("canon.cr3", Harmony::Complementary),
    ] {
        let original = corpus.join(name);
        let hash = lx_library::hash_file(&original).unwrap();
        let copy = scratch.path().join(name);
        std::fs::copy(&original, &copy).unwrap();
        let id = engine.load(copy).unwrap();
        let (mut applier, state) = Applier::prepare(&engine, id).unwrap();
        worker.reset_image();
        let (frame, working, roi) = capture_before_sigmoid(&engine, id, &state, &mut worker, fit);
        let input = frame.photo.grade_input(state.live_grade()).unwrap();
        let before = score(&frame, relationship);
        let request = HarmonySearch {
            rev: 0,
            relationship,
            baseline: state.clone(),
            measurement: crate::instruments::measure_harmony(&frame.pixels).unwrap(),
            pixels: frame.pixels,
            verify_baseline: false,
        };
        let render_req = RenderReq { rev: 0, full: true };
        let mut run_wheel = || harmony::solve(&request, &input, Some(&gpu), &lut, || true, |target| {
            worker.render(&engine, id, target, render_req, &lut, fit)
        }).unwrap();
        let cold = Instant::now();
        run_wheel();
        let wheel_first_ms = cold.elapsed().as_secs_f64() * 1e3;
        let start = Instant::now();
        let wheel = run_wheel();
        let wheel_ms = start.elapsed().as_secs_f64() * 1e3;
        let wheel_state = wheel.as_ref().map_or_else(|| state.clone(), |wheel| wheel.at_amount(&state, 200));
        let wheel_fit = score(&worker.render(&engine, id, &wheel_state, render_req, &lut, fit).unwrap(), relationship);
        let sigmoid = hybrid::sigmoid_data(&state);
        let run = |gpu: &mut AnalysisGpu, wheel_grade| MixerAutoRequest { baseline: &state, relationship: Some(relationship), wheel_grade }
            .solve_sigmoid(gpu, &working, AnalysisGpu::default_mixer_params(), roi, &sigmoid, 256, false)
            .unwrap().unwrap();

        // Warm the kernels before measuring the interactive recompute path.
        let first = run(&mut gpu, None);
        let start = Instant::now();
        let mixer = run(&mut gpu, None);
        let mixer_ms = start.elapsed().as_secs_f64() * 1e3;
        assert_eq!(first.fit, mixer.fit);
        let start = Instant::now();
        let both = run(&mut gpu, Some(wheel_state.live_grade()));
        let both_ms = start.elapsed().as_secs_f64() * 1e3;
        assert_eq!(both.fit, run(&mut gpu, Some(wheel_state.live_grade())).fit);
        assert_eq!(mixer.fit.rotation, both.fit.rotation);
        assert_eq!(mixer.fit.ideal_fit, both.fit.ideal_fit);
        assert_eq!(mixer.fit.reference_fit, both.fit.reference_fit);
        for result in [&mixer, &both] {
            let mut previous = result.fit.protected_fit;
            for step in result.fit.upper_steps() {
                assert!(step.fit > previous);
                previous = step.fit;
            }
            assert_eq!(previous, result.fit.reachable_fit);
        }
        let mut actual = |target: &SemanticState| {
            applier.apply(&engine, id, target).unwrap();
            score(&worker.render(&engine, id, target, render_req, &lut, fit).unwrap(), relationship)
        };
        let mixer_fit = actual(&mixer.state_at(mixer.fit.best_amount));
        let combined_fit = actual(&both.state_at(both.fit.best_amount));
        assert!(mixer_fit > before, "{name}: {mixer_fit} <= {before}");
        assert!(combined_fit > wheel_fit.max(mixer_fit), "{name}: {combined_fit} <= max({wheel_fit}, {mixer_fit})");
        use std::hash::{Hash, Hasher};
        let mut fingerprint = std::hash::DefaultHasher::new();
        for solution in [&mixer.fit, &both.fit] {
            [solution.rotation, solution.ideal_fit, solution.reference_fit, solution.current_fit,
                solution.protected_fit, solution.reachable_fit].map(f64::to_bits).hash(&mut fingerprint);
            for amount in 0..=200 {
                solution.bands(amount).map(|channel| channel.map(f64::to_bits)).hash(&mut fingerprint);
                solution.verified_fit(amount).map(f64::to_bits).hash(&mut fingerprint);
            }
        }
        let fingerprint = fingerprint.finish();
        eprintln!(
            "P530 {name} {relationship:?} base={before:.5} wheel={wheel_fit:.5} mixer={mixer_fit:.5} both={combined_fit:.5} replay_base={:.5} replay_wheel={:.5} replay_mixer={:.5} replay_both={:.5} protected={:.5}/{:.5} upper={}/{} wheel_ms={wheel_ms:.2} mixer_ms={mixer_ms:.2} both_ms={both_ms:.2} wheel_first_ms={wheel_first_ms:.2} bits={fingerprint:016x}",
            mixer.fit.current_fit, both.fit.current_fit, mixer.fit.reachable_fit, both.fit.reachable_fit,
            mixer.fit.protected_fit, both.fit.protected_fit, mixer.fit.upper_steps().len(), both.fit.upper_steps().len()
        );
        assert_eq!(lx_library::hash_file(&original).unwrap(), hash);
    }
}

fn edit_for(state: &SemanticState) -> (Option<AnalysisMixerEdit>, lx_grade::GradeV1) {
    let mixer = state.required_modules().contains(&"colorequal").then(|| {
        let native =
            |channel| Band::ALL.map(|band| state.mixer_native(MixerId::new(band, channel)) as f32);
        AnalysisMixerEdit {
            saturation: native(MixerChannel::Sat),
            hue: native(MixerChannel::Hue),
        }
    });
    (mixer, state.live_grade())
}

fn score(frame: &Frame, relationship: Harmony) -> f64 {
    let report = crate::instruments::measure_harmony(&frame.pixels).unwrap();
    fit_relationship(&normalized_wheel(&report.raw), relationship).score
}

fn scores(frame: &Frame) -> [f64; 6] {
    let report = crate::instruments::measure_harmony(&frame.pixels).unwrap();
    ORDER.map(|relationship| report.report.fit(relationship).unwrap().score)
}

fn ranking(scores: &[f64]) -> Vec<usize> {
    let mut order: Vec<_> = (0..scores.len()).collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    order
}

fn best_amount(scores: &[f64]) -> Option<usize> {
    // Match the app's strict replacement rule and order of measurement.
    [100, 150, 200, 50, 125, 175, 75, 25, 0]
        .into_iter()
        .filter_map(|amount| scores.get(amount / 25).map(|&score| (amount, score)))
        .reduce(|a, b| if b.1 > a.1 { b } else { a })
        .map(|(amount, _)| amount)
}

fn reference_box(source: &ImageF32, (w, h): (u32, u32)) -> ImageF32 {
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let top = y * source.h;
        let bottom = top + source.h;
        for x in 0..w {
            let left = x * source.w;
            let right = left + source.w;
            let mut total = [0.0; 4];
            for sy in top / h..=(bottom - 1) / h {
                let wy = bottom.min((sy + 1) * h) - top.max(sy * h);
                for sx in left / w..=(right - 1) / w {
                    let wx = right.min((sx + 1) * w) - left.max(sx * w);
                    let i = ((sy * source.w + sx) * 4) as usize;
                    for (sum, value) in total.iter_mut().zip(&source.data[i..i + 4]) {
                        *sum += value * (wx * wy) as f32;
                    }
                }
            }
            data.extend(total.map(|v| v / (source.w * source.h) as f32));
        }
    }
    ImageF32 {
        w,
        h,
        channels: 4,
        data,
    }
}

/// Independent small-image oracle for the protection checks, including masks
/// and patch medians. The batched GPU evaluator reads back statistics.
fn reference_small_frame(
    source: &ImageF32,
    state: &SemanticState,
    roi: f32,
    lut: &EncodeLut,
) -> Frame {
    let (mixer, grade) = edit_for(state);
    let mut adjusted = Vec::new();
    let input = if let Some(mixer) = mixer {
        use lx_op_colorequal::{WORK_REC2020, commit_params, process};
        let params = lx_op_colorequal::Params {
            saturation: mixer.saturation,
            hue: mixer.hue,
            ..AnalysisGpu::default_mixer_params()
        };
        let profile = Some(&WORK_REC2020);
        adjusted.resize(source.data.len(), 0.0);
        assert!(process(
            &commit_params(&params, profile),
            profile,
            &source.data,
            &mut adjusted,
            source.w as i32,
            source.h as i32,
            roi,
            false
        ));
        &adjusted
    } else {
        &source.data
    };
    let mut data = vec![0.0; source.data.len()];
    let sigmoid = hybrid::sigmoid_data(state);
    lx_op_sigmoid::process(&sigmoid, input, (source.w * source.h) as usize, &mut data);
    if !grade.is_identity() {
        let mapped = data;
        data = vec![0.0; mapped.len()];
        lx_grade::process(&mapped, &mut data, &grade);
    }
    let image = ImageF32 {
        w: source.w,
        h: source.h,
        channels: 4,
        data,
    };
    let encoded = encode_frame(&image, lut);
    Frame {
        rev: 0,
        full: true,
        px: (image.w, image.h),
        pixels: encoded.pixels,
        texture: None,
        render_ms: 0.0,
        hash: encoded.hash,
        photo: Arc::new(PhotoFrame::bridge(image)),
        info: FrameInfo::default(),
    }
}

#[test]
#[ignore = "explicit RTX corpus sizing audit; run the tiny GPU gates first"]
fn advice_analysis_corpus_sizes() {
    if crate::test_support::run_isolated() {
        return;
    }
    let paths = crate::default_paths();
    let data = crate::data_dir();
    std::fs::create_dir_all(&data).unwrap();
    let scratch = tempfile::tempdir_in(&data).unwrap();
    let engine = Engine::start(
        paths.runtime,
        scratch.path().join("config"),
        scratch.path().join("cache"),
    )
    .unwrap();
    let mut worker = Hybrid::new();
    let mut analysis = AnalysisGpu::new(Core::headless().unwrap()).unwrap();
    let corpus =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus");
    let cases = [
        ("d750.nef", Harmony::Square),
        ("z62.nef", Harmony::Square),
        ("leica.dng", Harmony::Square),
        ("canon.cr3", Harmony::Complementary),
    ];
    let lut = EncodeLut::new();
    let mut matching_sizes = Vec::from([128, 256, 384, 512]);
    for (name, relationship) in cases {
        let original = corpus.join(name);
        let hash = lx_library::hash_file(&original).unwrap();
        let copy = scratch.path().join(name);
        std::fs::copy(&original, &copy).unwrap();
        let id = engine.load(&copy).unwrap();
        let (mut applier, state) = Applier::prepare(&engine, id).unwrap();
        worker.reset_image();
        let fit = (1600, 814);
        let (frame, working, roi) = capture_before_sigmoid(&engine, id, &state, &mut worker, fit);
        let baseline = scores(&frame);
        let relation = ORDER
            .iter()
            .position(|&candidate| candidate == relationship)
            .unwrap();
        let sigmoid = hybrid::sigmoid_data(&state);
        let mut mapped = ImageF32 {
            w: working.w,
            h: working.h,
            channels: 4,
            data: vec![0.0; working.data.len()],
        };
        lx_op_sigmoid::process(
            &sigmoid,
            &working.data,
            (working.w * working.h) as usize,
            &mut mapped.data,
        );
        let replay =
            crate::instruments::measure_harmony(&encode_frame(&mapped, &lut).pixels).unwrap();
        let replay_fit = replay.report.fit(relationship).unwrap().score;
        let actual_fit = frame.photo.grade_input(state.live_grade()).unwrap();
        let fit_samples: Vec<_> = actual_fit.data.as_chunks::<4>().0.iter()
            .step_by((actual_fit.w as usize * actual_fit.h as usize / 8192).max(1))
            .copied().collect();
        let exact = analysis.fit_samples(&fit_samples).unwrap();
        let gpu_fit = analysis.measure_grades(&exact, &[state.live_grade()]).unwrap()[0].fits[relation];
        let mapped_small = analysis.downsample(&actual_fit, 128).unwrap();
        let mapped_small_fit = analysis.measure_grades(&mapped_small, &[state.live_grade()]).unwrap()[0].fits[relation];
        eprintln!("P526 {name} actual Fit {:.5} exact GPU Fit {gpu_fit:.5} mapped 128 {mapped_small_fit:.5}", baseline[relation]);
        assert!((f64::from(gpu_fit) - baseline[relation]).abs() <= 0.5);
        let request = HarmonySearch {
            rev: 0,
            relationship,
            baseline: state.clone(),
            measurement: crate::instruments::measure_harmony(&frame.pixels).unwrap(),
            pixels: frame.pixels.clone(),
            verify_baseline: false,
        };
        let mut candidates = vec![edit_for(&state)];
        let mut full_scores = vec![baseline[relation]];
        let mut ramp = harmony::GreyRamp::load(&engine, &scratch.path().join("config")).unwrap();
        let reference = ramp.render(&engine, &lut, &state).unwrap();
        let start = Instant::now();
        let winner = harmony::search(
            &request,
            || true,
            |target| {
                applier.apply(&engine, id, target)?;
                let rendered = worker.render(
                    &engine,
                    id,
                    target,
                    RenderReq { rev: 0, full: true },
                    &lut,
                    fit,
                )?;
                candidates.push(edit_for(target));
                full_scores.push(score(&rendered, relationship));
                Ok(rendered)
            },
            |target| {
                let trial = ramp.render(&engine, &lut, target)?;
                Ok(harmony::preserves_ramp(&reference, &trial))
            },
        )
        .unwrap();
        let search_ms = start.elapsed().as_secs_f64() * 1000.0;
        let mut full_amounts = Vec::new();
        let mut amount_edits = Vec::new();
        for amount in (0..=200).step_by(25).filter(|_| winner.is_some()) {
            let target = scaled_target(&state, &winner.as_ref().unwrap().target, amount);
            applier.apply(&engine, id, &target).unwrap();
            let rendered = worker
                .render(
                    &engine,
                    id,
                    &target,
                    RenderReq { rev: 0, full: true },
                    &lut,
                    fit,
                )
                .unwrap();
            full_amounts.push(score(&rendered, relationship));
            amount_edits.push(edit_for(&target));
        }
        applier.apply(&engine, id, &state).unwrap();
        let full_ms = start.elapsed().as_secs_f64() * 1000.0;
        let full_best = best_amount(&full_amounts);
        let action = winner.as_ref().map(|winner| &winner.action);
        eprintln!(
            "P523 {name} Fit={:?} {relationship:?} full_fit={:.5} replay_fit={replay_fit:.5} order={:?} action={action:?} best={full_best:?} search_ms={search_ms:.2} full_ms={full_ms:.2}",
            frame.px,
            baseline[relation],
            ranking(&full_scores)
        );
        for edge in [128, 256, 384, 512] {
            let start = Instant::now();
            let checkpoint = analysis.downsample(&working, edge).unwrap();
            let params = AnalysisGpu::default_mixer_params();
            let small_roi = roi * edge as f32 / working.w.max(working.h) as f32;
            let result = analysis
                .measure_mixer(&checkpoint, params, small_roi, &sigmoid, &candidates)
                .unwrap();
            let amounts = analysis
                .measure_mixer(&checkpoint, params, small_roi, &sigmoid, &amount_edits)
                .unwrap();
            let selected_scores = |items: &[lx_pipe::gpu::AnalysisMeasurement]| {
                items
                    .iter()
                    .map(|m| f64::from(m.fits[relation]))
                    .collect::<Vec<_>>()
            };
            let small_fit = selected_scores(&result);
            let small_amounts = selected_scores(&amounts);
            let small_best = best_amount(&small_amounts);
            let max_error = small_fit
                .iter()
                .zip(&full_scores)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f64::max);
            let order = ranking(&small_fit);
            let rank_match = order == ranking(&full_scores);
            eprintln!(
                "P523 {name} edge={edge} fit={:.5} max_trial_error={max_error:.5} order={order:?} rank_match={rank_match} best={small_best:?} gpu_ms={:.2}",
                small_fit[0],
                start.elapsed().as_secs_f64() * 1000.0
            );
            let small_source = reference_box(&working, checkpoint.dimensions());
            let small_frame = reference_small_frame(&small_source, &state, small_roi, &lut);
            let small_measurement =
                crate::instruments::measure_harmony(&small_frame.pixels).unwrap();
            let cpu_small_fit = small_measurement.report.fit(relationship).unwrap().score;
            let small_request = HarmonySearch {
                rev: 0,
                relationship,
                baseline: state.clone(),
                pixels: small_frame.pixels,
                measurement: small_measurement,
                verify_baseline: false,
            };
            let small_winner = harmony::search(
                &small_request,
                || true,
                |target| {
                    Ok(reference_small_frame(
                        &small_source,
                        target,
                        small_roi,
                        &lut,
                    ))
                },
                |target| {
                    let trial = ramp.render(&engine, &lut, target)?;
                    Ok(harmony::preserves_ramp(&reference, &trial))
                },
            )
            .unwrap();
            let same_advice = match (&winner, &small_winner) {
                (None, None) => true,
                (Some(full), Some(small)) => {
                    full.action == small.action
                        && crate::controller::same_edit(&full.target, &small.target)
                }
                _ => false,
            };
            let independent_best = small_winner.as_ref().and_then(|verified| {
                let scores: Vec<_> = (0..=200)
                    .step_by(25)
                    .map(|amount| {
                        let target = scaled_target(&state, &verified.target, amount);
                        score(
                            &reference_small_frame(&small_source, &target, small_roi, &lut),
                            relationship,
                        )
                    })
                    .collect();
                best_amount(&scores)
            });
            eprintln!(
                "P523 selection {name} edge={edge} cpu_small_fit={cpu_small_fit:.5} action={:?} same_advice={same_advice} independent_best={independent_best:?} same_best={}",
                small_winner.as_ref().map(|winner| &winner.action),
                independent_best == full_best
            );
            if !same_advice || independent_best != full_best {
                matching_sizes.retain(|&size| size != edge);
            }
            const CONFIRM_TOLERANCE: f64 = 0.05;
            for (index, (&estimate, &confirmed)) in
                small_amounts.iter().zip(&full_amounts).enumerate()
            {
                if (estimate - confirmed).abs() > CONFIRM_TOLERANCE {
                    eprintln!(
                        "P523 confirmation {name} edge={edge} amount={} estimate={estimate:.5} confirmed={confirmed:.5}",
                        index * 25
                    );
                }
            }
        }
        assert_eq!(lx_library::hash_file(&copy).unwrap(), hash);
        assert_eq!(lx_library::hash_file(&original).unwrap(), hash);
    }
    eprintln!(
        "P523 sizes matching advice and best Amount on the available corpus: {matching_sizes:?}"
    );
    if std::env::var_os("LX_REQUIRE_ADVICE_PARITY").is_some() {
        assert!(
            !matching_sizes.is_empty(),
            "full-Fit advice and best Amount must match on every photo"
        );
    }
}

fn corpus_photos(root: &std::path::Path, photos: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            corpus_photos(&path, photos);
        } else if path.extension().is_some_and(|ext| !ext.eq_ignore_ascii_case("json")) {
            photos.push(path);
        }
    }
}

#[test]
#[ignore = "full RAW corpus and explicit GPU audit"]
fn solved_advice_full_corpus() {
    if crate::test_support::run_isolated() {
        return;
    }
    use lx_chroma::solve::Screen;
    use std::path::Path;
    let paths = crate::default_paths();
    let data = crate::data_dir();
    std::fs::create_dir_all(&data).unwrap();
    let scratch = tempfile::tempdir_in(&data).unwrap();
    let engine = Engine::start(paths.runtime, scratch.path().join("config"), scratch.path().join("cache")).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work");
    let mut photos = Vec::new();
    corpus_photos(&root.join("corpus"), &mut photos);
    corpus_photos(&root.join("fullcorpus"), &mut photos);
    photos.sort();
    let mut hybrid = Hybrid::new();
    let gpu = hybrid.advice_gpu().unwrap().expect("GPU evaluator");
    let mut ramp = harmony::GreyRamp::load(&engine, &scratch.path().join("config")).unwrap();
    let lut = EncodeLut::new();
    let fit = (1600, 814);
    let q = RenderReq { rev: 0, full: true };
    let repeat_legacy = std::env::var_os("LX_SOLVED_AUDIT_REUSE_BASELINE").is_none();
    let range = |key, default| std::env::var(key).ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(default);
    let mut failed = 0;
    for (index, original) in photos.iter().enumerate()
        .skip(range("LX_SOLVED_AUDIT_SKIP", 0)).take(range("LX_SOLVED_AUDIT_TAKE", photos.len()))
    {
        let name = original.strip_prefix(&root).unwrap().display();
        let hash = lx_library::hash_file(original).unwrap();
        let copy = scratch.path().join(format!("{index}.{}", original.extension().unwrap().to_string_lossy()));
        std::fs::copy(original, &copy).unwrap();
        let result = (|| -> Result<(), String> {
            let id = engine.load(&copy).map_err(|e| e.to_string())?;
            let (mut applier, state) = Applier::prepare(&engine, id)?;
            hybrid.reset_image();
            let frame = hybrid.render_canvas(&engine, id, &state, q, &lut, fit)?;
            let started = Instant::now();
            let Some(measurement) = crate::instruments::measure_harmony(&frame.pixels) else {
                eprintln!("P526 {index} {name} no measurable colour");
                return Ok(());
            };
            let relationship = if original.file_name().is_some_and(|n| n.eq_ignore_ascii_case("canon.cr3")) {
                Harmony::Complementary
            } else {
                Harmony::Square
            };
            let request = HarmonySearch {
                rev: 0, relationship, baseline: state.clone(), measurement,
                pixels: frame.pixels, verify_baseline: false,
            };
            let source = frame.photo.grade_input(state.live_grade()).ok_or("missing mapped Fit")?;
            let solved = harmony::solve(&request, &source, Some(&gpu), &lut, || true, |target| {
                hybrid.render(&engine, id, target, q, &lut, fit)
            })?;
            let solved_ms = started.elapsed().as_secs_f64() * 1000.0;
            if let Some(solved) = &solved {
                let rgb: Vec<_> = request.pixels.as_slice().iter().map(|p| [p.r, p.g, p.b]).collect();
                let screen = Screen::skin_only(&rgb, frame.px.0 as usize, frame.px.1 as usize).unwrap();
                let pixels = solved.pixels.as_slice();
                assert!(screen.accepts_skin(pixels.len(), |i| {
                    let p = pixels[i];
                    [p.r, p.g, p.b]
                }), "{name} skin at 100%");
                let mut previous = solved.after;
                let mut previous_target = solved.target.clone();
                for amount in 101..=200 {
                    let target = solved.at_amount(&state, amount);
                    if !crate::controller::same_edit(&target, &previous_target) {
                        let confirmed = score(&hybrid.render(&engine, id, &target, q, &lut, fit)?, relationship);
                        if confirmed < previous {
                            eprintln!("P526 monotonic violation {index} {name} at {amount}: {previous:.6} -> {confirmed:.6}");
                            failed += 1;
                        }
                        previous = confirmed;
                        previous_target = target;
                    }
                }
            }
            let legacy_started = Instant::now();
            let mut reference = None;
            let legacy = if repeat_legacy {
                harmony::search(&request, || true, |target| {
                    applier.apply(&engine, id, target)?;
                    hybrid.render(&engine, id, target, q, &lut, fit)
                }, |target| {
                    if reference.is_none() {
                        reference = Some(ramp.render(&engine, &lut, &state)?);
                    }
                    let trial = ramp.render(&engine, &lut, target)?;
                    Ok(harmony::preserves_ramp(reference.as_ref().unwrap(), &trial))
                })?
            } else {
                None
            };
            if let Some(legacy) = &legacy {
                for amount in (0..=200).step_by(25) {
                    let target = scaled_target(&state, &legacy.target, amount);
                    applier.apply(&engine, id, &target)?;
                    let _ = score(&hybrid.render(&engine, id, &target, q, &lut, fit)?, relationship);
                }
            }
            let legacy_ms = if repeat_legacy { legacy_started.elapsed().as_secs_f64() * 1000.0 } else { 0.0 };
            let mut wb = state;
            wb.set(ControlId::Tint, wb.get(ControlId::Tint) + 3.);
            let released = Instant::now();
            applier.apply(&engine, id, &wb)?;
            let frame = hybrid.render_canvas(&engine, id, &wb, q, &lut, fit)?;
            let wb_fit_ms = released.elapsed().as_secs_f64() * 1000.0;
            if let (Some(measurement), Some(source)) = (
                crate::instruments::measure_harmony(&frame.pixels), frame.photo.grade_input(wb.live_grade()),
            ) {
                let request = HarmonySearch {
                    rev: 0, relationship, baseline: wb, measurement,
                    pixels: frame.pixels, verify_baseline: false,
                };
                harmony::solve(&request, &source, Some(&gpu), &lut, || true, |target| {
                    hybrid.render(&engine, id, target, q, &lut, fit)
                })?;
            }
            eprintln!(
                "P526 {index} {name} {:?} before_ms={legacy_ms:.2} after_ms={solved_ms:.2} wb_release_ms={:.2} wb_fit_ms={wb_fit_ms:.2} old={:?} solved={:?}",
                relationship, released.elapsed().as_secs_f64() * 1000.0,
                legacy.as_ref().map(|v| v.after),
                solved.as_ref().and_then(|v| v.solved_amount().map(|a| (v.before, v.after, a.reachable_fit, a.best_amount))),
            );
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("P526 unsupported or failed {index} {name}: {error}");
            failed += 1;
        }
        assert_eq!(lx_library::hash_file(original).unwrap(), hash, "{name}");
        assert_eq!(lx_library::hash_file(&copy).unwrap(), hash, "{name} copy");
        std::fs::remove_file(copy).unwrap();
    }
    assert_eq!(failed, 0, "See P526 audit failures above");
}
