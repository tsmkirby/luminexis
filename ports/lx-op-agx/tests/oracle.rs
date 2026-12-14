use lx_op_agx::{
    commit_params, process, Data, Params, PrimariesParams, Profile, ToneMappingParams, WORK_REC2020,
    WORK_REC709,
};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}};

const FIXTURES: &str = r"C:\Dev\LUMINEXIS\ports\fixtures\agx";

fn fnum(v: &Value) -> f32 {
    if let Some(bits) = v.get("bits").and_then(Value::as_str) {
        return f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap());
    }
    v.as_f64().unwrap() as f32
}

fn fbool(v: &Value) -> bool { fnum(v) != 0.0 }

fn params(v: &Value) -> Params {
    Params {
        look_lift: fnum(&v["look_lift"]),
        look_slope: fnum(&v["look_slope"]),
        look_brightness: fnum(&v["look_brightness"]),
        look_saturation: fnum(&v["look_saturation"]),
        look_original_hue_mix_ratio: fnum(&v["look_original_hue_mix_ratio"]),
        range_black_relative_ev: fnum(&v["range_black_relative_ev"]),
        range_white_relative_ev: fnum(&v["range_white_relative_ev"]),
        dynamic_range_scaling: fnum(&v["dynamic_range_scaling"]),
        curve_pivot_x: fnum(&v["curve_pivot_x"]),
        curve_pivot_y_linear_output: fnum(&v["curve_pivot_y_linear_output"]),
        curve_contrast_around_pivot: fnum(&v["curve_contrast_around_pivot"]),
        curve_linear_ratio_below_pivot: fnum(&v["curve_linear_ratio_below_pivot"]),
        curve_linear_ratio_above_pivot: fnum(&v["curve_linear_ratio_above_pivot"]),
        curve_toe_power: fnum(&v["curve_toe_power"]),
        curve_shoulder_power: fnum(&v["curve_shoulder_power"]),
        curve_gamma: fnum(&v["curve_gamma"]),
        auto_gamma: fnum(&v["auto_gamma"]) as i32,
        curve_target_display_black_ratio: fnum(&v["curve_target_display_black_ratio"]),
        curve_target_display_white_ratio: fnum(&v["curve_target_display_white_ratio"]),
        base_primaries: fnum(&v["base_primaries"]) as i32,
        disable_primaries_adjustments: fnum(&v["disable_primaries_adjustments"]) as i32,
        red_inset: fnum(&v["red_inset"]),
        red_rotation: fnum(&v["red_rotation"]),
        green_inset: fnum(&v["green_inset"]),
        green_rotation: fnum(&v["green_rotation"]),
        blue_inset: fnum(&v["blue_inset"]),
        blue_rotation: fnum(&v["blue_rotation"]),
        master_outset_ratio: fnum(&v["master_outset_ratio"]),
        master_unrotation_ratio: fnum(&v["master_unrotation_ratio"]),
        red_outset: fnum(&v["red_outset"]),
        red_unrotation: fnum(&v["red_unrotation"]),
        green_outset: fnum(&v["green_outset"]),
        green_unrotation: fnum(&v["green_unrotation"]),
        blue_outset: fnum(&v["blue_outset"]),
        blue_unrotation: fnum(&v["blue_unrotation"]),
        completely_reverse_primaries: fnum(&v["completely_reverse_primaries"]) as i32,
    }
}

/// `commit_data` object, keyed by `<struct>.<field>`.
fn expected_tone(v: &Value) -> ToneMappingParams {
    let g = |n: &str| fnum(&v[format!("tone_mapping.{n}")]);
    ToneMappingParams {
        black_relative_ev: g("black_relative_ev"),
        white_relative_ev: g("white_relative_ev"),
        range_in_ev: g("range_in_ev"),
        curve_gamma: g("curve_gamma"),
        pivot_x: g("pivot_x"),
        pivot_y: g("pivot_y"),
        target_black: g("target_black"),
        toe_power: g("toe_power"),
        toe_transition_x: g("toe_transition_x"),
        toe_transition_y: g("toe_transition_y"),
        toe_scale: g("toe_scale"),
        need_convex_toe: fbool(&v["tone_mapping.need_convex_toe"]),
        toe_fallback_coefficient: g("toe_fallback_coefficient"),
        toe_fallback_power: g("toe_fallback_power"),
        slope: g("slope"),
        intercept: g("intercept"),
        target_white: g("target_white"),
        shoulder_power: g("shoulder_power"),
        shoulder_transition_x: g("shoulder_transition_x"),
        shoulder_transition_y: g("shoulder_transition_y"),
        shoulder_scale: g("shoulder_scale"),
        need_concave_shoulder: fbool(&v["tone_mapping.need_concave_shoulder"]),
        shoulder_fallback_coefficient: g("shoulder_fallback_coefficient"),
        shoulder_fallback_power: g("shoulder_fallback_power"),
        look_lift: g("look_lift"),
        look_slope: g("look_slope"),
        look_power: g("look_power"),
        look_saturation: g("look_saturation"),
        look_original_hue_mix_ratio: g("look_original_hue_mix_ratio"),
        look_tuned: fbool(&v["tone_mapping.look_tuned"]),
        restore_hue: fbool(&v["tone_mapping.restore_hue"]),
    }
}

fn expected_primaries(v: &Value) -> PrimariesParams {
    let a = |n: &str| [fnum(&v[format!("primaries.{n}")][0]), fnum(&v[format!("primaries.{n}")][1]),
                       fnum(&v[format!("primaries.{n}")][2])];
    PrimariesParams {
        base_primaries: v["primaries.base_primaries"].as_i64().unwrap() as i32,
        inset: a("inset"),
        rotation: a("rotation"),
        master_outset_ratio: fnum(&v["primaries.master_outset_ratio"]),
        master_unrotation_ratio: fnum(&v["primaries.master_unrotation_ratio"]),
        outset: a("outset"),
        unrotation: a("unrotation"),
    }
}

fn bits(x: f32) -> String { format!("0x{:08x}", x.to_bits()) }

fn diff_f32(name: &str, a: f32, b: f32, out: &mut Vec<String>) {
    if a.to_bits() != b.to_bits() {
        out.push(format!("{name}: actual={} {} expected={} {}", bits(a), a, bits(b), b));
    }
}

fn diff_bool(name: &str, a: bool, b: bool, out: &mut Vec<String>) {
    if a != b {
        out.push(format!("{name}: actual={a} expected={b}"));
    }
}

fn diff_data(actual: &Data, expected: &Data, out: &mut Vec<String>) {
    let (a, e) = (&actual.tone_mapping, &expected.tone_mapping);
    diff_f32("tone_mapping.black_relative_ev", a.black_relative_ev, e.black_relative_ev, out);
    diff_f32("tone_mapping.white_relative_ev", a.white_relative_ev, e.white_relative_ev, out);
    diff_f32("tone_mapping.range_in_ev", a.range_in_ev, e.range_in_ev, out);
    diff_f32("tone_mapping.curve_gamma", a.curve_gamma, e.curve_gamma, out);
    diff_f32("tone_mapping.pivot_x", a.pivot_x, e.pivot_x, out);
    diff_f32("tone_mapping.pivot_y", a.pivot_y, e.pivot_y, out);
    diff_f32("tone_mapping.target_black", a.target_black, e.target_black, out);
    diff_f32("tone_mapping.toe_power", a.toe_power, e.toe_power, out);
    diff_f32("tone_mapping.toe_transition_x", a.toe_transition_x, e.toe_transition_x, out);
    diff_f32("tone_mapping.toe_transition_y", a.toe_transition_y, e.toe_transition_y, out);
    diff_f32("tone_mapping.toe_scale", a.toe_scale, e.toe_scale, out);
    diff_bool("tone_mapping.need_convex_toe", a.need_convex_toe, e.need_convex_toe, out);
    diff_f32("tone_mapping.toe_fallback_coefficient", a.toe_fallback_coefficient,
             e.toe_fallback_coefficient, out);
    diff_f32("tone_mapping.toe_fallback_power", a.toe_fallback_power, e.toe_fallback_power, out);
    diff_f32("tone_mapping.slope", a.slope, e.slope, out);
    diff_f32("tone_mapping.intercept", a.intercept, e.intercept, out);
    diff_f32("tone_mapping.target_white", a.target_white, e.target_white, out);
    diff_f32("tone_mapping.shoulder_power", a.shoulder_power, e.shoulder_power, out);
    diff_f32("tone_mapping.shoulder_transition_x", a.shoulder_transition_x,
             e.shoulder_transition_x, out);
    diff_f32("tone_mapping.shoulder_transition_y", a.shoulder_transition_y,
             e.shoulder_transition_y, out);
    diff_f32("tone_mapping.shoulder_scale", a.shoulder_scale, e.shoulder_scale, out);
    diff_bool("tone_mapping.need_concave_shoulder", a.need_concave_shoulder,
              e.need_concave_shoulder, out);
    diff_f32("tone_mapping.shoulder_fallback_coefficient", a.shoulder_fallback_coefficient,
             e.shoulder_fallback_coefficient, out);
    diff_f32("tone_mapping.shoulder_fallback_power", a.shoulder_fallback_power,
             e.shoulder_fallback_power, out);
    diff_f32("tone_mapping.look_lift", a.look_lift, e.look_lift, out);
    diff_f32("tone_mapping.look_slope", a.look_slope, e.look_slope, out);
    diff_f32("tone_mapping.look_power", a.look_power, e.look_power, out);
    diff_f32("tone_mapping.look_saturation", a.look_saturation, e.look_saturation, out);
    diff_f32("tone_mapping.look_original_hue_mix_ratio", a.look_original_hue_mix_ratio,
             e.look_original_hue_mix_ratio, out);
    diff_bool("tone_mapping.look_tuned", a.look_tuned, e.look_tuned, out);
    diff_bool("tone_mapping.restore_hue", a.restore_hue, e.restore_hue, out);

    let (a, e) = (&actual.primaries, &expected.primaries);
    if a.base_primaries != e.base_primaries {
        out.push(format!("primaries.base_primaries: actual={} expected={}",
                         a.base_primaries, e.base_primaries));
    }
    for c in 0..3 {
        diff_f32(&format!("primaries.inset[{c}]"), a.inset[c], e.inset[c], out);
        diff_f32(&format!("primaries.rotation[{c}]"), a.rotation[c], e.rotation[c], out);
        diff_f32(&format!("primaries.outset[{c}]"), a.outset[c], e.outset[c], out);
        diff_f32(&format!("primaries.unrotation[{c}]"), a.unrotation[c], e.unrotation[c], out);
    }
    diff_f32("primaries.master_outset_ratio", a.master_outset_ratio, e.master_outset_ratio, out);
    diff_f32("primaries.master_unrotation_ratio", a.master_unrotation_ratio,
             e.master_unrotation_ratio, out);
}

fn ordered(x: f32) -> u32 {
    let b = x.to_bits();
    if b & 0x8000_0000 != 0 { !b } else { b | 0x8000_0000 }
}

fn read_f32(p: &Path) -> Vec<f32> {
    let b = fs::read(p).unwrap();
    assert_eq!(b.len() % 4, 0);
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn pipe_profile(v: &Value) -> &'static Profile {
    // Every capture uses either the pipeline's linear Rec.2020 work profile or, for the cases that
    // exercise the non-identity `pipe_to_base` path, darktable profile enum 3 = linear Rec.709.
    match v["working_profile_enum"].as_i64().unwrap_or(-1) {
        3 => WORK_REC709,
        _ => WORK_REC2020,
    }
}

fn meta_paths() -> Vec<PathBuf> {
    let mut metas = fs::read_dir(FIXTURES).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
        .collect::<Vec<_>>();
    metas.sort();
    metas
}

/// First gate: `commit_data` must be bit-exact on every fixture.
#[test]
fn gate1_commit_data_is_bit_exact() {
    let mut mismatches = Vec::new();
    let mut rows = 0;
    for meta in meta_paths() {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        let actual = commit_params(&params(&v["params"]));
        let expected = Data {
            tone_mapping: expected_tone(&v["commit_data"]),
            primaries: expected_primaries(&v["commit_data"]),
        };
        let mut diffs = Vec::new();
        diff_data(&actual, &expected, &mut diffs);
        rows += 1;
        eprintln!("{stem}: {} field diffs", diffs.len());
        if !diffs.is_empty() {
            mismatches.push(format!("{stem}:\n  {}", diffs.join("\n  ")));
        }
    }
    eprintln!("gate 1: {rows} fixtures");
    assert!(mismatches.is_empty(), "commit_data mismatches:\n{}", mismatches.join("\n"));
}

/// Fixtures whose RGB lanes are not parity data, by their own capture contract. Each entry is asserted
/// on a defined property instead of on RGB (see the result file).
const UNDEFINED_RGB: &[(&str, &str)] = &[(
    "synthetic__singular-outbound",
    "all outbound primary rays scale to zero, so `_create_matrices` inverts a rank-1 matrix; \
     `mat3SSEinv` fails and leaves `rendering_to_base_transposed` as its caller's stack contents \
     (`agx.c:1319`, return code discarded). The fixture note says: \"Capture inversion failure and \
     status, without treating undefined RGB as parity data.\"",
)];

/// Second gate: channels 0-2 bit-exact on every case, alpha copied.
#[test]
fn gate2_pixels_are_bit_exact() {
    let mut failures = Vec::new();
    let mut rows = 0;
    let mut exempt = 0;
    for meta in meta_paths() {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        let data = Data {
            tone_mapping: expected_tone(&v["commit_data"]),
            primaries: expected_primaries(&v["commit_data"]),
        };
        let input = read_f32(&meta.with_extension("in.f32"));
        let expected = read_f32(&meta.with_extension("out.f32"));
        let pixels = v["w"].as_u64().unwrap() as usize * v["h"].as_u64().unwrap() as usize;
        assert_eq!(input.len(), pixels * 4, "{stem} input length");
        assert_eq!(expected.len(), input.len(), "{stem} output length");
        let mut actual = vec![0.0f32; input.len()];
        process(&data, pipe_profile(&v), &input, pixels, &mut actual);

        if let Some((_, why)) = UNDEFINED_RGB.iter().find(|(n, _)| *n == stem) {
            // The defined properties: the port must take the same failed-inversion branch, and alpha must
            // still be exact.
            let pipe = pipe_profile(&v);
            let base = lx_op_agx::base_profile_of(&data, pipe);
            let (_, _, _, _, singular) =
                lx_op_agx::create_matrices_checked(&data.primaries, pipe, base);
            assert!(singular, "{stem}: expected the outbound inversion to fail");
            for i in 0..pixels {
                assert_eq!(actual[i * 4 + 3].to_bits(), expected[i * 4 + 3].to_bits(),
                           "{stem}: alpha at pixel {i}");
            }
            eprintln!("{stem}: UNDEFINED RGB — {why}");
            exempt += 1;
            continue;
        }

        let (mut max_abs, mut max_ulp, mut worst) = (0.0f32, 0u32, 0usize);
        let mut alpha_ulp = 0u32;
        for (i, (&a, &b)) in actual.iter().zip(&expected).enumerate() {
            let u = ordered(a).abs_diff(ordered(b));
            if i % 4 == 3 {
                alpha_ulp = alpha_ulp.max(u);
                continue;
            }
            let e = (a - b).abs();
            if e > max_abs || (e == max_abs && u > max_ulp) {
                max_abs = e;
                worst = i;
            }
            max_ulp = max_ulp.max(u);
        }
        rows += 1;
        eprintln!("{stem}: max_abs={max_abs:.9e} max_ulp={max_ulp} worst_pixel={} channel={} \
                   expected={} actual={} alpha_ulp={alpha_ulp}",
                  worst / 4, worst % 4, expected[worst], actual[worst]);
        if max_ulp != 0 || alpha_ulp != 0 {
            failures.push(format!("{stem}: max_abs={max_abs:.9e} max_ulp={max_ulp} worst pixel {} \
                                   channel {} expected={} actual={} alpha_ulp={alpha_ulp}",
                                  worst / 4, worst % 4, expected[worst], actual[worst]));
        }
    }
    eprintln!("gate 2: {rows} fixtures, {exempt} undefined-RGB exemption(s)");
    assert!(failures.is_empty(), "pixel mismatches:\n{}", failures.join("\n"));
}
