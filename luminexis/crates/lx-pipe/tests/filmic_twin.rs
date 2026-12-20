use lx_op_filmicrgb::{
    color::LIN_REC2020,
    commit_params,
    pixels::{process, Ctx},
    Params,
};
use lx_pipe::gpu::GpuPipe;
#[test]
fn filmic_pointwise_smoke() {
    let mut pipe = GpuPipe::new().unwrap();
    let input = [0.1, 0.2, 0.3, 1.0, 1.0, 0.5, 0.25, 1.0];
    let ctx = Ctx {
        roi_width: 2,
        roi_height: 1,
        roi_scale: 1.0,
        iscale: 1.0,
        buf_w: 2,
        buf_h: 1,
        fast_pipe: false,
        work: Some(&LIN_REC2020),
        export: Some(&LIN_REC2020),
    };
    for version in 0..5 {
        for preserve_color in 0..6 {
            let d = commit_params(&Params {
                version,
                preserve_color,
                enable_highlight_reconstruction: 0,
                ..Params::default()
            });
            let mut cpu = [0.0; 8];
            process(&d, &ctx, &input, 2, &mut cpu);
            let gpu = pipe.eval_filmic(&input, &d, &ctx).unwrap();
            for i in [0, 1, 2, 4, 5, 6] {
                assert!(
                    (cpu[i] - gpu[i]).abs() < 1e-5,
                    "version {version} method {preserve_color}: cpu={cpu:?} gpu={gpu:?}"
                );
            }
        }
    }
}

use serde_json::Value;
use std::{fs, path::PathBuf};
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../ports/fixtures/filmicrgb");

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
pub fn meta_paths() -> Vec<PathBuf> {
    let mut metas = fs::read_dir(FIXTURES)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json"))
        .collect::<Vec<_>>();
    metas.sort();
    metas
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

// Lane 3 is undefined on the CPU path; compare RGB only.

#[test]
fn filmic_fixture_gate() {
    let mut pipe = GpuPipe::new().unwrap();
    let mut maxima = [(0.0f32, 0u32); 2];
    let mut failures = Vec::new();
    let mut counts = [0usize; 2];
    for meta in meta_paths() {
        let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
        let d = commit_params(&params(&v["params"]));
        let input = read_f32(&meta.with_extension("in.f32"));

        let w = v["w"].as_u64().unwrap() as usize;
        let h = v["h"].as_u64().unwrap() as usize;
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
        let mut expected = vec![0.0; input.len()];
        process(&d, &ctx, &input, w * h, &mut expected);
        let gpu = pipe.eval_filmic(&input, &d, &ctx).unwrap();
        let mut max_abs = 0.0f32;
        let mut max_ulp = 0u32;
        let mut worst = 0usize;
        for (i, (a, b)) in gpu
            .chunks_exact(4)
            .zip(expected.chunks_exact(4))
            .enumerate()
        {
            for c in 0..3 {
                if a[c].to_bits() == b[c].to_bits() {
                    continue;
                }
                let abs = if a[c].is_finite() && b[c].is_finite() {
                    (a[c] - b[c]).abs()
                } else {
                    f32::INFINITY
                };
                if abs > max_abs {
                    max_abs = abs;
                    worst = i;
                }
                max_ulp = max_ulp.max(ordered(a[c]).abs_diff(ordered(b[c])));
            }
        }
        let category = usize::from(d.enable_highlight_reconstruction != 0);
        counts[category] += 1;
        maxima[category].0 = maxima[category].0.max(max_abs);
        maxima[category].1 = maxima[category].1.max(max_ulp);
        let name = meta.file_stem().unwrap().to_string_lossy();
        println!("{name} recon={category} max_abs={max_abs:e} max_ulp={max_ulp}");
        if max_abs > 1e-5 {
            println!(
                "worst {worst} input={:?} cpu={:?} gpu={:?}",
                &input[4 * worst..4 * worst + 3],
                &expected[4 * worst..4 * worst + 3],
                &gpu[4 * worst..4 * worst + 3]
            );
            failures.push(name.into_owned());
        }
    }
    println!("recon off/on counts={counts:?} maxima={maxima:?}");
    assert_eq!(counts, [162, 35]);
    assert!(
        failures.is_empty(),
        "outside provisional 1e-5 absolute gate: {failures:?}"
    );
}

#[test]
fn filmic_selected_in_live_tail() {
    use lx_pipe::gpu::{encode_rgba8, EncodeLut, Stage};
    let mut pipe = GpuPipe::new().unwrap();
    let (w, h) = (13, 3);
    let input: Vec<f32> = (0..w * h)
        .flat_map(|i| {
            [
                0.8 + i as f32 * 0.15,
                0.6 + i as f32 * 0.12,
                0.3 + i as f32 * 0.08,
                1.0,
            ]
        })
        .collect();
    pipe.upload_rgba(&input, w as u32, h as u32).unwrap();
    let ctx = Ctx {
        roi_width: w,
        roi_height: h,
        roi_scale: 1.0,
        iscale: 1.0,
        buf_w: w as u32,
        buf_h: h as u32,
        fast_pipe: false,
        work: Some(&LIN_REC2020),
        export: Some(&LIN_REC2020),
    };
    for reconstruction in [0, 1] {
        let d = commit_params(&Params {
            enable_highlight_reconstruction: reconstruction,
            reconstruct_threshold: -3.0,
            ..Params::default()
        });
        pipe.set_filmic(&d, ctx.work, ctx.export).unwrap();
        let report = pipe.run().unwrap();
        assert!(report.stages.contains(&Stage::Filmic));
        let tone_input = pipe.read_sigmoid().unwrap();
        assert_eq!(tone_input, pipe.read_basecurve().unwrap());
        if reconstruction != 0 {
            let (_, clips) = lx_op_filmicrgb::pixels::mask_clipped_pixels(
                &tone_input,
                d.normalize,
                d.reconstruct_feather,
                w,
                h,
            );
            assert!(clips > 9);
        }
        let mut cpu = vec![0.0; input.len()];
        process(&d, &ctx, &tone_input, w * h, &mut cpu);
        let mut encoded = vec![0; input.len()];
        encode_rgba8(&cpu, &EncodeLut::new(), &mut encoded);
        let gpu = pipe.read_display().unwrap();
        assert!(gpu.iter().zip(encoded).all(|(a, b)| a.abs_diff(b) <= 1));
    }
    pipe.disable_filmic();
    pipe.run().unwrap();
    assert_eq!(pipe.uploads(), 1);
}

/// Full-resolution GPU stage timing without RAW import or CPU oracle rendering.
#[test]
#[ignore = "full-resolution GPU benchmark"]
fn filmic_fixture_timing() {
    use lx_pipe::gpu::Stage;
    let names = ["leica_m10", "nikon_z6_2"];
    let selected = std::env::var("LX_FILMIC_TIMING_FIXTURE").ok();
    assert!(selected.as_deref().is_none_or(|name| names.contains(&name)));
    // Measure all pointwise cases before allocating the reconstruction planes.
    for reconstruction in [0, 1] {
        for name in names {
            if selected.as_deref().is_some_and(|value| value != name) {
                continue;
            }
            let meta = PathBuf::from(FIXTURES).join(format!(
                "{name}__enable_highlight_reconstruction-1_full.json"
            ));
            let v: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
            let input = read_f32(&meta.with_extension("in.f32"));
            let w = v["w"].as_u64().unwrap() as u32;
            let h = v["h"].as_u64().unwrap() as u32;
            let mut pipe = GpuPipe::new().unwrap();
            pipe.upload_rgba(&input, w, h).unwrap();
            let d = commit_params(&Params {
                enable_highlight_reconstruction: reconstruction,
                reconstruct_threshold: -3.0,
                ..Params::default()
            });
            if reconstruction != 0 {
                let (_, clips) = lx_op_filmicrgb::pixels::mask_clipped_pixels(
                    &input,
                    d.normalize,
                    d.reconstruct_feather,
                    w as usize,
                    h as usize,
                );
                assert!(clips > 9, "benchmark must execute reconstruction");
            }
            let mut runs = Vec::new();
            for run in 0..6 {
                pipe.set_filmic(&d, Some(&LIN_REC2020), Some(&LIN_REC2020))
                    .unwrap();
                let report = pipe.run().unwrap();
                let ms = report
                    .stage_gpu
                    .iter()
                    .find(|(s, _)| *s == Stage::Filmic)
                    .unwrap()
                    .1
                    .as_secs_f64()
                    * 1000.0;
                if run != 0 {
                    runs.push(ms);
                }
            }
            runs.sort_by(f64::total_cmp);
            println!(
                "{name} {w}x{h} recon={reconstruction}: p50 {:.3} ms, samples {runs:?}",
                runs[2]
            );
        }
    }
}
