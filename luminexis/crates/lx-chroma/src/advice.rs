//! Colour-only recommendations for a fitted relationship.
use crate::harmony::{
    COVERAGE_FLOOR, Harmony, HarmonyAnalysis, HarmonyFit, SECTOR_HALF, Wheel, mean_hue,
    normalized_wheel, overlaps_skin_wheel, score, sector_distance, smooth, tonal_place,
};
use crate::{ang_diff, wheel_name};
use serde::Deserialize;

const OUTSIDE_MIN: f64 = 0.03;
const BIN_FLOOR: f64 = 0.0005;
const NEAR_NODE: f64 = 30.0;
const NEAR_WEIGHT: f64 = 0.01;
const SHIFT_LIMIT: i32 = 30;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Essential,
    Beneficial,
    Optional,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    HueShift,
    Saturation,
    Accent,
    TonalTint,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Evidence {
    Outside {
        share: f64,
        mean_hue: f64,
        start: usize,
        end: usize,
        node: f64,
        node_index: usize,
        shift_edge: f64,
        shift_center: f64,
        shift_lo: Option<i32>,
        shift_hi: Option<i32>,
        harmony: Harmony,
    },
    Missing {
        node: f64,
        node_index: usize,
        node_share: f64,
        near_share: f64,
        in_sector_share: f64,
        harmony: Harmony,
    },
}

#[derive(Debug, Deserialize)]
pub struct Recommendation {
    pub id: String,
    pub title: String,
    pub observation: String,
    pub intent: String,
    pub action: String,
    pub magnitude: String,
    pub tradeoff: String,
    pub priority: Priority,
    pub confidence: f64,
    pub evidence: Evidence,
    pub region: String,
    pub category: Category,
    pub check: String,
    pub hue_range: [f64; 2],
}

fn span(start: usize, end: usize) -> String {
    if start == end {
        format!("wheel ≈ {start}°")
    } else {
        format!("wheel ≈ {start}-{end}°")
    }
}

fn sector_range(node: f64) -> [f64; 2] {
    [
        (node - SECTOR_HALF).rem_euclid(360.0),
        (node + SECTOR_HALF).rem_euclid(360.0),
    ]
}

fn priority(share: f64) -> Priority {
    if share >= 0.20 {
        Priority::Essential
    } else if share >= 0.08 {
        Priority::Beneficial
    } else {
        Priority::Optional
    }
}

fn confidence(share: f64) -> f64 {
    (0.34 + 1.2 * share).clamp(0.35, 0.9)
}

fn lower(priority: Priority) -> Priority {
    match priority {
        Priority::Essential => Priority::Beneficial,
        Priority::Beneficial | Priority::Optional => Priority::Optional,
    }
}

fn signed_range(edge: f64, centre: f64) -> (i32, i32) {
    let mut edge = edge.round_ties_even() as i32;
    let mut centre = centre.round_ties_even() as i32;
    if centre.abs() < edge.abs() {
        std::mem::swap(&mut edge, &mut centre);
    }
    if edge == 0 {
        edge = centre.signum();
    }
    if edge == centre {
        centre += edge.signum();
    }
    (edge, centre)
}

fn score_at(weights: &Wheel, fit: &HarmonyFit, dist: &Wheel, nearest: &[usize; 360]) -> f64 {
    let mut shares = [0.0; 4];
    let mut deviation = 0.0;
    for (i, &weight) in weights.iter().enumerate() {
        deviation += weight * dist[i];
        if dist[i] <= 1e-6 {
            shares[nearest[i]] += weight;
        }
    }
    score(deviation, &shares[..fit.nodes.len()], false)
}

fn landing_interval(run: &[usize], node: f64) -> Option<(f64, f64, i32, i32)> {
    let (mut real_lo, mut real_hi) = (-1e9_f64, 1e9_f64);
    let (mut int_lo, mut int_hi) = (-10000, 10000);
    for &bin in run {
        let d = ang_diff(bin as f64, node);
        real_lo = real_lo.max(-SECTOR_HALF - d);
        real_hi = real_hi.min(SECTOR_HALF - d);
        int_lo = int_lo.max((-SECTOR_HALF - d - 1e-9).ceil() as i32);
        int_hi = int_hi.min((SECTOR_HALF - d + 1e-9).floor() as i32);
    }
    if int_lo > int_hi || 0_i32.clamp(int_lo, int_hi).abs() > SHIFT_LIMIT {
        return None;
    }
    Some((real_lo, real_hi, int_lo, int_hi))
}

fn runs(qualifies: [bool; 360]) -> Vec<Vec<usize>> {
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for (i, ok) in qualifies.into_iter().enumerate() {
        if ok {
            if i == 0 || !qualifies[i - 1] {
                runs.push(Vec::new());
            }
            runs.last_mut().unwrap().push(i);
        }
    }
    if runs.len() >= 2 && qualifies[0] && qualifies[359] {
        let mut tail = runs.pop().unwrap();
        tail.append(&mut runs[0]);
        runs[0] = tail;
    }
    runs
}

fn outside_groups(weights: &Wheel, fit: &HarmonyFit, skin: bool) -> Vec<Recommendation> {
    let (dist, nearest, nodes) = sector_distance(fit.harmony, fit.rotation);
    let smooth = smooth(weights);
    let runs = runs(std::array::from_fn(|i| {
        dist[i] > 1e-6 && smooth[i] >= BIN_FLOOR && weights[i] > 0.0
    }));
    let pieces = runs
        .iter()
        .flat_map(|run| run.chunk_by(|a, b| nearest[*a] == nearest[*b]));
    let rel = fit.harmony.name();
    let mut recs = Vec::new();
    for (i, run) in pieces.enumerate() {
        let share = run.iter().map(|&b| weights[b]).sum::<f64>();
        if share < OUTSIDE_MIN {
            continue;
        }
        let Some(hue) = mean_hue(run, weights).filter(|h| h.is_finite()) else {
            continue;
        };
        let start = run[0];
        let end = *run.last().unwrap();
        let node_index = nearest[start];
        let node = nodes[node_index];
        if ang_diff(hue, node).abs() < 1e-6 {
            continue;
        }
        let shift_center = ang_diff(node, hue);
        let far = run
            .iter()
            .map(|&b| ang_diff(b as f64, node))
            .min_by(|a, b| b.abs().total_cmp(&a.abs()))
            .unwrap();
        let shift_edge = -(far.abs() - SECTOR_HALF).max(0.0).copysign(far);
        let landing = landing_interval(run, node);
        let name = wheel_name(hue);
        let node_name = wheel_name(node);
        let region = span(start, end);
        let mut priority = priority(share);
        let mut tradeoff = format!(
            "Every {name} object moves together, including ones that are already where you want them."
        );
        if skin && overlaps_skin_wheel(start, end) {
            priority = lower(priority);
            tradeoff.push_str(" These hues overlap the skin range (wheel 0-50°). Prefer the skin-tone check for them; wood, sand and warm walls can match that range too.");
        }
        let percent = share * 100.0;
        let capitalized = format!("{}{}", name[..1].to_ascii_uppercase(), &name[1..]);
        let mut rec = if let Some((real_lo, real_hi, int_lo, int_hi)) = landing {
            let (lo, hi) = signed_range(shift_edge, shift_center.clamp(real_lo, real_hi));
            let lo = lo.clamp(int_lo, int_hi);
            let hi = hi.clamp(int_lo, int_hi);
            let (title, dest) = if name == node_name {
                let direction = if lo > 0 { "up" } else { "down" };
                (
                    format!("Shift {name} {direction} the wheel to {node:.0}°"),
                    format!("the {node:.0}° {node_name} node"),
                )
            } else {
                (
                    format!("Shift {name} toward {node_name}"),
                    format!("{node_name} ({node:.0}°)"),
                )
            };
            Recommendation {
                id: format!("hue_shift_{i}"),
                title,
                observation: format!(
                    "{capitalized} hues ({region}) hold {percent:.0}% of the colour weight and sit outside the {rel} sector around {node_name} ({node:.0}°)."
                ),
                intent: format!(
                    "A {rel} relationship needs this weight inside the {node_name} sector."
                ),
                action: format!(
                    "Shift the {name} hues ({region}) by {lo:+} to {hi:+}° toward {dest}."
                ),
                magnitude: format!("{lo:+} to {hi:+}° from the current setting."),
                check: format!(
                    "Re-import the export: {name} should sit inside the relationship's sector; the score should rise."
                ),
                category: Category::HueShift,
                priority,
                confidence: confidence(share),
                tradeoff,
                region,
                evidence: Evidence::Outside {
                    share,
                    mean_hue: hue,
                    start,
                    end,
                    node,
                    node_index,
                    shift_edge,
                    shift_center,
                    shift_lo: Some(lo),
                    shift_hi: Some(hi),
                    harmony: fit.harmony,
                },
                hue_range: [start as f64, end as f64 + 1.0 - 1e-4],
            }
        } else {
            let mut trial = *weights;
            for &bin in run {
                trial[bin] *= 0.4;
            }
            let holds =
                score_at(&normalized_wheel(&trial), fit, &dist, &nearest) + 1e-6 >= fit.score;
            let suffix = if holds {
                "; the score should not fall."
            } else {
                "."
            };
            tradeoff.push_str(" Large hue shifts look unnatural, so the hue is left alone.");
            Recommendation {
                id: format!("sat_reduce_{i}"),
                title: format!("Reduce {name} saturation"),
                observation: format!(
                    "{capitalized} hues ({region}) hold {percent:.0}% of the colour weight, {:.0}° from the nearest {rel} node ({node_name}, {node:.0}°).",
                    shift_center.abs()
                ),
                intent: format!(
                    "They sit too far from the {rel} relationship to steer in by hue. Lowering saturation lets the relationship's own hues dominate."
                ),
                action: format!("Reduce the saturation of the {name} hues ({region}) by 30-60%."),
                magnitude:
                    "30-60% from the current setting. A large hue shift would look unnatural."
                        .into(),
                check: format!(
                    "Re-import the export: less of the colour weight should sit this far out{suffix}"
                ),
                category: Category::Saturation,
                priority,
                confidence: confidence(share),
                tradeoff,
                region,
                evidence: Evidence::Outside {
                    share,
                    mean_hue: hue,
                    start,
                    end,
                    node,
                    node_index,
                    shift_edge,
                    shift_center,
                    shift_lo: None,
                    shift_hi: None,
                    harmony: fit.harmony,
                },
                hue_range: [start as f64, end as f64 + 1.0 - 1e-4],
            }
        };
        rec.hue_range[1] = rec.hue_range[1].rem_euclid(360.0);
        recs.push(rec);
    }
    recs
}

fn missing_nodes(weights: &Wheel, fit: &HarmonyFit) -> Vec<Recommendation> {
    if fit.harmony == Harmony::Analogous {
        return Vec::new();
    }
    let (dist, nearest, _) = sector_distance(fit.harmony, fit.rotation);
    let rel = fit.harmony.name();
    let mut recs = Vec::new();
    for (i, (&node, &share)) in fit.nodes.iter().zip(&fit.node_shares).enumerate() {
        if share >= COVERAGE_FLOOR {
            continue;
        }
        let mut near = 0.0;
        let mut in_share = 0.0;
        let mut trial = *weights;
        for (bin, &weight) in weights.iter().enumerate() {
            if ang_diff(bin as f64, node).abs() <= NEAR_NODE {
                near += weight;
            }
            if dist[bin] <= 1e-6 && nearest[bin] == i {
                in_share += weight;
                trial[bin] *= 1.25;
            }
        }
        let boost_ok = in_share >= NEAR_WEIGHT
            && score_at(&normalized_wheel(&trial), fit, &dist, &nearest) + 1e-6 >= fit.score;
        let name = wheel_name(node);
        let priority = if i == 1 {
            Priority::Beneficial
        } else {
            Priority::Optional
        };
        let evidence = Evidence::Missing {
            node,
            node_index: i,
            node_share: share,
            near_share: near,
            in_sector_share: in_share,
            harmony: fit.harmony,
        };
        let hue_range = sector_range(node);
        let percent = share * 100.0;
        let near_percent = near * 100.0;
        if boost_ok {
            recs.push(Recommendation {
                id: format!("accent_{i}"), title: format!("Strengthen the {name} accent"),
                observation: format!("The {rel} node at wheel {node:.0}° ({name}) holds {percent:.0}% of the colour weight, with {near_percent:.0}% already within 30° of it."),
                intent: format!("A {rel} relationship needs each node populated. This one is only a weak accent."),
                action: format!("Increase the saturation of the {name} hues near wheel ≈ {node:.0}° by 10-25%."),
                magnitude: "10-25% from the current setting.".into(),
                tradeoff: "Only hues already near this node get stronger; nothing new is painted in.".into(),
                priority, confidence: confidence(near.max(share).max(0.05)), evidence,
                region: format!("wheel ≈ {node:.0}°"), category: Category::Accent,
                check: format!("Re-import the export: the {name} accent should remain inside the sector; the score should not fall."),
                hue_range,
            });
        } else if near < NEAR_WEIGHT {
            let place = tonal_place(node);
            recs.push(Recommendation {
                id: format!("tint_{i}"), title: format!("Tint the {place} toward {name}"),
                observation: format!("The {rel} node at wheel {node:.0}° ({name}) holds {percent:.0}% of the colour weight, and almost none of the colour sits within 30° of it."),
                intent: format!("A {rel} relationship is missing {name}. A light tint in the {place} introduces it without repainting the subject."),
                action: format!("Tint the {place} toward {name} (hue ≈ {node:.0}°) at low strength (≈ 5-15 on a 0-100 grading-saturation scale)."),
                magnitude: "About 5-15 on a 0-100 grading-saturation scale, from the current setting.".into(),
                tradeoff: format!("A tint colours every tone in the {place}, including neutrals. Keep it weak."),
                priority, confidence: 0.45, evidence, region: place.into(), category: Category::TonalTint,
                check: format!("Re-import the export: {name} should sit inside the relationship's sector; the score should rise."),
                hue_range,
            });
        }
    }
    recs
}

pub fn harmony_recommendations(
    raw: &Wheel,
    analysis: &HarmonyAnalysis,
    fit: &HarmonyFit,
) -> Vec<Recommendation> {
    let weights = normalized_wheel(raw);
    let skin = analysis.skin.as_ref().is_some_and(|skin| skin.detected);
    let mut recs = outside_groups(&weights, fit, skin);
    recs.extend(missing_nodes(&weights, fit));
    recs
}
