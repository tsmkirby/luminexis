use lx_app::{ExportState, headless::Headless};
use lx_library::Catalogue;
use lx_semantic::{SemanticState, defringe::Control};
use slint::{ComponentHandle, Model};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(60);

fn settled(h: &mut Headless) -> u64 {
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert_eq!(h.ui.get_render_state(), "Ready");
    h.ctrl.last_hash()
}

fn export(h: &mut Headless, destination: &Path, index: usize) {
    let view = h.ui.global::<ExportState>();
    view.invoke_open(0);
    view.set_destination(destination.to_string_lossy().as_ref().into());
    view.set_format(4);
    view.set_profile(3);
    view.invoke_enqueue(false);
    h.wait(WAIT, |h| {
        h.ui.global::<ExportState>()
            .get_rows()
            .row_data(index)
            .is_some_and(|row| !row.active && row.status.starts_with("Saved "))
    })
    .unwrap();
}

#[test]
fn optics_and_local_defringe_offscreen() {
    let data = lx_app::data_dir();
    fs::create_dir_all(&data).unwrap();
    let scratch = tempfile::tempdir_in(data).unwrap();
    let path = scratch.path().join("fringed-edges.png");
    image::RgbImage::from_fn(1024, 640, |x, y| {
        let distance = ((x + y / 11) % 101) as i32 - 50;
        image::Rgb(match distance {
            -1 => [150, 55, 178],
            0 => [184, 239, 151],
            ..=-2 => [42; 3],
            _ => [234; 3],
        })
    })
    .save(&path)
    .unwrap();
    let original = lx_library::hash_file(&path).unwrap();
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&path, WAIT).unwrap();
    h.ui.set_optics_open(true);
    let before = settled(&mut h);
    assert_eq!(h.ui.get_defringe_rows().row_count(), Control::ALL.len());
    assert_eq!(h.ui.get_defringe_rows().row_data(Control::PurpleCenter as usize).unwrap().value, 310.0);
    h.ui.invoke_defringe_commit(2, 160.0);
    assert_eq!(h.ctrl.state().defringe().get(Control::PurpleWidth), 160.0);
    h.ui.invoke_defringe_commit(0, 100.0);
    h.ui.invoke_defringe_commit(3, 100.0);
    let global_hash = settled(&mut h);
    assert_ne!(global_hash, before);
    h.ctrl.undo();
    assert_ne!(settled(&mut h), global_hash);
    h.ctrl.redo();
    assert_eq!(settled(&mut h), global_hash);

    #[cfg(feature = "local-defringe")]
    {
        assert!(h.ui.get_local_defringe());
        h.ui.set_masks_open(true);
        h.ui.invoke_mask_action("new".into(), 0);
        h.ui.invoke_mask_action("add".into(), 1);
        h.ui.invoke_mask_pointer(0, 0.44, 0.48);
        h.ui.invoke_mask_pointer(1, 0.67, 0.67);
        h.ui.invoke_mask_pointer(2, 0.67, 0.67);
        h.ui.invoke_mask_value("defringe".into(), 100.0, true);
        let protected = settled(&mut h);
        assert_ne!(protected, global_hash);
        h.ctrl.undo();
        assert_eq!(settled(&mut h), global_hash);
        h.ctrl.redo();
        assert_eq!(settled(&mut h), protected);
        h.ui.invoke_mask_value("defringe".into(), -100.0, true);
        assert_ne!(settled(&mut h), protected);
    }

    let count = h.ctrl.history_len();
    let mut latencies = Vec::new();
    for amount in (25..85).step_by(3) {
        let start = Instant::now();
        h.ui.invoke_defringe_live(0, amount as f32);
        settled(&mut h);
        h.repaint();
        latencies.push(start.elapsed().as_secs_f64() * 1e3);
    }
    assert_eq!(h.ctrl.history_len(), count);
    h.ui.invoke_defringe_commit(0, 82.0);
    settled(&mut h);
    assert_eq!(h.ctrl.history_len(), count + 1);
    latencies.sort_by(f64::total_cmp);
    eprintln!(
        "Defringe Fit {:?} callback to offscreen paint p50/p95/max {:.2}/{:.2}/{:.2} ms (n=20)",
        h.ctrl.last_frame_px(),
        latencies[9],
        latencies[18],
        latencies[19]
    );

    h.ctrl.flush_history().unwrap();
    let store = std::env::var_os("LX_LIBRARY_STORE").map_or_else(
        || lx_app::default_paths().config.join("library"),
        From::from,
    );
    let catalogue = Catalogue::open(&store).unwrap();
    let id = catalogue
        .photo_id_at(&path.canonicalize().unwrap())
        .unwrap()
        .unwrap();
    let history = catalogue
        .load_edit_history(id, SemanticState::decode_edit)
        .unwrap();
    let saved = &history
        .steps
        .iter()
        .find(|step| step.id == history.cursor)
        .unwrap()
        .state;
    assert_eq!(saved.defringe(), h.ctrl.state().defringe());
    assert_eq!(saved.mask_layers, h.ctrl.state().mask_layers);

    let edited = scratch.path().join("edited");
    export(&mut h, &edited, 0);
    h.ui.invoke_defringe_reset(0);
    h.ui.invoke_defringe_reset(3);
    if cfg!(feature = "local-defringe") {
        h.ui.invoke_mask_value("defringe".into(), 0.0, true);
    }
    h.ctrl.flush_history().unwrap();
    let neutral = scratch.path().join("neutral");
    export(&mut h, &neutral, 1);
    let edited = image::open(edited.join("fringed-edges.png"))
        .unwrap()
        .to_rgb16();
    let neutral = image::open(neutral.join("fringed-edges.png"))
        .unwrap()
        .to_rgb16();
    assert_eq!(edited.dimensions(), neutral.dimensions());
    assert_ne!(edited.as_raw(), neutral.as_raw());
    assert_eq!(lx_library::hash_file(&path).unwrap(), original);
}
