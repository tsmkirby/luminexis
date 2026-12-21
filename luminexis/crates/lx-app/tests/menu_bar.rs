use lx_app::headless::Headless;
use lx_app::{AppMenuGroup, LibraryState, MenuGate, MenuState};
use slint::{ComponentHandle, Model};
use slint::platform::Key;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[path = "common/library_fixture.rs"]
mod fixture;

fn press(h: &Headless, key: &str) {
    h.key(key, true);
    h.key(key, false);
}

fn special(h: &Headless, key: Key) {
    h.key_special(key, true);
    h.key_special(key, false);
}

fn tap(h: &Headless, x: f32, y: f32) {
    h.pointer_down(x, y);
    h.pointer_up(x, y);
}

fn open(h: &mut Headless, index: usize) -> Duration {
    let start = Instant::now();
    tap(h, 46.0 + 76.0 * index as f32, 16.0);
    h.repaint();
    let elapsed = start.elapsed();
    assert_eq!(h.ui.global::<MenuState>().get_open_index(), index as i32);
    elapsed
}

fn filename(group: &AppMenuGroup) -> String {
    group.title.replace('&', "").to_ascii_lowercase()
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
fn system_menu_dispatch_context_keyboard_and_review_capture() {
    if test_support::run_isolated() {
        return;
    }
    let mut h = Headless::new().unwrap();
    let parent = lx_app::data_dir();
    std::fs::create_dir_all(&parent).unwrap();
    let temp = tempfile::tempdir_in(parent).unwrap();
    let catalogue = fixture::synthetic_catalogue(temp.path());
    let sources: Vec<_> = std::fs::read_dir(temp.path().join("photos")).unwrap()
        .map(|file| {
            let path = file.unwrap().path();
            let hash = lx_library::hash_file(&path).unwrap();
            (path, hash)
        })
        .collect();
    h.ctrl.install_library(catalogue).unwrap();
    let ui = h.ui.clone_strong();
    let menu = ui.global::<MenuState>();
    let library = ui.global::<LibraryState>();
    let groups: Vec<_> = menu.get_groups().iter().collect();
    assert_eq!(groups.iter().map(filename).collect::<Vec<_>>(),
        ["file", "edit", "library", "develop", "photo", "settings", "tools", "view", "window", "help"]);

    // Exercise production bindings with pointer input and the Ctrl+K editor.
    open(&mut h, 8);
    tap(&h, 46.0 + 76.0 * 8.0, 51.0);
    h.repaint();
    assert!(ui.get_library_mode());
    assert!(library.get_selection_count() > 0);
    open(&mut h, 4);
    press(&h, "5");
    h.repaint();
    assert!(library.get_decision().contains("★★★★★"));
    assert!(ui.invoke_menu_enabled(MenuGate::Undo));
    open(&mut h, 4);
    press(&h, "4");
    h.repaint();
    assert!(
        library.get_decision().contains("★★★★☆"),
        "four-star rating was not applied: {} ({})",
        library.get_decision(),
        library.get_message()
    );
    open(&mut h, 1);
    press(&h, "u");
    h.repaint();
    assert!(library.get_decision().contains("★★★★★"));
    assert!(ui.invoke_menu_enabled(MenuGate::Redo));
    open(&mut h, 4);
    press(&h, "l");
    h.repaint();
    assert_eq!(library.get_delete_mode(), 1);
    assert!(library.get_delete_open());
    assert!(!ui.invoke_menu_enabled(MenuGate::Selection));
    special(&h, Key::Escape);
    assert!(!library.get_delete_open());
    h.key_special(Key::Control, true);
    press(&h, "k");
    h.key_special(Key::Control, false);
    h.repaint();
    assert!(ui.get_cmd_open());
    for ch in "Develop Workspace".chars() {
        press(&h, &ch.to_string());
    }
    special(&h, Key::Return);
    h.repaint();
    assert!(!ui.get_library_mode());
    assert!(!ui.get_cmd_open());

    // An uninterrupted Alt tap opens the bar only on release.
    h.key_special(Key::Alt, true);
    h.repaint();
    assert_eq!(menu.get_open_index(), -1);
    h.key_special(Key::Alt, false);
    h.repaint();
    assert_eq!(menu.get_open_index(), 0);
    special(&h, Key::RightArrow);
    h.repaint();
    assert_eq!(menu.get_open_index(), 1);
    special(&h, Key::Escape);
    h.repaint();
    assert_eq!(menu.get_open_index(), -1);
    h.key_special(Key::Alt, true);
    press(&h, "f");
    h.key_special(Key::Alt, false);
    h.repaint();
    assert_eq!(menu.get_open_index(), -1, "a key chord must cancel the Alt tap");
    assert!(!ui.invoke_menu_enabled(MenuGate::Image));
    assert!(!ui.invoke_menu_enabled(MenuGate::Selection));
    h.load_and_wait(&temp.path().join("photos/Frame-00003.jpg"), test_support::COMPLETION).unwrap();
    open(&mut h, 3);
    press(&h, "b");
    h.repaint();
    assert!(ui.get_split_active());
    open(&mut h, 3);
    press(&h, "b");
    h.repaint();
    assert!(!ui.get_split_active());

    // Record real menu-row activations at the controller boundary. Synthetic
    // context values enable every action at least once, including actions
    // that require a folder dialog or mutate the catalogue.
    let received = Rc::new(Cell::new(None));
    let sink = received.clone();
    menu.on_item_selected(move |id| sink.set(Some(id)));
    let review = std::env::var_os("LX_MENU_REVIEW").map(PathBuf::from);
    if let Some(dir) = &review {
        std::fs::create_dir_all(dir).unwrap();
    }
    let mut seen = Vec::new();
    let mut checked = 0;
    for (mode, name) in [(false, "develop"), (true, "library")] {
        if mode {
            ui.invoke_toggle_library();
            h.wait(test_support::COMPLETION, |_| library.get_preview().size().width > 0).unwrap();
            let exposure = h.ctrl.value(lx_semantic::ControlId::Exposure);
            assert_eq!(h.ctrl.run_command("exposure 1"), lx_app::controller::CmdOutcome::NoMatch);
            assert_eq!(h.ctrl.value(lx_semantic::ControlId::Exposure), exposure);
        }
        library.set_can_undo(mode);
        library.set_can_redo(mode);
        library.set_can_undo_removal(mode);
        let mut timings = Vec::new();
        for (i, group) in groups.iter().enumerate() {
            timings.push(open(&mut h, i).as_secs_f64() * 1000.0);
            if let Some(dir) = &review {
                write_png(&dir.join(format!("{name}-{}.png", filename(group))), &h.render()).unwrap();
            }
            for (row, entry) in group.items.iter().enumerate() {
                if menu.get_open_index() != i as i32 {
                    open(&mut h, i);
                }
                let expected = match entry.gate {
                    MenuGate::Library | MenuGate::Selection | MenuGate::Removal | MenuGate::DevelopWorkspace |
                        MenuGate::Undo | MenuGate::Redo => mode,
                    MenuGate::Develop | MenuGate::Image | MenuGate::Zoom | MenuGate::LibraryWorkspace => !mode,
                    _ => true,
                };
                received.set(None);
                tap(&h, 46.0 + 76.0 * i as f32, 51.0 + 28.0 * row as f32);
                h.repaint();
                assert_eq!(received.get(), expected.then_some(entry.id),
                    "{name}: {}", entry.title);
                if expected { seen.push(entry.id); }
                checked += 1;
            }
            if menu.get_open_index() >= 0 {
                special(&h, Key::Escape);
                h.repaint();
                assert_eq!(menu.get_open_index(), -1);
            }
        }
        timings.sort_by(f64::total_cmp);
        println!("{name} pointer-to-software-frame, n={}: median {:.2} ms, max {:.2} ms",
            timings.len(), (timings[4] + timings[5]) / 2.0, timings[9]);
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), groups.iter().map(|group| group.items.row_count()).sum::<usize>());
    println!("{} menu entries, {checked} context and dispatch checks", seen.len());
    for (path, hash) in sources {
        assert_eq!(lx_library::hash_file(&path).unwrap(), hash, "{}", path.display());
    }
}
