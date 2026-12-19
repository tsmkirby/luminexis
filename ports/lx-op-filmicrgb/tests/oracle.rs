use lx_op_filmicrgb::{commit_params, Data, Params, Spline};
use serde_json::Value;
use std::{fs, path::PathBuf};

const FIXTURES: &str = r"C:\Dev\LUMINEXIS\ports\fixtures\filmicrgb";

/// Fixture numbers are either a bare number or `{v, bits}`; `bits` is the
/// authoritative f32 (the agx lesson: it is a hex spelling of the value, not a
/// little-endian memory image).
fn fnum(v: &Value) -> f32 {
    if let Some(bits) = v.get("bits").and_then(Value::as_str) {
        return f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap());
    }
    if let Some(n) = v.as_f64() {
        return n as f32;
    }
    panic!("unexpected fixture value {v}");
}

fn inum(v: &Value) -> i32 {
    if let Some(n) = v.as_i64() {
        return n as i32;
    }
    fnum(v) as i32
}

pub fn params(v: &Value) -> Params {
    let c = |n: &str| fnum(&v[n]);
    let i = |n: &str| inum(&v[n]);
    Params {
        grey_point_source: c("grey_point_source"),
        black_point_source: c("black_point_source"),
        white_point_source: c("white_point_source"),
        reconstruct_threshold: c("reconstruct_threshold"),
        reconstruct_feather: c("reconstruct_feather"),
        reconstruct_bloom_vs_details: c("reconstruct_bloom_vs_details"),
        reconstruct_grey_vs_color: c("reconstruct_grey_vs_color"),
        reconstruct_structure_vs_texture: c("reconstruct_structure_vs_texture"),
        security_factor: c("security_factor"),
        grey_point_target: c("grey_point_target"),
        black_point_target: c("black_point_target"),
        white_point_target: c("white_point_target"),
        output_power: c("output_power"),
        latitude: c("latitude"),
        contrast: c("contrast"),
        saturation: c("saturation"),
        balance: c("balance"),
        noise_level: c("noise_level"),
        preserve_color: i("preserve_color"),
        version: i("version"),
        auto_hardness: i("auto_hardness"),
        custom_grey: i("custom_grey"),
        high_quality_reconstruction: i("high_quality_reconstruction"),
        noise_distribution: i("noise_distribution"),
        shadows: i("shadows"),
        highlights: i("highlights"),
        compensate_icc_black: i("compensate_icc_black"),
        spline_version: i("spline_version"),
        enable_highlight_reconstruction: i("enable_highlight_reconstruction"),
    }
}

/// `v[name]` is an array of `{v, bits}` objects in this fixture format.
fn av(v: &Value, n: &str, len: usize) -> Vec<f32> {
    (0..len).map(|i| fnum(&v[n][i])).collect()
}

fn expected(v: &Value) -> Data {
    let g = |n: &str| fnum(&v[n]);
    let x = av(v, "spline.x", 5);
    let y = av(v, "spline.y", 5);
    let mut s = Spline::default();
    let m: [Vec<f32>; 5] = [
        av(v, "spline.M1", 4),
        av(v, "spline.M2", 4),
        av(v, "spline.M3", 4),
        av(v, "spline.M4", 4),
        av(v, "spline.M5", 4),
    ];
    for k in 0..4 {
        s.m1[k] = m[0][k];
        s.m2[k] = m[1][k];
        s.m3[k] = m[2][k];
        s.m4[k] = m[3][k];
        s.m5[k] = m[4][k];
    }
    s.latitude_min = x[1];
    s.latitude_max = x[3];
    s.x.copy_from_slice(&x);
    s.y.copy_from_slice(&y);
    s.curve_type = [inum(&v["spline.type"][0]), inum(&v["spline.type"][1])];
    Data {
        max_grad: g("max_grad"),
        white_source: g("white_source"),
        grey_source: g("grey_source"),
        black_source: g("black_source"),
        reconstruct_threshold: g("reconstruct_threshold"),
        reconstruct_feather: g("reconstruct_feather"),
        reconstruct_bloom_vs_details: g("reconstruct_bloom_vs_details"),
        reconstruct_grey_vs_color: g("reconstruct_grey_vs_color"),
        reconstruct_structure_vs_texture: g("reconstruct_structure_vs_texture"),
        normalize: g("normalize"),
        dynamic_range: g("dynamic_range"),
        saturation: g("saturation"),
        output_power: g("output_power"),
        contrast: g("contrast"),
        sigma_toe: g("sigma_toe"),
        sigma_shoulder: g("sigma_shoulder"),
        noise_level: g("noise_level"),
        preserve_color: inum(&v["preserve_color"]),
        version: inum(&v["version"]),
        spline_version: inum(&v["spline_version"]),
        high_quality_reconstruction: inum(&v["high_quality_reconstruction"]),
        spline: s,
        noise_distribution: inum(&v["noise_distribution"]),
        enable_highlight_reconstruction: inum(&v["enable_highlight_reconstruction"]),
    }
}

fn bits(x: f32) -> String {
    format!("0x{:08x}", x.to_bits())
}

fn diff_f32(name: &str, a: f32, b: f32, out: &mut Vec<String>) {
    if a.to_bits() != b.to_bits() {
        out.push(format!(
            "{name}: actual={} {} expected={} {}",
            bits(a),
            a,
            bits(b),
            b
        ));
    }
}

fn diff_i32(name: &str, a: i32, b: i32, out: &mut Vec<String>) {
    if a != b {
        out.push(format!("{name}: actual={a} expected={b}"));
    }
}

fn diff_data(a: &Data, e: &Data, out: &mut Vec<String>) {
    diff_f32("grey_source", a.grey_source, e.grey_source, out);
    diff_f32("black_source", a.black_source, e.black_source, out);
    diff_f32(
        "reconstruct_threshold",
        a.reconstruct_threshold,
        e.reconstruct_threshold,
        out,
    );
    diff_f32(
        "reconstruct_feather",
        a.reconstruct_feather,
        e.reconstruct_feather,
        out,
    );
    diff_f32(
        "reconstruct_bloom_vs_details",
        a.reconstruct_bloom_vs_details,
        e.reconstruct_bloom_vs_details,
        out,
    );
    diff_f32(
        "reconstruct_grey_vs_color",
        a.reconstruct_grey_vs_color,
        e.reconstruct_grey_vs_color,
        out,
    );
    diff_f32(
        "reconstruct_structure_vs_texture",
        a.reconstruct_structure_vs_texture,
        e.reconstruct_structure_vs_texture,
        out,
    );
    diff_f32("normalize", a.normalize, e.normalize, out);
    diff_f32("dynamic_range", a.dynamic_range, e.dynamic_range, out);
    diff_f32("saturation", a.saturation, e.saturation, out);
    diff_f32("output_power", a.output_power, e.output_power, out);
    diff_f32("contrast", a.contrast, e.contrast, out);
    diff_f32("sigma_toe", a.sigma_toe, e.sigma_toe, out);
    diff_f32("sigma_shoulder", a.sigma_shoulder, e.sigma_shoulder, out);
    diff_f32("noise_level", a.noise_level, e.noise_level, out);
    diff_i32("preserve_color", a.preserve_color, e.preserve_color, out);
    diff_i32("version", a.version, e.version, out);
    diff_i32("spline_version", a.spline_version, e.spline_version, out);
    diff_i32(
        "high_quality_reconstruction",
        a.high_quality_reconstruction,
        e.high_quality_reconstruction,
        out,
    );
    diff_i32(
        "noise_distribution",
        a.noise_distribution,
        e.noise_distribution,
        out,
    );
    diff_i32(
        "enable_highlight_reconstruction",
        a.enable_highlight_reconstruction,
        e.enable_highlight_reconstruction,
        out,
    );
    for k in 0..4 {
        diff_f32(
            &format!("spline.M1[{k}]"),
            a.spline.m1[k],
            e.spline.m1[k],
            out,
        );
        diff_f32(
            &format!("spline.M2[{k}]"),
            a.spline.m2[k],
            e.spline.m2[k],
            out,
        );
        diff_f32(
            &format!("spline.M3[{k}]"),
            a.spline.m3[k],
            e.spline.m3[k],
            out,
        );
        diff_f32(
            &format!("spline.M4[{k}]"),
            a.spline.m4[k],
            e.spline.m4[k],
            out,
        );
        diff_f32(
            &format!("spline.M5[{k}]"),
            a.spline.m5[k],
            e.spline.m5[k],
            out,
        );
    }
    // `spline.latitude_min` / `spline.latitude_max` in the JSON are NOT the
    // spline fields: `plan.rs:619` emits them from `fl(20)`/`fl(21)`, i.e. data
    // bytes 80 and 84 (`high_quality_reconstruction` and padding), so every
    // fixture says 1.4e-45 / 0. The real fields are at spline offsets 80 and 84
    // (data 208 / 212) and are bit-identical to `spline.x[1]` / `spline.x[3]`,
    // which are compared below; `latitude_fields_are_the_x_nodes` proves it from
    // the captured hex.
    for k in 0..5 {
        diff_f32(&format!("spline.x[{k}]"), a.spline.x[k], e.spline.x[k], out);
        diff_f32(&format!("spline.y[{k}]"), a.spline.y[k], e.spline.y[k], out);
    }
    diff_i32(
        "spline.type[0]",
        a.spline.curve_type[0],
        e.spline.curve_type[0],
        out,
    );
    diff_i32(
        "spline.type[1]",
        a.spline.curve_type[1],
        e.spline.curve_type[1],
        out,
    );
    // Fields the fixture records but `commit_params` never writes.
    let _ = (&a.max_grad, &a.white_source);
}

pub fn meta_paths() -> Vec<PathBuf> {
    let mut metas = fs::read_dir(FIXTURES)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
        .collect::<Vec<_>>();
    metas.sort();
    metas
}

#[test]
fn gate1_commit_data_is_bit_exact() {
    let mut failures = Vec::new();
    let mut rows = 0;
    for meta in meta_paths() {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        let actual = commit_params(&params(&v["params"]));
        let want = expected(&v["commit_data"]);
        let mut diffs = Vec::new();
        diff_data(&actual, &want, &mut diffs);
        rows += 1;
        if !diffs.is_empty() {
            eprintln!("{stem}: {} field diffs", diffs.len());
            failures.push(format!("{stem}:\n  {}", diffs.join("\n  ")));
        }
    }
    eprintln!("gate 1: {rows} fixtures, {} with diffs", failures.len());
    assert!(
        failures.is_empty(),
        "commit_data mismatches:\n{}",
        failures.join("\n")
    );
}

fn ordered(x: f32) -> u32 {
    let b = x.to_bits();
    if b & 0x8000_0000 != 0 {
        !b
    } else {
        b | 0x8000_0000
    }
}

pub fn read_f32(p: &std::path::Path) -> Vec<f32> {
    let b = fs::read(p).unwrap();
    assert_eq!(b.len() % 4, 0);
    b.chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

pub fn num_or(v: &Value, name: &str, default: f32) -> f32 {
    match v.get(name) {
        Some(x) if x.is_object() => fnum(x),
        Some(x) => x.as_f64().unwrap() as f32,
        None => default,
    }
}

/// Work-profile key. `-1` means "the pipe's own", which every capture set to
/// linear Rec.2020; `-2` means no profile at all; `>= 0` is a darktable
/// profile type.
pub fn work_profile(v: &Value) -> Option<lx_op_filmicrgb::color::Profile> {
    match v.as_i64() {
        Some(-2) => None,
        Some(e) if e >= 0 => lx_op_filmicrgb::color::profile_for(e),
        _ => lx_op_filmicrgb::color::profile_for(4),
    }
}

/// Output-profile key. `plan.rs:470-472`: a synthetic case defaults
/// `$outputProfile` to linear Rec.2020 (type 4) because the real export pipe
/// (`dtb_render_filter`) installs that as its *output* profile. The image
/// fixtures do not record the key at all but come from that same pipe, so they
/// default to it too. `$outputProfile: null` captures as `-1` and means no
/// output profile (`export_profile == NULL`).
pub fn out_profile(v: &Value) -> Option<lx_op_filmicrgb::color::Profile> {
    match v.as_i64() {
        None => lx_op_filmicrgb::color::profile_for(4),
        Some(-1) | Some(-2) => None,
        Some(e) => lx_op_filmicrgb::color::profile_for(e),
    }
}

/// Gate 2: channels 0-2 bit-exact on every case. Lane 3 is undefined on the
/// CPU path (dossier "GPU and compiler evidence"; P4-04 measured repeats
/// differing by ~1e-10 there), so it is not compared.
#[test]
fn gate2_pixels_are_bit_exact() {
    use lx_op_filmicrgb::pixels::{process, Ctx};
    let mut failures = Vec::new();
    let mut rows = 0;
    let mut lanes = 0usize;
    for meta in meta_paths() {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let stem = meta.file_stem().unwrap().to_string_lossy().to_string();
        let data = commit_params(&params(&v["params"]));
        let input = read_f32(&meta.with_extension("in.f32"));
        let expected = read_f32(&meta.with_extension("out.f32"));
        let w = v["w"].as_u64().unwrap() as usize;
        let h = v["h"].as_u64().unwrap() as usize;
        let pixels = w * h;
        assert_eq!(input.len(), pixels * 4, "{stem} input length");
        assert_eq!(expected.len(), input.len(), "{stem} output length");

        let work = work_profile(&v["working_profile_enum"]);
        let export = out_profile(&v["output_profile_enum"]);
        let (buf_w, buf_h) = match v.get("full_buffer_wh").and_then(Value::as_array) {
            Some(a) => (a[0].as_u64().unwrap() as u32, a[1].as_u64().unwrap() as u32),
            None => (w as u32, h as u32),
        };
        let ctx = Ctx {
            roi_width: w,
            roi_height: h,
            roi_scale: num_or(&v, "roi_scale", 1.0),
            iscale: num_or(&v, "iscale", 1.0),
            buf_w,
            buf_h,
            fast_pipe: v.get("fast_pipe").and_then(Value::as_bool).unwrap_or(false),
            work: work.as_ref(),
            export: export.as_ref(),
        };

        let mut actual = input.clone();
        process(&data, &ctx, &input, pixels, &mut actual);

        let (mut max_abs, mut max_ulp, mut worst) = (0.0f32, 0u32, 0usize);
        let mut differing = 0usize;
        for i in 0..pixels {
            for c in 0..3 {
                let k = i * 4 + c;
                let (a, b) = (actual[k], expected[k]);
                if a.to_bits() == b.to_bits() {
                    continue;
                }
                differing += 1;
                let u = ordered(a).abs_diff(ordered(b));
                let e = (a - b).abs();
                if e > max_abs || (e == max_abs && u > max_ulp) {
                    max_abs = e;
                    worst = k;
                }
                max_ulp = max_ulp.max(u);
            }
        }
        lanes += pixels;
        rows += 1;
        if differing != 0 {
            eprintln!(
                "{stem}: differing={differing} max_abs={max_abs:.9e} max_ulp={max_ulp} worst_pixel={} channel={} expected={} actual={}",
                worst / 4, worst % 4, expected[worst], actual[worst]
            );
            failures.push(format!(
                "{stem}: differing={differing} max_abs={max_abs:.9e} max_ulp={max_ulp} worst pixel {} channel {} expected={} actual={}",
                worst / 4, worst % 4, expected[worst], actual[worst]
            ));
        }
    }
    eprintln!("gate 2: {rows} fixtures, {lanes} RGB pixels");
    assert!(
        failures.is_empty(),
        "pixel mismatches:\n{}",
        failures.join("\n")
    );
}
