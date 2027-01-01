use super::*;
use lx_semantic::{Calibration, ControlId};

fn fixture() -> std::path::PathBuf {
    std::env::var_os("LX_CALIBRATION_PHOTO")
        .expect("set LX_CALIBRATION_PHOTO")
        .into()
}

#[test]
#[ignore = "offscreen, run outside sandbox with LX_CALIBRATION_PHOTO"]
fn calibration_drag_benchmark() {
    // A CPU export otherwise opens a separate Vulkan pipe.
    if std::env::var_os("LX_CALIBRATION_CPU_ONLY").is_none()
        && std::env::var_os("LX_CALIBRATION_GPU_ONLY").is_none()
    {
        for flag in ["LX_CALIBRATION_CPU_ONLY", "LX_CALIBRATION_GPU_ONLY"] {
            assert!(crate::test_support::run_isolated_with(|cmd| {
                cmd.env(flag, "1")
                    .env("LX_TEST_RENDER_ENGINE", "native-vulkan");
                if flag == "LX_CALIBRATION_CPU_ONLY" {
                    cmd.env("LX_GPU", "off");
                }
            }));
        }
        return;
    }
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
        if std::env::var_os("LX_CALIBRATION_CPU_ONLY").is_some() {
            cmd.env("LX_GPU", "off");
        }
    }) {
        return;
    }
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    for shared in [false, true] {
        if shared && std::env::var_os("LX_CALIBRATION_CPU_ONLY").is_some() {
            break;
        }
        if !shared && std::env::var_os("LX_CALIBRATION_GPU_ONLY").is_some() {
            continue;
        }
        let mut doc = Document::open(&path).unwrap();
        let device = shared.then(|| crate::library_viewport::offscreen_core().unwrap());
        let mut gpu = device
            .as_ref()
            .map(|(_, core)| native_gpu::PreparedGpu::rebuild(core.clone()).unwrap());
        let mut hybrid = Hybrid::new();
        let lut = EncodeLut::new();
        let base = doc.baseline.clone();
        for zoom in [false, true] {
            for axis in ["Exposure", "Red hue", "Blue from green"] {
                let mut times = Vec::new();
                for step in 0..10 {
                    let mut state = base.clone();
                    let mut edit = Calibration::default();
                    edit.0[0] = 20;
                    edit.0[13] = 10;
                    match axis {
                        "Exposure" => state.set(ControlId::Exposure, step as f64 / 20.),
                        "Red hue" => edit.0[0] += step,
                        _ => edit.0[13] += step,
                    }
                    state.set_calibration(edit);
                    let t = Instant::now();
                    if zoom {
                        let view = DetailView {
                            scale: 1.,
                            stage: [2880., 1620.],
                            center: [0.5; 2],
                            loupe: None,
                            zooming: false, live: false,
                        };
                        let (_, _, texture) = doc
                            .develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut)
                            .unwrap();
                        assert_eq!(texture.is_some(), shared);
                    } else {
                        let req = RenderReq {
                            rev: 0,
                            full: false,
                        };
                        if shared {
                            let frame = doc
                                .canvas(&mut hybrid, gpu.as_mut(), &state, req, &lut, (2880, 1620))
                                .unwrap();
                            assert!(frame.texture.is_some());
                        } else {
                            doc.frame(&state, req, &lut, (2880, 1620)).unwrap();
                        }
                    }
                    if let Some((_, core)) = &device {
                        core.wait();
                    }
                    if step > 0 {
                        times.push(t.elapsed().as_secs_f64() * 1000.);
                    }
                }
                times.sort_by(f64::total_cmp);
                eprintln!(
                    "gpu={shared} zoom={zoom} {axis} ms median {:.3} range {:.3}..{:.3} pool peak {:?}",
                    times[4],
                    times[0],
                    times[8],
                    gpu.as_ref().map(|g| g.pipe.memory().peak_pool_bytes)
                );
            }
        }
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
#[ignore = "two real photos, set LX_PANEL_SHOTS and LX_CALIBRATION_PHOTO for each"]
fn calibration_sheet() {
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_GPU", "off");
    }) {
        return;
    }
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let dir = std::path::PathBuf::from(std::env::var_os("LX_PANEL_SHOTS").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let base = doc.baseline.clone();
    let fit = Some((384, 256));
    let off = doc.render_linear(&base, fit).unwrap();
    let mut sheet = image::RgbImage::new(3 * off.w, 15 * off.h);
    for i in 0..15 {
        for (col, value) in [-100, 0, 100].into_iter().enumerate() {
            let mut state = base.clone();
            let mut c = Calibration::default();
            c.0[i] = value;
            state.set_calibration(c);
            let frame = doc.render_linear(&state, fit).unwrap();
            assert!(frame.data.iter().all(|v| v.is_finite()));
            if i == 0 && value == 100 {
                assert_eq!(doc.auto_base(&state).calibration(), c);
                let pick = |st| crate::auto_wb::pick(&doc.source, st, [0.5; 2], [384., 256.]);
                assert_eq!(pick(&base), pick(&state));
                let mut saved =
                    SemanticState::decode_edit(&state.encode_edit(None).unwrap(), None).unwrap();
                assert_eq!(
                    frame.data,
                    Document::open(&path)
                        .unwrap()
                        .render_linear(&saved, fit)
                        .unwrap()
                        .data
                );
                saved.reset_all();
                let sel = lx_semantic::TransferSelection::from_group_mask(
                    lx_semantic::transfer::Group::Calibration.bit(),
                );
                let mut target = base.clone();
                target.transfer_from(&state, sel, None);
                assert_eq!(frame.data, doc.render_linear(&target, fit).unwrap().data);
            }
            for y in 0..frame.h {
                for x in 0..frame.w {
                    let index = ((y * frame.w + x) * 4) as usize;
                    sheet.put_pixel(
                        x + col as u32 * frame.w,
                        y + i as u32 * frame.h,
                        image::Rgb([0, 1, 2].map(|c| {
                            let v = frame.data[index + c].clamp(0., 1.);
                            let s = if v <= 0.0031308 {
                                12.92 * v
                            } else {
                                1.055 * v.powf(1. / 2.4) - 0.055
                            };
                            (255. * s).round() as u8
                        })),
                    );
                }
            }
        }
    }
    sheet
        .save(dir.join(format!(
            "{}-calibration.png",
            path.file_stem().unwrap().to_string_lossy()
        )))
        .unwrap();
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}
