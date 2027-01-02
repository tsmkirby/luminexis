//! UI-thread controller: turns control gestures into edit state, revision-tagged
//! render requests, and shows results. The inspector samples the displayed float frame.

mod color;
mod harmony;
mod repairs;
mod masks;
mod export;
mod print;
mod slideshow;
mod loupe;
#[cfg(feature = "map-workspace")]
mod map;
mod menu;
mod import;
mod mixer_auto;
pub(crate) mod library;
mod photo_controls;
mod rendering;
mod settings;
mod sharpening;
mod defringe;
mod geometry;
mod guides;
mod v2;
mod edit_sync;
mod auto_wb;
mod light_auto;
mod profiles;
mod curve;
mod calibration;
mod effects;
mod noise;

use crate::edit::History;
use crate::edit_storage::{EditStorage, Event as EditEvent};
use crate::revision::{RenderReq, RevisionGate};
use crate::worker::{Frame, FrameInfo, Msg, Paths, PhotoFrame, Req, Worker};
use crate::{BandDot, GradeHandle, MainWindow, RowData};
use lx_core::ImageF32;
use lx_semantic::mixer::{self, Band, MixerChannel, MixerId};
use lx_semantic::{spec, Command, ControlId, SemanticState, Value, WbPreset, ALL};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use photo_controls::PhotoControls;
use rendering::{Compare, RenderingTarget};
use v2::Shell;

struct DeferredFit {
    rendering: SemanticState,
    queued: Option<SemanticState>,
    ready_since: Option<Instant>,
    // Last Fit of this drag. The instruments follow a long drag at this pace.
    fit_at: Instant,
    overview: Option<crate::worker::OverviewFrame>,
    replies: (std::sync::mpsc::SyncSender<crate::worker::OverviewFrame>,
              std::sync::mpsc::Receiver<crate::worker::OverviewFrame>),
}

// The next sample can be one whole detail render past this deadline.
const LIVE_FIT: std::time::Duration = std::time::Duration::from_millis(150);

struct Inner {
    /// Canonical edit state (semantic values, WB preset, captured baseline). Native values never live here.
    state: SemanticState,
    history: Option<History<SemanticState>>,
    gate: RevisionGate,
    last_sent: Option<SemanticState>,
    // A live zoom edit has its own detail request. Fit stays keyed to
    // the last real Fit render until release, zoom-out or a pause.
    deferred_fit: Option<DeferredFit>,
    analysis_fit: Option<crate::worker::Overview>,
    last_hash: u64,
    loaded_hash: u64,
    last_float: Option<Arc<PhotoFrame>>,
    last_full: bool,
    committed_rev: Option<u64>,
    shown_state: Option<SemanticState>,
    inputs: HashMap<u64, (Instant, SemanticState)>,
    before_float: Option<Arc<PhotoFrame>>,
    photo: PhotoControls,
    compare: Option<Compare>,
    shell: Shell,
    lat_interactive: Vec<f64>,
    lat_full: Vec<f64>,
    last_frame_px: (u32, u32),
    last_frame_info: FrameInfo,
    first_frame_times: (f64, f64, f64),
    last_shown_input: Option<Instant>,
    before_img: Option<Image>,
    before_pending: bool,
    live_img: Option<Image>,
    before_held: bool,
    /// input -> image-set milliseconds
    latencies: Vec<f64>,
    cancelled: usize,
    dropped_stale: usize,
    log: Option<std::fs::File>,
}

pub struct Controller {
    ui: slint::Weak<MainWindow>,
    rows: Rc<VecModel<RowData>>,
    rendering_rows: Rc<VecModel<crate::MapperRow>>,
    mixer_rows: Rc<VecModel<RowData>>,
    mixer_auto: mixer_auto::Panel,
    auto_wb: auto_wb::Panel,
    light_auto: light_auto::Panel,
    sharpening_rows: Rc<VecModel<RowData>>,
    defringe_rows: Rc<VecModel<RowData>>,
    sharpening_preview: Cell<Option<lx_semantic::sharpening::Control>>,
    grade_handles: Rc<VecModel<GradeHandle>>,
    band_dots: Rc<VecModel<BandDot>>,
    touch_sample_path: PathBuf,
    library: RefCell<Option<library::LibraryController>>,
    import: RefCell<import::ImportController>,
    library_store: RefCell<Option<PathBuf>>,
    edit_storage: RefCell<EditStorage>,
    edit_sync: RefCell<edit_sync::EditSync>,
    edit_key: Cell<u64>,
    active_edit_key: Cell<Option<u64>>,
    edit_save_error: RefCell<Option<String>>,
    offscreen: bool,
    export: RefCell<export::ExportController>,
    print: RefCell<print::PrintController>,
    slideshow: RefCell<slideshow::Workspace>,
    color: RefCell<color::Workspace>,
    #[cfg(feature = "map-workspace")]
    map: RefCell<map::Workspace>,
    worker: Worker,
    loupe: RefCell<loupe::Loupe>,
    ai_noise: RefCell<noise::Panel>,
    profiles: RefCell<profiles::ProfilesPanel>,
    curve: RefCell<curve::Panel>,
    repairs: RefCell<repairs::Panel>,
    masks: RefCell<masks::Panel>,
    guides: guides::Panel,
    geometry_drag: Cell<Option<geometry::Drag>>,
    inner: RefCell<Inner>,
}

fn neutral_changed(v: f64, default: f64) -> bool {
    (v - default).abs() > 5e-4
}

/// Called on the render worker with the current source and upstream cache.
/// Return a completed edit for a single undo step on the controller.
pub(crate) fn add_repair(
    state: &SemanticState,
    source: &lx_pipe::raw_input::RawSource,
    history: &lx_history::History,
    cache: &mut lx_pipe::raw_prefix::StockCache,
    mut patch: lx_semantic::retouch::Patch,
) -> Result<SemanticState, String> {
    let mut edit = state.retouch().clone();
    patch.id = edit.next_id();
    lx_pipe::raw_prefix::choose_repair_source(source, history, cache, &mut patch)?;
    edit.enabled = true;
    edit.patches.push(patch);
    let mut next = state.clone();
    next.set_retouch(edit);
    Ok(next)
}

/// Two snapshots are the same edit when every control value and the preset match (the version counter is ignored).
pub fn same_edit(a: &SemanticState, b: &SemanticState) -> bool {
    a.perspective_guides() == b.perspective_guides() && same_picture(a, b)
}

// Guide endpoints belong to history but only solved controls change pixels.
fn same_picture(a: &SemanticState, b: &SemanticState) -> bool {
    a.wb_preset == b.wb_preset
        && a.baseline == b.baseline
        && a.temperature_baseline == b.temperature_baseline
        && a.as_shot_xy == b.as_shot_xy
        && a.auto_xy == b.auto_xy
        && a.auto_wb == b.auto_wb
        && a.same_rendering(b)
        && a.same_mixer(b)
        && a.retouch() == b.retouch()
        && a.effects() == b.effects()
        && a.calibration() == b.calibration()
        && a.noise() == b.noise()
        && a.tone_curve() == b.tone_curve()
        && a.same_grading(b)
        && a.look == b.look && a.lens_options == b.lens_options
        && a.lens_profile == b.lens_profile
        && a.camera_profile == b.camera_profile
        && a.camera_profile_curve == b.camera_profile_curve
        && a.same_transfer_bases(b)
        && a.sharpening() == b.sharpening()
        && a.defringe() == b.defringe()
        && a.hot_pixels() == b.hot_pixels()
        && a.chromatic_aberration() == b.chromatic_aberration()
        && a.geometry() == b.geometry()
        && a.mask_layers == b.mask_layers
        && ALL.iter().all(|c| a.get(*c) == b.get(*c))
}

fn same_frame(a: &SemanticState, b: &SemanticState) -> bool {
    same_picture(a, b) && a.sharpening_preview() == b.sharpening_preview()
}

pub fn control_index(id: ControlId) -> usize {
    ALL.iter().position(|c| *c == id).expect("control in ALL")
}

/// Index of the preset selector in `focus-row` / `CmdOutcome::Focused`.
pub const PRESET_ROW: usize = ALL.len();

pub fn format_value(id: ControlId, v: f64) -> String {
    let min_decimals = if id == ControlId::Exposure { 2 } else { 0 };
    let millis = (v * 1000.0).round() as i64;
    let decimals = if millis % 1000 == 0 { 0 } else if millis % 100 == 0 { 1 } else if millis % 10 == 0 { 2 } else { 3 };
    let decimals = decimals.max(min_decimals);
    if millis == 0 { format!("{:.*}", decimals, 0.0) } else { format!("{v:+.*}", decimals) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CmdOutcome {
    /// The command changed the edit; the string describes the result.
    Applied(String),
    /// Unknown text: the best-matching control row was focused (`PRESET_ROW` = the preset selector).
    Focused(usize),
    OpenedRendering(&'static str),
    NoMatch,
}

/// Best-matching control for free text: exact label, prefix, substring, then synonyms. No fuzzy model.
pub fn best_match(text: &str) -> Option<usize> {
    let t = text.trim().to_ascii_lowercase();
    if t.is_empty() {
        return None;
    }
    let first = t.split_whitespace().next().unwrap_or("");
    let mut best: Option<(u32, usize)> = None;
    let mut consider = |score: u32, idx: usize| {
        if score > 0 && best.is_none_or(|(s, _)| score > s) {
            best = Some((score, idx));
        }
    };
    for (i, id) in ALL.iter().enumerate() {
        let l = spec(*id).label.to_ascii_lowercase();
        let score = if l == t {
            100
        } else if l.starts_with(&t) {
            80
        } else if l.contains(&t) {
            60
        } else if t.contains(&l) {
            50
        } else if !first.is_empty() && l.starts_with(first) {
            40
        } else {
            0
        };
        consider(score, i);
    }
    let wb = ["white balance", "balance", "wb", "preset", "illuminant", "white"];
    if wb.iter().any(|w| w.starts_with(&t) || t.contains(w)) {
        consider(70, PRESET_ROW);
    }
    best.map(|b| b.1)
}

fn describe_set(id: ControlId, operation: Value, current: f64, target: f64) -> String {
    let label = spec(id).label;
    let value = format_value(id, target);
    match operation {
        Value::Absolute(_) => format!("Set {label} to {value}"),
        Value::Relative(_) => format!("{label}: {} → {value}", format_value(id, current)),
    }
}

fn describe_mixer(band: Band, channel: MixerChannel, operation: Value, current: f64, applied: f64) -> String {
    let label = format!("{} {}", band.label(), channel.label().to_ascii_lowercase());
    match operation {
        Value::Absolute(_) => format!("Set {label} to {}", format_mixer(applied)),
        Value::Relative(_) => format!("{label}: {} → {}", format_mixer(current), format_mixer(applied)),
    }
}

fn describe_sky(channel: MixerChannel, state: &SemanticState, weights: &[f64; 8]) -> String {
    let mut text = format!("Sky {}", channel.label().to_ascii_lowercase());
    let mut bands: Vec<(f64, Band)> = Band::ALL
        .into_iter()
        .filter(|b| weights[*b as usize].abs() >= mixer::WEIGHT_FLOOR)
        .map(|b| (weights[b as usize].abs(), b))
        .collect();
    bands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    for (_, band) in bands.iter().take(4) {
        let v = state.mixer(MixerId::new(*band, channel));
        text.push_str(&format!(" · {} {}", band.label(), format_mixer(v)));
    }
    text
}

/// `value_i = start_i + w_i * d` for a relative sky; an absolute sky sets every weighted band to that value.
fn apply_weighted(state: &mut SemanticState, channel: MixerChannel, value: Value, weights: &[f64; 8]) {
    for band in Band::ALL {
        let w = weights[band as usize];
        if w.abs() < mixer::WEIGHT_FLOOR {
            continue;
        }
        let id = MixerId::new(band, channel);
        let next = match value {
            Value::Absolute(v) => v,
            Value::Relative(d) => state.mixer(id) + w * d,
        };
        state.set_mixer(id, round3(next));
    }
}

fn format_mixer(v: f64) -> String {
    let millis = (v * 1000.0).round() as i64;
    let decimals = if millis % 1000 == 0 { 0 } else if millis % 100 == 0 { 1 } else if millis % 10 == 0 { 2 } else { 3 };
    if millis == 0 { "0".into() } else { format!("{v:+.*}", decimals) }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Parts of a benchmark edit that `set_bench_memory_edit` sets.
pub(crate) const BENCH_EDITS: [&str; 11] =
    ["glow", "noise", "fringes", "crop", "turn", "agx", "filmic", "recon", "fusion", "straight", "defringe"];

impl Controller {
    pub fn new(ui: &MainWindow, paths: Paths, log_path: Option<PathBuf>) -> Rc<Self> {
        let worker = Worker::spawn(paths.clone());
        worker.prepare_grade();
        Self::new_started(ui, paths, worker, log_path)
    }

    pub fn new_started(ui: &MainWindow, paths: Paths, worker: Worker, log_path: Option<PathBuf>) -> Rc<Self> {
        let touch_sample_path = settings::user_path(&paths.config);
        Self::with_touch_sample_path(ui, paths, worker, log_path, touch_sample_path, false)
    }

    pub(crate) fn new_offscreen(ui: &MainWindow, paths: Paths, worker: Worker, log_path: Option<PathBuf>) -> Rc<Self> {
        let touch_sample_path = paths.config.join("touch-sample");
        Self::with_touch_sample_path(ui, paths, worker, log_path, touch_sample_path, true)
    }

    fn with_touch_sample_path(
        ui: &MainWindow, paths: Paths, worker: Worker, log_path: Option<PathBuf>, touch_sample_path: PathBuf, offscreen: bool,
    ) -> Rc<Self> {
        let log = log_path.and_then(|p| {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            std::fs::OpenOptions::new().create(true).append(true).open(p).ok()
        });
        let rows = Rc::new(VecModel::from(Vec::<RowData>::new()));
        let rendering_rows = Rc::new(VecModel::from(Vec::<crate::MapperRow>::new()));
        let mixer_rows = Rc::new(VecModel::from(Vec::<RowData>::new()));
        let grade_handles = Rc::new(VecModel::from(Vec::<GradeHandle>::new()));
        let band_dots = Rc::new(VecModel::from(Vec::<BandDot>::new()));
        ui.set_touch_sample(settings::load(&touch_sample_path).size());
        let panel_path = touch_sample_path.with_file_name("panels");
        settings::PanelSettings::load(&panel_path).restore(ui);
        let c = Rc::new(Self {
            ui: ui.as_weak(),
            rows: rows.clone(),
            rendering_rows: rendering_rows.clone(),
            mixer_rows: mixer_rows.clone(),
            mixer_auto: Default::default(),
            auto_wb: Default::default(),
            light_auto: Default::default(),
            grade_handles: grade_handles.clone(),
            band_dots: band_dots.clone(),
            sharpening_rows: Rc::new(VecModel::default()),
            defringe_rows: Rc::new(VecModel::default()),
            sharpening_preview: Cell::new(None),
            touch_sample_path: touch_sample_path.clone(),
            library: RefCell::new(None),
            import: RefCell::default(),
            library_store: RefCell::new(std::env::var_os("LX_LIBRARY_STORE").map(PathBuf::from)
                .or_else(|| (offscreen || std::env::var_os("LX_DATA").is_some()).then(|| paths.config.join("library")))
                .or_else(|| crate::portable_root().map(|root| root.join("data").join("library")))
                .or_else(|| lx_library::Catalogue::default_store().ok())),
            edit_storage: RefCell::new(EditStorage::new()),
            edit_sync: RefCell::new(edit_sync::EditSync::default()),
            edit_key: Cell::new(0),
            active_edit_key: Cell::new(None),
            edit_save_error: RefCell::new(None),
            offscreen,
            export: RefCell::new(export::ExportController::new(touch_sample_path.with_file_name("export.json"), worker.tx.clone())),
            print: RefCell::new(print::PrintController::new(touch_sample_path.with_file_name("print.json"))),
            slideshow: RefCell::default(),
            worker,
            loupe: RefCell::new(loupe::Loupe::default()),
            ai_noise: RefCell::default(),
            profiles: RefCell::default(),
            curve: RefCell::default(),
            repairs: RefCell::default(),
            masks: RefCell::default(),
            guides: Default::default(),
            geometry_drag: Cell::new(None),
            color: RefCell::default(),
            #[cfg(feature = "map-workspace")]
            map: RefCell::default(),
            inner: RefCell::new(Inner {
                state: SemanticState::default(),
                history: None,
                gate: RevisionGate::new(),
                last_sent: None,
                deferred_fit: None,
                analysis_fit: None,
                last_hash: 0,
                loaded_hash: 0,
                last_float: None,
                last_full: false,
                committed_rev: None,
                last_frame_info: FrameInfo::default(),
                first_frame_times: (0.0, 0.0, 0.0),
                inputs: HashMap::new(),
                shown_state: None,
                before_float: None,
                photo: PhotoControls::default(),
                compare: None,
                shell: Shell::default(),
                lat_interactive: Vec::new(),
                lat_full: Vec::new(),
                last_frame_px: (0, 0),
                last_shown_input: None,
                before_img: None,
                before_pending: false,
                live_img: None,
                before_held: false,
                latencies: Vec::new(),
                cancelled: 0,
                dropped_stale: 0,
                log,
            }),
        });
        ui.set_rows(ModelRc::from(rows));
        ui.set_rendering_rows(ModelRc::from(rendering_rows));
        ui.set_mixer_rows(ModelRc::from(mixer_rows));
        ui.set_grade_handles(ModelRc::from(grade_handles));
        ui.set_band_dots(ModelRc::from(band_dots));
        ui.set_reduce_motion(v2::reduce_motion());
        // Before a photo is loaded the menu is the camera-independent default; `Msg::Loaded` replaces both.
        let labels: Vec<SharedString> = lx_semantic::WbMenu::default().labels().into_iter().map(SharedString::from).collect();
        ui.set_preset_labels(ModelRc::new(VecModel::from(labels)));
        c.show_all();
        c.wire(ui);
        c.wire_export(ui);
        c.wire_print(ui);
        c.wire_slideshow(ui);
        c.wire_loupe(ui);
        c.wire_repairs(ui);
        c.wire_masks(ui);
        let weak = ui.as_weak();
        let path = panel_path.clone();
        let panel = c.clone();
        ui.on_panel_save_open(move || {
            panel.request_curve_input(&panel.state());
            if let Some(ui) = weak.upgrade() {
                if let Err(error) = settings::PanelSettings::from_ui(&ui).save(&path) {
                    ui.set_settings_message(format!("Panel settings: {error}").into());
                }
            }
        });
        let weak = ui.as_weak();
        let path = panel_path.clone();
        ui.on_panel_move(move |id, rank| {
            if let Some(ui) = weak.upgrade() {
                let mut panels = settings::PanelSettings::from_ui(&ui);
                panels.move_to(id as usize, rank as usize);
                panels.apply_order(&ui);
                if let Some(position) = panels.order.iter().position(|&panel| panel == id as usize) {
                    ui.set_panel_announcement(format!("{} moved to {} of {}", settings::PANELS[id as usize],
                        position + 1, settings::PANELS.len()).into());
                }
                if let Err(error) = panels.save(&path) {
                    ui.set_settings_message(format!("Panel settings: {error}").into());
                }
            }
        });
        let weak = ui.as_weak();
        ui.on_reset_panel_order(move || {
            if let Some(ui) = weak.upgrade() {
                let mut panels = settings::PanelSettings::from_ui(&ui);
                panels.order = settings::PanelSettings::default().order;
                panels.apply_order(&ui);
                ui.set_panel_announcement("Panel order reset".into());
                if let Err(error) = panels.save(&panel_path) {
                    ui.set_settings_message(format!("Panel settings: {error}").into());
                }
            }
        });
        c
    }

    fn wire(self: &Rc<Self>, ui: &MainWindow) {
        self.wire_sharpening(ui);
        self.wire_defringe(ui);
        self.wire_geometry(ui);
        let c = self.clone();
        ui.on_control_live(move |i, v| c.control_live(i as usize, v as f64));
        let c = self.clone();
        ui.on_control_committed(move |i, v| c.control_commit(i as usize, v as f64));
        let c = self.clone();
        ui.on_control_reset(move |i| c.control_reset(i as usize));
        let c = self.clone();
        ui.on_control_typed(move |i, t| c.control_typed(i as usize, t.as_str()));
        let c = self.clone();
        ui.on_preset_selected(move |i| c.preset_select(i as usize));
        let c = self.clone();
        ui.on_preset_step(move |d| c.preset_step(d));
        let c = self.clone();
        ui.on_wb_shot(move || c.toggle_as_shot());
        let c = self.clone();
        ui.on_wb_auto(move || c.select_preset(WbPreset::Auto));
        let c = self.clone();
        ui.on_command_submitted(move |t| {
            c.run_command(t.as_str());
        });
        let c = self.clone();
        ui.on_undo(move || c.undo());
        let c = self.clone();
        ui.on_redo(move || c.redo());
        let c = self.clone();
        ui.on_before_key(move |down| c.set_before(down));
        self.wire_photo(ui);
        self.wire_rendering(ui);
        self.wire_mixer(ui);
        self.wire_mixer_auto(ui);
        self.wire_light_auto(ui);
        self.wire_shell(ui);
        self.wire_harmony(ui);
        self.wire_color(ui);
        self.wire_library(ui);
        self.wire_import(ui);
        self.wire_profiles(ui);
        self.wire_curve(ui);
        self.wire_calibration(ui);
        self.wire_effects(ui);
        self.wire_noise(ui);
        #[cfg(feature = "map-workspace")]
        self.wire_map(ui);
        #[cfg(not(feature = "map-workspace"))]
        {
            let c = self.clone();
            ui.global::<crate::MapState>().on_open(move || {
                if let Some(ui) = c.ui.upgrade() {
                    ui.global::<crate::MapState>().set_active(false);
                    if ui.get_slideshow_mode() {
                        ui.global::<crate::SlideshowState>().invoke_close();
                    }
                    ui.set_print_mode(false);
                    ui.set_color_mode(false);
                    ui.global::<crate::ExportState>().invoke_close(0);
                    if !ui.get_library_mode() {
                        c.toggle_library();
                    }
                }
            });
        }
        self.wire_menu(ui);
        ui.set_app_version(env!("CARGO_PKG_VERSION").into());
        ui.set_third_party_notices(include_str!("../../../../docs/THIRD_PARTY.md").into());
        self.wire_edit_sync(ui);
        let c = self.clone();
        ui.on_command_preview(move |t| c.preview_command(t.as_str()));
        let c = self.clone();
        ui.on_notice_open(move || {
            if let Err(error) = crate::crash::open_crashes_folder() {
                c.show_error(&format!("Could not open the crash folder: {error}"));
            }
        });
        let c = self.clone();
        ui.on_notice_dismiss(move || {
            crate::crash::dismiss_notice();
            if let Some(ui) = c.ui.upgrade() {
                ui.set_notice("".into());
                ui.set_notice_open_folder(false);
            }
        });
    }

    pub fn show_startup_notices(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        if let Some(backend) = crate::library_viewport::render_backend() {
            ui.set_notice(backend.message.into());
            ui.set_notice_open_folder(false);
        }
        if let Some(crash) = crate::crash::startup_notice() {
            let current = ui.get_notice();
            let text = if current.is_empty() {
                crash
            } else {
                format!("{current} {crash}")
            };
            ui.set_notice(text.into());
            ui.set_notice_open_folder(true);
        }
    }

    fn backup_catalogue(&self) {
        let result = (|| -> Result<std::path::PathBuf, String> {
            self.ensure_library().map_err(|error| error.to_string())?;
            let library = self.library.borrow();
            let catalogue = library
                .as_ref()
                .ok_or_else(|| "The catalogue is not open".to_string())?;
            catalogue.model.catalogue.backup().map_err(|error| error.to_string())
        })();
        if let Some(ui) = self.ui.upgrade() {
            match result {
                Ok(path) => {
                    let message = format!("Catalogue backed up to {}", path.display());
                    ui.set_notice(message.clone().into());
                    ui.global::<crate::LibraryState>().set_message(message.into());
                }
                Err(error) => {
                    let message = format!("Catalogue backup failed: {error}");
                    ui.set_notice(message.clone().into());
                    ui.global::<crate::LibraryState>().set_message(message.into());
                }
            }
        }
    }

    pub fn load(&self, raw: &Path) {
        self.close_profile_picker(true);
        if self.settings_busy() { return; }
        self.close_repairs();
        self.cancel_search();
        self.keep_pending_auto();
        self.clear_river();
        self.clear_range();
        self.close_compare();
        self.close_variation(false);
        if !self.begin_photo_load(raw) { return; }
        self.inner.borrow_mut().deferred_fit = None;
        self.inner.borrow_mut().analysis_fit = None;
        self.clear_overview();
        self.stale_mixer_auto("Loading photo…");
        self.cancel_light_auto();
        self.reset_masks();
        self.guides.reset();
        self.geometry_drag.set(None);
        self.sharpening_preview.set(None);
        self.export.borrow_mut().develop = Some(raw.to_owned());
        self.reset_loupe(raw);
        self.invalidate_harmony();
        self.update_fit();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_message("Loading…".into());
            ui.set_defringe_picking(false);
            ui.set_guide_mode(0);
            ui.set_geometry_open(false);
            ui.set_sharpening_preview_visible(false);
            ui.set_latency_text("".into());
            ui.set_has_image(false);
            ui.set_render_state("Loading".into());
        }
        let key = self.edit_key.get() + 1;
        self.edit_key.set(key);
        self.clear_curve_input();
        let saved_history = match self.library_store.borrow().as_ref() {
            Some(store) => self.edit_storage.borrow().open(key, store.clone(), raw),
            None => {
                let (tx, rx) = std::sync::mpsc::channel();
                let _ = tx.send(crate::edit_storage::Opened {
                    warning: Some("No catalogue directory for saving edits. Set LX_LIBRARY_STORE.".into()),
                    ..Default::default()
                });
                rx
            }
        };
        let initial_harmony = Some((
            self.worker.harmony_rev.load(std::sync::atomic::Ordering::Relaxed),
            self.inner.borrow().shell.harmony.initial_selection(),
        ));
        if self.worker.tx.send(Req::Load { raw: raw.to_path_buf(), initial_harmony, saved_history, requested: Instant::now() }).is_err() {
            self.cancel_photo_load();
            self.show_error("The renderer stopped before the photo could load");
        }
    }

    pub fn flush_history(&self) -> Result<(), String> {
        self.edit_storage.borrow().flush(std::time::Duration::from_secs(30))?;
        self.pump_edit_storage();
        match self.edit_save_error.borrow_mut().take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub(crate) fn loading_photo(&self) -> bool {
        self.inner.borrow().shell.loading()
    }

    pub fn is_loaded(&self) -> bool {
        let i = self.inner.borrow();
        i.history.is_some() && !i.shell.loading() && !self.settings_busy()
    }
    /// A snapshot of the current semantic state.
    pub fn state(&self) -> SemanticState {
        self.inner.borrow().state.clone()
    }
    pub fn value(&self, id: ControlId) -> f64 {
        self.inner.borrow().state.get(id)
    }
    /// Semantic Exposure (0.00 = the loaded state).
    pub fn current_exposure(&self) -> Option<f64> {
        let i = self.inner.borrow();
        i.history.as_ref().map(|_| i.state.get(ControlId::Exposure))
    }
    pub fn history_len(&self) -> usize {
        self.inner.borrow().history.as_ref().map_or(0, |h| h.len())
    }
    /// Fingerprint of the most recently shown render.
    pub fn last_hash(&self) -> u64 {
        self.inner.borrow().last_hash
    }
    /// Hash of the load render (the "before" state).
    pub fn loaded_hash(&self) -> u64 {
        self.inner.borrow().loaded_hash
    }
    /// Materialize the last linear render for offscreen analysis. The UI
    /// inspector samples individual pixels and masks materialize on the worker.
    pub fn last_float(&self) -> Option<Arc<ImageF32>> {
        let i = self.inner.borrow();
        // This accessor follows the most recent Fit used for analysis. The
        // main canvas and pixel inspector retain their native-size sources.
        i.deferred_fit.as_ref().and_then(|d| d.overview.as_ref())
            .map(|o| &o.frame.photo).or(i.last_float.as_ref()).map(|frame| frame.linear())
    }
    pub fn settled(&self) -> bool {
        let i = self.inner.borrow();
        i.gate.settled() && i.deferred_fit.as_ref().is_none_or(|live| {
            live.queued.is_none() && self.ui.upgrade().is_some_and(|ui| ui.get_zoomed() && ui.get_zoom_ready())
        })
    }
    pub fn settle_debug(&self) -> String {
        let i = self.inner.borrow();
        format!(
            "settled={} issued={} shown={} inputs={} last_sent={} shown_state={} variation={:?} compare={:?}",
            i.gate.settled(),
            i.gate.issued(),
            i.gate.shown(),
            i.inputs.len(),
            i.last_sent.is_some(),
            i.shown_state.is_some(),
            i.photo.variation_hashes(),
            i.compare.as_ref().map(|c| c.batch.hashes),
        )
    }
    pub fn latencies(&self) -> Vec<f64> {
        self.inner.borrow().latencies.clone()
    }
    pub(crate) fn live_frame_count(&self) -> usize {
        self.inner.borrow().lat_interactive.len()
    }

    /// (interactive, full) input -> image-set milliseconds.
    pub fn latencies_split(&self) -> (Vec<f64>, Vec<f64>) {
        let i = self.inner.borrow();
        (i.lat_interactive.clone(), i.lat_full.clone())
    }
    pub fn last_frame_px(&self) -> (u32, u32) {
        self.inner.borrow().last_frame_px
    }
    pub fn last_frame_info(&self) -> FrameInfo {
        self.inner.borrow().last_frame_info
    }
    pub(crate) fn first_frame_times(&self) -> (f64, f64, f64) {
        self.inner.borrow().first_frame_times
    }
    pub fn last_shown_input(&self) -> Option<Instant> {
        self.inner.borrow().last_shown_input
    }
    pub fn stats(&self) -> (usize, usize) {
        let i = self.inner.borrow();
        (i.cancelled, i.dropped_stale)
    }

    fn log_line(&self, line: &str) {
        eprintln!("{line}");
        crate::crash::log(line);
        if let Some(f) = self.inner.borrow_mut().log.as_mut() {
            let _ = writeln!(f, "{line}");
        }
    }

    // ---- gestures -------------------------------------------------------

    fn wire_mixer(self: &Rc<Self>, ui: &MainWindow) {
        let c = self.clone();
        ui.on_mixer_live(move |i, v| c.mixer_live(i as usize, v as f64));
        let c = self.clone();
        ui.on_mixer_commit(move |i, v| c.mixer_commit(i as usize, v as f64));
        let c = self.clone();
        ui.on_mixer_reset(move |i| c.mixer_reset(i as usize));
        let c = self.clone();
        ui.on_mixer_typed(move |i, t| c.mixer_typed(i as usize, t.as_str()));
    }

    /// Live drag of one Mixer slider (full fit-size frame; no history entry).
    pub fn mixer_live(&self, idx: usize, v: f64) {
        let Some(&id) = mixer::IDS.get(idx) else { return };
        if !self.is_loaded() {
            return;
        }
        self.inner.borrow_mut().state.set_mixer(id, round3(v));
        self.sync_slider(Instant::now());
        self.show_all();
    }

    pub fn mixer_commit(&self, idx: usize, v: f64) {
        let Some(&id) = mixer::IDS.get(idx) else { return };
        if !self.is_loaded() {
            return;
        }
        self.inner.borrow_mut().state.set_mixer(id, round3(v));
        self.commit_current();
    }

    pub fn mixer_reset(&self, idx: usize) {
        self.mixer_commit(idx, 0.0);
    }

    pub fn mixer_typed(&self, idx: usize, text: &str) {
        let t = text.trim().trim_end_matches(|c: char| c == '%' || c == '°');
        match t.parse::<f64>() {
            Ok(v) if v.is_finite() => self.mixer_commit(idx, v),
            _ => self.show_all(),
        }
    }

    /// Live colour-touch update of every band. Values are rounded as they are stored.
    pub(super) fn write_mixer_live(&self, values: &[f64; mixer::COUNT]) {
        if !self.is_loaded() {
            return;
        }
        let now = Instant::now();
        {
            let mut i = self.inner.borrow_mut();
            for id in mixer::IDS {
                i.state.set_mixer(id, round3(values[mixer::index(id)]));
            }
        }
        self.sync_render(false, now);
        self.show_all();
    }

    /// Live drag/key preview of one control (full fit-size frame; no history entry).
    pub fn control_live(&self, idx: usize, v: f64) {
        if !self.is_loaded() || idx >= ALL.len() {
            return;
        }
        let now = Instant::now();
        {
            let mut i = self.inner.borrow_mut();
            i.state.set(ALL[idx], round3(v));
        }
        self.sync_slider(now);
        self.show_all();
    }

    /// Release / typed / wheel: set the value, record a history snapshot, render the full frame.
    pub fn control_commit(&self, idx: usize, v: f64) {
        if !self.is_loaded() || idx >= ALL.len() {
            return;
        }
        self.inner.borrow_mut().state.set(ALL[idx], round3(v));
        self.commit_current();
    }

    pub fn control_reset(&self, idx: usize) {
        if let Some(&id) = ALL.get(idx) {
            self.edit(|state| state.reset(id));
        }
    }

    pub fn control_typed(&self, idx: usize, text: &str) {
        let t = text.trim().trim_end_matches('%').trim_end_matches("EV").trim_end_matches("ev").trim();
        match t.parse::<f64>() {
            Ok(v) if v.is_finite() => self.control_commit(idx, v),
            _ => self.show_all(), // unparseable: restore the field text
        }
    }

    pub fn preset_select(&self, idx: usize) {
        let preset = {
            let i = self.inner.borrow();
            i.state.wb_menu.choice(idx).map(|choice| choice.preset.clone())
        };
        let Some(p) = preset else { return };
        self.select_preset(p);
    }

    /// Step the preset row. A camera preset with a fine-tune range moves through its values first, exactly as
    /// darktable's preset slider does (`temperature.c:1808-1913`), and falls through to the next menu row at the
    /// end of the range.
    pub fn preset_step(&self, delta: i32) {
        let mut next = None;
        {
            let mut i = self.inner.borrow_mut();
            let mut state = i.state.clone();
            if let Some(tuned) = state.tune_preset(delta) {
                next = Some(tuned);
                i.state = state;
            }
        }
        if let Some(preset) = next {
            self.edit(|s| s.set_preset(preset));
            return;
        }
        let index = {
            let i = self.inner.borrow();
            let n = i.state.wb_menu.len() as i32;
            if n == 0 {
                return;
            }
            let current = i.state.wb_menu.position(&i.state.wb_preset).unwrap_or(0) as i32;
            (current + delta).rem_euclid(n) as usize
        };
        self.preset_select(index);
    }

    /// Apply a mutation to the state and commit it as one history entry.
    fn edit(&self, f: impl FnOnce(&mut SemanticState)) {
        self.restore_profile_preview();
        if !self.is_loaded() {
            return;
        }
        f(&mut self.inner.borrow_mut().state);
        self.commit_current();
    }

    /// The command parser with this image's camera presets resolved first.
    fn parse_command(&self, text: &str) -> Command {
        lx_semantic::parse_command_for(text, &self.inner.borrow().state.wb_menu)
    }

    /// Command bar: parse with lx-semantic and apply; unknown text focuses the best-matching control.
    pub fn run_command(&self, text: &str) -> CmdOutcome {
        if let Some(outcome) = self.run_menu_command(text) {
            return outcome;
        }
        if let Some(ui) = self.ui.upgrade() {
            if ui.get_library_mode() || ui.get_export_mode() {
                ui.set_cmd_status(format!("No menu command matches \"{}\"", text.trim()).into());
                return CmdOutcome::NoMatch;
            }
        }
        let out = if !self.is_loaded() {
            CmdOutcome::NoMatch
        } else if let Some(target) = RenderingTarget::find(text) {
            let opened = self.activate_rendering_target(target);
            CmdOutcome::OpenedRendering(if opened {
                target.description()
            } else {
                "Apply Sigmoid to edit its Advanced controls"
            })
        } else {
            match self.parse_command(text) {
                Command::Set { control, value } => {
                    let cur = self.value(control);
                    let target = match value {
                        Value::Absolute(v) => v,
                        Value::Relative(d) => cur + d,
                    };
                    self.edit(|s| s.set(control, round3(target)));
                    let v = self.value(control);
                    CmdOutcome::Applied(describe_set(control, value, cur, v))
                }
                Command::SetMixer { band, channel, value } => {
                    let id = MixerId::new(band, channel);
                    let cur = self.inner.borrow().state.mixer(id);
                    let target = match value {
                        Value::Absolute(v) => v,
                        Value::Relative(d) => cur + d,
                    };
                    self.edit(|s| s.set_mixer(id, round3(target)));
                    let v = self.inner.borrow().state.mixer(id);
                    CmdOutcome::Applied(describe_mixer(band, channel, value, cur, v))
                }
                Command::Sky { channel, value } => {
                    let weights = self.sky_weights();
                    self.edit(|s| apply_weighted(s, channel, value, &weights));
                    CmdOutcome::Applied(describe_sky(channel, &self.inner.borrow().state, &weights))
                }
                Command::Preset(p) => {
                    self.select_preset(p.clone());
                    CmdOutcome::Applied(format!("White balance: {}", p.label()))
                }
                Command::Reset(c) => {
                    self.edit(|s| s.reset(c));
                    CmdOutcome::Applied(format!("{} reset", spec(c).label))
                }
                Command::ResetWb => {
                    self.edit(|s| s.reset_wb());
                    CmdOutcome::Applied("White balance reset".into())
                }
                Command::ResetAll => {
                    self.edit(|s| s.reset_all());
                    CmdOutcome::Applied("Basic and Detail controls reset".into())
                }
                Command::Search(t) => match best_match(&t) {
                    Some(i) => {
                        if let Some(ui) = self.ui.upgrade() {
                            ui.invoke_focus_row(i as i32);
                        }
                        CmdOutcome::Focused(i)
                    }
                    None => CmdOutcome::NoMatch,
                },
            }
        };
        if let Some(ui) = self.ui.upgrade() {
            let status = match &out {
                CmdOutcome::Applied(s) => s.clone(),
                CmdOutcome::OpenedRendering(s) => (*s).into(),
                CmdOutcome::Focused(i) => {
                    format!("Focused {}", if *i == PRESET_ROW { "White Balance" } else { spec(ALL[*i]).label })
                }
                CmdOutcome::NoMatch => format!("No control matches \"{}\"", text.trim()),
            };
            ui.set_cmd_status(status.into());
        }
        out
    }

    pub fn undo(&self) {
        if self.undo_search() { return; }
        self.cancel_light_auto();
        self.close_profile_picker(true);
        if self.batch_history(true, false) { return; }
        if !self.is_loaded() { return; }
        if self.abandon_pending_auto() {
            self.sync_render(true, Instant::now());
            self.show_all();
            return;
        }
        let s = self.inner.borrow_mut().history.as_mut().and_then(|h| h.undo());
        if let Some(s) = s {
            self.save_history_cursor();
            self.apply_state(s);
        }
    }

    pub fn redo(&self) {
        self.cancel_search();
        self.cancel_light_auto();
        self.close_profile_picker(true);
        if self.batch_history(false, false) { return; }
        if !self.is_loaded() { return; }
        self.abandon_pending_auto();
        let s = self.inner.borrow_mut().history.as_mut().and_then(|h| h.redo());
        if let Some(s) = s {
            self.save_history_cursor();
            self.apply_state(s);
        }
    }

    pub(crate) fn set_bench_memory_edit(&self, edit: &str) {
        let has = |name: &str| edit.split('+').any(|part| part == name);
        self.edit(|state| {
            use lx_semantic::RenderingCharacter as Character;
            let mut geometry = lx_semantic::geometry::Edit::default();
            if has("crop") { geometry.crop = [0.07, 0.11, 0.93, 0.88]; }
            if has("turn") { geometry.quarter_turns = 1; }
            if has("straight") { geometry.angle = 2.; }
            state.set_geometry(geometry);
            let filmic = has("filmic") || has("recon");
            state.set_character(if has("agx") { Character::AgX } else if filmic { Character::Filmic }
                else if has("fusion") { Character::BaseCurve } else { Character::default() });
            if has("recon") {
                state.set_rendering(Character::Filmic.param("enable_highlight_reconstruction").unwrap(), 1.);
                state.set_rendering(Character::Filmic.param("reconstruct_threshold").unwrap(), -2.);
            }
            if has("fusion") {
                state.set_rendering(Character::BaseCurve.param("exposure_fusion").unwrap(), 1.);
            }
            let mut effects = lx_semantic::effects::Values::default();
            if has("glow") { effects.glow[0].amount = 40.; }
            state.set_effects(effects);
            let mut noise = state.noise();
            noise.mode = if has("noise") { lx_semantic::NoiseMode::Profiled } else { lx_semantic::NoiseMode::Off };
            state.set_noise(noise);
            let mut ca = state.chromatic_aberration();
            ca.amount = if has("fringes") { 60 } else { 0 };
            state.set_chromatic_aberration(ca);
            state.enable_defringe(has("defringe"));
        });
    }

    pub(crate) fn set_bench_masks(&self, layers: Vec<lx_semantic::masks::Layer>) {
        self.inner.borrow_mut().state.mask_layers = layers;
        self.commit_current();
    }

    pub(crate) fn set_bench_profiles(
        &self, camera: Option<[u8; 32]>, lens: Option<[u8; 32]>, look: Option<lx_semantic::LookEdit>,
    ) {
        {
            let state = &mut self.inner.borrow_mut().state;
            state.set_camera_profile(camera);
            state.set_lens_profile(lens);
            state.set_look(look);
        }
        self.commit_current();
    }

    fn apply_state(&self, s: SemanticState) {
        self.sharpening_preview.set(None);
        self.inner.borrow_mut().state = s;
        self.sync_render(true, Instant::now());
        self.show_all();
        self.show_river();
        self.maybe_request_auto_wb();
    }

    fn save_history_cursor(&self) {
        if let (Some(key), Some(history)) = (self.active_edit_key.get(), self.inner.borrow().history.as_ref()) {
            if history.len() > 1 {
                self.edit_storage.borrow_mut().select(key, history.stored_cursor());
            }
        }
    }

    pub fn set_before(&self, held: bool) {
        self.clear_harmony_preview();
        self.inner.borrow_mut().before_held = held;
        if held {
            self.request_before();
        }
        self.refresh_canvas();
        self.refresh_instruments();
        self.show_harmony();
    }

    fn request_before(&self) {
        let mut i = self.inner.borrow_mut();
        if !i.shell.loading() && i.history.is_some() && i.before_img.is_none() && !i.before_pending {
            i.before_pending = self.worker.tx.send(Req::Before).is_ok();
        }
    }

    fn preview_command(&self, text: &str) {
        let status = if let Some(status) = self.menu_command_preview(text) {
            status
        } else if self.ui.upgrade().is_some_and(|ui| ui.get_library_mode() || ui.get_export_mode()) {
            "Type a menu command, such as Settings".into()
        } else if let Some(target) = RenderingTarget::find(text) {
            target.description().into()
        } else { match self.parse_command(text) {
            Command::Set { control, value } => {
                let cur = self.value(control);
                let target = match value { Value::Absolute(v) => v, Value::Relative(d) => cur + d };
                let sp = spec(control);
                describe_set(control, value, cur, round3(target).clamp(sp.min, sp.max))
            }
            Command::SetMixer { band, channel, value } => {
                let id = MixerId::new(band, channel);
                let cur = self.inner.borrow().state.mixer(id);
                let sp = mixer::spec(id);
                let target = match value { Value::Absolute(v) => v, Value::Relative(d) => cur + d };
                describe_mixer(band, channel, value, cur, round3(target).clamp(sp.min, sp.max))
            }
            Command::Sky { channel, value } => {
                let weights = self.sky_weights();
                let mut preview = self.inner.borrow().state.clone();
                apply_weighted(&mut preview, channel, value, &weights);
                describe_sky(channel, &preview, &weights)
            }
            Command::Preset(p) => format!("Set White Balance to {}", p.label()),
            Command::Reset(c) => format!("Reset {}", spec(c).label),
            Command::ResetWb => "Reset White Balance".into(),
            Command::ResetAll if !text.trim().is_empty() => "Reset Basic and Detail controls".into(),
            Command::Search(t) if !t.trim().is_empty() => match best_match(&t) {
                Some(PRESET_ROW) => "Open White Balance".into(),
                Some(i) => format!("Focus {}", spec(ALL[i]).label),
                None => "No matching control".into(),
            },
            _ => "Try shadows +20, warmer, exposure 0.3, or d65".into(),
        }};
        if let Some(ui) = self.ui.upgrade() {
            ui.set_cmd_status(status.into());
        }
    }

    // ---- internals ------------------------------------------------------

    /// Record one edit, then reuse the displayed or in-flight full-fit render if it matches.
    fn commit_current(&self) {
        self.commit_named(None);
    }

    fn commit_named(&self, name: Option<&str>) {
        if self.settings_busy() { return; }
        if self.auto_wb_pending() {
            // The estimate commits this edit together with Auto, as one step.
            self.sync_render(true, Instant::now());
            self.show_all();
            return;
        }
        let states = self.auto_sync_enabled().then(|| {
            let inner = self.inner.borrow();
            inner.history.as_ref().map(|history| (history.current(), inner.state.clone()))
        }).flatten();
        if states.is_some_and(|(before, next)| self.commit_auto_sync(&before, &next)) { return; }
        let mut i = self.inner.borrow_mut();
        let st = i.state.clone();
        if let Some(h) = i.history.as_mut() {
            let label = name.map(str::to_owned).unwrap_or_else(|| v2::edit_label(&h.current(), &st));
            if h.push_named(st, label) {
                if let Some(key) = self.active_edit_key.get() {
                    self.edit_storage.borrow_mut().append(key, h);
                }
            }
        }
        drop(i);
        self.sync_render(true, Instant::now());
        self.show_all();
        self.show_river();
    }

    fn sync_slider(&self, origin: Instant) {
        let defer = self.ui.upgrade().is_some_and(|ui| ui.get_zoomed()
            && !ui.get_loupe_active() && !ui.get_before_view() && !ui.get_split_active())
            && crate::library_viewport::has_shared_device()
            && crate::library_viewport::check_shared_device().is_ok();
        self.sync_render_inner(false, origin, defer);
    }

    fn sync_render(&self, full: bool, origin: Instant) {
        self.sync_render_inner(full, origin, false);
    }

    fn sync_render_inner(&self, full: bool, origin: Instant, defer: bool) {
        let mut st = self.profiles.borrow().preview_state.clone().unwrap_or_else(|| self.inner.borrow().state.clone()).with_sharpening_preview(self.sharpening_preview.get());
        self.geometry_preview(&mut st);
        self.check_ai_state(st.noise());
        let (unchanged, edit_unchanged) = {
            let inner = self.inner.borrow();
            (
                inner.shown_state.as_ref().is_some_and(|shown| same_frame(shown, &st)),
                inner.last_sent.as_ref().or(inner.shown_state.as_ref())
                    .is_some_and(|sent| same_edit(sent, &st)),
            )
        };
        if full {
            let released = self.harmony_dragging();
            if !unchanged || released {
                self.invalidate_harmony();
            }
            if released && unchanged {
                self.expedite_instruments();
            }
        } else if !unchanged {
            self.stale_harmony();
        }
        if !full && !edit_unchanged {
            self.stale_mixer_auto("Waiting for release…");
        }
        self.clear_river();
        self.clear_range();
        self.close_compare();
        self.close_variation(false);
        let mut i = self.inner.borrow_mut();
        // Let one detail render finish during continuous input. Coalesce
        // subsequent pointer samples until that picture is on stage.
        let settled = i.gate.settled();
        if defer && let Some(live) = &mut i.deferred_fit {
            live.queued = Some(st);
            drop(i);
            if self.next_zoom_edit() { self.update_loupe(); }
            return;
        }
        let ended = i.deferred_fit.take().is_some();
        if ended { self.clear_overview(); }
        if ended || defer {
            if let Some(ui) = self.ui.upgrade() { ui.set_zoom_ready(false); }
        }
        // An older Fit may still be in flight. The zoomed view then waits for it,
        // and not for every later pointer sample.
        if defer && (!unchanged || !settled) {
            i.deferred_fit = Some(DeferredFit { rendering: st, queued: None, ready_since: None, fit_at: Instant::now(), overview: Default::default(), replies: std::sync::mpsc::sync_channel(1) });
            drop(i);
            self.update_loupe();
            return;
        }
        // A live overlay has no editable guide. Commit via the original Fit
        // route, even when the slider was released at the last painted value.
        let commit_overlay = full && (!settled || !i.last_full) && crate::masks::DeviceCoverage::supports(&st);
        if !commit_overlay && unchanged && i.gate.reuse_matching_frame(full) {
            let promote = full && !i.last_full;
            i.last_full |= full;
            i.inputs.clear();
            i.last_sent = Some(st);
            drop(i);
            if let Some(ui) = self.ui.upgrade() {
                ui.set_render_state("Ready".into());
            }
            if full { self.recompute_mixer_auto(); }
            if ended || promote || (full && self.mask_scope_active()) {
                self.refresh_instruments();
            }
            return;
        }
        if !commit_overlay && i.last_sent.as_ref().is_some_and(|sent| same_frame(sent, &st)) {
            // A matching in-flight request can still be lost if its inputs were
            // cleared or the worker cancelled it. Re-issue rather than leaving
            // the gate unsettled while the UI reports Ready.
            if i.gate.settled() || !i.inputs.is_empty() {
                if full && !i.gate.settled() {
                    i.committed_rev = Some(i.gate.issued());
                }
                drop(i);
                if full { self.recompute_mixer_auto(); }
                return;
            }
        }
        drop(i);
        self.send_render(st, full, origin);
        if full { self.recompute_mixer_auto(); }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_render_state("Rendering".into());
        }
    }

    /// Move a zoomed drag to its newest value once the picture before it is on
    /// stage. Now and then that picture's edit also goes to Fit and the instruments.
    fn next_zoom_edit(&self) -> bool {
        let Some(ui) = self.ui.upgrade() else { return false };
        if !ui.get_zoom_ready() { return false; }
        let mut i = self.inner.borrow_mut();
        let every = if i.last_frame_info.gpu { std::time::Duration::from_millis(225) } else { LIVE_FIT };
        let Some(live) = &mut i.deferred_fit else { return false };
        let Some(next) = live.queued.take() else { return false };
        if same_frame(&next, &live.rendering) { return false; }
        let shown = std::mem::replace(&mut live.rendering, next);
        live.ready_since = None;
        ui.set_zoom_ready(false);
        if live.fit_at.elapsed() >= every {
            live.fit_at = Instant::now();
            let reply = live.replies.0.clone();
            if i.analysis_fit.is_none() {
                i.analysis_fit = self.auto_wb.sensor.borrow().upgrade()
                    .map(|source| crate::worker::Overview::start(source, &self.worker));
            }
            if let Some(overview) = &mut i.analysis_fit { overview.submit(shown, reply); }
        }
        true
    }

    fn send_render(&self, st: SemanticState, full: bool, origin: Instant) {
        let mut i = self.inner.borrow_mut();
        let rev = i.gate.next();
        i.inputs.insert(rev, (origin, st.clone()));
        i.last_sent = Some(st.clone());
        drop(i);
        self.worker.edits.bump();
        if full { self.worker.commits.bump(); }
        self.worker.detail.bump();
        let _ = self.worker.tx.send(Req::Render(RenderReq { rev, full }, Box::new(st)));
    }

    /// Push the semantic state to the UI rows (registry ranges, steps, units, neutral values).
    fn show_all(&self) {
        self.show_geometry();
        self.show_masks();
        self.show_repairs();
        let sharpening_changed = self.show_sharpening();
        let defringe_changed = self.show_defringe();
        if let Some(ui) = self.ui.upgrade() {
            let inner = self.inner.borrow();
            ui.set_edit_can_undo(inner.history.as_ref().is_some_and(History::can_undo));
            ui.set_edit_can_redo(inner.history.as_ref().is_some_and(History::can_redo));
        }
        let st = self.inner.borrow().state.clone();
        let mut changed = 0;
        for (i, id) in ALL.iter().enumerate() {
            let sp = spec(*id);
            let v = st.get(*id);
            let ch = neutral_changed(v, sp.neutral);
            changed += ch as i32;
            let row = RowData {
                label: sp.label.into(),
                minimum: sp.min as f32,
                maximum: sp.max as f32,
                neutral: sp.neutral as f32,
                step: sp.step as f32,
                units: sp.units.into(),
                value: v as f32,
                text: format_value(*id, v).into(),
                changed: ch,
            };
            match self.rows.row_data(i) {
                None => self.rows.push(row),
                Some(current) if current != row => self.rows.set_row_data(i, row),
                _ => {}
            }
        }
        let preset_changed = st.wb_preset != WbPreset::AsShot;
        changed += preset_changed as i32;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_preset_text(st.wb_preset.display().into());
            ui.set_preset_changed(preset_changed);
            ui.set_preset_labels(ModelRc::new(VecModel::from(
                st.wb_menu.labels().into_iter().map(SharedString::from).collect::<Vec<_>>(),
            )));
            ui.set_preset_current(st.wb_menu.position(&st.wb_preset).map_or(-1, |i| i as i32));
            ui.set_wb_camera(st.camera_white());
            self.show_curve(&ui, *st.tone_curve());
            Self::show_calibration(&ui, st.calibration());
            Self::show_effects(&ui, st.effects());
            Self::show_noise(&ui, st.noise());
            self.request_curve_input(&st);
            ui.set_basic_changed(changed);
            ui.set_mixer_changed(st.mixer_edit_count());
            ui.set_changed_count(changed + st.rendering_edit_count() + st.mixer_edit_count() + st.grading_edit_count() + sharpening_changed + defringe_changed
                + self.profile_changed_count(&st) + self.lens_changed_count(&st) + ui.global::<crate::CurveState>().get_count()
                + i32::from(!st.retouch().is_empty()));
            self.show_shell_state(&st, &ui);
            self.show_rendering(&st, &ui);
            self.show_mixer(&st);
            self.show_harmony();
            self.refresh_profile_panel();
        }
    }

    fn show_mixer(&self, st: &SemanticState) {
        for (n, band) in Band::ALL.into_iter().enumerate() {
            let dot = v2::band_dot(st, band);
            match self.band_dots.row_data(n) {
                None => self.band_dots.push(dot),
                Some(current) if current != dot => self.band_dots.set_row_data(n, dot),
                _ => {}
            }
        }
        for (i, id) in mixer::IDS.iter().enumerate() {
            let sp = mixer::spec(*id);
            let v = st.mixer(*id);
            let row = RowData {
                label: format!("{} {}", id.band.label(), id.channel.short()).into(),
                minimum: sp.min as f32,
                maximum: sp.max as f32,
                neutral: 0.0,
                step: sp.step as f32,
                units: sp.units.into(),
                value: v as f32,
                text: format_mixer(v).into(),
                changed: neutral_changed(v, 0.0),
            };
            match self.mixer_rows.row_data(i) {
                None => self.mixer_rows.push(row),
                Some(current) if current != row => self.mixer_rows.set_row_data(i, row),
                _ => {}
            }
        }
    }

    fn refresh_canvas(&self) {
        let i = self.inner.borrow();
        let selection = i.compare.as_ref().and_then(Compare::selection);
        let harmony_preview = i.shell.harmony.image();
        let wheel = i.shell.harmony.wheel();
        let harmony_visible = !i.before_held && harmony_preview.is_some();
        let preview = harmony_preview.clone().or_else(|| i.shell.river_preview.as_ref().and_then(|p| p.image.clone()));
        let img = if i.before_held { i.before_img.clone().or_else(|| i.live_img.clone()) }
            else { preview.or_else(|| i.live_img.clone()) };
        let before = i.before_img.clone();
        let held = i.before_held;
        let live = i.live_img.clone();
        drop(i);
        if let Some(ui) = self.ui.upgrade() {
            if let Some(img) = img {
                ui.set_canvas_image(img);
            }
            ui.set_before_view(held);
            ui.set_harmony_previewing(harmony_visible);
            if ui.get_color_mode() {
                let photo = if harmony_visible {
                    harmony_preview.clone().unwrap_or_default()
                } else {
                    live.clone().unwrap_or_default()
                };
                let view = ui.global::<crate::ColorState>();
                let mut current = view.get_current();
                if current.photo != photo {
                    current.photo = photo;
                    view.set_current(current);
                }
            }
            if let Some(wheel) = wheel {
                ui.set_wheel_image(wheel);
            }
            ui.set_compare_selected(selection.map_or(-1, |n| n as i32));
            ui.set_before_ready(before.is_some());
            ui.set_before_image(before.unwrap_or_default());
        }
        self.refresh_probe();
    }

    /// Whether an answer or a timed step is due, so [`Self::pump`] must run often.
    pub fn working(&self) -> bool {
        self.loading_photo() || !self.settled() || self.slideshow.borrow().playing()
    }

    /// Drain worker messages. Call regularly on the UI thread. Returns true if
    /// anything was received.
    pub fn pump(&self) -> bool {
        if self.ui.upgrade().is_some_and(|ui| ui.get_library_mode() || ui.get_export_mode() || ui.get_color_mode() || ui.get_print_mode()) {
            self.close_profile_picker(true);
        }
        self.pump_ai_noise();
        self.pump_repairs();
        let mut any = self.pump_edit_storage();
        let overview = {
            let mut i = self.inner.borrow_mut();
            if i.deferred_fit.is_none() && i.analysis_fit.as_ref().is_some_and(|a| a.idle()) {
                i.analysis_fit = None;
            }
            i.deferred_fit.as_ref().and_then(|d| d.replies.1.try_recv().ok())
        };
        if let Some(frame) = overview {
            self.show_overview(frame);
            any = true;
        }
        any |= self.pump_library();
        any |= self.pump_import();
        self.pump_catalogue_list();
        self.pump_profile_import();
        #[cfg(feature = "map-workspace")]
        { any |= self.pump_map(); }
        any |= self.pump_export();
        any |= self.pump_print();
        any |= self.pump_slideshow();
        if self.is_loaded() { self.update_fit(); }
        let flush = self.inner.borrow_mut().deferred_fit.as_mut().is_some_and(|live| {
            self.ui.upgrade().is_some_and(|ui| !ui.get_zoomed() || ui.get_before_view()
                || ui.get_loupe_active() || ui.get_split_active()
                || (ui.get_zoom_ready() && live.queued.is_none()
                    && live.ready_since.get_or_insert_with(Instant::now).elapsed() >= std::time::Duration::from_millis(300)))
                || crate::library_viewport::check_shared_device().is_err()
        });
        if flush { self.sync_render(true, Instant::now()); }
        self.next_zoom_edit();
        if self.ui.upgrade().is_some_and(|ui| ui.get_split_active() || ui.get_before_view()) {
            self.request_before();
        }
        while let Ok(msg) = self.worker.rx.try_recv() {
            any = true;
            match msg {
                Msg::Loupe { token, result } => self.receive_loupe(token, result),
                Msg::MaskAi { token, result } => self.receive_mask_ai(token, result),
                Msg::MaskThumbnails { revision, thumbnails } => self.receive_mask_thumbnails(revision, thumbnails),
                Msg::AiMissing(sensor, tier) => {
                    if sensor.ptr_eq(&self.auto_wb.sensor.borrow())
                        && sensor.upgrade().is_some_and(|s| {
                            let key = crate::ai_denoise::PairKey::new(&s, tier, self.inner.borrow().state.sensor_corrections());
                            crate::ai_denoise::lookup(&s, key).is_none()
                        }) {
                        self.restore_ai_noise(tier);
                    }
                }
                Msg::Loaded { ai_pending, sensor, state, frame_is_before, fit, frame, init_ms, load_ms, swapped, camera, metadata, format, menu, early_harmony, saved_history, prefetch_full, detail_extent } => {
                    self.set_loupe_prefetch(prefetch_full, detail_extent);
                    let (hash, render_ms) = (frame.hash, frame.render_ms);
                    let (img, pixels) = canvas_image(frame.texture, frame.pixels);
                    {
                        let mut i = self.inner.borrow_mut();
                        i.shell.harmony.active_wheel = None;
                        if let Some((rev, relationship, measurement)) = early_harmony.filter(|(rev, _, _)|
                            *rev == self.worker.harmony_rev.load(std::sync::atomic::Ordering::Relaxed)) {
                            i.shell.harmony.set_measurement(&frame.photo, Some(measurement));
                            i.shell.harmony.initial_pending(Some((rev, relationship)));
                        } else {
                            i.shell.harmony.set_measurement(&frame.photo, None);
                            i.shell.harmony.initial_pending(None);
                        }
                        let mut state = *state;
                        // The camera's preset rows and daylight gains are per-image data; a restored edit may
                        // predate them, so the freshly decoded menu wins.
                        state.daylight_gains = menu
                            .choices()
                            .iter()
                            .find_map(|choice| match &choice.preset {
                                WbPreset::CameraReference { gains } => Some(*gains),
                                _ => None,
                            })
                            .unwrap_or(state.daylight_gains);
                        state.wb_menu = *menu;
                        i.state = state;
                        i.photo = PhotoControls::default();
                        i.analysis_fit = None;
                        self.set_pick_sensor(sensor);
                        i.before_held = false;
                        i.last_sent = Some(i.state.clone());
                        i.shown_state = Some(i.state.clone());
                        i.last_frame_px = frame.px;
                        i.before_pending = false;
                        i.before_float = frame_is_before.then(|| frame.photo.clone());
                        i.before_img = frame_is_before.then(|| img.clone());
                        i.shell.before_pixels = if frame_is_before { pixels.clone() } else { None };
                        i.live_img = Some(img);
                        i.shell.live_pixels = pixels;
                        i.last_hash = hash;
                        i.loaded_hash = hash;
                        i.last_float = Some(frame.photo);
                        i.last_full = frame.full;
                        i.last_frame_info = frame.info;
                        i.first_frame_times = (init_ms, load_ms, render_ms);
                    }
                    if let Some(ui) = self.ui.upgrade() {
                        ui.set_camera_title(camera.clone().into());
                        ui.set_has_image(true);
                        ui.set_photo_width(frame.px.0 as i32);
                        ui.set_photo_height(frame.px.1 as i32);
                        ui.set_latency_text(format!("render {render_ms:.0} ms").into());
                        ui.set_render_state("Ready".into());
                        ui.set_message("".into());
                        ui.set_history_message(saved_history.warning.unwrap_or_default().into());
                    }
                    let key = saved_history.writable.then_some(self.edit_key.get());
                    if let Some(old) = self.active_edit_key.replace(key) {
                        self.edit_storage.borrow().release(old);
                    }
                    self.finish_photo_load(saved_history.history);
                    self.show_all();
                    self.refresh_canvas();
                    self.show_river();
                    self.refresh_instruments();
                    self.show_roll_image();
                    if self.worker.fit() != fit {
                        self.worker.set_fit(fit);
                        self.update_fit();
                    }
                    self.recompute_mixer_auto();
                    self.settle_loaded_auto_wb();
                    {
                        self.on_photo_identity(*metadata, format);
                        if ai_pending {
                            let tier = self.inner.borrow().state.noise().tier;
                            self.restore_ai_noise(tier);
                        }
                    }
                    let exp = self.inner.borrow().state.baseline.exposure;
                    self.log_line(&format!(
                        "loaded path={} prefix_taps={} prefix_uploads={} baseline.exposure={exp:.4} engine_init_ms={init_ms:.0} load_and_first_render_ms={load_ms:.0} first_render_ms={render_ms:.0} swaps={swapped}",
                        frame.info.path.label(), frame.info.prefix_taps, frame.info.prefix_uploads,
                    ));
                }
                Msg::LoadFailed(error) => {
                    self.edit_storage.borrow().release(self.edit_key.get());
                    self.cancel_photo_load();
                    self.show_error(&error);
                }
                Msg::Frame(f) => {
                    if self.is_loaded() { self.on_frame(f); }
                }
                Msg::Before { fit, frame } => {
                    self.inner.borrow_mut().before_pending = false;
                    if !self.loading_photo() && self.worker.fit() == fit {
                        let mut i = self.inner.borrow_mut();
                        let (img, pixels) = canvas_image(frame.texture, frame.pixels);
                        i.before_img = Some(img);
                        i.shell.before_pixels = pixels;
                        i.before_float = Some(frame.photo);
                        drop(i);
                        self.refresh_canvas();
                        self.refresh_instruments();
                    }
                }
                Msg::Variant { rev, tile, result } => self.on_variant(rev, tile, result),
                Msg::Amount { rev, amount, result } => self.receive_amount(rev, amount, result),
                Msg::Harmony { rev, result } => self.receive_harmony(rev, result),
                Msg::MixerAuto { rev, result } => self.receive_mixer_auto(rev, result),
                Msg::AutoWb { rev, photo, result } => self.receive_auto_wb(rev, photo, result),
                Msg::CurveInput { rev, photo, result } => self.receive_curve(rev, photo, result),
                Msg::Perspective(req, action, answer) => self.receive_perspective(*req, action, answer),
                Msg::Spots(rev, pixels, bounds) => self.receive_spots(rev, pixels, bounds),
                Msg::Repair(req, result) => self.receive_repair(*req, result),
                Msg::LightAuto { rev, photo, result } => self.receive_light_auto(rev, photo, result),
                Msg::ToneMask { rev, pixels, texture } | Msg::ColourMask { rev, pixels, texture } => {
                    if self.range_current(rev) {
                        if let Some(ui) = self.ui.upgrade() { ui.set_range_mask(canvas_image(texture, pixels).0); }
                    }
                }
                Msg::Cancelled(revs) => {
                    let mut i = self.inner.borrow_mut();
                    i.cancelled += revs.len();
                    for r in &revs {
                        i.inputs.remove(r);
                    }
                }
                Msg::RenderFailed { rev, error } => {
                    let mut i = self.inner.borrow_mut();
                    i.inputs.remove(&rev);
                    if i.gate.is_latest_pending(rev) {
                        i.last_sent = None; // the same edit can be retried
                        drop(i);
                        if self.loading_photo() {
                            self.cancel_photo_load();
                        }
                        self.show_error(&error);
                    }
                }
                Msg::Failed(error) => {
                    if self.loading_photo() {
                        self.cancel_photo_load();
                    }
                    self.show_error(&error);
                }
            }
        }
        // Loss can arrive after presentation, with no further input.
        // Invalidate both deduplication keys once and request real CPU pixels.
        if self.is_loaded() && !self.loading_photo() && self.last_frame_info().gpu && self.settled()
            && crate::library_viewport::check_shared_device().is_err()
        {
            let mut inner = self.inner.borrow_mut();
            inner.shown_state = None;
            inner.last_sent = None;
            drop(inner);
            self.sync_render(true, Instant::now());
            any = true;
        }
        let zoom_was_ready = self.ui.upgrade().is_some_and(|ui| ui.get_zoom_ready());
        self.update_loupe();
        if let Some(ui) = self.ui.upgrade() {
            if !zoom_was_ready && ui.get_zoom_ready() { ui.invoke_refresh_zoom_pointer(); }
        }
        let instruments = self.poll_instruments();
        self.refresh_harmony_eligibility();
        self.pump_color() || instruments || any
    }

    fn pump_edit_storage(&self) -> bool {
        let mut changed = false;
        loop {
            let event = {
                let mut storage = self.edit_storage.borrow_mut();
                let Ok(event) = storage.events.try_recv() else { break; };
                storage.finished();
                event
            };
            changed = true;
            match event {
                EditEvent::Saved { store, id, edited } => self.library_edit_saved(&store, id, edited),
                EditEvent::Failed { key, error } => {
                    let message = format!("Edits could not be saved. {error}");
                    *self.edit_save_error.borrow_mut() = Some(message.clone());
                    let active = self.active_edit_key.get() == Some(key);
                    if active {
                        self.active_edit_key.set(None);
                    }
                    if let Some(ui) = self.ui.upgrade() {
                        if active {
                            ui.set_history_message(message.into());
                        } else {
                            ui.global::<crate::LibraryState>().set_message(message.into());
                        }
                    }
                }
                EditEvent::Skipped => {}
                EditEvent::Batch(result) => self.finish_settings(*result),
            }
        }
        changed
    }

    fn show_error(&self, error: &str) {
        self.log_line(&format!("error: {error}"));
        if let Some(ui) = self.ui.upgrade() {
            ui.set_message(error.into());
            ui.set_render_state("Error".into());
        }
    }

    fn on_frame(&self, f: Frame) {
        let ui_start = Instant::now();
        let rev = f.rev;
        let (accepted, input, settled) = {
            let mut i = self.inner.borrow_mut();
            let a = i.gate.accept(rev);
            let input = i.inputs.remove(&rev);
            if !a {
                i.dropped_stale += 1;
            }
            let settled = i.gate.settled();
            let origin = input.map(|(origin, state)| {
                if a {
                    i.shown_state = Some(state);
                }
                origin
            });
            (a, origin, settled)
        };
        if !accepted {
            self.log_line(&format!("rev={rev} path={} dropped (stale)", f.info.path.label()));
            return;
        }
        let (full, px) = (f.full, f.px);
        let handoff_start = Instant::now();
        let (img, pixels) = canvas_image(f.texture, f.pixels);
        {
            let mut i = self.inner.borrow_mut();
            i.live_img = Some(img);
            i.shell.live_pixels = pixels;
            i.last_frame_px = px;
            i.last_hash = f.hash;
            i.last_float = Some(f.photo);
            i.last_full = f.full || i.committed_rev == Some(rev);
            i.last_frame_info = f.info;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_photo_width(px.0 as i32);
            ui.set_photo_height(px.1 as i32);
            ui.set_sharpening_preview_visible(self.inner.borrow().shown_state.as_ref()
                .is_some_and(|s| s.sharpening_preview().is_some()));
        }
        self.refresh_canvas();
        self.request_spots();
        self.show_mask_overlay();
        if settled {
            self.request_mask_thumbnails();
        }
        self.inner.borrow_mut().last_frame_info.image_handoff_ms = handoff_start.elapsed().as_secs_f64() * 1e3;
        let ms = input.map(|t| t.elapsed().as_secs_f64() * 1e3);
        if let Some(ms) = ms {
            let mut i = self.inner.borrow_mut();
            i.latencies.push(ms);
            if full { i.lat_full.push(ms) } else { i.lat_interactive.push(ms) }
            i.last_shown_input = input;
        }
        if let Some(ui) = self.ui.upgrade() {
            if settled {
                ui.set_render_state("Ready".into());
            }
            ui.set_latency_text(format!("render {:.0} ms", f.render_ms).into());
        }
        // Scope analysis shares the process thread pool with the pixelpipe.
        // GreyCard holds background develops until the editor is idle
        // (`reduced.rs:93-96`). A live drag frame is not idle, so instruments
        // wait until the gate settles.
        if settled {
            self.refresh_instruments();
        }
        self.inner.borrow_mut().last_frame_info.ui_ms = ui_start.elapsed().as_secs_f64() * 1e3;
        if std::env::var_os("LX_FIT_TIMELINE").is_some() {
            let info = self.last_frame_info();
            eprintln!("fit-ui rev={rev} input_ms={ms:?} render_ms={:.2} handoff_ms={:.2} ui_ms={:.2}",
                f.render_ms, info.image_handoff_ms, info.ui_ms);
        }
        self.log_line(&format!(
            "rev={rev} {} {}x{} path={} prefix_taps={} prefix_uploads={} input_to_image_ms={} render_ms={:.1}",
            if full { "full" } else { "interactive" },
            px.0,
            px.1,
            f.info.path.label(),
            f.info.prefix_taps,
            f.info.prefix_uploads,
            ms.map(|m| format!("{m:.1}")).unwrap_or_else(|| "-".into()),
            f.render_ms
        ));
    }
}

fn canvas_image(texture: Option<slint::wgpu_30::wgpu::Texture>, pixels: slint::SharedPixelBuffer<slint::Rgba8Pixel>) -> (Image, Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>) {
    if let Some(texture) = texture {
        (Image::try_from(texture).expect("shared canvas texture"), None)
    } else {
        (Image::from_rgba8(pixels.clone()), Some(pixels))
    }
}
