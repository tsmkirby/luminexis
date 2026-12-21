use lx_op_flip::{Rect, process};
use lx_pipe::gpu::GpuPipe;
use std::path::PathBuf;

/// Exercise normal WGSL compilation on the same headless Vulkan adapter by
/// omitting the optional SPIR-V passthrough feature from the test device.
fn test_pipe() -> GpuPipe {
    if std::env::var_os("LX_P471_WGSL").is_none() {
        return GpuPipe::new().unwrap();
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN))
        .into_iter()
        .find(|a| a.get_info().device_type == wgpu::DeviceType::DiscreteGpu)
        .unwrap();
    let requested = if std::env::var_os("LX_P471_WGSL").is_some_and(|v| v == "f32") {
        wgpu::Features::TIMESTAMP_QUERY
    } else {
        wgpu::Features::SHADER_F64 | wgpu::Features::TIMESTAMP_QUERY
    };
    let features = adapter.features() & requested;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .unwrap();
    GpuPipe::with_core(lx_pipe::gpu::Core::from_device(
        device,
        queue,
        adapter.get_info(),
    ))
    .unwrap()
}
#[test]
fn flip_fixtures_bit_exact() {
    let mut pipe = test_pipe();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../ports/fixtures/flip");
    let mut cases = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if !name.ends_with(".json")
            || !(name.starts_with("orientation-all-eight_")
                || name.starts_with("tiling-and-opencl-"))
            || name.contains("__opencl")
        {
            continue;
        }
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let Some(desc) = v.get("process") else {
            continue;
        };
        let roi = &desc["roi_in"];
        let w = roi["w"].as_i64().unwrap() as i32;
        let h = roi["h"].as_i64().unwrap() as i32;
        let o = name
            .split(['-', '_'])
            .find_map(|s| s.strip_prefix('o')?.strip_suffix('y')?.parse::<i32>().ok())
            .unwrap();
        let stem = name.strip_suffix(".json").unwrap();
        for (suffix, channels) in [("in.f32", 4), ("mask_in.f32", 1)] {
            let path = dir.join(format!("{stem}.{suffix}"));
            if !path.exists() {
                continue;
            }
            let bytes = std::fs::read(path).unwrap();
            let input: Vec<f32> = bytes
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            let mut expected = vec![0.0; input.len()];
            process(o, Rect::new(w, h), channels, &input, &mut expected).unwrap();
            let actual = pipe
                .eval_flip(&input, w as u32, h as u32, channels as u32, o)
                .unwrap();
            assert_eq!(actual.len(), expected.len(), "{stem}");
            for (a, b) in actual.iter().zip(&expected) {
                assert_eq!(a.to_bits(), b.to_bits(), "{stem}");
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 136);
    eprintln!("flip: {cases} planes, max abs 0, max ULP 0");
}

#[test]
fn crop_fixtures_bit_exact() {
    use lx_op_crop::{Roi, copy_image_roi};
    let mut pipe = test_pipe();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../ports/fixtures/crop");
    let mut cases = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if !name.ends_with(".json")
            || name.contains("__opencl")
            || !(name.starts_with("roi-copy-mask-and-device-")
                || name.starts_with("tile-boundaries-and-malformed-state-"))
        {
            continue;
        }
        let stem = name.strip_suffix(".json").unwrap();
        if !dir.join(format!("{stem}.in.f32")).exists() {
            continue;
        }
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let roi = |key: &str, rect: &str| {
            if let Some(a) = v[rect].as_array() {
                Roi::new(
                    a[0].as_i64().unwrap() as i32,
                    a[1].as_i64().unwrap() as i32,
                    a[2].as_i64().unwrap() as i32,
                    a[3].as_i64().unwrap() as i32,
                )
            } else {
                let r = &v["process"][key];
                Roi::new(
                    r["x"].as_i64().unwrap() as i32,
                    r["y"].as_i64().unwrap() as i32,
                    r["w"].as_i64().unwrap() as i32,
                    r["h"].as_i64().unwrap() as i32,
                )
            }
        };
        let ri = roi("roi_in", "input_rect");
        let ro = roi("roi_out", "output_rect");
        for (suffix, channels) in [("in.f32", 4), ("mask_in.f32", 1)] {
            let path = dir.join(format!("{stem}.{suffix}"));
            if !path.exists() {
                continue;
            }
            let bytes = std::fs::read(path).unwrap();
            let input: Vec<f32> = bytes
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            let mut expected = vec![0.0; (ro.width * ro.height) as usize * channels];
            copy_image_roi(channels, &input, &ri, &mut expected, &ro).unwrap();
            let actual = pipe.eval_crop(&input, ri, ro, channels as u32).unwrap();
            assert_eq!(actual.len(), expected.len(), "{stem}");
            for (a, b) in actual.iter().zip(&expected) {
                assert_eq!(a.to_bits(), b.to_bits(), "{stem}");
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 9);
    eprintln!("crop: {cases} planes, max abs 0, max ULP 0");
}

#[test]
fn gamma_normal_fixtures_bit_exact() {
    use lx_op_gamma::{Ctx, Roi, process};
    let mut pipe = test_pipe();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../ports/fixtures/gamma");
    let mut pixels = 0;
    for stem in [
        "ordinary-byte-encode_bytes",
        "ordinary-byte-encode_halfstep",
    ] {
        let bytes = std::fs::read(dir.join(format!("{stem}.in.f32"))).unwrap();
        let input: Vec<f32> = bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let width = input.len() / 4;
        let roi = Roi::new(width as i32, 1);
        let mut expected = vec![0xa5; input.len()];
        process(&input, &roi, 4, &mut expected, &roi, &Ctx::default()).unwrap();
        let actual = pipe
            .eval_gamma(&input, width as u32, 1, &Ctx::default(), 0xa5)
            .unwrap();
        assert_eq!(actual, expected, "{stem}");
        pixels += width;
    }
    assert_eq!(pixels, 784);
    eprintln!("gamma normal: {pixels} pixels, max abs 0, max code difference 0");
}

fn captured_f32(v: &serde_json::Value) -> f32 {
    if let Some(bits) = v["bits"].as_str() {
        f32::from_bits(u32::from_str_radix(bits.trim_start_matches("0x"), 16).unwrap())
    } else {
        v.as_f64().unwrap() as f32
    }
}

#[test]
fn gamma_overlay_fixtures() {
    use lx_op_gamma::{ChannelDisplay, Ctx, Roi, process};
    use std::collections::BTreeMap;
    let mut pipe = test_pipe();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../ports/fixtures/gamma");
    let mut groups: BTreeMap<(i32, bool, u32), Vec<f32>> = BTreeMap::new();
    for name in ["overlay-transfer-and-mix", "all-false-color-channels"] {
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(format!("{name}.json"))).unwrap())
                .unwrap();
        for p in v["probes"].as_array().unwrap() {
            if p.get("sector_sweep").is_some() {
                let selector = match p["channel"].as_str().unwrap() {
                    "LCh h" => 9,
                    "HSL H" => 10,
                    "Jz hz" => 15,
                    s => panic!("{s}"),
                };
                let group = groups
                    .entry((6 | (selector << 3), true, 0.3f32.to_bits()))
                    .or_default();
                for row in p["out_bytes"].as_array().unwrap() {
                    group.extend([0.5, captured_f32(&row["h"]), 0.5, 0.5]);
                }
                continue;
            }
            let flags = p["flags"].as_i64().unwrap() as i32;
            let fc = p["mode"].as_str() == Some("channel false-color")
                || p["pref"].as_str() == Some("false color");
            let mix = lx_op_gamma::clip(
                p["mix"]
                    .as_str()
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|f| !f.is_nan())
                    .unwrap_or(0.3),
            );
            let group = groups.entry((flags, fc, mix.to_bits())).or_default();
            let px = p["in_rgba"].as_array().unwrap();
            if px[0].is_array() {
                for row in px {
                    group.extend(row.as_array().unwrap().iter().map(captured_f32));
                }
            } else {
                group.extend(px.iter().map(captured_f32));
            }
        }
    }
    let mut max = 0;
    let mut differing = 0;
    let mut count = 0;
    for ((flags, fc, mix), input) in groups {
        let ctx = Ctx {
            mask_display: flags,
            channel_display: if fc {
                ChannelDisplay::FalseColor
            } else {
                ChannelDisplay::Monochrome
            },
            mask_mix: f32::from_bits(mix),
        };
        let width = input.len() / 4;
        let roi = Roi::new(width as i32, 1);
        let mut expected = vec![0xa5; input.len()];
        process(&input, &roi, 4, &mut expected, &roi, &ctx).unwrap();
        let actual = pipe
            .eval_gamma(&input, width as u32, 1, &ctx, 0xa5)
            .unwrap();
        if let Some((i, (a, b))) = actual
            .iter()
            .zip(&expected)
            .enumerate()
            .find(|(_, (a, b))| a.abs_diff(**b) > 1)
        {
            eprintln!(
                "flags {flags} fc {fc} mix {} pixel {:?} lane {}: {a} vs {b}",
                f32::from_bits(mix),
                &input[(i / 4) * 4..(i / 4) * 4 + 4],
                i % 4
            );
        }
        for (a, b) in actual.iter().zip(&expected) {
            let diff = a.abs_diff(*b);
            max = max.max(diff);
            differing += usize::from(diff != 0);
        }
        count += width;
    }
    eprintln!("gamma overlays: {count} pixels, max code error {max}, {differing} differing bytes");
    assert_eq!(count, 2073);
    assert_eq!(max, 0);
}

#[test]
fn finalscale_fixtures() {
    use lx_op_finalscale::{Interpolator, Roi, Sampling, distort_mask, process};
    use std::collections::BTreeMap;
    let mut pipe = test_pipe();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../ports/fixtures/finalscale");
    let roi = |v: &serde_json::Value| {
        Roi::new(
            v["x"].as_i64().unwrap() as i32,
            v["y"].as_i64().unwrap() as i32,
            v["w"].as_i64().unwrap() as i32,
            v["h"].as_i64().unwrap() as i32,
            captured_f32(&v["scale"]),
        )
    };
    let mut stats: BTreeMap<String, (usize, usize, f32, u32)> = BTreeMap::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if !name.ends_with(".json")
            || name.contains("__opencl")
            || name.contains("summary")
            || name.ends_with("_pixels.json")
        {
            continue;
        }
        let stem = name.strip_suffix(".json").unwrap();
        if !dir.join(format!("{stem}.out.f32")).exists()
            && !dir.join(format!("{stem}.mask_out.f32")).exists()
        {
            continue;
        }
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let kernel = Interpolator::from_name(
            v["resolved"]["name"]
                .as_str()
                .or_else(|| v["interpolator"].as_str())
                .unwrap(),
        )
        .unwrap();
        for (suffix, channels) in [("in.f32", 4), ("mask_in.f32", 1)] {
            let path = dir.join(format!("{stem}.{suffix}"));
            if !path.exists() {
                continue;
            }
            let (ri, ro, sampling) = if channels == 4 {
                let p = &v["process"];
                if p.is_null() {
                    continue;
                }
                let sampling = if let Some(t) = p["pipe_type"].as_i64() {
                    Sampling::for_pipe(t as i32)
                } else if v["pipe"].as_str().is_some_and(|s| s.starts_with("EXPORT")) {
                    Sampling::Export
                } else {
                    Sampling::Plain
                };
                (roi(&p["roi_in"]), roi(&p["roi_out"]), sampling)
            } else {
                (roi(&v["roi_in"]), roi(&v["roi_out"]), Sampling::Plain)
            };
            let bytes = std::fs::read(path).unwrap();
            let input: Vec<f32> = bytes
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            let mut expected = vec![0.0; ro.samples() * channels];
            if channels == 4 {
                process(kernel, sampling, &mut expected, &ro, &input, &ri).unwrap();
            } else {
                distort_mask(kernel, &mut expected, &ro, &input, &ri).unwrap();
            }
            let actual = pipe
                .eval_finalscale(&input, ri, ro, kernel, sampling, channels as u32)
                .unwrap();
            let entry = stats.entry(kernel.name().to_string()).or_default();
            if let Some((i, (a, b))) = actual
                .iter()
                .zip(&expected)
                .enumerate()
                .find(|(_, (a, b))| a.to_bits() != b.to_bits())
            {
                eprintln!(
                    "{stem} ch{channels} first {i}: {:08x} vs {:08x}",
                    a.to_bits(),
                    b.to_bits()
                );
            }
            entry.0 += 1;
            entry.1 += actual.len();
            assert_eq!(actual.len(), expected.len(), "{stem}");
            for (a, b) in actual.iter().zip(&expected) {
                if a.to_bits() != b.to_bits() {
                    entry.2 = entry.2.max((a - b).abs());
                    entry.3 = entry.3.max(a.to_bits().abs_diff(b.to_bits()));
                }
            }
        }
    }
    for (name, (cases, lanes, abs, ulp)) in &stats {
        eprintln!("finalscale {name}: {cases} planes {lanes} lanes max abs {abs:e} max ULP {ulp}");
    }
    assert_eq!(stats.len(), 4);
    assert!(stats.values().map(|s| s.0).sum::<usize>() >= 90);
    assert!(stats.values().all(|s| s.3 == 0));
}

#[test]
fn rcd_small_tile_gate() {
    let mut pipe = test_pipe();
    for (w, h) in [(7, 7), (23, 23), (113, 117), (224, 231)] {
        let input: Vec<f32> = (0..w * h)
            .map(|i| ((i * 2654435761u64) % 10007) as f32 / 10007.0)
            .collect();
        let mut expected = vec![0.0; (w * h * 4) as usize];
        lx_op_demosaic_rcd::rcd::rcd_demosaic(
            &mut expected,
            &input,
            w as usize,
            h as usize,
            0x94949494,
            1.0,
        );
        let actual = pipe
            .eval_rcd(&input, w as u32, h as u32, 0x94949494, 1.0)
            .unwrap();
        let max = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        let ulp = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| a.to_bits().abs_diff(b.to_bits()))
            .max()
            .unwrap();
        let i = actual
            .iter()
            .zip(&expected)
            .position(|(a, b)| (a - b).abs() == max)
            .unwrap();
        eprintln!(
            "RCD {w}x{h}: max abs {max:e}, ULP {ulp}, worst {i}: {} vs {}",
            actual[i], expected[i]
        );
        assert_eq!(ulp, 0);
    }
}

#[path = "../../../../ports/lx-op-demosaic-rcd/tests/common/mod.rs"]
mod rcd_common;

#[test]
fn rcd_full_resolution_bayer_fixtures() {
    use lx_op_demosaic_rcd::{processed_maximum, rcd};
    let mut pipe = test_pipe();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../ports/fixtures/demosaic");
    let mut cases = 0;
    let mut worst = 0.0f32;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|x| x.to_str()) != Some("json")
            || !path.with_extension("in.f32").exists()
        {
            continue;
        }
        let v = rcd_common::load(&path);
        let Some(hex) = v["commit_data_hex"].as_str().map(str::to_owned) else {
            continue;
        };
        let c = rcd_common::Case::open(&path, &hex, v);
        let filters = rcd_common::filters(&c.v["input"]);
        if c.data().method() != 5 || filters == 0 || filters == 9 {
            continue;
        }
        let (w, h) = if let Some((_, _, ww, hh)) = c.window() {
            (
                (ww + 2 * c.margin()) as usize,
                (hh + 2 * c.margin()) as usize,
            )
        } else {
            (c.width() as usize, c.height() as usize)
        };
        let input = rcd_common::f32s(&path.with_extension("in.f32"));
        assert!(input.len() >= w * h, "{} input", c.name);
        let scaler = processed_maximum(&c.processed_maximum());
        let mut expected = vec![0.0; w * h * 4];
        rcd::rcd_demosaic(&mut expected, &input, w, h, filters, scaler);
        let actual = pipe
            .eval_rcd(&input[..w * h], w as u32, h as u32, filters, scaler)
            .unwrap();
        let max = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        let ulp = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| a.to_bits().abs_diff(b.to_bits()))
            .max()
            .unwrap();
        let i = actual
            .iter()
            .zip(&expected)
            .position(|(a, b)| (a - b).abs() == max)
            .unwrap();
        eprintln!(
            "{} {w}x{h}: abs {max:e}, ULP {ulp}, worst {i}: {} vs {}",
            c.name, actual[i], expected[i]
        );
        assert_eq!(ulp, 0, "{} local RCD", c.name);
        let (ox, oy) = c.buffer_origin();
        if ox != 0 || oy != 0 {
            rcd::rcd_demosaic_at(&mut expected, &input, w, h, filters, scaler, ox, oy);
            let actual = pipe
                .eval_rcd_at(
                    &input[..w * h],
                    w as u32,
                    h as u32,
                    filters,
                    scaler,
                    [ox, oy],
                )
                .unwrap();
            assert!(
                actual
                    .iter()
                    .zip(&expected)
                    .all(|(a, b)| a.to_bits() == b.to_bits()),
                "{} frame phase RCD",
                c.name
            );
        }
        worst = worst.max(max);
        cases += 1;
    }
    eprintln!("RCD {cases} full-resolution Bayer cases, max abs {worst:e}");
    assert_eq!(cases, 53);
    assert_eq!(worst, 0.0);
}

#[test]
#[ignore = "explicit full-resolution timing after small GPU gates"]
fn full_resolution_twin_timing() {
    use lx_op_finalscale::{Interpolator, Roi, Sampling};
    let mut pipe = test_pipe();
    for (w, h) in [(256, 192), (5976, 3984), (9568, 6376)] {
        let name = match w {
            5976 => "leica",
            9568 => "sony",
            _ => "small",
        };
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let file = root.join(format!("p471_{name}.f32"));
        let (mosaic, filters, rgba) = if file.exists() {
            let bytes = std::fs::read(file).unwrap();
            let filter_word = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
            let filters = (0..16).fold(0u32, |acc, i| {
                let c = (filter_word >> (2 * i)) & 3;
                acc | (if c == 3 { 1 } else { c }) << (2 * i)
            });
            let mosaic: Vec<f32> = bytes[12..]
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            assert_eq!(mosaic.len(), w as usize * h as usize);
            let mut rgba = vec![0.0; mosaic.len() * 4];
            lx_op_demosaic_rcd::rcd::rcd_demosaic(
                &mut rgba, &mosaic, w as usize, h as usize, filters, 1.0,
            );
            eprintln!("{name}: decoded corpus mosaic and CPU RCD RGBA");
            (mosaic, filters, rgba)
        } else {
            let mosaic: Vec<f32> = (0..u64::from(w) * u64::from(h))
                .map(|i| ((i * 2654435761) % 10007) as f32 / 10007.0)
                .collect();
            (
                mosaic,
                0x94949494,
                vec![0.25f32; w as usize * h as usize * 4],
            )
        };
        let mut time = |name: &str, f: &mut dyn FnMut(&mut GpuPipe)| {
            let mut times = Vec::new();
            for run in 0..4 {
                f(&mut pipe);
                if run != 0 {
                    times.push(pipe.last_twin_time().as_secs_f64() * 1000.0);
                }
            }
            times.sort_by(f64::total_cmp);
            eprintln!("{w}x{h} {name}: {:.3} ms", times[1]);
            pipe.reclaim_idle();
        };
        time("flip orientation 5", &mut |p| {
            p.eval_flip(&rgba, w, h, 4, 5).unwrap();
        });
        let ri = lx_op_crop::Roi::new(0, 0, w as i32, h as i32);
        let ro = lx_op_crop::Roi::new(0, 0, (w * 3 / 4) as i32, (h * 3 / 4) as i32);
        time("crop 75% axes", &mut |p| {
            p.eval_crop(&rgba, ri, ro, 4).unwrap();
        });
        time("gamma", &mut |p| {
            p.eval_gamma(&rgba, w, h, &lx_op_gamma::Ctx::default(), 0xa5)
                .unwrap();
        });
        let ri = Roi::new(0, 0, w as i32, h as i32, 1.0);
        let ro = Roi::new(0, 0, (w / 2) as i32, (h / 2) as i32, 0.5);
        for k in Interpolator::ALL {
            time(k.name(), &mut |p| {
                p.eval_finalscale(&rgba, ri, ro, k, Sampling::Export, 4)
                    .unwrap();
            });
        }
        drop(rgba);
        time("rcd", &mut |p| {
            p.eval_rcd(&mosaic, w, h, filters, 1.0).unwrap();
        });
    }
}

#[test]
fn native_pre_mixer_checkpoint_includes_exposure_and_excludes_mixer() {
    use lx_op_colorequal::{Params, WORK_REC2020};
    use lx_pipe::gpu::NativeOptions;

    let mut pipe = test_pipe();
    let mosaic: Vec<_> = (0..65 * 53)
        .map(|i| match (i / 65 % 2, i % 65 % 2) {
            (0, 0) => 0.375,
            (1, 1) => 0.0625,
            _ => 0.1875,
        })
        .collect();
    pipe.upload_native_bayer(&mosaic, 65, 53, 0x94949494, 1.0, NativeOptions::default())
        .unwrap();
    let (baseline, scale) = pipe.capture_native_pre_mixer().unwrap();
    assert_eq!((baseline.w, baseline.h, scale), (65, 53, 1.0));
    assert!(baseline.data.chunks_exact(4).any(|pixel| pixel[0] > 0.0));

    let unedited_display = pipe.read_display().unwrap();
    pipe.set_colorequal(&Params {
        threshold: 0.1,
        smoothing_hue: 1.0,
        contrast: 0.0,
        white_level: 1.0,
        chroma_size: 1.5,
        param_size: 1.0,
        use_filter: 0,
        saturation: [0.25; 8],
        hue: [30.0; 8],
        brightness: [1.5; 8],
        hue_shift: 0.0,
    }, &WORK_REC2020, 1.0);
    let (mixer, _) = pipe.capture_native_pre_mixer().unwrap();
    assert!(pipe.read_display().unwrap() != unedited_display, "mixer must change the display");
    assert_eq!(bytemuck::cast_slice::<_, u32>(&baseline.data), bytemuck::cast_slice::<_, u32>(&mixer.data));

    pipe.set_exposure(&lx_op_exposure::Data::from_committed(0.0, 1.0, 50.0, -4.0, false))
        .unwrap();
    let (exposed, _) = pipe.capture_native_pre_mixer().unwrap();
    for (before, after) in baseline.data.chunks_exact(4).zip(exposed.data.chunks_exact(4)) {
        for lane in 0..3 {
            assert_eq!((before[lane] * 2.0).to_bits(), after[lane].to_bits());
        }
    }
    assert_eq!(pipe.uploads(), 1);
}

#[test]
fn native_bayer_graph_keeps_upload_and_presents_scaled_texture() {
    use lx_op_finalscale::{Interpolator, Roi};
    use lx_pipe::gpu::{NativeOptions, Stage};
    let mut pipe = test_pipe();
    let w = 65;
    let h = 53;
    let mosaic: Vec<f32> = (0..w * h)
        .map(|i| 0.01 + (i % 107) as f32 / 200.0)
        .collect();
    let options = NativeOptions {
        orientation: 5,
        crop: Some(lx_op_crop::Roi::new(3, 5, 40, 48)),
        finalscale: Some((Roi::new(0, 0, 20, 24, 0.5), Interpolator::Lanczos3)),
        ..Default::default()
    };
    pipe.upload_native_bayer(&mosaic, w, h, 0x94949494, 1.0, options)
        .unwrap();
    let report = pipe.run().unwrap();
    assert_eq!(
        report.stages,
        Stage::NATIVE_ALL
            .into_iter()
            .filter(|s| *s >= Stage::Demosaic && *s <= Stage::Gamma)
            .collect::<Vec<_>>()
    );
    let before = pipe.read_display().unwrap();
    assert_eq!(before.len(), 20 * 24 * 4);
    let mut demosaiced = vec![0.0; (w * h * 4) as usize];
    lx_op_demosaic_rcd::rcd::rcd_demosaic(
        &mut demosaiced,
        &mosaic,
        w as usize,
        h as usize,
        0x94949494,
        1.0,
    );
    let mut flipped = vec![0.0; demosaiced.len()];
    lx_op_flip::process(
        5,
        Rect::new(w as i32, h as i32),
        4,
        &demosaiced,
        &mut flipped,
    )
    .unwrap();
    lx_op_exposure::process(
        &lx_op_exposure::Data::from_committed(0.0, 0.0, 50.0, -4.0, false),
        &flipped,
        (w * h) as usize,
        4,
        &mut demosaiced,
    );
    let mut cropped = vec![0.0; 40 * 48 * 4];
    lx_op_crop::process(
        &demosaiced,
        &lx_op_crop::Roi::new(0, 0, h as i32, w as i32),
        &mut cropped,
        &lx_op_crop::Roi::new(3, 5, 40, 48),
    )
    .unwrap();
    let sigmoid = lx_op_sigmoid::commit_params(&lx_op_sigmoid::Params::default());
    let mapped = pipe.eval_sigmoid(&cropped, 40, 48, &sigmoid).unwrap();
    let mut scaled = vec![0.0; 20 * 24 * 4];
    lx_op_finalscale::process(
        Interpolator::Lanczos3,
        lx_op_finalscale::Sampling::Plain,
        &mut scaled,
        &Roi::new(0, 0, 20, 24, 0.5),
        &mapped,
        &Roi::new(0, 0, 40, 48, 1.0),
    )
    .unwrap();
    let mut expected = vec![0; 20 * 24 * 4];
    lx_pipe::gpu::encode_rgba8(&scaled, &lx_pipe::gpu::EncodeLut::new(), &mut expected);
    assert_eq!(
        before, expected,
        "native order and dimensions against CPU geometry + existing GPU sigmoid"
    );
    let texture = pipe.display_texture().unwrap();
    assert_eq!((texture.width(), texture.height()), (20, 24));
    assert!(pipe.run().unwrap().stages.is_empty());
    pipe.set_exposure(&lx_op_exposure::Data::from_committed(
        0.0, 0.5, 50.0, -4.0, false,
    ))
    .unwrap();
    pipe.run().unwrap();
    assert_eq!(pipe.uploads(), 1);
    assert_ne!(before, pipe.read_display().unwrap());
}

#[test]
fn native_raw_prefix_uses_one_upload_through_temperature_edit() {
    use lx_op_rawprepare::{Call, Ctx, Data};
    use lx_pipe::gpu::{NativeOptions, Stage};
    let mut pipe = test_pipe();
    let (w, h) = (41usize, 35usize);
    let input: Vec<f32> = (0..w * h).map(|i| 100.0 + (i % 701) as f32).collect();
    let rp = Data {
        crop: [0; 4],
        sub: [64.0; 4],
        div: [1024.0; 4],
        black: 64,
        white: 1088,
        apply_gainmaps: false,
    };
    let call = Call::new(w, h, w, [0, 0]);
    let tp = lx_op_temperature::Data {
        coeffs: [1.2, 1.0, 1.4, 1.0],
        preset: 0,
    };
    let hl = lx_op_highlights::Data {
        params: lx_op_highlights::Params {
            mode: lx_op_highlights::mode::CLIP,
            clip: 1.0,
            ..Default::default()
        },
    };
    let ctx = lx_op_highlights::Ctx::mosaic(0x94949494);
    pipe.upload_native_raw(
        &input,
        &rp,
        &call,
        &Ctx::plain(),
        &tp,
        &hl,
        &ctx,
        1.4,
        NativeOptions::default(),
    )
    .unwrap();
    let report = pipe.run().unwrap();
    assert_eq!(
        report.stages[0..4],
        [
            Stage::RawPrepare,
            Stage::Temperature,
            Stage::Highlights,
            Stage::Demosaic
        ]
    );
    let before = pipe.read_display().unwrap();
    pipe.set_temperature(
        &lx_op_temperature::Data {
            coeffs: [1.0; 4],
            preset: 0,
        },
        ctx.filters,
    )
    .unwrap();
    pipe.run().unwrap();
    assert_ne!(before, pipe.read_display().unwrap());
    assert_eq!(pipe.uploads(), 1);
}

#[test]
#[ignore = "requires read-only corpus conversion using examples/p471_raw_dump.c"]
fn rcd_real_full_resolution_gate() {
    let mut pipe = test_pipe();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
    for name in ["leica", "sony"] {
        let bytes = std::fs::read(root.join(format!("p471_{name}.f32"))).unwrap();
        let word = |i: usize| u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        let (w, h, filters) = (word(0), word(1), word(2));
        let filters = (0..16).fold(0u32, |acc, i| {
            let c = (filters >> (2 * i)) & 3;
            acc | (if c == 3 { 1 } else { c }) << (2 * i)
        });
        let input: Vec<f32> = bytes[12..]
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        drop(bytes);
        let mut expected = vec![0.0; input.len() * 4];
        lx_op_demosaic_rcd::rcd::rcd_demosaic(
            &mut expected,
            &input,
            w as usize,
            h as usize,
            filters,
            1.0,
        );
        let actual = pipe.eval_rcd(&input, w, h, filters, 1.0).unwrap();
        let max = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        let ulp = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| a.to_bits().abs_diff(b.to_bits()))
            .max()
            .unwrap();
        let i = actual
            .iter()
            .zip(&expected)
            .position(|(a, b)| (a - b).abs() == max)
            .unwrap();
        eprintln!(
            "{name} {w}x{h}: max abs {max:e}, ULP {ulp}, worst pixel {} lane {}: {} vs {}, GPU {:.3} ms",
            i / 4,
            i % 4,
            actual[i],
            expected[i],
            pipe.last_twin_time().as_secs_f64() * 1000.0
        );
        assert_eq!(ulp, 0);
        pipe.reclaim_idle();
    }
}

#[test]
fn gamma_format_and_shape_fixtures() {
    use lx_op_gamma::{Ctx, Roi, process};
    let mut pipe = test_pipe();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../ports/fixtures/gamma");
    let mut cases = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if !name.starts_with("shape-history-and-no-gamma_")
            || !name.ends_with(".json")
            || name.contains("_history")
        {
            continue;
        }
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let channels = v["in_channels"].as_u64().unwrap() as usize;
        let (w, h) = name
            .split('_')
            .find_map(|s| {
                let (w, h) = s.split_once('x')?;
                Some((w.parse::<i32>().ok()?, h.parse::<i32>().ok()?))
            })
            .unwrap();
        let stem = name.strip_suffix(".json").unwrap();
        let bytes = std::fs::read(dir.join(format!("{stem}.in.f32"))).unwrap();
        let input: Vec<f32> = bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let len = std::fs::metadata(dir.join(format!("{stem}.out.bin")))
            .unwrap()
            .len() as usize;
        let fill = if v["write_ran"].as_bool().unwrap() {
            0xa5
        } else {
            0
        };
        let mut expected = vec![fill; len];
        let mut actual = expected.clone();
        let roi = Roi::new(w, h);
        let ctx = Ctx::default();
        let cpu = process(&input, &roi, channels, &mut expected, &roi, &ctx);
        let gpu = pipe.eval_gamma_into(&input, roi, channels, &mut actual, roi, &ctx);
        assert_eq!(cpu.is_ok(), gpu.is_ok(), "{stem}");
        assert_eq!(expected, actual, "{stem}");
        cases += 1;
    }
    assert_eq!(cases, 36);
    let mut output = [17, 18, 19, 20, 21, 22, 23, 24];
    let input = [0.25; 8];
    let roi = Roi::new(2, 1);
    pipe.eval_gamma_into(&input, roi, 4, &mut output, roi, &Ctx::default())
        .unwrap();
    assert_eq!(output, [64, 64, 64, 20, 64, 64, 64, 24]);
    let prior = output;
    pipe.eval_gamma_into(&input, roi, 4, &mut output, Roi::new(1, 2), &Ctx::default())
        .unwrap();
    assert_eq!(output, prior);
    eprintln!("gamma guards: {cases} captures, max byte error 0");
}

#[test]
fn finalscale_long_tap_vectors() {
    use lx_op_finalscale::{Interpolator, Roi, Sampling, process};
    let mut pipe = test_pipe();
    let (w, h) = (201, 111);
    let input: Vec<f32> = (0..w * h * 4).map(|i| (i % 251) as f32 / 251.0).collect();
    let ri = Roi::new(0, 0, w, h, 1.0);
    let ro = Roi::new(0, 0, 2, 1, 0.01);
    for kernel in Interpolator::ALL {
        let mut expected = vec![0.0; 8];
        process(kernel, Sampling::Export, &mut expected, &ro, &input, &ri).unwrap();
        let actual = pipe
            .eval_finalscale(&input, ri, ro, kernel, Sampling::Export, 4)
            .unwrap();
        assert!(
            actual
                .iter()
                .zip(&expected)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "{}",
            kernel.name()
        );
    }
}

#[test]
fn rcd_reciprocal_table_matches_the_cpu_port() {
    let source = include_str!("../../../../ports/lx-op-demosaic-rcd/src/rcp_table.rs");
    let table = source
        .split_once("const MANT: [u32; 2048] = [")
        .unwrap()
        .1
        .split_once("];")
        .unwrap()
        .0;
    let expected: Vec<u32> = table
        .split(',')
        .filter_map(|x| x.trim().strip_prefix("0x"))
        .map(|x| u32::from_str_radix(x, 16).unwrap())
        .collect();
    let actual: Vec<u32> = include_bytes!("../src/gpu/rcd_rcp.bin")
        .chunks_exact(4)
        .map(|x| u32::from_le_bytes(x.try_into().unwrap()))
        .collect();
    assert_eq!(actual.len(), 2048);
    assert_eq!(actual, expected);
}
