use lx_chroma::analysis::analyse_xyz;
use lx_chroma::colour::{oklab_to_linear_rec2020, srgb_decode, srgb_encode, xyz_to_oklab};
use lx_chroma::harmony::{
    Harmony, ORDER, fit_at, fit_relationship, normalized_wheel, sector_distance,
};
use lx_chroma::solve::{
    Grade, MAX_OFFSET, Mode, Sample, Screen, SolveError, Solver, Verification, display_xyz,
    predict_display, zone_weights,
};
use lx_chroma::wheel_to_oklab;
use lx_grade::{Crossovers, GradeV1, Handle};

#[path = "solve/legacy.rs"]
mod legacy;

type Pixel = [f32; 4];

fn native(grade: Grade) -> GradeV1 {
    GradeV1 {
        curve: Default::default(),
        crossovers: Crossovers::from_controls(grade.blending as f32, grade.balance as f32),
        handles: grade.offsets.map(|[x, y]| Handle {
            hue: y.atan2(x).to_degrees().rem_euclid(360.) as f32,
            radius: (x.hypot(y) / MAX_OFFSET).min(1.) as f32,
            luminance: 0.,
        }),
    }
}

fn render(image: &[Pixel], grade: Grade) -> Vec<[u8; 3]> {
    let mut out = vec![0.; image.len() * 4];
    lx_grade::process(image.as_flattened(), &mut out, &native(grade));
    out.chunks_exact(4)
        .map(|p| {
            // lx-app's CPU display transform and 4096-step LUT.
            [
                [1.660_491, -0.587_641_1, -0.072_849_9],
                [-0.124_550_5, 1.132_899_9, -0.008_349_4],
                [-0.018_150_8, -0.100_578_9, 1.118_729_7],
            ]
            .map(|m| {
                let y = m[0] * p[0] + m[1] * p[1] + m[2] * p[2];
                let y = (y.clamp(0., 1.) * 4096. + 0.5) as usize;
                (srgb_encode(y as f32 / 4096.) * 255. + 0.5) as u8
            })
        })
        .collect()
}

fn samples(image: impl IntoIterator<Item = Pixel>) -> Vec<Sample> {
    image
        .into_iter()
        .map(|[r, g, b, _]| Sample::from_rec2020([r, g, b], [0.; 3]).unwrap())
        .collect()
}

fn fit(pixels: &[[u8; 3]], stride: usize, relationship: Harmony) -> f64 {
    let analysis = analyse_xyz(pixels.iter().step_by(stride).copied().map(display_xyz)).unwrap();
    let weights = normalized_wheel(&std::array::from_fn(|i| f64::from(analysis.wheel_hist[i])));
    fit_relationship(&weights, relationship).score
}

#[test]
fn mixer_reuses_wheel_target_and_scores_registered_steps() {
    use lx_chroma::solve::mixer::{Bands, solve};
    let hues = [15., 36., 55., 175., 196., 218., 245., 270.];
    let current: Bands = [[0.; 8]; 3];
    let frames = |bands: Bands, wheel: f64| {
        let pixels: Vec<_> = (0..1024).map(|i| {
            let b = i % 8;
            let l = 0.55 + bands[2][b] * 0.09;
            let c = 0.10 + bands[1][b] * 0.06;
            colour(l, c, hues[b] + bands[0][b] * 40. + wheel)
        }).collect();
        render(&pixels, Grade::default())
    };
    let reference = frames(current, 0.);
    let solve_at = |relationship, wheel| solve(
        [32, 32],
        &reference,
        relationship,
        current,
        [[[-1.; 8]; 3], [[1.; 8]; 3]],
        |i| {
            let mut row = [0.; 8];
            row[i % 8] = 1.;
            [row; 3]
        },
        |candidates| Ok(candidates.iter().map(|&bands| frames(bands, wheel)).collect()),
    ).unwrap().unwrap();
    let mixer = solve_at(None, 0.);
    let combined = solve_at(Some(mixer.relationship), 7.);
    assert_eq!(combined, solve_at(Some(mixer.relationship), 7.));
    assert_eq!(mixer.rotation, combined.rotation);
    assert_eq!(mixer.ideal_fit, combined.ideal_fit);
    assert_eq!(mixer.reference_fit, combined.reference_fit);
    for (result, wheel) in [(&mixer, 0.), (&combined, 7.)] {
        assert_eq!(result.bands(0), current);
        assert!(result.reachable_fit > result.current_fit);
        let mut previous = result.protected_fit;
        for step in result.upper_steps() {
            assert!(step.fit > previous);
            assert_eq!(result.bands(step.amount), step.bands);
            assert_eq!(fit(&frames(step.bands, wheel), 1, result.relationship), step.fit);
            previous = step.fit;
        }
        let selected = result.bands(result.best_amount);
        assert_eq!(fit(&frames(selected, wheel), 1, result.relationship), result.reachable_fit);
    }
}

fn colour(l: f64, c: f64, hue: f64) -> Pixel {
    let (sin, cos) = wheel_to_oklab(hue).to_radians().sin_cos();
    let [r, g, b] = oklab_to_linear_rec2020([l, c * cos, c * sin]);
    [r, g, b, 1.]
}

fn ramp() -> Vec<Pixel> {
    (0..=255)
        .map(|i| {
            let l = srgb_decode(i as f32 / 255.);
            [l, l, l, 1.]
        })
        .collect()
}

#[test]
fn crossovers_match_native_and_prediction_tracks_cpu_display() {
    for blending in [0., 18.7, 50., 61.3, 100.] {
        for balance in [-100., -2.5, 0., 43.6, 100.] {
            let crossovers = Crossovers::from_controls(blending as f32, balance as f32);
            for i in 0..=1000 {
                let tone = i as f32 / 1000.;
                assert_eq!(
                    zone_weights(tone, blending, balance),
                    crossovers.weights(tone)
                );
            }
        }
    }
    let image: Vec<_> = (0..180)
        .map(|i| {
            colour(
                0.1 + (i % 19) as f64 * 0.045,
                0.01 + (i % 11) as f64 * 0.02,
                (i * 2) as f64,
            )
        })
        .collect();
    let grade = Grade {
        offsets: [[0.011, 0.017], [-0.023, 0.013], [0.006, -0.021]],
        blending: 85.,
        balance: -16.,
    };
    let actual = render(&image, grade);
    for (&pixel, sample) in actual.iter().zip(samples(image)) {
        for (a, b) in pixel.into_iter().zip(predict_display(sample, grade)) {
            assert!(a.abs_diff(b) <= 1, "display mismatch: {a} {b}");
        }
    }
}

#[test]
fn sensitivity_matches_native_finite_differences() {
    let sample = Sample::new([0.55, 0.03, 0.01], 0.44_f32.powi(3), [0.; 3]).unwrap();
    let grade = Grade {
        offsets: [[0.01, -0.03], [0.02, 0.01], [-0.025, 0.]],
        blending: 75.,
        balance: 0.,
    };
    let j = sample.sensitivity(grade);
    let ab = sample.oklab_sensitivity(grade);
    assert!(ab.into_iter().flatten().all(f64::is_finite));
    assert!(ab[0][0].hypot(ab[1][0]) > 0.1);
    assert!(j[0][0] > 0.35 && j[0][2] > 0.35);
    assert_eq!(j[0][1], 0.);
    assert_eq!(j[1][0], 0.);
    let weights =
        |g: Grade| Crossovers::from_controls(g.blending as f32, g.balance as f32).weights(0.44);
    for column in [6, 7] {
        let mut low = grade;
        let mut high = grade;
        if column == 6 {
            low.blending -= 0.05;
            high.blending += 0.05;
        } else {
            low.balance -= 0.05;
            high.balance += 0.05;
        }
        for (axis, row) in j.iter().enumerate() {
            let expected: f64 = weights(high)
                .into_iter()
                .zip(weights(low))
                .zip(grade.offsets)
                .map(|((a, b), p)| f64::from(a - b) * p[axis] / 0.1)
                .sum();
            assert!((row[column] - expected).abs() < 2e-6);
        }
    }
}

#[test]
fn target_amount_and_registered_refinement() {
    let image: Vec<_> = (0..1200)
        .map(|i| {
            let (l, h) = if i < 600 { (0.35, 100.) } else { (0.67, 204.) };
            colour(l, 0.08, h + (i % 97) as f64 * 0.65)
        })
        .chain(ramp())
        .collect();
    let data = samples(image.iter().copied());
    let solver = Solver::new(&data, Grade::default()).unwrap();
    let all = solver.solve_all();
    for (relationship, result) in ORDER.into_iter().zip(&all) {
        assert_eq!(result.target.relationship, relationship);
        assert_eq!(result.target.ab.len(), data.len());
        assert!(result.target.ideal_fit >= result.current.predicted_fit - 1e-8);
        let (distances, _, nodes) = sector_distance(relationship, result.target.rotation);
        for (bin, (&flow, distance)) in result.target.hue_flow.iter().zip(distances).enumerate() {
            assert!((flow.abs() - distance).abs() < 1e-9);
            assert!(
                nodes
                    .iter()
                    .any(|&node| lx_chroma::ang_diff(bin as f64 + flow, node).abs() <= 15. + 1e-9)
            );
        }
        assert!(result.optimal.grade.valid() && result.optimal.deviation.passes());
        assert!(result.unconstrained.grade.valid());
        assert_eq!(solver.amount_to_optimal(result, 0.).grade, Grade::default());
        assert_eq!(
            solver.amount_to_optimal(result, 100.).grade,
            result.optimal.grade
        );
        if let Ok(curve) = solver.amount_curve(result) {
            assert_eq!(curve.at(0.).grade, Grade::default());
            assert_eq!(
                curve.at(50.).grade,
                Grade::default().interpolate(result.optimal.grade, 0.5)
            );
            let mut previous = result.optimal.predicted_fit;
            for i in 100..=2000 {
                let amount = (i as f64 / 10.).max(100.);
                let at = curve.at(amount);
                assert!(at.predicted_fit >= previous);
                previous = at.predicted_fit;
            }
            assert_eq!(curve.at(200.).grade, result.unconstrained.grade);
        } else {
            assert!(result.unconstrained.predicted_fit < result.optimal.predicted_fit);
        }
        let actual = render(&image, result.optimal.grade);
        let lab: Vec<_> = actual
            .iter()
            .map(|&p| xyz_to_oklab(display_xyz(p)))
            .collect();
        let measured_fit = fit(&actual, 1, relationship);
        let refinement = solver
            .refine(
                result,
                result.optimal.grade,
                Mode::Optimal,
                Verification {
                    fit: measured_fit,
                    lab: &lab,
                },
            )
            .unwrap();
        assert_eq!(refinement.measured_fit, measured_fit);
        assert!(refinement.proposal.grade.valid() && refinement.proposal.deviation.passes());
        assert!(matches!(
            solver.refine(
                result,
                result.optimal.grade,
                Mode::Unconstrained,
                Verification {
                    fit: measured_fit,
                    lab: &[]
                }
            ),
            Err(SolveError::InvalidVerification)
        ));
    }
    assert!(
        all.iter()
            .any(|result| result.unconstrained.predicted_fit > result.optimal.predicted_fit)
    );
    assert!(
        all.iter()
            .any(|result| !result.unconstrained.deviation.passes())
    );
    let empty = Solver::new(&[], Grade::default()).unwrap();
    assert!(
        empty
            .solve_all()
            .iter()
            .all(|a| a.target.ideal_fit == 0. && a.optimal.grade == Grade::default())
    );
    assert!(Sample::new([f32::NAN, 0., 0.], 0., [0.; 3]).is_none());
}

#[test]
fn symmetry_optimized_fit_matches_full_rotation_scan() {
    let uniform = [1. / 360.; 360];
    let varied = normalized_wheel(&std::array::from_fn(|i| ((i * i + 13 * i) % 1077) as f64));
    let sparse = normalized_wheel(&std::array::from_fn(|i| f64::from(i % 77 == 0)));
    for wheel in [uniform, varied, sparse, [0.; 360]] {
        for relationship in ORDER {
            let expected = (0..360)
                .map(|a| fit_at(&wheel, relationship, a as f64))
                .min_by_key(|f| {
                    (
                        -(f.score * 1e9).round_ties_even() as i64,
                        (f.mean_deviation * 1e9).round_ties_even() as i64,
                        f.rotation as usize,
                    )
                })
                .unwrap();
            let actual = fit_relationship(&wheel, relationship);
            assert_eq!(actual.rotation, expected.rotation);
            assert_eq!(actual.score, expected.score);
        }
    }
}

#[test]
fn amount_conflict_keeps_both_solutions_and_exact_verification_can_retract() {
    let base = Grade {
        offsets: [[0.005, -0.003]; 3],
        blending: 80.,
        balance: -23.,
    };
    let image: Vec<_> = (0..360)
        .map(|i| colour(0.65, 0.08, (i % 80) as f64))
        .collect();
    let data = samples(image);
    let solver = Solver::new(&data, base).unwrap();
    let mut result = solver.solve(Harmony::Triadic);
    result.optimal.predicted_fit = 80.;
    result.unconstrained.predicted_fit = 79.;
    assert!(matches!(
        solver.amount_curve(&result),
        Err(SolveError::ConflictingAmountEndpoints)
    ));
    assert_eq!(solver.amount_to_optimal(&result, 0.).grade, base);
    let mut attempts = 0;
    solver
        .verify_optimal(&mut result, |_| {
            attempts += 1;
            Ok::<_, std::convert::Infallible>(false)
        })
        .unwrap();
    assert_eq!(attempts, 6);
    assert_eq!(result.optimal.grade, base);
    assert_eq!(result.optimal.predicted_fit, result.current.predicted_fit);
    assert_eq!(result.unconstrained.predicted_fit, 79.);
}

#[test]
fn scored_amount_orders_real_fit_and_respects_skin_gate() {
    let image: Vec<_> = (0..384)
        .map(|i| colour(0.63, 0.13, [26., 128., 199., 291.][i % 4]))
        .collect();
    let base = Grade::default();
    let data = samples(image.iter().copied());
    let displayed = render(&image, base);
    let screen = Screen::skin_only(&displayed, 24, 16).unwrap();
    let solver = Solver::with_skin_screen(&data, base, &image, &displayed, screen.clone()).unwrap();
    for relationship in ORDER {
        let score = |grade| fit(&render(&image, grade), 1, relationship);
        let plan = solver.solve_scored(
            relationship,
            |grades, _| Ok::<_, std::convert::Infallible>(grades.iter().copied().map(score).collect()),
            |grade| {
                let rendered = render(&image, grade);
                Ok(screen.accepts_skin(rendered.len(), |i| rendered[i]))
            },
        ).unwrap();
        assert_eq!(plan.grade(0), base);
        assert!(plan.grade(100).valid());
        let rendered = render(&image, plan.grade(100));
        assert!(screen.accepts_skin(rendered.len(), |i| rendered[i]));
        let mut previous = (plan.grade(100), score(plan.grade(100)));
        for amount in 101..=200 {
            let grade = plan.grade(amount);
            assert!(grade.valid());
            if grade != previous.0 {
                let measured = score(grade);
                assert!(measured > previous.1);
                previous = (grade, measured);
            }
        }
    }
}

#[test]
fn registered_local_skin_detects_a_patch_hidden_by_the_global_median() {
    let before = vec![[176, 121, 90]; 320 * 320];
    let screen = Screen::from_frame(&before, 320, 320).unwrap();
    let mut changed = before.clone();
    for (i, p) in changed.iter_mut().enumerate() {
        p[1] = if (120..200).contains(&(i % 320)) && (120..200).contains(&(i / 320)) {
            118
        } else {
            123
        };
    }
    assert!(screen.measure(&before, (&[], &[])).unwrap().passes());
    assert!(screen.measure(&changed, (&[], &[])).unwrap().skin_violation);
    assert!(screen.measure(&changed[..2], (&[], &[])).is_none());
}

#[test]
#[ignore = "loads disposable RAW copies through the headless darktable runtime"]
fn fit_corpus() {
    use lx_dtbridge::{Engine, RenderSize};
    use std::{fs, path::PathBuf, time::Instant};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let audit = root
        .join("target/p524-corpus")
        .join(std::process::id().to_string());
    fs::create_dir_all(&audit).unwrap();
    let engine = Engine::start(
        root.join("runtime/darktable"),
        audit.join("config"),
        audit.join("cache"),
    )
    .unwrap();
    let files = if let Some(list) = std::env::var_os("LX_SOLVER_RAW_LIST") {
        std::env::split_paths(&list).collect::<Vec<_>>()
    } else {
        let corpus = PathBuf::from(r"C:\Dev\LUMINEXIS_data\corpus\nikon");
        ["D750", "D780", "D850", "Z_5", "Z_6_2", "Z_9"]
            .map(|name| {
                fs::read_dir(&corpus)
                    .unwrap()
                    .map(Result::unwrap)
                    .map(|e| e.path())
                    .find(|p| {
                        p.file_name()
                            .unwrap()
                            .to_string_lossy()
                            .contains(&format!("_-_{name}_-_"))
                    })
                    .unwrap()
            })
            .into()
    };
    let base = Grade::default();
    for original in files {
        let copy = audit.join(original.file_name().unwrap());
        let original_bytes = fs::read(&original).unwrap();
        fs::write(&copy, &original_bytes).unwrap();
        let id = engine.load(&copy).unwrap();
        let character = legacy::prepare_photo(&engine, id);
        let size = RenderSize::Fit(1219, 814);
        let image = engine.preview_render(id, size).unwrap();
        assert_eq!(image.channels, 4);
        let image_pixels: Vec<Pixel> = image
            .data
            .chunks_exact(4)
            .map(|p| p.try_into().unwrap())
            .collect();
        let stride = (image_pixels.len() / 8192).max(1);
        let data = samples(image_pixels.iter().step_by(stride).copied());
        let baseline = render(&image_pixels, base);
        let screen = Screen::from_frame(&baseline, image.w as usize, image.h as usize).unwrap();
        let start = Instant::now();
        let solver = Solver::with_frame(
            &data,
            base,
            &image_pixels,
            &baseline,
            image.w as usize,
            image.h as usize,
        )
        .unwrap();
        let prep = start.elapsed();
        let solutions = solver.solve_all();
        let mut timings = [std::time::Duration::ZERO; 5];
        for elapsed in &mut timings {
            let begin = Instant::now();
            std::hint::black_box(solver.solve_all());
            *elapsed = begin.elapsed();
        }
        timings.sort_unstable();
        eprintln!(
            "{} {}x{} prep {:.2?} solve {:.2?}",
            original.file_name().unwrap().to_string_lossy(),
            image.w,
            image.h,
            prep,
            timings[2]
        );
        let legacy = legacy::Legacy::new(
            &engine,
            id,
            size,
            &image_pixels,
            &baseline,
            &screen,
            &audit,
            character,
        );
        let ramp = legacy.ramp_source();
        let ramp_base = render(ramp, base);
        for mut advice in solutions {
            let relationship = advice.target.relationship;
            let mut screened = 0;
            solver
                .verify_optimal(&mut advice, |grade| {
                    screened += 1;
                    let applied = render(&image_pixels, grade);
                    let ramp_applied = render(ramp, grade);
                    Ok::<_, std::convert::Infallible>(
                        screen
                            .measure(&applied, (&ramp_base, &ramp_applied))
                            .unwrap()
                            .passes(),
                    )
                })
                .unwrap();
            let mut real = [[0.; 5]; 2];
            for (i, solved) in [advice.optimal, advice.unconstrained]
                .into_iter()
                .enumerate()
            {
                let applied = render(&image_pixels, solved.grade);
                let ramp_applied = render(ramp, solved.grade);
                let report = screen
                    .measure(&applied, (&ramp_base, &ramp_applied))
                    .unwrap();
                real[i] = [
                    fit(&applied, stride, relationship),
                    f64::from(report.neutral_delta_e),
                    f64::from(report.ramp_delta_e),
                    report.skin_hue_worsening,
                    report.skin_saturation_change,
                ];
                assert!(
                    i != 0 || report.passes(),
                    "optimal CPU gate failed {report:?}"
                );
            }
            let amount = match solver.amount_curve(&advice) {
                Ok(curve) => {
                    let mut previous = advice.optimal.predicted_fit;
                    for i in 1000..=2000 {
                        let at = curve.at(i as f64 / 10.);
                        assert!(at.predicted_fit >= previous);
                        previous = at.predicted_fit;
                    }
                    "monotone"
                }
                Err(SolveError::ConflictingAmountEndpoints) => "endpoint conflict",
                Err(e) => panic!("{e:?}"),
            };
            let searched = legacy
                .search(relationship)
                .map_or_else(|| "none".to_string(), |score| format!("{score:.3}"));
            eprintln!(
                "{relationship:?} actual baseline {:.3} predicted baseline {:.3} ideal {:.3} protected {:.3}/{:.3} free {:.3}/{:.3} protected [DE,ramp,skin,sat] {:.4?} free {:.4?} {amount} verify {screened} searched {searched}",
                fit(&baseline, stride, relationship),
                advice.current.predicted_fit,
                advice.target.ideal_fit,
                advice.optimal.predicted_fit,
                real[0][0],
                advice.unconstrained.predicted_fit,
                real[1][0],
                &real[0][1..],
                &real[1][1..]
            );
        }
        assert_eq!(fs::read(original).unwrap(), original_bytes);
    }
}
