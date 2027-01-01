//! Profile and lens panels: catalogue lists, import, picker, and semantic edits.

use super::{Controller, MainWindow};
use crate::{
    LensChooseState, ProfileImportState, ProfilePickerRow, ProfilePickerState, ProfileReportRow,
};
use lx_library::{Catalogue, ImportedProfile};
use lx_profiles::{ProfileKind, ProfileStatus, ScanReport, hex_hash};
use lx_semantic::LookEdit;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::Instant;

#[cfg(windows)]
mod picker;

const STANDARD_HASH: [u8; 32] = [0; 32];

#[derive(Clone, Debug, Default)]
struct PhotoIdentity {
    make: String,
    model: String,
    metadata: lx_history::ImageMetadata,
    format: f32,
}

#[derive(Clone, Debug)]
struct LensChoice {
    label: String,
    hash: [u8; 32],
}

#[derive(Clone, Debug)]
struct PickerItem {
    section: SharedString,
    label: SharedString,
    detail: SharedString,
    hash: [u8; 32],
    kind: ProfileKind,
    cube: bool,
    look_base: Option<[u8; 32]>,
    default_amount: f32,
    adjustable: bool,
    unsupported: SharedString,
    favourite: bool,
}

pub(super) struct ProfilesPanel {
    identity: Option<PhotoIdentity>,
    items: Vec<PickerItem>,
    visible: Vec<usize>,
    folded: HashSet<SharedString>,
    favourites: HashSet<[u8; 32]>,
    import_scan: Option<ScanReport>,
    import_cancel: Option<std::sync::Arc<AtomicBool>>,
    import_rx: Option<mpsc::Receiver<ImportEvent>>,
    catalogue_rx: Option<
        mpsc::Receiver<
            Result<
                (
                    Vec<PickerItem>,
                    Vec<String>,
                    BTreeMap<String, Vec<LensChoice>>,
                    Option<LensChoice>,
                ),
                String,
            >,
        >,
    >,
    pub(super) preview_state: Option<lx_semantic::SemanticState>,
    lens_makers: Vec<String>,
    lens_by_maker: BTreeMap<String, Vec<LensChoice>>,
    automatic_lens: Option<LensChoice>,
    lens_draft_maker: String,
    lens_draft_lens: Option<[u8; 32]>,
    choosing_paths: bool,
    path_pick_rx: Option<mpsc::Receiver<Vec<PathBuf>>>,
}

enum ImportEvent {
    Scanned(Result<ScanReport, String>),
    Imported(Result<lx_library::ProfileImportReport, String>),
}

impl Default for ProfilesPanel {
    fn default() -> Self {
        Self {
            identity: None,
            items: Vec::new(),
            visible: Vec::new(),
            folded: HashSet::new(),
            favourites: HashSet::new(),
            import_scan: None,
            import_cancel: None,
            import_rx: None,
            catalogue_rx: None,
            preview_state: None,
            lens_makers: Vec::new(),
            lens_by_maker: BTreeMap::new(),
            automatic_lens: None,
            lens_draft_maker: String::new(),
            lens_draft_lens: None,
            choosing_paths: false,
            path_pick_rx: None,
        }
    }
}

fn rows_from(scan: &ScanReport) -> Vec<ProfileReportRow> {
    scan.entries
        .iter()
        .map(|entry| ProfileReportRow {
            name: entry.display_name.clone().into(),
            kind: entry.kind.map(|k| k.as_str()).unwrap_or("file").into(),
            status: entry.status.as_str().into(),
            reason: entry.reason.clone().into(),
            group: entry.group.clone().into(),
        })
        .collect()
}

fn import_summary(scan: &ScanReport) -> String {
    let mut ready = 0usize;
    let mut partial = 0usize;
    let mut refused = 0usize;
    for entry in &scan.entries {
        match entry.status {
            ProfileStatus::Ready => {
                ready += 1;
                if !entry.reason.is_empty() {
                    partial += 1;
                }
            }
            ProfileStatus::Missing | ProfileStatus::Invalid | ProfileStatus::Unsupported => {
                refused += 1
            }
        }
    }
    format!(
        "{} found · {ready} ready · {partial} partly supported · {refused} refused",
        scan.entries.len()
    )
}

pub(super) fn humanize_unsupported(raw: &str) -> String {
    if raw.trim().is_empty() {
        return String::new();
    }
    raw.split(", ")
        .map(|key| {
            key.strip_suffix("2012")
                .unwrap_or(key)
                .replace("SplitToning", "Split toning")
                .replace("ColorGrade", "Color grade")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn camera_section(group: &str) -> &'static str {
    if group.to_ascii_lowercase().contains("adobe standard") {
        "Adobe Standard"
    } else {
        "Camera matching"
    }
}

fn decode_hex32(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, pair) in text.as_bytes().chunks(2).enumerate() {
        let pair = std::str::from_utf8(pair).ok()?;
        out[i] = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(out)
}

impl Controller {
    pub(super) fn wire_profiles(self: &Rc<Self>, ui: &MainWindow) {
        let import = ui.global::<ProfileImportState>();
        let c = self.clone();
        import.on_open(move || c.open_profile_import());
        let c = self.clone();
        import.on_close(move || c.close_profile_import());
        let c = self.clone();
        import.on_scan_installed(move || c.scan_installed_profiles());
        let c = self.clone();
        import.on_choose_files(move || c.choose_profile_paths(false));
        let c = self.clone();
        import.on_choose_folder(move || c.choose_profile_paths(true));
        let c = self.clone();
        import.on_import_ready(move || c.import_discovered_profiles());
        let c = self.clone();
        import.on_cancel_work(move || c.cancel_profile_import());

        let picker = ui.global::<ProfilePickerState>();
        let c = self.clone();
        picker.on_close(move || c.close_profile_picker(true));
        let c = self.clone();
        picker.on_apply(move |index| c.apply_profile_picker(index as usize));
        let c = self.clone();
        picker.on_hover(move |index| c.hover_profile_picker(index as i32));
        let c = self.clone();
        picker.on_toggle_favourite(move |index| c.toggle_profile_favourite(index as usize));
        let c = self.clone();
        picker.on_import_profiles(move || c.open_profile_import());
        let c = self.clone();
        picker.on_search_changed(move || {
            c.restore_profile_preview();
            c.push_picker_model();
        });
        let c = self.clone();
        picker.on_move_focus(move |delta| {
            let Some(ui) = c.ui.upgrade() else { return };
            let picker = ui.global::<ProfilePickerState>();
            let panel = c.profiles.borrow();
            let mut index = picker.get_focus_index();
            if index < 0 && delta < 0 {
                index = panel.visible.len() as i32;
            }
            loop {
                index += delta;
                if index < 0 || index as usize >= panel.visible.len() {
                    return;
                }
                if panel.visible[index as usize] != usize::MAX {
                    break;
                }
            }
            drop(panel);
            picker.set_focus_index(index);
            c.hover_profile_picker(index);
        });
        let c = self.clone();
        picker.on_toggle_group(move |name| {
            let mut panel = c.profiles.borrow_mut();
            if !panel.folded.insert(name.clone()) {
                panel.folded.remove(&name);
            }
            drop(panel);
            c.restore_profile_preview();
            c.push_picker_model();
        });

        let lens = ui.global::<LensChooseState>();
        let c = self.clone();
        lens.on_close(move || c.close_lens_choose());
        let c = self.clone();
        lens.on_pick_maker(move |index| c.pick_lens_maker(index as usize));
        let c = self.clone();
        lens.on_pick_lens(move |index| c.pick_lens_name(index as usize));
        let c = self.clone();
        lens.on_confirm(move || c.confirm_manual_lens());

        let c = self.clone();
        ui.on_profile_open_picker(move || c.open_profile_picker());
        let c = self.clone();
        ui.on_profile_amount_changed(move |v, committed| c.set_profile_amount(v, committed));
        let c = self.clone();
        ui.on_profile_curve_changed(move |on| c.set_profile_curve(on));
        let c = self.clone();
        ui.on_lens_mode_changed(move |mode| c.set_lens_mode(mode as i32));
        let c = self.clone();
        ui.on_lens_correction_changed(move |distortion, fringing, vignetting| {
            c.set_lens_corrections(distortion, fringing, vignetting);
        });
        let c = self.clone();
        ui.on_lens_choose_open(move || c.open_lens_choose());
        let c = self.clone();
        ui.on_open_profile_import(move || c.open_profile_import());
    }

    pub fn refresh_profile_panel(&self) {
        self.pump_profile_import();
        let Some(ui) = self.ui.upgrade() else { return };
        let state = self
            .profiles
            .borrow()
            .preview_state
            .clone()
            .unwrap_or_else(|| self.inner.borrow().state.clone());
        ui.set_profile_name(self.profile_button_label(&state).into());
        let default_amount = state
            .look
            .and_then(|look| self.profiles.borrow().items.iter().find(|r| r.hash == look.hash).map(|r| r.default_amount))
            .unwrap_or(100.);
        ui.set_profile_amount_default(default_amount);
        let (amount, adjustable) = state
            .look
            .and_then(|look| {
                self.profiles
                    .borrow()
                    .items
                    .iter()
                    .find(|row| row.hash == look.hash)
                    .map(|row| {
                        (
                            if row.adjustable {
                                look.amount.unwrap_or(row.default_amount)
                            } else {
                                100.
                            },
                            row.adjustable,
                        )
                    })
            })
            .unwrap_or((100., false));
        ui.set_profile_amount(amount);
        ui.set_profile_amount_enabled(adjustable);
        ui.set_profile_amount_visible(state.look.is_some());
        let camera_on = state.camera_profile.is_some();
        ui.set_profile_curve_enabled(camera_on);
        ui.set_profile_curve(state.camera_profile_curve);
        ui.set_profile_unsupported(self.unsupported_notice(&state).into());
        ui.set_lens_mode(self.lens_mode_ui(&state));
        ui.set_lens_label(self.lens_button_label(&state).into());
        let o = state.lens_options;
        ui.set_lens_distortion(o.distortion);
        ui.set_lens_fringing(o.fringing);
        ui.set_lens_vignetting(o.vignetting);
        ui.set_rendering_profile_curve_note(if camera_on && state.camera_profile_curve {
            "The profile's contrast curve is in charge.".into()
        } else {
            "".into()
        });
        ui.set_profile_changed(self.profile_changed_count(&state));
        ui.set_lens_changed(self.lens_changed_count(&state));
        ui.set_profile_summary(self.profile_summary_text(&state).into());
        ui.set_lens_summary(self.lens_summary_text(&state).into());
    }

    pub(super) fn on_photo_identity(&self, metadata: lx_history::ImageMetadata, format: f32) {
        {
            let mut panel = self.profiles.borrow_mut();
            panel.items.clear();
            panel.lens_by_maker.clear();
            panel.lens_makers.clear();
            panel.automatic_lens = None;
        }
        if let Some(ui) = self.ui.upgrade() {
            self.stop_ai_noise(&ui, "");
            crate::ai_denoise::release_previous(&self.auto_wb.sensor.borrow());
            crate::ai_repair::release_previous(&self.auto_wb.sensor.borrow());
            ui.set_ai_default(crate::ai_denoise::seed(metadata.iso).into());
            Self::show_noise(&ui, self.inner.borrow().state.noise());
            ui.set_ai_xtrans(metadata.filters == 9);
            ui.set_noise_raw(metadata.raw && metadata.filters != 0 && !metadata.four_bayer);
            ui.set_noise_profile(if metadata.raw && !ui.get_noise_raw() {
                "Noise needs a Bayer or X-Trans RAW".into()
            } else { metadata.noise_description().into() });
        }
        self.profiles.borrow_mut().identity = Some(PhotoIdentity {
            make: metadata.make.clone(),
            model: metadata.model.clone(),
            metadata,
            format,
        });
        self.load_favourites();
        self.reload_catalogue_list();
    }

    fn profile_button_label(&self, state: &lx_semantic::SemanticState) -> String {
        if let Some(look) = state.look {
            if let Some(row) = self
                .profiles
                .borrow()
                .items
                .iter()
                .find(|i| i.hash == look.hash)
            {
                return row.label.to_string();
            }
        }
        if let Some(hash) = state.camera_profile {
            if let Some(row) = self.profiles.borrow().items.iter().find(|i| i.hash == hash) {
                return row.label.to_string();
            }
        }
        match state.look.map(|l| l.hash).or(state.camera_profile) {
            None => "LUMINEXIS Standard".into(),
            Some(_) if self.profiles.borrow().items.is_empty() => "Loading profiles".into(),
            Some(_) => "Profile not in the library".into(),
        }
    }

    fn unsupported_notice(&self, state: &lx_semantic::SemanticState) -> String {
        let Some(look) = state.look else {
            return String::new();
        };
        let panel = self.profiles.borrow();
        let Some(row) = panel.items.iter().find(|i| i.hash == look.hash) else {
            return String::new();
        };
        let text = row.unsupported.to_string();
        drop(panel);
        if text.is_empty() {
            return String::new();
        }
        format!("Not applied: {text}")
    }

    fn lens_mode_ui(&self, state: &lx_semantic::SemanticState) -> i32 {
        if state.lens_options.automatic {
            1
        } else if state.lens_profile.is_some() {
            2
        } else {
            0
        }
    }

    fn lens_button_label(&self, state: &lx_semantic::SemanticState) -> String {
        if state.lens_options.automatic {
            if let Some(name) = self.automatic_lens_name() {
                return format!("Automatic · {name}");
            }
            return if self.profiles.borrow().items.is_empty() {
                "Automatic".into()
            } else {
                "Automatic, no matching profile".into()
            };
        }
        if let Some(hash) = state.lens_profile {
            if let Some(row) = self
                .profiles
                .borrow()
                .lens_by_maker
                .values()
                .flatten()
                .find(|i| i.hash == hash)
            {
                return row.label.clone();
            }
            return "Chosen profile unavailable".into();
        }
        "No lens profile".into()
    }

    fn automatic_lens_name(&self) -> Option<String> {
        self.profiles
            .borrow()
            .automatic_lens
            .as_ref()
            .map(|row| row.label.clone())
    }

    fn profile_summary_text(&self, state: &lx_semantic::SemanticState) -> String {
        self.profile_button_label(state)
    }

    fn lens_summary_text(&self, state: &lx_semantic::SemanticState) -> String {
        self.lens_button_label(state)
    }

    pub(super) fn profile_changed_count(&self, state: &lx_semantic::SemanticState) -> i32 {
        (state.camera_profile.is_some() || state.look.is_some()) as i32
    }

    pub(super) fn lens_changed_count(&self, state: &lx_semantic::SemanticState) -> i32 {
        if self.lens_mode_ui(state) == 0
            && state.lens_options.distortion
            && state.lens_options.fringing
            && state.lens_options.vignetting
        {
            0
        } else {
            1
        }
    }

    fn load_favourites(&self) {
        let Ok(store) = self.library_store.borrow().clone().ok_or(()) else {
            return;
        };
        let path = store.join("profiles").join("favourites.txt");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut set = HashSet::new();
        for line in text.lines() {
            if let Some(hash) = decode_hex32(line) {
                set.insert(hash);
            }
        }
        {
            let mut panel = self.profiles.borrow_mut();
            panel.favourites = set;
            let favourites = panel.favourites.clone();
            for item in &mut panel.items {
                item.favourite = favourites.contains(&item.hash);
            }
        }
        self.push_picker_model();
    }

    fn save_favourites(&self) {
        let Some(store) = self.library_store.borrow().clone() else {
            return;
        };
        let path = store.join("profiles").join("favourites.txt");
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let text: String = self
            .profiles
            .borrow()
            .favourites
            .iter()
            .map(hex_hash)
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(path, format!("{text}\n"));
    }

    fn reload_catalogue_list(&self) {
        let identity = self.profiles.borrow().identity.clone();
        let store = match self.library_store.borrow().clone() {
            Some(store) => store,
            None => return,
        };
        let favourites = self.profiles.borrow().favourites.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = (|| {
                let cat = Catalogue::open(&store).map_err(|e| e.to_string())?;
                let identity = identity.unwrap_or_default();
                let mut items = build_picker_items(&cat, &identity, &favourites);
                let candidates = crate::worker::profiles::lens_candidates(
                    &cat,
                    &identity.metadata,
                    identity.format,
                    true,
                );
                let automatic = candidates
                    .iter()
                    .find(|(_, profile)| {
                        crate::worker::profiles::compatible_lens(
                            &identity.metadata,
                            identity.format,
                            profile,
                            false,
                        )
                    })
                    .map(|(row, _)| LensChoice {
                        label: row.display_name.clone(),
                        hash: row.hash,
                    });
                let mut by_maker: BTreeMap<String, Vec<LensChoice>> = BTreeMap::new();
                let mut seen = HashSet::new();
                for (row, profile) in candidates {
                    let key = (profile.make.clone(), profile.lens.to_ascii_lowercase());
                    let choices = by_maker.entry(profile.make).or_default();
                    let label = row.display_name;
                    if seen.insert(key) {
                        choices.push(LensChoice {
                            label,
                            hash: row.hash,
                        });
                    }
                }
                for choices in by_maker.values_mut() {
                    choices.sort_by(|a, b| a.label.cmp(&b.label));
                }
                let makers: Vec<_> = by_maker.keys().cloned().collect();
                items.insert(
                    0,
                    PickerItem {
                        section: "Built-in".into(),
                        label: "LUMINEXIS Standard".into(),
                        detail: "".into(),
                        hash: STANDARD_HASH,
                        kind: ProfileKind::CameraDcp,
                        cube: false,
                        look_base: None,
                        default_amount: 100.,
                        adjustable: false,
                        unsupported: "".into(),
                        favourite: false,
                    },
                );
                Ok((items, makers, by_maker, automatic))
            })();
            let _ = tx.send(result);
        });
        self.profiles.borrow_mut().catalogue_rx = Some(rx);
    }

    pub(super) fn pump_catalogue_list(&self) {
        loop {
            let result = {
                let panel = self.profiles.borrow();
                let Some(rx) = panel.catalogue_rx.as_ref() else {
                    return;
                };
                rx.try_recv().ok()
            };
            let Some(result) = result else { break };
            match result {
                Ok((items, makers, by_maker, automatic)) => {
                    let mut panel = self.profiles.borrow_mut();
                    panel.items = items;
                    panel.lens_makers = makers;
                    panel.lens_by_maker = by_maker;
                    panel.automatic_lens = automatic;
                    drop(panel);
                    self.push_picker_model();
                    self.refresh_profile_panel();
                }
                Err(error) => {
                    if let Some(ui) = self.ui.upgrade() {
                        ui.set_message(error.into());
                    }
                }
            }
        }
    }

    pub(super) fn pump_profile_import(&self) {
        self.pump_profile_path_pick();
        let Some(ui) = self.ui.upgrade() else { return };
        let import = ui.global::<ProfileImportState>();
        loop {
            let event = {
                let panel = self.profiles.borrow();
                let Some(rx) = panel.import_rx.as_ref() else {
                    return;
                };
                rx.try_recv().ok()
            };
            let Some(event) = event else { break };
            match event {
                ImportEvent::Scanned(result) => {
                    import.set_working(false);
                    let cancelled = self
                        .profiles
                        .borrow_mut()
                        .import_cancel
                        .take()
                        .is_some_and(|flag| flag.load(Ordering::Relaxed));
                    match result {
                        Ok(scan) => {
                            self.profiles.borrow_mut().import_scan = Some(scan.clone());
                            import.set_rows(ModelRc::new(VecModel::from(rows_from(&scan))));
                            import.set_summary(import_summary(&scan).into());
                            import.set_status(if cancelled {
                                "Scan cancelled. Review the files found so far.".into()
                            } else {
                                "Review the list, then import.".into()
                            });
                        }
                        Err(error) => import.set_status(error.into()),
                    }
                }
                ImportEvent::Imported(result) => {
                    import.set_working(false);
                    let cancelled = self
                        .profiles
                        .borrow_mut()
                        .import_cancel
                        .take()
                        .is_some_and(|flag| flag.load(Ordering::Relaxed));
                    match result {
                        Ok(report) => {
                            import.set_status(
                                format!(
                                    "{} added · {} duplicates{}",
                                    report.imported,
                                    report.duplicates,
                                    if cancelled { " (cancelled)" } else { "" }
                                )
                                .into(),
                            );
                            crate::worker::profiles::LIBRARY_GENERATION
                                .fetch_add(1, Ordering::Relaxed);
                            self.reload_catalogue_list();
                            self.request_curve_input(&self.state());
                            if self.inner.borrow().state.lens_options.automatic {
                                let mut inner = self.inner.borrow_mut();
                                inner.shown_state = None;
                                inner.last_sent = None;
                                drop(inner);
                                self.sync_render(true, Instant::now());
                            }
                            import.set_rows(ModelRc::default());
                            self.profiles.borrow_mut().import_scan = None;
                        }
                        Err(error) => import.set_status(error.into()),
                    }
                }
            }
        }
    }

    fn open_profile_import(&self) {
        self.restore_profile_preview();
        let Some(ui) = self.ui.upgrade() else { return };
        let import = ui.global::<ProfileImportState>();
        if import.get_opened() {
            return;
        }
        import.set_opened(true);
        import.set_rows(ModelRc::default());
        import.set_summary("".into());
        import.set_status("".into());
        import.set_working(false);
        ui.invoke_focus_profile_import();
    }

    fn close_profile_import(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let import = ui.global::<ProfileImportState>();
        if import.get_working() {
            self.cancel_profile_import();
        }
        import.set_opened(false);
        ui.invoke_focus_keys();
    }

    fn scan_installed_profiles(&self) {
        if self.library_store.borrow().is_none() {
            return;
        }
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        self.profiles.borrow_mut().import_cancel = Some(cancel.clone());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = Ok(lx_profiles::scan_roots_until(
                &lx_profiles::installed_roots(),
                || cancel.load(Ordering::Relaxed),
            ));
            let _ = tx.send(ImportEvent::Scanned(result));
        });
        self.profiles.borrow_mut().import_rx = Some(rx);
        if let Some(ui) = self.ui.upgrade() {
            let import = ui.global::<ProfileImportState>();
            import.set_working(true);
            import.set_status("Scanning installed Adobe profiles…".into());
        }
    }

    fn choose_profile_paths(&self, folder: bool) {
        if self.offscreen || self.profiles.borrow().choosing_paths {
            return;
        }
        #[cfg(windows)]
        {
            use slint::winit_030::{
                WinitWindowAccessor,
                winit::raw_window_handle::{HasWindowHandle, RawWindowHandle},
            };
            let owner = self
                .ui
                .upgrade()
                .and_then(|ui| {
                    ui.window().with_winit_window(|window| {
                        match window.window_handle().ok()?.as_raw() {
                            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
                            _ => None,
                        }
                    })
                })
                .flatten()
                .unwrap_or_default();
            let (tx, rx) = mpsc::channel();
            self.profiles.borrow_mut().path_pick_rx = Some(rx);
            self.profiles.borrow_mut().choosing_paths = true;
            std::thread::spawn(move || {
                let paths = picker::pick(folder, owner).unwrap_or_default();
                let _ = tx.send(paths);
            });
        }
        #[cfg(not(windows))]
        let _ = folder;
    }

    fn pump_profile_path_pick(&self) {
        let paths = {
            let panel = self.profiles.borrow();
            let Some(rx) = panel.path_pick_rx.as_ref() else {
                return;
            };
            rx.try_recv().ok()
        };
        let Some(paths) = paths else { return };
        self.profiles.borrow_mut().path_pick_rx = None;
        self.profiles.borrow_mut().choosing_paths = false;
        self.finish_profile_path_pick(paths);
    }

    fn finish_profile_path_pick(&self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if self.library_store.borrow().is_none() {
            return;
        }
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        self.profiles.borrow_mut().import_cancel = Some(cancel.clone());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = (|| {
                Ok(lx_profiles::scan_paths_until(&paths, || {
                    cancel.load(Ordering::Relaxed)
                }))
            })()
            .map_err(|e: String| e);
            let _ = tx.send(ImportEvent::Scanned(result));
        });
        self.profiles.borrow_mut().import_rx = Some(rx);
        if let Some(ui) = self.ui.upgrade() {
            let import = ui.global::<ProfileImportState>();
            import.set_working(true);
            import.set_status("Classifying profiles…".into());
        }
    }

    fn import_discovered_profiles(&self) {
        let scan = match self.profiles.borrow().import_scan.clone() {
            Some(scan) => scan,
            None => return,
        };
        let store = match self.library_store.borrow().clone() {
            Some(store) => store,
            None => return,
        };
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        self.profiles.borrow_mut().import_cancel = Some(cancel.clone());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = (|| {
                let mut cat = Catalogue::open(&store).map_err(|e| e.to_string())?;
                cat.import_discovered_profiles_until(&scan, || cancel.load(Ordering::Relaxed))
                    .map_err(|e| e.to_string())
            })();
            let _ = tx.send(ImportEvent::Imported(result));
        });
        self.profiles.borrow_mut().import_rx = Some(rx);
        if let Some(ui) = self.ui.upgrade() {
            let import = ui.global::<ProfileImportState>();
            import.set_working(true);
            import.set_status("Copying profiles into the library…".into());
        }
    }

    fn cancel_profile_import(&self) {
        if let Some(flag) = &self.profiles.borrow().import_cancel {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<ProfileImportState>()
                .set_status("Cancelling…".into());
        }
    }

    fn open_profile_picker(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let picker = ui.global::<ProfilePickerState>();
        picker.set_opened(true);
        picker.set_search("".into());
        self.push_picker_model();
        picker.set_hover_index(-1);
        picker.set_focus_index(-1);
        ui.invoke_focus_profile_picker();
    }

    pub(super) fn close_profile_picker(&self, restore: bool) {
        if restore {
            self.restore_profile_preview();
        }
        if let Some(ui) = self.ui.upgrade() {
            if ui.global::<ProfilePickerState>().get_opened() {
                ui.global::<ProfilePickerState>().set_opened(false);
                ui.invoke_focus_keys();
            }
        }
    }

    fn apply_profile_picker(&self, index: usize) {
        self.restore_profile_preview();
        let item = self
            .profiles
            .borrow()
            .visible
            .get(index)
            .and_then(|&i| self.profiles.borrow().items.get(i).cloned());
        let Some(item) = item else { return };
        self.edit(|state| self.apply_picker_item(state, &item));
        self.close_profile_picker(false);
    }

    fn hover_profile_picker(&self, index: i32) {
        if index < 0 {
            self.restore_profile_preview();
            return;
        }
        let item = self
            .profiles
            .borrow()
            .visible
            .get(index as usize)
            .and_then(|&i| self.profiles.borrow().items.get(i).cloned());
        let Some(item) = item else {
            self.restore_profile_preview();
            return;
        };
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<ProfilePickerState>().set_hover_index(index);
        }
        let mut preview = self.inner.borrow().state.clone();
        self.apply_picker_item(&mut preview, &item);
        self.profiles.borrow_mut().preview_state = Some(preview);
        self.sync_render(false, Instant::now());
        self.refresh_profile_panel();
    }

    pub(super) fn restore_profile_preview(&self) {
        let restore = self.profiles.borrow_mut().preview_state.take();
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<ProfilePickerState>().set_hover_index(-1);
        }
        if restore.is_some() {
            self.sync_render(true, Instant::now());
            self.refresh_profile_panel();
        }
    }

    fn apply_picker_item(&self, state: &mut lx_semantic::SemanticState, item: &PickerItem) {
        if item.hash == STANDARD_HASH {
            state.set_look(None);
            state.set_camera_profile(None);
            return;
        }
        match item.kind {
            ProfileKind::CameraDcp => {
                state.set_look(None);
                state.set_camera_profile(Some(item.hash));
            }
            ProfileKind::LookXmp | ProfileKind::Cube => {
                let base = item.look_base;
                // A look made for a camera profile sits on that profile, so
                // its contrast curve can be switched off like any other.
                if base.is_some() {
                    state.set_camera_profile(base);
                }
                let amount = state
                    .look
                    .filter(|l| l.hash == item.hash)
                    .and_then(|l| l.amount);
                state.set_look(Some(LookEdit {
                    hash: item.hash,
                    cube: item.cube,
                    amount,
                    base,
                }));
            }
            ProfileKind::LensLcp => {
                state.set_lens_profile(Some(item.hash));
                let mut o = state.lens_options;
                o.automatic = false;
                o.manual = true;
                state.set_lens_options(o);
            }
        }
    }

    fn toggle_profile_favourite(&self, index: usize) {
        let hash = self
            .profiles
            .borrow()
            .visible
            .get(index)
            .and_then(|&i| self.profiles.borrow().items.get(i).map(|item| item.hash));
        let Some(hash) = hash else { return };
        if hash == STANDARD_HASH {
            return;
        }
        let mut panel = self.profiles.borrow_mut();
        if !panel.favourites.insert(hash) {
            panel.favourites.remove(&hash);
        }
        {
            let favourite = panel.favourites.contains(&hash);
            if let Some(item) = panel.items.iter_mut().find(|i| i.hash == hash) {
                item.favourite = favourite;
            }
        }
        drop(panel);
        self.save_favourites();
        self.push_picker_model();
    }

    fn push_picker_model(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let search = ui
            .global::<ProfilePickerState>()
            .get_search()
            .to_ascii_lowercase();
        let panel = self.profiles.borrow();
        let state = self.inner.borrow().state.clone();
        let selected = state
            .look
            .map(|look| look.hash)
            .or(state.camera_profile)
            .unwrap_or(STANDARD_HASH);
        let mut groups: BTreeMap<SharedString, Vec<usize>> = BTreeMap::new();
        for (index, item) in panel.items.iter().enumerate() {
            if !search.is_empty()
                && !format!("{} {} {}", item.section, item.label, item.detail)
                    .to_ascii_lowercase()
                    .contains(&search)
            {
                continue;
            }
            let group = if item.favourite {
                SharedString::from("Favourites")
            } else {
                item.section.clone()
            };
            groups.entry(group).or_default().push(index);
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by_key(|(section, _)| match section.as_str() {
            "Favourites" => 0,
            "Built-in" => 1,
            "Camera matching" => 2,
            "Adobe Standard" => 3,
            "Imported LUTs" => 5,
            _ => 4,
        });
        let mut visible = Vec::new();
        let mut rows = Vec::new();
        for (section, indices) in groups {
            visible.push(usize::MAX);
            rows.push(ProfilePickerRow {
                section: section.clone(),
                label: section.clone(),
                header: true,
                folded: panel.folded.contains(&section),
                ..Default::default()
            });
            if panel.folded.contains(&section) && search.is_empty() {
                continue;
            }
            for index in indices {
                let item = &panel.items[index];
                visible.push(index);
                rows.push(ProfilePickerRow {
                    section: section.clone(),
                    label: item.label.clone(),
                    detail: item.detail.clone(),
                    hash_key: hex_hash(&item.hash).into(),
                    favourite: item.favourite,
                    unsupported: item.unsupported.clone(),
                    chosen: item.hash == selected,
                    header: false,
                    folded: false,
                });
            }
        }
        drop(panel);
        self.profiles.borrow_mut().visible = visible;
        ui.global::<ProfilePickerState>().set_focus_index(-1);
        ui.global::<ProfilePickerState>()
            .set_rows(ModelRc::new(VecModel::from(rows)));
    }

    fn set_profile_amount(&self, value: f32, committed: bool) {
        let mut inner = self.inner.borrow_mut();
        let state = &mut inner.state;
        if let Some(mut look) = state.look {
            look.amount = Some(value.clamp(0., 200.));
            state.set_look(Some(look));
        }
        drop(inner);
        if committed {
            self.commit_current();
        } else {
            self.sync_render(false, Instant::now());
            self.refresh_profile_panel();
        }
    }

    fn set_profile_curve(&self, on: bool) {
        self.edit(|state| state.set_camera_profile_curve(on));
    }

    fn set_lens_mode(&self, mode: i32) {
        if mode == 2 {
            self.open_lens_choose();
            return;
        }
        self.edit(|state| {
            let mut o = state.lens_options;
            match mode {
                1 => {
                    o.automatic = true;
                    o.manual = false;
                    state.set_lens_profile(None);
                }
                _ => {
                    o.automatic = false;
                    o.manual = false;
                    state.set_lens_profile(None);
                }
            }
            state.set_lens_options(o);
        });
    }

    fn set_lens_corrections(&self, distortion: bool, fringing: bool, vignetting: bool) {
        self.edit(|state| {
            let mut o = state.lens_options;
            o.distortion = distortion;
            o.fringing = fringing;
            o.vignetting = vignetting;
            state.set_lens_options(o);
        });
    }

    fn open_lens_choose(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let makers: Vec<SharedString> = self
            .profiles
            .borrow()
            .lens_makers
            .iter()
            .cloned()
            .map(Into::into)
            .collect();
        let lens_state = ui.global::<LensChooseState>();
        lens_state.set_makers(ModelRc::new(VecModel::from(makers)));
        // Start at the profile in use, otherwise at the maker of the camera.
        let (maker, lens) = {
            let panel = self.profiles.borrow();
            let state = &self.inner.borrow().state;
            let current = if state.lens_options.automatic {
                panel.automatic_lens.as_ref().map(|choice| choice.hash)
            } else {
                state.lens_profile
            };
            let camera = panel.identity.as_ref().map(|i| i.make.to_ascii_lowercase()).unwrap_or_default();
            panel
                .lens_makers
                .iter()
                .enumerate()
                .find_map(|(m, name)| {
                    let at = panel.lens_by_maker.get(name)?.iter().position(|c| Some(c.hash) == current)?;
                    Some((m, at))
                })
                .or_else(|| {
                    let word = camera.split_whitespace().next()?;
                    Some((panel.lens_makers.iter().position(|m| m.to_ascii_lowercase().starts_with(word))?, 0))
                })
                .unwrap_or_default()
        };
        self.pick_lens_maker(maker);
        self.pick_lens_name(lens);
        lens_state.set_opened(true);
        ui.invoke_focus_lens_choose();
    }

    fn close_lens_choose(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<LensChooseState>().set_opened(false);
            ui.invoke_focus_keys();
        }
    }

    fn fill_lens_list(&self, maker: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        let lenses: Vec<SharedString> = self
            .profiles
            .borrow()
            .lens_by_maker
            .get(maker)
            .map(|list| {
                list.iter()
                    .map(|choice| SharedString::from(choice.label.clone()))
                    .collect()
            })
            .unwrap_or_default();
        ui.global::<LensChooseState>()
            .set_lenses(ModelRc::new(VecModel::from(lenses)));
    }

    fn pick_lens_maker(&self, index: usize) {
        let maker = self
            .profiles
            .borrow()
            .lens_makers
            .get(index)
            .cloned()
            .unwrap_or_default();
        self.profiles.borrow_mut().lens_draft_maker = maker.clone();
        if let Some(ui) = self.ui.upgrade() {
            let lens_state = ui.global::<LensChooseState>();
            lens_state.set_maker(maker.clone().into());
            self.fill_lens_list(&maker);
            self.pick_lens_name(0);
        }
    }

    fn pick_lens_name(&self, index: usize) {
        let choice = {
            let panel = self.profiles.borrow();
            panel
                .lens_by_maker
                .get(&panel.lens_draft_maker)
                .and_then(|choices| choices.get(index))
                .cloned()
        };
        self.profiles.borrow_mut().lens_draft_lens = choice.as_ref().map(|c| c.hash);
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<LensChooseState>()
                .set_lens(choice.map(|c| c.label).unwrap_or_default().into());
        }
    }

    fn confirm_manual_lens(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let panel = self.profiles.borrow();
        let hash = panel.lens_draft_lens;
        drop(panel);
        let Some(hash) = hash else {
            ui.set_message("No compatible lens profile selected".into());
            return;
        };
        self.edit(|state| {
            let mut o = state.lens_options;
            o.automatic = false;
            o.manual = true;
            state.set_lens_options(o);
            state.set_lens_profile(Some(hash));
        });
        self.close_lens_choose();
    }
}

fn build_picker_items(
    cat: &Catalogue,
    identity: &PhotoIdentity,
    favourites: &HashSet<[u8; 32]>,
) -> Vec<PickerItem> {
    let camera_key = (identity.make.clone(), identity.model.clone());
    let mut items = Vec::new();
    let camera_profiles = cat.imported_profiles_for_camera(camera_key);
    for row in &camera_profiles {
        items.push(item_from_imported(
            &row,
            camera_section(&format!("{} {}", row.group, row.display_name)),
            false,
            favourites,
            None,
        ));
    }
    for row in cat.imported_looks() {
        let section: SharedString = if row.kind == ProfileKind::Cube {
            "Imported LUTs".into()
        } else {
            format!("Looks · {}", row.group).into()
        };
        let prepared =
            crate::worker::profiles::prepared_look(row.hash, row.kind == ProfileKind::Cube, || {
                cat.imported_profile_bytes(&row.hash, row.kind).ok()
            });
        let base = prepared
            .as_ref()
            .and_then(|look| look.base.as_deref())
            .and_then(|name| {
                camera_profiles
                    .iter()
                    .filter(|p| p.display_name.eq_ignore_ascii_case(name))
                    .max_by_key(|p| (p.revision, p.id))
                    .map(|p| p.hash)
            });
        let mut item = item_from_imported(
            &row,
            section,
            row.kind == ProfileKind::Cube,
            favourites,
            base,
        );
        if let Some(look) = prepared {
            item.default_amount = look.amount(None) * 100.;
            item.adjustable = look.supports_amount();
        }
        items.push(item);
    }
    items.sort_by(|a, b| a.section.cmp(&b.section).then(a.label.cmp(&b.label)));
    items
}

fn item_from_imported(
    row: &ImportedProfile,
    section: impl Into<SharedString>,
    cube: bool,
    favourites: &HashSet<[u8; 32]>,
    look_base: Option<[u8; 32]>,
) -> PickerItem {
    let unsupported = humanize_unsupported(if row.status == ProfileStatus::Ready {
        &row.reason
    } else {
        ""
    });
    PickerItem {
        section: section.into(),
        label: row.display_name.clone().into(),
        detail: row.group.clone().into(),
        hash: row.hash,
        kind: row.kind,
        cube,
        look_base,
        default_amount: 100.,
        adjustable: cube,
        unsupported: unsupported.into(),
        favourite: favourites.contains(&row.hash),
    }
}
