use lx_chroma::advice::{Category, Recommendation, harmony_recommendations};
use lx_chroma::harmony::{
    Harmony, HarmonyAnalysis, HarmonyFit, SkinMetrics, Wheel, analysis_from_arrays, fit_at,
    normalized_wheel,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    name: String,
    raw: Vec<f64>,
    count: Option<Vec<f64>>,
    skin_metrics: SkinMetrics,
    skin_patches: Option<Vec<([f64; 3], usize)>>,
    report: HarmonyAnalysis,
    best: Option<Harmony>,
    pinned: Vec<HarmonyFit>,
    advice: Vec<Vec<Recommendation>>,
}

fn close(actual: f64, expected: f64, context: &str) {
    assert!(
        (actual - expected).abs() <= 1e-9,
        "{context}: {actual:.15} vs {expected:.15}"
    );
}

fn angle(actual: f64, expected: f64, context: &str) {
    assert!(
        lx_chroma::ang_diff(actual, expected).abs() <= 1e-5,
        "{context}: {actual} vs {expected}"
    );
}

fn compare_fit(actual: &HarmonyFit, expected: &HarmonyFit, context: &str) {
    assert_eq!(actual.harmony, expected.harmony, "{context}: fit ordering");
    if expected.rotation.fract() == 0.0 {
        assert_eq!(
            actual.rotation, expected.rotation,
            "{context}: rotation bin for {:?}",
            actual.harmony
        );
    } else {
        angle(actual.rotation, expected.rotation, context);
    }
    close(actual.score, expected.score, context);
    close(actual.outside_share, expected.outside_share, context);
    close(actual.mean_deviation, expected.mean_deviation, context);
    assert_eq!(actual.nodes.len(), expected.nodes.len());
    for (a, e) in actual.nodes.iter().zip(&expected.nodes) {
        angle(*a, *e, context);
    }
    for (a, e) in actual.node_shares.iter().zip(&expected.node_shares) {
        close(*a, *e, context);
    }
}

fn compare_advice(actual: &Recommendation, expected: &Recommendation, context: &str) {
    for (a, e) in [
        (&actual.id, &expected.id),
        (&actual.title, &expected.title),
        (&actual.observation, &expected.observation),
        (&actual.intent, &expected.intent),
        (&actual.action, &expected.action),
        (&actual.magnitude, &expected.magnitude),
        (&actual.tradeoff, &expected.tradeoff),
        (&actual.check, &expected.check),
        (&actual.region, &expected.region),
    ] {
        assert_eq!(a, e, "{context}");
    }
    assert_eq!(actual.priority, expected.priority, "{context}");
    assert_eq!(actual.category, expected.category, "{context}");
    close(actual.confidence, expected.confidence, context);
    for (a, e) in actual.hue_range.into_iter().zip(expected.hue_range) {
        angle(a, e, context);
    }
    use lx_chroma::advice::Evidence::{Missing, Outside};
    match (&actual.evidence, &expected.evidence) {
        (
            Outside {
                share,
                mean_hue,
                start,
                end,
                node,
                node_index,
                shift_edge,
                shift_center,
                shift_lo,
                shift_hi,
                harmony,
            },
            Outside {
                share: s,
                mean_hue: h,
                start: a,
                end: b,
                node: n,
                node_index: i,
                shift_edge: e,
                shift_center: c,
                shift_lo: lo,
                shift_hi: hi,
                harmony: rel,
            },
        ) => {
            assert_eq!(
                (start, end, node_index, shift_lo, shift_hi, harmony),
                (a, b, i, lo, hi, rel),
                "{context}"
            );
            close(*share, *s, context);
            for (a, e) in [(mean_hue, h), (node, n), (shift_edge, e), (shift_center, c)] {
                angle(*a, *e, context);
            }
        }
        (
            Missing {
                node,
                node_index,
                node_share,
                near_share,
                in_sector_share,
                harmony,
            },
            Missing {
                node: n,
                node_index: i,
                node_share: s,
                near_share: near,
                in_sector_share: inside,
                harmony: rel,
            },
        ) => {
            assert_eq!((node_index, harmony), (i, rel), "{context}");
            angle(*node, *n, context);
            for (a, e) in [
                (node_share, s),
                (near_share, near),
                (in_sector_share, inside),
            ] {
                close(*a, *e, context);
            }
        }
        _ => panic!("{context}: different evidence"),
    }
}

#[test]
fn harmony_matches_chromascope() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("fixtures/harmony.json")).unwrap();
    let rotations = [-12.25, 359.9999997, 360.0, 88.5];
    let mut categories = Vec::new();
    for case in cases {
        let name = &case.name;
        let raw: Wheel = case.raw.try_into().unwrap();
        let counts: Option<Wheel> = case.count.map(|c| c.try_into().unwrap());
        let skin_metrics = case.skin_patches.map_or(case.skin_metrics, |patches| {
            lx_chroma::harmony::measure_skin(
                patches
                    .into_iter()
                    .flat_map(|(rgb, n)| std::iter::repeat_n(rgb, n)),
            )
        });
        let weights = normalized_wheel(&raw);
        let got = analysis_from_arrays(
            &weights,
            &raw,
            counts.as_ref(),
            case.report.chromatic_share,
            Some(&skin_metrics),
        );
        assert_eq!(got.enough_colour, case.report.enough_colour, "{name}");
        assert_eq!(got.best().map(|fit| fit.harmony), case.best, "{name}");
        assert_eq!(got.fits.len(), case.report.fits.len(), "{name}");
        for rel in lx_chroma::harmony::ORDER {
            close(
                got.as_shot_scores[&rel],
                case.report.as_shot_scores[&rel],
                name,
            );
        }
        for ((actual, expected), advice) in got.fits.iter().zip(&case.report.fits).zip(case.advice)
        {
            compare_fit(actual, expected, name);
            let recs = harmony_recommendations(&raw, &got, actual);
            assert_eq!(
                recs.len(),
                advice.len(),
                "{name}: advice count for {:?}",
                actual.harmony
            );
            for (actual, expected) in recs.iter().zip(&advice) {
                compare_advice(actual, expected, name);
                categories.push(actual.category);
            }
        }
        for (rotation, expected) in rotations.into_iter().zip(case.pinned) {
            compare_fit(
                &fit_at(&weights, expected.harmony, rotation),
                &expected,
                name,
            );
        }
        assert_eq!(got.clusters.len(), case.report.clusters.len(), "{name}");
        for (a, e) in got.clusters.iter().zip(&case.report.clusters) {
            assert_eq!(
                (a.start, a.end, &a.name),
                (e.start, e.end, &e.name),
                "{name}"
            );
            angle(a.wheel_hue, e.wheel_hue, name);
            for (a, e) in [
                (a.share, e.share),
                (a.area, e.area),
                (a.mean_chroma, e.mean_chroma),
            ] {
                close(a, e, name);
            }
        }
        let a = got.skin.unwrap();
        let e = case.report.skin.unwrap();
        assert_eq!(
            (
                a.detected,
                a.source,
                a.faces,
                a.pixels,
                a.verdict,
                a.saturation_verdict
            ),
            (
                e.detected,
                e.source,
                e.faces,
                e.pixels,
                e.verdict,
                e.saturation_verdict
            ),
            "{name}"
        );
        for (a, e) in [
            (a.hue_angle, e.hue_angle),
            (a.deviation, e.deviation),
            (a.hue_start, e.hue_start),
            (a.hue_end, e.hue_end),
        ] {
            match (a, e) {
                (Some(a), Some(e)) => angle(a, e, name),
                _ => assert_eq!(a, e, "{name}"),
            }
        }
        angle(a.line_angle, e.line_angle, name);
        close(a.share, e.share, name);
        close(a.confidence, e.confidence, name);
        match (a.saturation, e.saturation) {
            (Some(a), Some(e)) => close(a, e, name),
            (a, e) => assert_eq!(a, e, "{name}"),
        }
    }
    for category in [
        Category::HueShift,
        Category::Saturation,
        Category::TonalTint,
        Category::Accent,
    ] {
        assert!(
            categories.contains(&category),
            "missing fixture coverage for {category:?}"
        );
    }
}
