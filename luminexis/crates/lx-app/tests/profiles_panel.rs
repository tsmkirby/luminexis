use lx_app::headless::Headless;
use lx_library::Catalogue;
use lx_profiles::{
    CameraProfile, ProfileStatus, classify_bytes, identity_matrix, write_synthetic_dcp,
};
use slint::platform::Key;
use slint::{ComponentHandle, Model};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const WAIT: Duration = test_support::COMPLETION;

#[path = "common/capture.rs"]
mod capture;
#[path = "../../../test-support/mod.rs"]
mod test_support;

fn settled(h: &mut Headless) -> u64 {
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.ctrl.last_hash()
}

fn write_png(path: &Path, rgba: &[u8], w: u32, h: u32) {
    let image = image::RgbaImage::from_raw(w, h, rgba.to_vec()).unwrap();
    image.save(path).unwrap();
}

fn shot_panel(h: &mut Headless, name: &str) {
    // Pictures of the panel only on request.
    let Some(dir) = std::env::var_os("LX_PANEL_SHOTS").map(PathBuf::from) else { return };
    fs::create_dir_all(&dir).unwrap();
    for (scale, suffix) in [(1., "100"), (1.5, "150")] {
        h.ui.window()
            .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        h.ui.set_device_scale(scale);
        h.resize((1920. * scale) as u32, (1080. * scale) as u32);
        let rgb = h.render();
        let size = h.ui.window().size();
        let rgba: Vec<u8> = rgb
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect();
        write_png(
            &dir.join(format!("{name}-{suffix}.png")),
            &rgba,
            size.width,
            size.height,
        );
    }
    h.ui.window()
        .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 1. });
    h.ui.set_device_scale(1.);
    h.resize(1920, 1080);
}

fn seed_catalogue(
    store: &Path,
    camera: &str,
    metadata: &lx_history::ImageMetadata,
) -> ([u8; 32], [u8; 32]) {
    let mut cat = Catalogue::open(store).unwrap();
    let dcp = write_synthetic_dcp(&CameraProfile {
        unique_camera_model: camera.into(),
        name: "Synth Panel Standard".into(),
        uuid: None,
        copyright: None,
        illuminant1: 21,
        illuminant2: None,
        color_matrix1: identity_matrix(),
        color_matrix2: None,
        calibration1: None,
        calibration2: None,
        forward_matrix1: None,
        forward_matrix2: None,
        huesat: None,
        look: None,
        tone_curve: None,
        baseline_exposure_offset: 0.0,
    });
    let incoming = store.join("incoming");
    fs::create_dir_all(&incoming).unwrap();
    let dcp_path = incoming.join("synth-body.dcp");
    fs::write(&dcp_path, &dcp).unwrap();
    let dcp_hash = lx_profiles::hash_bytes(&dcp);
    let xmp = format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/">
        <x:Description crs:PresetType="Look" crs:Name="Synth Panel Look" crs:Group="Synth" crs:SupportsAmount="True"
        crs:CameraProfile="Synth Panel Standard" crs:Amount="0.65" crs:Clarity2012="15"><crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 0</rdf:li><rdf:li>128, 80</rdf:li><rdf:li>255, 255</rdf:li></rdf:Seq></crs:ToneCurvePV2012></x:Description></x:xmpmeta>"#
    );
    let look_path = incoming.join("synth-look.xmp");
    fs::write(&look_path, xmp.as_bytes()).unwrap();
    let look = classify_bytes(&look_path, fs::read(&look_path).unwrap());
    assert_eq!(look.status, ProfileStatus::Ready);
    let mut scan = cat.scan_profile_paths(&[incoming]);
    let fixed = xmp
        .replace("Synth Panel Look", "Synthetic Fixed Look")
        .replace("SupportsAmount=\"True\"", "SupportsAmount=\"False\"");
    scan.entries
        .push(classify_bytes(Path::new("fixed.xmp"), fixed.into_bytes()));
    let lens = format!(
        r#"<root Lens="{}" Make="{}" Model="{}" ProfileName="Synthetic matched lens" FocalLength="{}"><PerspectiveModel RadialDistortParam1="-0.02"/></root>"#,
        metadata.lens, metadata.make, metadata.model, metadata.focal_length
    );
    scan.entries
        .push(classify_bytes(Path::new("matched.lcp"), lens.into_bytes()));
    for i in 0..5996 {
        let xml = format!(
            r#"<root Lens="Synthetic {i}" Make="Synthetic" Model="PanelCam" FocalLength="50"><PerspectiveModel RadialDistortParam1="-0.15"/></root>"#
        );
        scan.entries
            .push(classify_bytes(Path::new("synthetic.lcp"), xml.into_bytes()));
    }
    cat.import_discovered_profiles(&scan).unwrap();
    (dcp_hash, look.hash)
}

#[test]
fn profiles_panel_offscreen() {
    let scratch = test_support::scratch("profiles-panel-");
    let store = scratch.path().join("library");
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus");
    let (image_path, before_hash, source) = ["d750.nef", "z62.nef", "canon.cr3", "leica.dng"]
        .into_iter()
        .find_map(|name| {
            let path = corpus.join(name);
            let hash = lx_library::hash_file(&path).unwrap();
            let source = lx_pipe::raw_input::open(&path, lx_par::threads()).unwrap();
            println!(
                "{}: make={}, model={}, lens={}, focal={}, format={}",
                name,
                source.metadata.make,
                source.metadata.model,
                source.metadata.lens,
                source.metadata.focal_length,
                source.format_factor()
            );
            assert_eq!(lx_library::hash_file(&path).unwrap(), hash);
            (!source.metadata.lens.is_empty() && source.metadata.focal_length > 0.)
                .then_some((path, hash, source))
        })
        .expect("RAW with lens metadata");
    let camera = format!("{} {}", source.metadata.make, source.metadata.model);
    let (dcp, look_hash) = seed_catalogue(&store, &camera, &source.metadata);
    drop(source);

    unsafe {
        std::env::set_var("LX_LIBRARY_STORE", &store);
        std::env::set_var("LX_DATA", scratch.path());
    }

    let mut h = Headless::new().unwrap();
    h.load_and_wait(&image_path, WAIT).unwrap();
    h.ui.set_reduce_motion(true);
    h.ui.set_profile_open(true);
    h.ui.set_light_open(false);
    h.ui.set_colour_open(false);
    h.wait(WAIT, |h| {
        h.ui.global::<lx_app::ProfilePickerState>()
            .get_rows()
            .iter()
            .any(|row| row.hash_key == lx_profiles::hex_hash(&look_hash))
    })
    .unwrap();
    let started = std::time::Instant::now();
    h.ui.invoke_profile_open_picker();
    let picker_ms = started.elapsed().as_secs_f64() * 1000.;
    assert!(picker_ms <= 100., "picker opened in {picker_ms:.2} ms");
    let picker = h.ui.global::<lx_app::ProfilePickerState>();
    assert!(
        picker
            .get_rows()
            .iter()
            .all(|row| row.section != "Lens profiles")
    );
    for query in ["s", "sy", "syn", "synt", ""] {
        let start = std::time::Instant::now();
        picker.set_search(query.into());
        picker.invoke_search_changed();
        let ms = start.elapsed().as_secs_f64() * 1000.;
        assert!(ms <= 16., "search {query} took {ms:.2} ms");
        println!("search {query}: {ms:.2} ms");
    }
    println!("picker: {picker_ms:.2} ms");
    h.repaint();
    shot_panel(&mut h, "profile-picker");
    let dcp_row =
        h.ui.global::<lx_app::ProfilePickerState>()
            .get_rows()
            .iter()
            .position(|row| row.hash_key == lx_profiles::hex_hash(&dcp))
            .unwrap();
    h.ui.global::<lx_app::ProfilePickerState>()
        .invoke_apply(dcp_row as i32);
    settled(&mut h);
    shot_panel(&mut h, "profile-camera");
    h.ui.global::<lx_app::ProfilePickerState>().invoke_close();

    h.ui.global::<lx_app::ProfileImportState>().invoke_open();
    h.repaint();
    let import = h.ui.global::<lx_app::ProfileImportState>();
    import.set_summary("3 found, 1 ready, 1 partly supported, 1 refused".into());
    import.set_rows(slint::ModelRc::new(slint::VecModel::from(vec![
        lx_app::ProfileReportRow {
            name: "Synthetic camera".into(),
            kind: "dcp".into(),
            status: "ready".into(),
            ..Default::default()
        },
        lx_app::ProfileReportRow {
            name: "Synthetic look".into(),
            kind: "xmp".into(),
            status: "ready".into(),
            reason: "Clarity".into(),
            ..Default::default()
        },
        lx_app::ProfileReportRow {
            name: "Synthetic fisheye".into(),
            kind: "lcp".into(),
            status: "unsupported".into(),
            reason: "Fisheye model".into(),
            ..Default::default()
        },
    ])));
    shot_panel(&mut h, "profile-import-report");
    h.ui.global::<lx_app::ProfileImportState>().invoke_close();

    let start_len = h.ctrl.history_len();
    let file_lens = h.ctrl.state().lens_name.clone();
    assert_eq!(h.ui.get_lens_mode(), 0);
    h.ui.set_profile_open(false);
    h.ui.set_lens_open(true);
    h.ui.set_panel_ranks(slint::ModelRc::new(slint::VecModel::from(vec![
        1, 2, 4, 5, 6, 0, 7, 3,
    ])));
    shot_panel(&mut h, "lens-off");
    h.ui.invoke_lens_mode_changed(1);
    settled(&mut h);
    assert_eq!(h.ctrl.state().lens_name, file_lens);
    assert!(
        h.ui.get_lens_label().contains("Synthetic matched lens"),
        "{}",
        h.ui.get_lens_label()
    );
    shot_panel(&mut h, "lens-automatic");
    h.ui.invoke_lens_choose_open();
    shot_panel(&mut h, "lens-chooser");
    let chooser = h.ui.global::<lx_app::LensChooseState>();
    let maker = chooser
        .get_makers()
        .iter()
        .position(|name| name != "Synthetic")
        .unwrap();
    chooser.invoke_pick_maker(maker as i32);
    chooser.invoke_confirm();
    settled(&mut h);
    assert_eq!(h.ctrl.state().lens_name, file_lens);
    assert!(h.ctrl.state().lens_profile.is_some());
    shot_panel(&mut h, "lens-chosen");
    h.ctrl.undo();
    h.ctrl.undo();
    settled(&mut h);
    assert_eq!(h.ctrl.history_len(), start_len + 2);

    h.ui.invoke_profile_open_picker();
    h.ui.global::<lx_app::ProfilePickerState>().invoke_hover(1);
    settled(&mut h);
    h.ui.global::<lx_app::ProfilePickerState>().invoke_close();
    h.key_special(Key::Escape, true);
    h.key_special(Key::Escape, false);
    settled(&mut h);

    h.wait(WAIT, |h| {
        h.ctrl.pump();
        h.ui.global::<lx_app::ProfilePickerState>()
            .get_rows()
            .row_count()
            > 1
    })
    .ok();
    let picker = h.ui.global::<lx_app::ProfilePickerState>();
    let row = picker
        .get_rows()
        .iter()
        .position(|row| row.hash_key == lx_profiles::hex_hash(&look_hash))
        .expect("imported look in picker");
    let committed = h.ctrl.state();
    settled(&mut h);
    let steps = h.ctrl.history_len();
    let shown = |h: &Headless| h.ui.get_canvas_image().to_rgba8().unwrap().as_bytes().to_vec();
    let before_hover = shown(&h);
    // A preview changes the picture and nothing else, and every way out ends it.
    for leave in ["row", "close", "undo", "library"] {
        h.ui.invoke_profile_open_picker();
        let ui = h.ui.clone_strong();
        let picker = ui.global::<lx_app::ProfilePickerState>();
        picker.invoke_hover(row as i32);
        settled(&mut h);
        assert_ne!(shown(&h), before_hover, "{leave}: the preview shows");
        assert_eq!(h.ctrl.state().look, committed.look);
        assert_eq!(h.ctrl.history_len(), steps);
        match leave {
            "row" => picker.invoke_hover(-1),
            "close" => picker.invoke_close(),
            "undo" => {
                h.ctrl.undo();
                h.ctrl.redo();
            }
            _ => {
                h.ui.set_library_mode(true);
                h.ctrl.pump();
                h.ui.set_library_mode(false);
            }
        }
        settled(&mut h);
        assert!(shown(&h) == before_hover, "{leave}: the picture came back");
        assert_eq!(h.ctrl.state().look, committed.look);
    }
    h.ui.invoke_profile_open_picker();
    let picker = h.ui.global::<lx_app::ProfilePickerState>();
    picker.invoke_apply(row as i32);
    assert_eq!(h.ctrl.state().look.unwrap().amount, None);
    assert!((h.ui.get_profile_amount() - 65.).abs() < 0.01);
    h.ui.set_profile_open(true);
    h.ui.set_lens_open(false);
    h.ui.set_panel_ranks(slint::ModelRc::new(slint::VecModel::from(vec![
        0, 1, 3, 4, 5, 6, 7, 2,
    ])));
    settled(&mut h);
    shot_panel(&mut h, "profile-partial");
    let length = h.ctrl.history_len();
    h.ui.invoke_profile_amount_changed(120., false);
    h.ui.invoke_profile_amount_changed(130., false);
    assert_eq!(h.ctrl.history_len(), length);
    h.ui.invoke_profile_amount_changed(140., true);
    assert_eq!(h.ctrl.history_len(), length + 1);
    h.ui.invoke_profile_open_picker();
    let picker = h.ui.global::<lx_app::ProfilePickerState>();
    let same = picker
        .get_rows()
        .iter()
        .position(|row| row.hash_key == lx_profiles::hex_hash(&look_hash))
        .unwrap();
    picker.invoke_apply(same as i32);
    assert_eq!(h.ctrl.state().look.unwrap().amount, Some(140.));
    h.ui.invoke_profile_open_picker();
    let fixed = picker
        .get_rows()
        .iter()
        .position(|row| row.label == "Synthetic Fixed Look")
        .unwrap();
    picker.invoke_apply(fixed as i32);
    assert_eq!(h.ctrl.state().look.unwrap().amount, None);
    assert_eq!(h.ui.get_profile_amount(), 100.);
    assert!(!h.ui.get_profile_amount_enabled());
    settled(&mut h);
    h.ctrl.undo();
    settled(&mut h);

    assert_eq!(lx_library::hash_file(&image_path).unwrap(), before_hash);
    drop(h);
    unsafe {
        std::env::remove_var("LX_LIBRARY_STORE");
        std::env::remove_var("LX_DATA");
    }
}
