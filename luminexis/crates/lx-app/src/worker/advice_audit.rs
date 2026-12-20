//! Compare a real pre-colour Fit checkpoint with the legacy verification path.
use super::*;
use lx_chroma::harmony::{Harmony, ORDER, fit_relationship, normalized_wheel};
use lx_dtbridge::ProcessOutcome;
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
