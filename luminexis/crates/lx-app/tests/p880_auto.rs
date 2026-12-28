//! P8-80: Light Auto through the offscreen app. Compares pixels before, after
//! and after undo. One process: Slint's platform is process-global.

use lx_app::controller::control_index;
use lx_app::headless::{GpuHeadless, Headless};
use lx_app::light_auto::LightAuto;
use lx_core::ImageF32;
use lx_semantic::geometry::Edit;
use lx_semantic::{ControlId, SemanticState};
use sha2::{Digest, Sha256};
use slint::{ComponentHandle, Model};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;

const T: Duration = test_support::COMPLETION;
const AUTO: [ControlId; 8] = [
    ControlId::Exposure,
    ControlId::Contrast,
    ControlId::Highlights,
    ControlId::Shadows,
    ControlId::Whites,
    ControlId::Blacks,
    ControlId::Vibrance,
    ControlId::Saturation,
];

fn sha(path: &Path) -> [u8; 32] {
    Sha256::digest(std::fs::read(path).unwrap()).into()
}

fn corpus_raw() -> PathBuf {
    PathBuf::from(lx_app::DEFAULT_RAW)
}

fn settle(h: &mut Headless) {
    h.wait(T, |h| h.ctrl.settled() && !h.ctrl.light_auto_pending())
        .unwrap();
}

fn pixels(h: &Headless) -> ImageF32 {
    h.ctrl.last_float().expect("frame").as_ref().clone()
}

fn max_abs(a: &ImageF32, b: &ImageF32) -> f32 {
    assert_eq!((a.w, a.h, a.channels), (b.w, b.h, b.channels));
    a.data
        .iter()
        .zip(&b.data)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max)
}

fn auto_values(state: &SemanticState) -> LightAuto {
    LightAuto {
        exposure: state.get(ControlId::Exposure),
        contrast: state.get(ControlId::Contrast),
        highlights: state.get(ControlId::Highlights),
        shadows: state.get(ControlId::Shadows),
        whites: state.get(ControlId::Whites),
        blacks: state.get(ControlId::Blacks),
        vibrance: state.get(ControlId::Vibrance),
        saturation: state.get(ControlId::Saturation),
    }
}

fn click_auto(ui: &lx_app::MainWindow) {
    use slint::platform::{PointerEventButton, WindowEvent};
    let position = slint::LogicalPosition::new(ui.get_light_auto_x(), ui.get_light_auto_y());
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    let button = PointerEventButton::Left;
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });

    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
}

fn press_auto(h: &mut Headless) {
    h.ui.invoke_light_auto();
    settle(h);
}

fn crop_photo(h: &mut Headless) {
    h.ui.invoke_focus_keys();
    h.key("r", true);
    h.key("r", false);
    settle(h);
    h.repaint();
    let (x, y) = (h.ui.get_photo_x(), h.ui.get_photo_y());
    let (width, height) = (h.ui.get_photo_w(), h.ui.get_photo_h());
    h.pointer_down(x + 2.0, y + height - 2.0);
    h.pointer_move(x + width * 0.21, y + height * 0.72);
    h.pointer_up(x + width * 0.21, y + height * 0.72);
    settle(h);
    h.key("r", true);
    h.key("r", false);
}

#[test]
fn light_auto_offscreen_cpu() {
    if test_support::run_isolated() {
        return;
    }
    let original = corpus_raw();
    if !original.is_file() {
        eprintln!("RAW fixture unavailable");
        return;
    }
    let before_hash = sha(&original);
    let raw = common::CopiedRaw::new(&original);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(raw.path(), T).unwrap();
    settle(&mut h);

    h.ui.set_reduce_motion(true);
    h.ui.invoke_focus_row(2);
    h.repaint();
    let loaded = h.ctrl.state();
    let before_px = pixels(&h);
    let history = h.ctrl.history_len();

    click_auto(&h.ui);
    assert!(h.ctrl.light_auto_pending());
    settle(&mut h);
    let after = h.ctrl.state();
    let after_px = pixels(&h);
    assert_eq!(h.ctrl.history_len(), history + 1, "Auto is one undo step");
    assert_eq!(after.get(ControlId::Temp), loaded.get(ControlId::Temp));
    assert_eq!(after.get(ControlId::Tint), loaded.get(ControlId::Tint));
    assert_eq!(after.wb_preset, loaded.wb_preset);
    let first = auto_values(&after);
    assert_ne!(first, LightAuto::default());
    let mut expected = loaded.clone();
    first.apply(&mut expected);
    assert!(lx_app::controller::same_edit(&after, &expected));

    press_auto(&mut h);
    assert_eq!(
        auto_values(&h.ctrl.state()),
        first,
        "second press is idempotent"
    );

    h.ctrl.undo();
    settle(&mut h);
    let undo_px = pixels(&h);
    eprintln!(
        "unshared change={} undo={} {first:?}",
        max_abs(&before_px, &after_px),
        max_abs(&before_px, &undo_px)
    );
    assert!(
        max_abs(&before_px, &undo_px) <= 1e-5,
        "undo pixels {}",
        max_abs(&before_px, &undo_px)
    );
    assert!(
        max_abs(&before_px, &after_px) > 1e-5 || first == LightAuto::default(),
        "Auto changed neither pixels nor sliders"
    );

    h.ctrl
        .control_commit(control_index(ControlId::Exposure), 1.1);
    h.ctrl
        .control_commit(control_index(ControlId::Contrast), 25.0);
    settle(&mut h);
    press_auto(&mut h);
    assert_eq!(
        auto_values(&h.ctrl.state()),
        first,
        "earlier sliders must not change Auto"
    );

    h.ctrl.undo();
    settle(&mut h);
    let before_one = h.ctrl.state();
    h.repaint();
    let x = h.ui.get_exposure_slider_x() + h.ui.get_exposure_slider_w() * 0.5;
    let y = h.ui.get_exposure_slider_y() + 14.;
    h.key_special(slint::platform::Key::Shift, true);
    for _ in 0..2 {
        h.pointer_down(x, y);
        h.pointer_up(x, y);
    }
    h.key_special(slint::platform::Key::Shift, false);
    assert!(h.ctrl.light_auto_pending());
    settle(&mut h);
    assert_eq!(h.ctrl.state().get(ControlId::Exposure), first.exposure);
    for id in AUTO {
        if id != ControlId::Exposure {
            assert_eq!(h.ctrl.state().get(id), before_one.get(id), "{id:?}");
        }
    }
    assert_eq!(
        h.ctrl.state().get(ControlId::Temp),
        loaded.get(ControlId::Temp)
    );

    h.ctrl.undo();
    settle(&mut h);
    // Exercise every single-control callback with non-neutral WB and
    // displace even controls whose Auto answer is zero.
    h.ctrl.control_commit(control_index(ControlId::Tint), 5.);
    settle(&mut h);
    // Auto measures the photo with the user's white balance.
    press_auto(&mut h);
    let full = auto_values(&h.ctrl.state());
    for id in AUTO {
        h.ctrl.control_commit(
            control_index(id),
            if id == ControlId::Exposure {
                -0.5
            } else {
                -30.
            },
        );
        settle(&mut h);
        let mut expected = h.ctrl.state();
        full.apply_one(&mut expected, id);
        h.ui.invoke_light_auto_one(control_index(id) as i32);
        settle(&mut h);
        assert!(
            lx_app::controller::same_edit(&expected, &h.ctrl.state()),
            "{id:?}"
        );
    }
    let tint = h.ctrl.state().get(ControlId::Tint);
    assert_ne!(tint, loaded.get(ControlId::Tint));
    press_auto(&mut h);
    assert_eq!(auto_values(&h.ctrl.state()), full);
    assert_eq!(h.ctrl.state().get(ControlId::Tint), tint);
    crop_photo(&mut h);
    assert_ne!(h.ctrl.state().geometry().crop, Edit::FULL);
    press_auto(&mut h);
    let cropped = auto_values(&h.ctrl.state());
    assert_ne!(cropped, full, "a crop should be able to change Auto");
    h.ctrl.undo();
    settle(&mut h);
    let before_cancel = h.ctrl.state();
    h.ui.invoke_light_auto();
    h.ui.invoke_geometry_orientation(0);
    assert!(!h.ctrl.light_auto_pending());
    settle(&mut h);
    assert_eq!(auto_values(&h.ctrl.state()), auto_values(&before_cancel));

    assert_eq!(sha(&original), before_hash);
}

#[test]
fn light_auto_offscreen_gpu_shared_device() {
    if test_support::run_isolated() {
        return;
    }
    let original = corpus_raw();
    if !original.is_file() {
        eprintln!("RAW fixture unavailable");
        return;
    }
    let before_hash = sha(&original);
    let raw = common::CopiedRaw::new(&original);
    let h = GpuHeadless::new().unwrap();
    h.load_and_wait(raw.path(), T).unwrap();
    h.wait(T, |h| h.ctrl.settled() && !h.ctrl.light_auto_pending())
        .unwrap();
    let before_px = h.ctrl.last_float().unwrap();
    let history = h.ctrl.history_len();
    let loaded = h.ctrl.state();
    h.ui.set_reduce_motion(true);
    h.ui.invoke_focus_row(2);
    h.repaint().unwrap();
    click_auto(&h.ui);
    assert!(h.ctrl.light_auto_pending());
    h.wait(T, |h| h.ctrl.settled() && !h.ctrl.light_auto_pending())
        .unwrap();
    assert_eq!(h.ctrl.history_len(), history + 1);
    let gpu_values = auto_values(&h.ctrl.state());
    let after_px = h.ctrl.last_float().unwrap();
    h.ctrl.undo();
    h.wait(T, |h| h.ctrl.settled()).unwrap();
    let undo_px = h.ctrl.last_float().unwrap();
    assert_ne!(gpu_values, LightAuto::default());
    eprintln!(
        "shared change={} undo={} {gpu_values:?}",
        max_abs(&before_px, &after_px),
        max_abs(&before_px, &undo_px)
    );
    assert!(max_abs(&before_px, &undo_px) <= 1e-5);
    assert!(
        max_abs(&before_px, &after_px) > 1e-5 || gpu_values == LightAuto::default(),
        "GPU Auto changed neither pixels nor sliders"
    );
    assert_eq!(
        h.ctrl.state().get(ControlId::Temp),
        loaded.get(ControlId::Temp)
    );

    // CPU solve of the same file, same crop and loaded edit: numbers within one slider step.
    let (cpu, _, _) = lx_app::worker::light_auto_pair(raw.path(), Some(&loaded)).unwrap();
    assert!((cpu.exposure - gpu_values.exposure).abs() <= 0.05 + 1e-9);
    for (a, b) in [
        (cpu.contrast, gpu_values.contrast),
        (cpu.highlights, gpu_values.highlights),
        (cpu.shadows, gpu_values.shadows),
        (cpu.whites, gpu_values.whites),
        (cpu.blacks, gpu_values.blacks),
        (cpu.vibrance, gpu_values.vibrance),
        (cpu.saturation, gpu_values.saturation),
    ] {
        assert!((a - b).abs() <= 1.0 + 1e-9, "{a} vs {b}");
    }
    assert_eq!(sha(&original), before_hash);
}

#[test]
fn light_auto_corpus_restraint() {
    if test_support::run_isolated() {
        return;
    }
    let root = std::env::var_os("LX_AUTO_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:/Dev/LUMINEXIS_data/corpus"));
    let photos: &[(&str, &str)] = &[
        (
            "d750",
            r"nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
        ),
        (
            "d850",
            r"nikon\Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
        ),
        (
            "z5",
            r"nikon\Nikon_-_Z_5_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
        ),
        (
            "d780",
            r"nikon\Nikon_-_D780_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
        ),
        (
            "xt5",
            r"fujifilm\Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF",
        ),
        (
            "gfx",
            r"fujifilm\Fujifilm_-_GFX100S_-_14bit_14bit_lossless_compressed_(4_3).RAF",
        ),
        ("r5", r"libraw-extra\cr3-more\Canon_-_EOS_R5_-_3_2.CR3"),
        ("r6", r"libraw-extra\cr3-more\Canon_-_EOS_R6_-_3_2.CR3"),
        ("rp", r"libraw-extra\cr3-more\Canon_-_EOS_RP_-_3_2.CR3"),
        ("canon-r", r"libraw-extra\cr3-more\Canon_-_EOS_R_-_3_2.CR3"),
        (
            "1dx",
            r"libraw-extra\cr3-more\Canon_-_EOS-1D_X_Mark_III_-_3_2.CR3",
        ),
        ("250d", r"libraw\cr3\Canon_-_EOS_250D_-_C-RAW_(1_1).CR3"),
        (
            "sx70",
            r"libraw\cr3\Canon_-_PowerShot_SX70_HS_-_C-RAW__3_2_(3_2).CR3",
        ),
        ("x2d", r"hasselblad\Hasselblad_-_X2D_100C_-_16bit_(4_3).3FR"),
        (
            "d50",
            r"libraw-extra\nikon-legacy\Nikon_-_D50_-_12bit_12bit_compressed_(Lossy_(type_1))_(3_2).NEF",
        ),
        (
            "d70",
            r"libraw-extra\nikon-legacy\Nikon_-_D70_-_12bit_12bit_compressed_(Lossy_(type_1))_(3_2).NEF",
        ),
        (
            "s5pro",
            r"libraw-extra\fuji-superccd\Fujifilm_-_FinePix_S5Pro_-_3_2.RAF",
        ),
        (
            "z62",
            r"nikon\Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
        ),
        (
            "a7rm5",
            r"sony\Sony_-_ILCE-7RM5_-_14bit_14bit_compressed_(3_2).ARW",
        ),
        (
            "xt4",
            r"rawspeed\fujifilm\Fujifilm_-_X-T4_-_14bit_14bit_lossless_compressed_(3_2).RAF",
        ),
        (
            "r5-crop",
            r"libraw\cr3\Canon_-_EOS_R5_-_RAW__1.6_crop__dual-pixel_(3_2).CR3",
        ),
        (
            "r6ii",
            r"libraw-extra\cr3-more\Canon_-_EOS_R6_Mark_II_-_3_2.cr3",
        ),
        (
            "v1",
            r"libraw-extra\cr3-more\Canon_-_PowerShot_V1_-_CRAW_(3_2).CR3",
        ),
        (
            "sl2",
            r"rawspeed\dng\Leica_-_SL2_-_14bit_uncompressed_(3_2).DNG",
        ),
        (
            "j2",
            r"rawspeed\nikon\Nikon_-_1_J2_-_12bit_12bit_compressed_(Lossy_(type_2))_(3_2).NEF",
        ),
        (
            "d2hs",
            r"libraw-extra\nikon-legacy\Nikon_-_D2Hs_-_12bit_12bit_uncompressed_(3_2).NEF",
        ),
        (
            "zf",
            r"nikon\Nikon_-_Z_f_-_14bit_14bit_compressed_(3x2).NEF",
        ),
        ("z9", r"nikon\Nikon_-_Z_9_-_8bit_8bit_compressed_(3x2).NEF"),
        (
            "d810",
            r"rawspeed\nikon\Nikon_-_D810_-_12bit_12bit_compressed_((8))__small_raw_(3_2).NEF",
        ),
        (
            "iphone",
            r"rawspeed\dng\Apple_-_iPhone_6s_Plus_-_16bit_(4_3).DNG",
        ),
        ("gr", r"rawspeed\dng\Ricoh_-_GR_-_12bit_(4_3).DNG"),
        ("kr", r"rawspeed\dng\Pentax_-_K-r_-_12bit_(3_2).DNG"),
        (
            "sample-39",
            r"libraw-extra\fuji-superccd\Fujifilm_-_FinePix_S100FS_-_4_3.RAF",
        ),
        (
            "sample-41",
            r"libraw-extra\fuji-superccd\Fujifilm_-_FinePix_S5200_-_4_3.RAF",
        ),
        (
            "sample-44",
            r"libraw-extra\fuji-superccd\Fujifilm_-_FinePix_S9500_-_4_3.RAF",
        ),
        (
            "sample-80",
            r"libraw-extra\sigma\Sigma_-_SIGMA_dp2_Quattro_-_3_2.X3F",
        ),
        (
            "sample-191",
            r"rawspeed\samsung-phaseone\Samsung_-_EX1_-_14bit_(4_3).SRW",
        ),
    ];
    if photos
        .iter()
        .filter(|(_, rel)| root.join(rel).is_file())
        .count()
        < 24
    {
        eprintln!("Requires 24 available corpus fixtures");
        return;
    }
    let mut ran = 0usize;
    let mut report = String::from(
        "name\tmiddle0\tmiddle1\tp005_0\tp005_1\tp995_0\tp995_1\tclip0\tclip1\tchroma0\tchroma1\texposure\tcontrast\thighlights\tshadows\twhites\tblacks\tvibrance\tsaturation\tgamut0\tgamut1\n",
    );
    for (name, rel) in photos {
        let path = root.join(rel);
        if !path.is_file() {
            eprintln!("missing {name}: {}", path.display());
            continue;
        }
        let hash = sha(&path);
        let started = Instant::now();
        let pair = lx_app::worker::light_auto_pair(&path, None);
        assert_eq!(sha(&path), hash, "{name} original changed");
        // X3F has a preview but no stock RAW pipeline. Verify that error
        // explicitly until the native renderer gains Foveon support.
        if name == &"sample-80"
            && let Err(ref error) = pair
        {
            assert_eq!(error, "Sigma X3F: stock RAW buffer unavailable");
            eprintln!("{name}: {error}");
            continue;
        }
        let (auto, before_img, after_img) = pair.unwrap_or_else(|e| panic!("{name}: {e}"));
        let before = lx_app::light_auto::measure(&before_img);
        let after = lx_app::light_auto::measure(&after_img);
        eprintln!(
            "{name}: {:.0} ms exp={:.2} C={:.0} H={:.0} S={:.0} W={:.0} B={:.0} V={:.0} Sat={:.0} clip {:.4}->{:.4} mid {:.3}->{:.3}",
            started.elapsed().as_secs_f64() * 1e3,
            auto.exposure,
            auto.contrast,
            auto.highlights,
            auto.shadows,
            auto.whites,
            auto.blacks,
            auto.vibrance,
            auto.saturation,
            before.clipped,
            after.clipped,
            before.middle,
            after.middle
        );
        eprintln!(
            "  clip hi {:.4}->{:.4} blk {:.4}->{:.4} p005 {:.4}->{:.4} p995 {:.4}->{:.4} chroma {:.4}->{:.4}",
            before.highlight_clip,
            after.highlight_clip,
            before.black_clip,
            after.black_clip,
            before.p005,
            after.p005,
            before.p995,
            after.p995,
            before.chroma,
            after.chroma
        );
        assert!(
            auto.exposure.abs() <= 2.0 + 1e-9,
            "{name} exposure {}",
            auto.exposure
        );
        assert!(
            after.clipped <= before.clipped + 0.001 + 1e-6,
            "{name} clipping grew {} -> {}",
            before.clipped,
            after.clipped
        );
        report.push_str(&format!(
            "{name}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.5}\t{:.5}\t{:.4}\t{:.4}\t{:.2}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.5}\t{:.5}\n",
            before.middle, after.middle, before.p005, after.p005, before.p995, after.p995,
            before.clipped, after.clipped, before.chroma, after.chroma, auto.exposure, auto.contrast, auto.highlights, auto.shadows, auto.whites, auto.blacks, auto.vibrance, auto.saturation, before.gamut, after.gamut
        ));
        if let Some(dir) = std::env::var_os("LX_AUTO_REVIEW") {
            let dir = PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join(format!("{name}.txt")),
                format!("{auto:?}\n{before:?}\n{after:?}\n"),
            )
            .unwrap();
            write_sheet(&dir.join(format!("{name}.png")), &before_img, &after_img);
        }
        ran += 1;
    }
    assert!(ran >= 24, "only {ran} corpus photos ran");
    if let Some(dir) = std::env::var_os("LX_AUTO_REVIEW") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("corpus.tsv"), report).unwrap();
    }
}

fn write_sheet(path: &Path, before: &ImageF32, after: &ImageF32) {
    let w = before.w;
    let h = before.h;
    assert_eq!((after.w, after.h), (w, h));
    let mut rgba = vec![0u8; ((w * 2) * h * 4) as usize];
    let lut = lx_app::display::EncodeLut::new();
    let stride = w as usize * 4;
    for (side, img) in [before, after].into_iter().enumerate() {
        let mut data = vec![0; stride * h as usize];
        lx_app::display::encode_rgba8(img, &lut, &mut data);
        for (row, src) in rgba
            .chunks_exact_mut(2 * stride)
            .zip(data.chunks_exact(stride))
        {
            row[side * stride..][..stride].copy_from_slice(src);
        }
    }
    image::RgbaImage::from_raw(w * 2, h, rgba)
        .unwrap()
        .save(path)
        .unwrap();
}

fn seed_curve_profile(store: &Path, camera: &str) -> ([u8; 32], [u8; 32]) {
    let mut cat = lx_library::Catalogue::open(store).unwrap();
    let dcp = lx_profiles::write_synthetic_dcp(&lx_profiles::CameraProfile {
        unique_camera_model: camera.into(),
        name: "Synth Auto Curve".into(),
        uuid: None,
        copyright: None,
        illuminant1: 21,
        illuminant2: None,
        color_matrix1: lx_profiles::identity_matrix(),
        color_matrix2: None,
        calibration1: None,
        calibration2: None,
        forward_matrix1: None,
        forward_matrix2: None,
        huesat: None,
        look: None,
        tone_curve: Some(vec![(0.0, 0.0), (0.45, 0.22), (1.0, 1.0)]),
        baseline_exposure_offset: 0.0,
    });
    let incoming = store.join("incoming");
    std::fs::create_dir_all(&incoming).unwrap();
    let dcp_path = incoming.join("synth-auto-curve.dcp");
    std::fs::write(&dcp_path, &dcp).unwrap();
    let dcp_hash = lx_profiles::hash_bytes(&dcp);
    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/">
        <x:Description crs:PresetType="Look" crs:Name="Synth Auto Look" crs:Group="Synth" crs:SupportsAmount="True"
        crs:CameraProfile="Synth Auto Curve" crs:Amount="1.0" crs:Clarity2012="8"><crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 0</rdf:li><rdf:li>128, 96</rdf:li><rdf:li>255, 255</rdf:li></rdf:Seq></crs:ToneCurvePV2012></x:Description></x:xmpmeta>"#;
    let look_path = incoming.join("synth-auto-look.xmp");
    std::fs::write(&look_path, xmp.as_bytes()).unwrap();
    let look = lx_profiles::classify_bytes(&look_path, std::fs::read(&look_path).unwrap());
    assert_eq!(look.status, lx_profiles::ProfileStatus::Ready);
    let scan = cat.scan_profile_paths(&[incoming]);
    cat.import_discovered_profiles(&scan).unwrap();
    (dcp_hash, look.hash)
}

fn wait_profile_row(h: &mut Headless, hash: [u8; 32]) -> usize {
    h.wait(T, |h| {
        h.ctrl.pump();
        h.ui.global::<lx_app::ProfilePickerState>()
            .get_rows()
            .iter()
            .any(|row| row.hash_key == lx_profiles::hex_hash(&hash))
    })
    .unwrap();
    h.ui.global::<lx_app::ProfilePickerState>()
        .get_rows()
        .iter()
        .position(|row| row.hash_key == lx_profiles::hex_hash(&hash))
        .unwrap()
}

fn check_auto_sane(path: &Path, state: &SemanticState, label: &str) -> LightAuto {
    let (auto, left, right) = lx_app::worker::light_auto_pair(path, Some(state)).unwrap();
    let before = lx_app::light_auto::measure(&left);
    let after = lx_app::light_auto::measure(&right);
    assert!(
        auto.exposure.abs() <= 2.0 + 1e-9,
        "{label} exposure {}",
        auto.exposure
    );
    assert!(
        after.clipped <= before.clipped + 0.001 + 1e-6,
        "{label} clipping grew {} -> {}",
        before.clipped,
        after.clipped
    );
    auto
}

#[test]
fn light_auto_profile_curve_and_preview() {
    if test_support::run_isolated() {
        return;
    }
    let original = corpus_raw();
    if !original.is_file() {
        eprintln!("RAW fixture unavailable");
        return;
    }
    let before_hash = sha(&original);
    let raw = common::CopiedRaw::new(&original);
    let source = lx_pipe::raw_input::open(raw.path(), lx_par::threads()).unwrap();
    let camera = format!("{} {}", source.metadata.make, source.metadata.model);
    drop(source);
    let store = PathBuf::from(std::env::var_os("LX_LIBRARY_STORE").expect("isolated library"));
    let (dcp_hash, look_hash) = seed_curve_profile(&store, &camera);

    let mut h = Headless::new().unwrap();
    h.load_and_wait(raw.path(), T).unwrap();
    settle(&mut h);

    press_auto(&mut h);
    let plain = auto_values(&h.ctrl.state());
    assert_eq!(
        plain,
        check_auto_sane(raw.path(), &h.ctrl.state(), "profile off")
    );
    h.ctrl.undo();
    settle(&mut h);

    h.ui.invoke_profile_open_picker();
    let dcp_row = wait_profile_row(&mut h, dcp_hash);
    h.ui.global::<lx_app::ProfilePickerState>()
        .invoke_apply(dcp_row as i32);
    settle(&mut h);
    assert_eq!(h.ctrl.state().camera_profile, Some(dcp_hash));
    assert!(h.ctrl.state().camera_profile_curve);
    let curve_on_px = pixels(&h);
    press_auto(&mut h);
    let curve_on = auto_values(&h.ctrl.state());
    assert_eq!(
        curve_on,
        check_auto_sane(raw.path(), &h.ctrl.state(), "profile curve on")
    );
    assert_ne!(pixels(&h).data, curve_on_px.data);
    h.ctrl.undo();
    settle(&mut h);

    h.ui.invoke_profile_curve_changed(false);
    settle(&mut h);
    assert!(!h.ctrl.state().camera_profile_curve);
    press_auto(&mut h);
    let curve_off = auto_values(&h.ctrl.state());
    assert_eq!(
        curve_off,
        check_auto_sane(raw.path(), &h.ctrl.state(), "profile curve off")
    );
    assert_ne!(curve_on, curve_off);
    h.ctrl.undo();
    settle(&mut h);

    h.ui.invoke_profile_open_picker();
    let look_row = wait_profile_row(&mut h, look_hash);
    h.ui.global::<lx_app::ProfilePickerState>()
        .invoke_apply(look_row as i32);
    settle(&mut h);
    assert!(h.ctrl.state().look.is_some());
    press_auto(&mut h);
    assert_eq!(
        auto_values(&h.ctrl.state()),
        check_auto_sane(raw.path(), &h.ctrl.state(), "look on")
    );
    h.ctrl.undo();
    settle(&mut h);
    h.ctrl.undo();
    settle(&mut h);

    let committed = h.ctrl.state();
    let before_preview = pixels(&h);
    h.ui.invoke_profile_open_picker();
    let preview_row = wait_profile_row(&mut h, look_hash);
    h.ui.global::<lx_app::ProfilePickerState>()
        .invoke_hover(preview_row as i32);
    settle(&mut h);
    assert_ne!(pixels(&h).data, before_preview.data, "preview shows");
    assert_eq!(h.ctrl.state().look, committed.look);
    press_auto(&mut h);
    assert_eq!(
        h.ui.global::<lx_app::ProfilePickerState>()
            .get_hover_index(),
        -1,
        "Auto ends the profile preview"
    );
    assert_eq!(h.ctrl.state().look, committed.look);
    assert_eq!(h.ctrl.state().camera_profile, committed.camera_profile);
    let after_preview_auto = auto_values(&h.ctrl.state());
    assert_eq!(after_preview_auto, curve_off);
    h.ctrl.undo();
    settle(&mut h);
    assert!(
        max_abs(&before_preview, &pixels(&h)) <= 1e-5,
        "undo after preview Auto restores the committed picture"
    );

    eprintln!(
        "profile Auto plain={plain:?} curve_on={curve_on:?} curve_off={curve_off:?} preview={after_preview_auto:?}"
    );
    assert_eq!(sha(&original), before_hash);
}

#[test]
fn light_auto_open_45mp_time() {
    if test_support::run_isolated() {
        return;
    }
    let original = PathBuf::from(
        r"C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
    );
    if !original.is_file() {
        eprintln!("RAW fixture unavailable");
        return;
    }
    let before_hash = sha(&original);
    let raw = common::CopiedRaw::new(&original);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(raw.path(), T).unwrap();
    settle(&mut h);
    h.ui.set_reduce_motion(true);
    h.ui.invoke_focus_row(2);
    h.repaint();
    // Report separately from the immediate press. Let initial instruments
    // and Loupe finish in this optional already-idle measurement.
    if std::env::var_os("LX_AUTO_IDLE").is_some() {
        let open = Instant::now();
        h.wait(T, |_| open.elapsed() >= Duration::from_secs(2))
            .unwrap();
        settle(&mut h);
    }
    let mut first = None;
    for _ in 0..7 {
        let started = Instant::now();
        click_auto(&h.ui);
        assert!(h.ctrl.light_auto_pending());
        h.wait(T, |h| !h.ctrl.light_auto_pending()).unwrap();
        let solve = started.elapsed().as_secs_f64() * 1e3;
        settle(&mut h);
        let ms = started.elapsed().as_secs_f64() * 1e3;
        let values = auto_values(&h.ctrl.state());
        assert_eq!(*first.get_or_insert(values), values);
        eprintln!("D850 already-open Auto commit={solve:.1} settled={ms:.1} ms {values:?}");
        h.ctrl.undo();
        settle(&mut h);
    }
    assert_eq!(sha(&original), before_hash);
}

#[test]
fn all_rendering_characters() {
    if test_support::run_isolated() {
        return;
    }
    let original = corpus_raw();
    if !original.is_file() {
        return;
    }
    let raw = common::CopiedRaw::new(&original);
    for mapper in lx_semantic::RenderingCharacter::ALL {
        let mut state = SemanticState::default();
        state.set_character(mapper);
        let a = check_auto_sane(raw.path(), &state, &format!("{mapper:?}"));
        eprintln!("{mapper:?} {a:?}");
    }
}

#[test]
fn local_edits_lens_and_rotated_crop_are_measured() {
    use lx_semantic::masks::{Component, Layer, Source};
    if test_support::run_isolated() {
        return;
    }
    let original = PathBuf::from(
        "C:/Dev/LUMINEXIS_data/corpus/nikon/Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
    );
    if !original.is_file() {
        return;
    }
    let raw = common::CopiedRaw::new(&original);
    let source = lx_pipe::raw_input::open(raw.path(), lx_par::threads()).unwrap();
    let m = &source.metadata;
    let lens = format!(
        r#"<root Lens="{}" Make="{}" Model="{}" ProfileName="Auto lens" FocalLength="{}"><PerspectiveModel RadialDistortParam1="-0.05"/></root>"#,
        m.lens, m.make, m.model, m.focal_length
    );
    drop(source);
    let store = PathBuf::from(std::env::var_os("LX_LIBRARY_STORE").unwrap());
    let mut cat = lx_library::Catalogue::open(&store).unwrap();
    let folder = store.join("incoming");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("lens.lcp"), &lens).unwrap();
    let scan = cat.scan_profile_paths(&[folder]);
    cat.import_discovered_profiles(&scan).unwrap();
    drop(cat);
    let mut state = SemanticState::default();
    let measure = |s: &SemanticState| {
        lx_app::worker::light_auto_pair(raw.path(), Some(s))
            .unwrap()
            .1
    };
    let original = measure(&state);
    let mut g = state.geometry();
    g.turn(true);
    g.set_crop([0.2, 0.1, 0.85, 0.9]);
    state.set_geometry(g);
    let crop = measure(&state);
    assert!(crop.h > crop.w && original.w > original.h);
    state.set_lens_profile(Some(lx_profiles::hash_bytes(lens.as_bytes())));
    let corrected = measure(&state);
    assert!(corrected.data != crop.data, "lens");
    let mut layer = Layer::new(1);
    layer.adjustments.exposure = 1.;
    layer.components.push(Component::new(Source::Geometry {
        shape: lx_mask::Shape::Radial {
            center: [0.5; 2],
            radius: [0.75, 0.6],
            angle: 0.2,
            feather: 0.7,
        },
    }));
    state.mask_layers.push(layer);
    let masked = measure(&state);
    assert!(masked.data != corrected.data, "mask");
    state.set(ControlId::Exposure, 1.25);
    state.set(ControlId::Contrast, 40.);
    state.set(ControlId::Vibrance, -20.);
    assert!(measure(&state).data == masked.data);
}
