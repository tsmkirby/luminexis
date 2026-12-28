use super::*;
use crate::library::{LibraryModel, View};
use crate::{FilterChoice, LibraryState, LibraryTile, LibraryTributary};
use lx_library::{
    Catalogue, Exiv2, Flag, PhotoId, Thumbnail, ThumbnailCache, ThumbnailRenderer,
    ThumbnailRequest, ThumbnailSize,
};
use slint::Color;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Condvar, Mutex,
};

enum Event {
    Progress(usize),
    PreviewFailed(String),
    Imported(Result<String, String>),
    Thumbnail(Thumbnail, Option<Arc<Vec<u8>>>, Vec<(PhotoId, u64)>),
    EditedThumbnail { id: PhotoId, epoch: u64, hash: blake3::Hash, key: PathBuf, size: [u32; 2],
        rgba: Vec<u8>, pixels: Arc<Vec<u8>> },
    ThumbnailsDone { ids: Vec<PhotoId>, cancelled: bool },
}

struct Renderer;
impl ThumbnailRenderer for Renderer {
    fn render(&self, source: &Path, edge: u32) -> lx_library::Result<image::DynamicImage> {
        // A RAW render uses every core and holds a full photo, unlike the
        // embedded previews, so only two run at once.
        static FREE: (Mutex<usize>, Condvar) = (Mutex::new(2), Condvar::new());
        struct Slot;
        impl Drop for Slot {
            fn drop(&mut self) {
                *FREE.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
                FREE.1.notify_one();
            }
        }
        let free = FREE.0.lock().unwrap_or_else(|e| e.into_inner());
        *FREE.1.wait_while(free, |free| *free == 0).unwrap_or_else(|e| e.into_inner()) -= 1;
        let _slot = Slot;
        crate::worker::library_thumbnail(source, edge)
    }
}

/// Embedded previews and cached tiles decode on their own threads. A quarter
/// of the processor keeps scrolling and Develop responsive.
fn thumbnail_workers() -> usize {
    (lx_par::threads() / 4).clamp(2, 8)
}

fn edited_thumbnail(
    catalogue: &Catalogue, id: PhotoId,
    epoch: u64, request: &ThumbnailRequest, cancel: &Arc<AtomicBool>,
) -> lx_library::Result<Option<Event>> {
    if !catalogue.is_edited(id)? {
        return Ok(None);
    }
    let history = catalogue.load_edit_history(id, SemanticState::decode_edit)?;
    let Some(step) = history.steps.iter().find(|s| s.id == history.cursor && s.id > 0) else {
        return Ok(None);
    };
    if lx_library::hash_file(&request.file.path)? != request.file.hash {
        return Err("Source changed before rendering the edited thumbnail".into());
    }
    let mut state = step.state.clone();
    if crate::auto_wb::resolve_path(&request.file.path, &mut state).unwrap_or(false) {
        let _ = crate::auto_wb::persist_current(catalogue.store(), id, &state);
    }
    let image = crate::worker::edited_thumbnail(
        &request.file.path, request.size.edge(), &state, cancel,
    )?;
    let size = [image.width(), image.height()];
    let pixels = crate::library_viewport::thumbnail_pixels(image::DynamicImage::ImageRgba8(image.clone()));
    // The atlas uses a path as its cache key. Edited tiles are held in memory.
    let key = catalogue.store().join("edited-tiles").join(format!(
        "{id}-{}-{}-{}-{epoch}", request.file.hash, history.revision, history.cursor
    ));
    Ok(Some(Event::EditedThumbnail { id, epoch, hash: request.file.hash, key, size, rgba: image.into_raw(), pixels }))
}

#[cfg(test)]
#[test]
fn corrupt_raster_thumbnail_does_not_enter_bridge() {
    let temp = crate::test_support::scratch("broken-thumbnail-");
    let source = temp.path().join("broken.jpg");
    crate::test_support::io_retry(|| std::fs::write(&source, b"not a JPEG")).unwrap();
    // Native thumbnails render on the thumbnail thread. A corrupt raster
    // fails there and never falls back to the Bridge.
    let renderer = Renderer;
    assert!(renderer.render(&source, 256).is_err());
}

#[cfg(test)]
#[test]
fn native_raster_thumbnails_preserve_small_dimensions() {
    let scratch = crate::test_support::scratch("native-thumbnail-");
    for extension in ["jpg", "tiff"] {
        let source = scratch.path().join("source").with_extension(extension);
        image::RgbImage::new(4, 4).save(&source).unwrap();
        let renderer = Renderer;
        let image = renderer.render(&source, 256).unwrap();
        assert_eq!(image.width(), 4);
        assert_eq!(image.height(), 4);
        let small = renderer.render(&source, 2).unwrap();
        assert_eq!((small.width(), small.height()), (2, 2));
    }
}

pub(crate) fn exiv2() -> Exiv2 {
    // A packaged build carries exiv2 beside the executable (or in `bin/`), so
    // the folder runs without the MSYS2 tree; a development build falls back to
    // it as before.
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_owned))
        .and_then(|dir| {
            [dir.join(EXIV2), dir.join("bin").join(EXIV2)]
                .into_iter()
                .find(|path| path.is_file())
        });
    Exiv2::new(
        std::env::var_os("LX_EXIV2")
            .map(PathBuf::from)
            .or(beside)
            .unwrap_or_else(|| PathBuf::from(r"C:\msys64\ucrt64\bin\exiv2.exe")),
    )
}

/// Exiv2's executable name on this platform.
pub(crate) const EXIV2: &str = if cfg!(windows) { "exiv2.exe" } else { "exiv2" };

pub(super) struct LibraryController {
    pub model: LibraryModel,
    images: HashMap<PhotoId, Image>,
    thumbnail_paths: HashMap<PhotoId, (PathBuf, Arc<Vec<u8>>)>,
    viewport: Option<crate::library_viewport::Viewport>,
    generation: i32,
    viewport_size: [u32; 2],
    viewport_failed: bool,
    motion_pending: Option<std::time::Instant>,
    attempted: std::collections::HashSet<PhotoId>,
    visible: Vec<PhotoId>,
    filmstrip: Vec<PhotoId>,
    filmstrip_visible: Vec<PhotoId>,
    cache: ThumbnailCache,
    edit_epochs: HashMap<PhotoId, u64>,
    edits_changed: bool,
    catalogue_changed: bool,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    busy: bool,
    batch_cancel: Option<Arc<AtomicBool>>,
    request_pending: bool,
    cancel: Option<Arc<AtomicBool>>,
    summary_revision: Option<u64>,
    removal_plan: Option<(lx_library::RemovalPlan, lx_library::RemovalMode)>,
    removal_confirmed: Option<bool>,
    removal_undo: Vec<lx_library::RemovalUndo>,
    filter_edit_pending: Option<std::time::Instant>,
    tiles: Rc<VecModel<LibraryTile>>,
    tiles_bound: bool,
    last_tile_click: Option<(i32, std::time::Instant)>,
}

impl LibraryController {
    #[cfg(feature = "map-workspace")]
    pub(super) fn map_thumbnail(&self, id: PhotoId) -> Option<Image> {
        self.images.get(&id).cloned()
    }

    fn new(catalogue: Catalogue) -> lx_library::Result<Self> {
        let cache = ThumbnailCache::new(&catalogue, exiv2(), Arc::new(Renderer));
        let (tx, rx) = mpsc::channel();
        Ok(Self {
            model: LibraryModel::new(catalogue)?,
            images: HashMap::new(),
            thumbnail_paths: HashMap::new(),
            viewport: None,
            generation: 0,
            viewport_size: [0; 2],
            viewport_failed: false,
            motion_pending: None,
            attempted: Default::default(),
            visible: Vec::new(),
            filmstrip: Vec::new(),
            filmstrip_visible: Vec::new(),
            cache,
            edit_epochs: HashMap::new(),
            edits_changed: false,
            catalogue_changed: false,
            tx,
            rx,
            busy: false,
            batch_cancel: None,
            request_pending: false,
            cancel: None,
            summary_revision: None,
            removal_plan: None,
            removal_confirmed: None,
            removal_undo: Vec::new(),
            filter_edit_pending: None,
            tiles: Rc::new(VecModel::default()),
            tiles_bound: false,
            last_tile_click: None,
        })
    }
    fn thumbnail_is_current(&self, id: PhotoId, epoch: u64, hash: blake3::Hash) -> bool {
        self.edit_epochs.get(&id).copied().unwrap_or(0) == epoch
            && self.model.photos.get(&id).is_some_and(|photo| photo.file.hash == hash)
    }

    fn refresh_saved_edits(&mut self, ui: &MainWindow) -> bool {
        let reload = std::mem::take(&mut self.catalogue_changed);
        let refresh = std::mem::take(&mut self.edits_changed);
        let result = if reload {
            self.model.reload()
        } else if refresh {
            self.model.refresh()
        } else {
            return false;
        };
        if let Err(error) = result {
            ui.global::<LibraryState>().set_message(error.to_string().into());
        }
        true
    }
    fn request_visible(&mut self) {
        if self.busy
            || !self.request_pending
            || self.cancel.is_some()
            || self.removal_confirmed.is_some()
        {
            return;
        }
        self.request_pending = false;
        let mut ids = if self.model.active {
            self.visible.clone()
        } else {
            self.filmstrip_visible.clone()
        };
        if self.model.active {
            if let Some(id) = self.model.culler.selected {
                ids.insert(0, id);
            }
        }
        let mut requests = Vec::new();
        let mut requested = Vec::new();
        for id in ids {
            if self.attempted.insert(id) {
                if let Some(photo) = self.model.photos.get(&id) {
                    requested.push(id);
                    let epoch = self.edit_epochs.get(&id).copied().unwrap_or(0);
                    requests.push((id, epoch, ThumbnailRequest {
                        file: photo.file.clone(),
                        size: ThumbnailSize::Grid,
                    }));
                }
            }
        }
        if requests.is_empty() {
            return;
        }
        self.busy = true;
        let cancel = Arc::new(AtomicBool::new(false));
        self.batch_cancel = Some(cancel.clone());
        let cache = self.cache.clone();
        let tx = self.tx.clone();
        let store = self.model.catalogue.store().to_owned();
        std::thread::spawn(move || {
            let catalogue = Catalogue::open(&store).ok();
            let stop = || cancel.load(Ordering::Relaxed);
            let show = |requests: Vec<(PhotoId, u64, ThumbnailRequest)>| {
                let mut visible = Vec::new();
                let mut targets: HashMap<PathBuf, Vec<_>> = HashMap::new();
                for (id, epoch, request) in requests {
                    let ids = targets.entry(cache.path_for(&request)).or_default();
                    if ids.is_empty() {
                        visible.push(request);
                    }
                    ids.push((id, epoch));
                }
                let visible = visible.into_iter().take_while(|_| !stop());
                let workers = thumbnail_workers();
                cache.visible_first(visible, [], workers, 2 * workers, |result| {
                    if let Ok(thumbnail) = result {
                        if let Some(catalogue) = &catalogue {
                            let _ = catalogue.save_signature(&thumbnail);
                        }
                        let pixels = crate::library_viewport::decode_thumbnail(&thumbnail.path);
                        let ids = targets.remove(&thumbnail.path).unwrap_or_default();
                        let _ = tx.send(Event::Thumbnail(thumbnail, pixels, ids));
                    }
                });
            };
            // An edited tile is a RAW render, so the quick tiles come first.
            let (edited, plain): (Vec<_>, Vec<_>) = requests.into_iter().partition(|(id, ..)| {
                catalogue.as_ref().is_some_and(|cat| cat.is_edited(*id).unwrap_or(false))
            });
            show(plain);
            let mut unrendered = Vec::new();
            for (id, epoch, request) in edited.into_iter().take_while(|_| !stop()) {
                match catalogue.as_ref().map_or(Ok(None), |cat| edited_thumbnail(cat, id, epoch, &request, &cancel)) {
                    Ok(Some(event)) => { let _ = tx.send(event); }
                    Ok(None) => unrendered.push((id, epoch, request)),
                    Err(error) if !stop() => {
                        let _ = tx.send(Event::PreviewFailed(format!("{}: {error}", request.file.path.display())));
                    }
                    Err(_) => break,
                }
            }
            show(unrendered);
            let _ = tx.send(Event::ThumbnailsDone {
                ids: requested,
                cancelled: cancel.load(Ordering::Relaxed),
            });
        });
    }
    fn cancel_batch(&self) {
        if let Some(cancel) = &self.batch_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }
    fn filmstrip_window(&mut self, first: usize, count: usize) {
        let visible: Vec<_> = self
            .filmstrip
            .iter()
            .skip(first)
            .take(count)
            .copied()
            .collect();
        if visible != self.filmstrip_visible {
            self.cancel_batch();
            self.filmstrip_visible = visible;
        }
        self.request_pending = true;
        self.request_visible();
    }
    fn import(&mut self, path: PathBuf) {
        if self.cancel.is_some() {
            return;
        }
        self.cancel_batch();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        let store = self.model.catalogue.store().to_owned();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = (|| -> lx_library::Result<String> {
                let mut catalogue = Catalogue::open(store)?;
                let report = catalogue.scan(&path, &exiv2(), |count, _| {
                    let _ = tx.send(Event::Progress(count));
                    !cancel.load(Ordering::Relaxed)
                })?;
                Ok(if report.cancelled {
                    "Import cancelled".into()
                } else {
                    let mut text = format!("Imported {} · {} unchanged", report.added, report.unchanged);
                    if let Some(issue) = report.issues.first() {
                        text.push_str(&format!(" · {} issues · {issue}", report.issues.len()));
                    }
                    text
                })
            })();
            let _ = tx.send(Event::Imported(result.map_err(|e| e.to_string())));
        });
    }
    fn filter_options(&self, ui: &MainWindow) -> lx_library::Result<()> {
        use lx_library::{Chip, Comparison, Facet};
        let state = ui.global::<LibraryState>();
        let facets = [
            Facet::Rating,
            Facet::Flag,
            Facet::Label,
            Facet::Camera,
            Facet::Lens,
            Facet::Date,
            Facet::Iso,
            Facet::Aperture,
            Facet::Shutter,
            Facet::Focal,
            Facet::Kind,
            Facet::Edited,
            Facet::Keyword,
            Facet::Folder,
        ];
        let facet = facets
            .get(state.get_facet() as usize)
            .copied()
            .unwrap_or(Facet::Rating);
        let base = self.model.base_chips()?;
        let counts = self
            .model
            .index
            .counts_with_base(&self.model.chips, &base)?;
        let mut values = counts.get(&facet).cloned().unwrap_or_default();
        let fixed: &[&str] = match facet {
            Facet::Rating => &["0", "1", "2", "3", "4", "5"],
            Facet::Flag => &["none", "pick", "reject"],
            Facet::Label => &["none", "red", "yellow", "green", "blue", "purple"],
            Facet::Kind => &["raw", "jpeg", "tiff"],
            Facet::Edited => &["yes", "no"],
            _ => &[],
        };
        for value in fixed {
            values.entry((*value).into()).or_insert(0);
        }
        let max_count = values.values().copied().max().unwrap_or(1).max(1);
        let options: Vec<_> = values
            .into_iter()
            .map(|(value, count)| {
                let chip = Chip {
                    facet,
                    comparison: Comparison::Equal,
                    value: value.clone(),
                    negated: false,
                };
                let selected = self.model.chips.iter().find(|c| {
                    c.facet == facet && c.comparison == Comparison::Equal && c.value == value
                });
                FilterChoice {
                    term: chip.term().into(),
                    label: value.into(),
                    count: count as i32,
                    density: count as f32 / max_count as f32,
                    selected: selected.is_some(),
                    negated: selected.is_some_and(|c| c.negated),
                }
            })
            .collect();
        state.set_facet_options(ModelRc::new(VecModel::from(options)));
        let choices: Vec<_> = self
            .model
            .chips
            .iter()
            .map(|chip| {
                let mut positive = chip.clone();
                positive.negated = false;
                let mut chips: Vec<_> = self
                    .model
                    .chips
                    .iter()
                    .filter(|c| c.facet != chip.facet)
                    .cloned()
                    .collect();
                chips.push(chip.clone());
                let count = self
                    .model
                    .index
                    .count(&chips, &base)
                    .unwrap_or(self.model.order.len());
                FilterChoice {
                    term: positive.term().into(),
                    label: if positive.facet == Facet::Location { "Location".into() } else { positive.term().into() },
                    count: count as i32,
                    density: 0.,
                    selected: true,
                    negated: chip.negated,
                }
            })
            .collect();
        state.set_filter_chips(ModelRc::new(VecModel::from(choices)));
        state.set_shown_count(
            format!(
                "{} / {} shown",
                self.model.order.len(),
                self.model.photos.len()
            )
            .into(),
        );
        state.set_sort(match self.model.sort {
            lx_library::Sort::Capture => 0,
            lx_library::Sort::Newest => 1,
            lx_library::Sort::Path => 2,
            lx_library::Sort::Rating => 3,
        });
        let mut funnel = Vec::new();
        for term in [
            "",
            "rating:0 flag:none",
            "flag:pick",
            "rating>=3",
            "flag:reject",
        ] {
            funnel.push(
                self.model
                    .index
                    .count(&self.model.chips, &Chip::parse(term)?)? as i32,
            );
        }
        state.set_funnel_counts(ModelRc::new(VecModel::from(funnel)));
        Ok(())
    }
    fn filter_presets(&self, ui: &MainWindow) -> lx_library::Result<()> {
        let state = ui.global::<LibraryState>();
        state.set_saved_filters(ModelRc::new(VecModel::from(
            self.model
                .catalogue
                .saved_filters()?
                .into_iter()
                .map(|(name, _)| name.into())
                .collect::<Vec<slint::SharedString>>(),
        )));
        state.set_recent_filters(ModelRc::new(VecModel::from(
            self.model
                .catalogue
                .recent_filters()?
                .into_iter()
                .map(|f| {
                    format!(
                        "{} | {}",
                        ["All", "Unreviewed", "Picked", "3+", "Rejected"][f.decision as usize],
                        f.query
                    )
                    .into()
                })
                .collect::<Vec<slint::SharedString>>(),
        )));
        Ok(())
    }
    fn finish_removal(&mut self, ui: &MainWindow) {
        if self.busy {
            return;
        }
        let Some(include_related) = self.removal_confirmed.take() else {
            return;
        };
        let state = ui.global::<LibraryState>();
        if let Some((plan, mode)) = self.removal_plan.take() {
            match self
                .model
                .catalogue
                .execute_removal(&plan, mode, include_related)
            {
                Ok(undo) => {
                    if let Some(undo) = undo {
                        self.removal_undo.push(undo);
                    }
                    state.set_message("Removal completed.".into());
                }
                Err(e) => state.set_message(e.to_string().into()),
            }
            self.model.selection.clear();
            if let Err(e) = self.model.reload() {
                state.set_message(e.to_string().into());
            }
            self.images.clear();
            self.thumbnail_paths.clear();
            self.attempted.clear();
            self.show(ui, true);
        }
        state.set_delete_open(false);
        ui.invoke_focus_keys();
    }
    fn describe_removal(&self, ui: &MainWindow) {
        let Some((plan, mode)) = &self.removal_plan else {
            return;
        };
        let state = ui.global::<LibraryState>();
        let include = state.get_include_related();
        let count = plan.photos(include).count();
        state.set_delete_summary(
            format!(
                "{count} photos - {:.2} MiB",
                plan.total_size(include) as f64 / 1_048_576.
            )
            .into(),
        );
        state.set_delete_folders(if *mode == lx_library::RemovalMode::Library {
            "Original files will stay on disk.".into()
        } else {
            plan.folders(include)
                .iter()
                .map(|p| p.to_string_lossy().trim_start_matches(r"\\?\").to_owned())
                .collect::<Vec<_>>()
                .join("\n")
                .into()
        });
        state.set_delete_related(
            plan.related
                .iter()
                .map(|p| {
                    p.file
                        .path
                        .to_string_lossy()
                        .trim_start_matches(r"\\?\")
                        .to_owned()
                })
                .collect::<Vec<_>>()
                .join("\n")
                .into(),
        );
        state.set_related_count(plan.related.len() as i32);
    }
    pub(super) fn show(&mut self, ui: &MainWindow, request: bool) {
        let started = self
            .motion_pending
            .take()
            .unwrap_or_else(std::time::Instant::now);
        let state = ui.global::<LibraryState>();
        let tiles = self.model.tiles();
        let visible = tiles.iter().map(|tile| tile.id).collect::<Vec<_>>();
        if request && visible != self.visible {
            self.cancel_batch();
        }
        self.visible = visible;
        let selected = self.model.culler.selected;
        // Retain only the current viewport's decoded images.
        self.thumbnail_paths
            .retain(|id, _| self.visible.contains(id) || Some(*id) == selected);
        self.images
            .retain(|id, _| self.visible.contains(id) || Some(*id) == selected);
        self.attempted
            .retain(|id| self.visible.contains(id) || Some(*id) == selected);
        let mut previous_session = None;
        let mut tributaries = Vec::<LibraryTributary>::new();
        let items = tiles
            .iter()
            .enumerate()
            .map(|(index, tile)| {
                let photo = &self.model.photos[&tile.id];
                if self.model.view == View::River && self.model.expanded.is_none() {
                    if previous_session != photo.session || tributaries.is_empty() {
                        tributaries.push(LibraryTributary {
                            start: tile.x,
                            end: tile.x,
                            bank: 0.56 + photo.session.unwrap_or(0).rem_euclid(2) as f32 * 0.15,
                        });
                    } else if let Some(tributary) = tributaries.last_mut() {
                        tributary.end = tile.x;
                    }
                }
                let group = if previous_session != photo.session {
                    previous_session = photo.session;
                    photo
                        .day
                        .and_then(|day| chrono::DateTime::from_timestamp(day * 86_400, 0))
                        .map(|date| date.format("%d %b %Y").to_string())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                LibraryTile {
                    index: index as i32,
                    x: tile.x,
                    y: tile.y,
                    count: tile.count as i32,
                    stacked: tile.stack,
                    title: title(photo),
                    status: short_decision(photo),
                    detail: decision(photo),
                    group: group.into(),
                    selected: self.model.selection.contains(tile.id)
                        || (self.model.selection.ids().is_empty() && selected == Some(tile.id)),
                    rejected: photo.decision.flag == Flag::Reject,
                    image: self.images.get(&tile.id).cloned().unwrap_or_default(),
                    tint: tint(photo),
                }
            })
            .collect::<Vec<_>>();
        self.submit_viewport(ui, &items, started);
        // Keep one tile model so a selection click updates rows in place.
        // Replacing the model recreates each tile TouchArea and drops the
        // second click of a double-click.
        if self.tiles.row_count() == items.len() {
            for (index, item) in items.into_iter().enumerate() {
                self.tiles.set_row_data(index, item);
            }
        } else {
            self.tiles.set_vec(items);
        }
        if !self.tiles_bound {
            state.set_tiles(ModelRc::from(self.tiles.clone()));
            self.tiles_bound = true;
        }
        state.set_tributaries(ModelRc::new(VecModel::from(tributaries)));
        state.set_view(match self.model.view {
            View::River => 0,
            View::Colour => 1,
            View::Lanes => 2,
            View::Grid => 3,
        });
        state.set_filter(self.model.filter as i32);
        state.set_can_undo(self.model.culler.can_undo());
        state.set_can_redo(self.model.culler.can_redo());
        state.set_can_undo_removal(!self.removal_undo.is_empty());
        state.set_selection_count(
            self.model
                .selection
                .ids()
                .len()
                .max(usize::from(selected.is_some())) as i32,
        );
        let len = self.model.order.len();
        state.set_position(self.model.centre as f32 / len.saturating_sub(1).max(1) as f32);
        state.set_extent((self.model.zoom as f32 / len.max(1) as f32).min(1.));
        if self.summary_revision != Some(self.model.summary_revision) {
            self.summary_revision = Some(self.model.summary_revision);
            if let Err(e) = self.filter_options(ui).and_then(|_| {
                if self.filter_edit_pending.is_none() {
                    self.filter_presets(ui)
                } else {
                    Ok(())
                }
            }) {
                state.set_message(e.to_string().into());
            }
            let total = |query: &str| -> usize {
                lx_library::Chip::parse(query)
                    .and_then(|chips| self.model.index.count(&chips, &[]))
                    .unwrap_or_default()
            };
            let reviewed = self
                .model
                .photos
                .len()
                .saturating_sub(total("rating:0 flag:none"));
            let picks = total("flag:pick") + total("rating>=3") - total("flag:pick rating>=3");
            let rejects = total("flag:reject");
            state.set_progress(
                format!(
                    "{reviewed} / {} reviewed  ·  {picks} keepers  ·  {rejects} rejected",
                    self.model.photos.len()
                )
                .into(),
            );
            state.set_timeline(ModelRc::new(VecModel::from(
                self.model
                    .order
                    .iter()
                    .step_by(len.div_ceil(256).max(1))
                    .map(|id| tint(&self.model.photos[id]))
                    .collect::<Vec<_>>(),
            )));
            state.set_colour_pending(
                self.model
                    .base_chips()
                    .and_then(|base| {
                        self.model
                            .index
                            .pending_colour_count(&self.model.chips, &base)
                    })
                    .unwrap_or_default() as i32,
            );
        }
        self.inspect(ui, selected);
        state.set_expanded(self.model.expanded.is_some());
        state.set_deck_count(self.model.filtered_deck_count() as i32);
        self.request_pending |= request;
        self.request_visible();
    }
    fn note_tile_click(&mut self, index: i32) -> bool {
        let now = std::time::Instant::now();
        let doubled = self.last_tile_click.is_some_and(|(previous, at)| {
            previous == index && now.duration_since(at) <= std::time::Duration::from_millis(500)
        });
        self.last_tile_click = if doubled { None } else { Some((index, now)) };
        doubled
    }
    fn submit_viewport(
        &mut self,
        ui: &MainWindow,
        items: &[LibraryTile],
        started: std::time::Instant,
    ) {
        use crate::library_viewport::{Card, Scene, Viewport};
        if self.viewport_failed {
            return;
        }
        let state = ui.global::<LibraryState>();
        let size = ui.window().size();
        let w = if state.get_stage_width() > 0. {
            state.get_stage_width()
        } else {
            (size.width as f32 - 358.).max(1.)
        };
        let h = if state.get_stage_height() > 0. {
            state.get_stage_height()
        } else {
            (size.height as f32 - 216.).max(100.)
        };
        let size = [w.round() as u32, h.round() as u32];
        if size[0] > 4096 || size[1] > 2160 {
            return;
        }
        self.viewport_size = size;
        let n = items.len().max(1) as f32;
        let expanded = self.model.expanded.is_some();
        let cw = match self.model.view {
            View::Grid => 220f32.min((w / 6. - 14.).min(((h - 90.) / 5. - 28.) / 0.67)),
            View::Colour => 100f32.min(w / 13.),
            _ if expanded => 320f32.min(w / n - 24.),
            _ => 48f32.max(142f32.min((w - 80.) / n * 0.9)),
        }
        .max(4.);
        let cards = items
            .iter()
            .map(|tile| {
                let x = if expanded {
                    tile.x * w - cw / 2.
                } else {
                    (tile.x * w).min(w - cw)
                };
                let y = tile.y * (h - 90.);
                let tint = [
                    tile.tint.red() as f32 / 255.,
                    tile.tint.green() as f32 / 255.,
                    tile.tint.blue() as f32 / 255.,
                    1.,
                ];
                Card {
                    rect: [x, y, cw, cw * 0.67],
                    tint,
                    thumbnail: self
                        .visible
                        .get(tile.index as usize)
                        .and_then(|id| self.thumbnail_paths.get(id))
                        .cloned(),
                    count: tile.count.max(1) as usize,
                    stacked: tile.stacked,
                    selected: tile.selected,
                    rejected: tile.rejected,
                }
            })
            .collect();
        self.generation = self.generation.wrapping_add(1);
        state.set_requested_generation(self.generation);
        self.viewport
            .get_or_insert_with(Viewport::new)
            .submit(Scene {
                size,
                cards,
                river: self.model.view == View::River && !expanded,
                generation: self.generation,
                started,
            });
    }
    fn pump_viewport(&mut self, ui: &MainWindow) -> bool {
        use crate::library_viewport::Pixels;
        let Some(viewport) = &self.viewport else {
            return false;
        };
        let state = ui.global::<LibraryState>();
        let mut changed = false;
        loop {
            let result = match viewport.results.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    if !self.viewport_failed {
                        eprintln!("Library viewport worker stopped");
                        state.set_message("Library viewport worker stopped".into());
                        self.viewport_failed = true;
                    }
                    break;
                }
            };
            match result {
                Ok(frame) => {
                    if !self.model.active || frame.generation != self.generation {
                        continue;
                    }
                    let image = match frame.pixels {
                        Pixels::Texture(texture) => {
                            Image::try_from(texture).map_err(|e| format!("{e:?}"))
                        }
                        Pixels::Rgba(bytes, [w, h]) => Ok(Image::from_rgba8(
                            slint::SharedPixelBuffer::clone_from_slice(&bytes, w, h),
                        )),
                    };
                    match image {
                        Ok(image) => {
                            state.set_stage_image(image);
                            state.set_stage_generation(frame.generation);
                            if let Some(ms) = frame.gpu_ms {
                                eprintln!(
                                    "Library GPU frame {ms:.3} ms, render + readback copy {:?} ms, {} cards / {} quads at {}x{}, input to texture {:?}",
                                    frame.gpu_readback_ms,
                                    frame.cards,
                                    frame.instances,
                                    frame.size[0],
                                    frame.size[1],
                                    frame.elapsed
                                );
                            }
                            changed = true;
                        }
                        Err(error) => {
                            state.set_message(error.into());
                            self.viewport_failed = true;
                        }
                    }
                }
                Err(error) => {
                    eprintln!("Library GPU fault: {error}");
                    state.set_message(error.into());
                    self.viewport_failed = true;
                }
            }
        }
        if self.viewport_failed {
            self.viewport = None;
        }
        changed
    }
    fn inspect(&self, ui: &MainWindow, id: Option<PhotoId>) {
        let state = ui.global::<LibraryState>();
        if let Some(photo) = id.and_then(|id| self.model.photos.get(&id)) {
            state.set_title(title(photo));
            state.set_decision(decision(photo));
            let metadata = &photo.file.metadata;
            let capture = metadata
                .capture_us
                .and_then(chrono::DateTime::from_timestamp_micros)
                .map(|date| date.format("%d %b %Y · %H:%M:%S").to_string())
                .unwrap_or_else(|| "Unknown capture time".into());
            let deck = photo
                .burst
                .map(|id| self.model.deck_members(id))
                .unwrap_or_default();
            let burst = if deck.len() > 1 {
                format!(
                    "Frame {} of {}{}",
                    deck.iter().position(|id| *id == photo.id).unwrap_or(0) + 1,
                    deck.len(),
                    if photo.bracket {
                        " · bracket"
                    } else {
                        " · burst"
                    }
                )
            } else {
                "Single frame".into()
            };
            state.set_metadata(
                format!(
                    "{capture}\n{burst}\n{} · {} × {}",
                    metadata.camera, metadata.width, metadata.height
                )
                .into(),
            );
            state.set_colour(
                photo
                    .colour
                    .map(|[l, a, b]| format!("OKLab  L {l:.2}  a {a:.3}  b {b:.3}"))
                    .unwrap_or_else(|| "Colour pending".into())
                    .into(),
            );
            state.set_preview(self.images.get(&photo.id).cloned().unwrap_or_default());
        } else {
            state.set_title("No photo selected".into());
            state.set_metadata("".into());
            state.set_decision("".into());
            state.set_colour("".into());
            state.set_preview(Image::default());
        }
    }
}

impl Drop for LibraryController {
    fn drop(&mut self) {
        self.cancel_batch();
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

fn title(photo: &lx_library::Photo) -> SharedString {
    photo
        .file
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .as_ref()
        .into()
}
fn decision(photo: &lx_library::Photo) -> SharedString {
    let d = &photo.decision;
    let flag = match d.flag {
        Flag::None => "Unflagged",
        Flag::Pick => "✓ Pick",
        Flag::Reject => "× Reject",
    };
    format!(
        "{}  {}  {}",
        "★".repeat(d.rating as usize) + &"☆".repeat(5usize.saturating_sub(d.rating as usize)),
        flag,
        d.label.as_deref().unwrap_or("")
    )
    .into()
}
fn short_decision(photo: &lx_library::Photo) -> SharedString {
    let d = &photo.decision;
    let flag = match d.flag {
        Flag::None => "—",
        Flag::Pick => "✓ Pick",
        Flag::Reject => "× Reject",
    };
    format!(
        "{}★ · {} {}",
        d.rating,
        flag,
        d.label.as_deref().unwrap_or("")
    )
    .into()
}
fn tint(photo: &lx_library::Photo) -> Color {
    if let Some([l, a, b]) = photo.colour {
        let rgb = lx_chroma::colour::xyz_to_linear_srgb(lx_chroma::colour::oklab_to_xyz([l, a, b]));
        let [r, g, b] = rgb.map(|v| (lx_chroma::colour::srgb_encode(v.clamp(0., 1.)) * 255.) as u8);
        Color::from_rgb_u8(r, g, b)
    } else {
        Color::from_rgb_u8(46, 50, 56)
    }
}

impl Controller {
    pub(super) fn library_settings_selection(&self) -> (Option<PathBuf>, Vec<PathBuf>) {
        let library = self.library.borrow();
        let Some(lib) = library.as_ref() else { return (None, Vec::new()); };
        let current = lib.model.selected().map(|photo| photo.file.path.clone());
        let mut targets: Vec<_> = lib.model.order.iter().filter(|id| lib.model.selection.contains(**id))
            .filter_map(|id| lib.model.photos.get(id).map(|photo| photo.file.path.clone())).collect();
        if let Some(path) = &current {
            if targets.is_empty() { targets.push(path.clone()); }
        }
        (current, targets)
    }

    pub(super) fn refresh_after_import(&self, ui: &MainWindow, snapshot: crate::library::LibrarySnapshot) {
        if let Some(library) = self.library.borrow_mut().as_mut() {
            if let Err(error) = library.model.apply_snapshot(snapshot) {
                ui.global::<LibraryState>().set_message(error.to_string().into());
                return;
            }
            library.attempted.clear();
            library.images.clear();
            library.thumbnail_paths.clear();
            library.show(ui, true);
        }
    }

    pub fn install_library(&self, catalogue: Catalogue) -> lx_library::Result<()> {
        #[cfg(feature = "map-workspace")]
        { self.map.borrow_mut().index_revision = None; }
        let store = catalogue.store().to_owned();
        *self.library.borrow_mut() =
            Some(LibraryController::new(catalogue)?);
        *self.library_store.borrow_mut() = Some(store);
        if let Some(ui) = self.ui.upgrade() {
            if let Some(lib) = self.library.borrow().as_ref() {
                ui.global::<LibraryState>()
                    .set_search_text(lib.model.query_text().into());
                if let Some(message) = lib.model.catalogue.read_only_message() {
                    ui.global::<LibraryState>().set_message(message.into());
                }
            }
        }
        Ok(())
    }
    pub(super) fn ensure_library(&self) -> lx_library::Result<()> {
        if self.library.borrow().is_none() {
            let store = self.library_store.borrow().clone();
            let catalogue = match store {
                Some(path) => Catalogue::open(path)?,
                None => Catalogue::open_default()?,
            };
            self.install_library(catalogue)?;
        }
        Ok(())
    }
    pub(super) fn toggle_library(&self) {
        self.close_profile_picker(true);
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        if ui.get_library_mode() {
            ui.set_library_mode(false);
            if let Some(lib) = self.library.borrow_mut().as_mut() {
                lib.model.active = false;
                lib.cancel_batch();
                lib.request_pending = true;
                lib.request_visible();
            }
        } else {
            if let Err(error) = self.ensure_library() {
                ui.global::<LibraryState>().set_message(error.to_string().into());
            }
            ui.set_library_mode(true);
            if let Some(lib) = self.library.borrow_mut().as_mut() {
                lib.model.active = true;
                lib.refresh_saved_edits(&ui);
                lib.cancel_batch();
                lib.show(&ui, true);
            }
        }
        ui.invoke_focus_keys();
    }

    pub(super) fn library_edit_saved(&self, store: &Path, id: PhotoId, edited: bool) {
        if let Some(lib) = self.library.borrow_mut().as_mut() {
            if lib.model.catalogue.store() != store {
                return;
            }
            if lib.model.photos.contains_key(&id) {
                lib.model.index.update_edited(id, edited);
                lib.edits_changed = true;
                *lib.edit_epochs.entry(id).or_default() += 1;
                lib.attempted.remove(&id);
                lib.images.remove(&id);
                lib.thumbnail_paths.remove(&id);
                lib.request_pending |= lib.model.active || lib.filmstrip_visible.contains(&id);
            } else {
                lib.catalogue_changed = true;
            }
        }
    }

    pub(super) fn library_export_added(&self) {
        if let Some(lib) = self.library.borrow_mut().as_mut() { lib.catalogue_changed = true; }
    }
    pub(super) fn wire_library(self: &Rc<Self>, ui: &MainWindow) {
        let state = ui.global::<LibraryState>();
        state.set_motion(ui.get_reduce_motion());
        let c = self.clone();
        ui.on_toggle_library(move || c.toggle_library());
        let c = self.clone();
        state.on_develop(move || c.open_selected_photo());
        let c = self.clone();
        state.on_key(move |key| {
            c.library_action(|lib| {
                lib.model.key(key.as_str())?;
                if key.starts_with("alt:") {
                    if let Some(ui) = c.ui.upgrade() {
                        ui.global::<LibraryState>()
                            .set_search_text(lib.model.query_text().into());
                    }
                }
                Ok(())
            })
        });
        let c = self.clone();
        state.on_request_delete(move |mode| {
            let mut binding = c.library.borrow_mut();
            let (Some(ui), Some(lib)) = (c.ui.upgrade(), binding.as_mut()) else {
                return;
            };
            if lib.cancel.is_some() {
                return;
            }
            let state = ui.global::<LibraryState>();
            let mut ids: Vec<_> = lib.model.selection.ids().iter().copied().collect();
            if ids.is_empty() {
                ids.extend(lib.model.culler.selected);
            }
            if ids.is_empty() {
                return;
            }
            let mode = match mode {
                1 => lx_library::RemovalMode::Recycle,
                2 => lx_library::RemovalMode::Permanent,
                _ => lx_library::RemovalMode::Library,
            };
            match lib.model.catalogue.removal_plan(ids) {
                Ok(plan) => {
                    lib.removal_plan = Some((plan, mode));
                    state.set_delete_mode(if mode == lx_library::RemovalMode::Permanent {
                        2
                    } else if mode == lx_library::RemovalMode::Recycle {
                        1
                    } else {
                        0
                    });
                    state.set_include_related(false);
                    state.set_permanent_ack(false);
                    lib.describe_removal(&ui);
                    state.set_delete_open(true);
                }
                Err(e) => state.set_message(e.to_string().into()),
            }
        });
        let c = self.clone();
        state.on_delete_include(move || {
            if let (Some(ui), Some(lib)) = (c.ui.upgrade(), c.library.borrow().as_ref()) {
                lib.describe_removal(&ui);
            }
        });
        let c = self.clone();
        state.on_delete_cancel(move || {
            if let (Some(ui), Some(lib)) = (c.ui.upgrade(), c.library.borrow_mut().as_mut()) {
                lib.removal_plan = None;
                lib.removal_confirmed = None;
                ui.global::<LibraryState>().set_delete_open(false);
                ui.invoke_focus_keys();
            }
        });
        let c = self.clone();
        state.on_delete_confirm(move || {
            if let (Some(ui), Some(lib)) = (c.ui.upgrade(), c.library.borrow_mut().as_mut()) {
                let state = ui.global::<LibraryState>();
                if state.get_delete_mode() == 2 && !state.get_permanent_ack() {
                    return;
                }
                lib.cancel_batch();
                lib.removal_confirmed = Some(state.get_include_related());
                if c.edit_storage.borrow().is_idle() {
                    lib.finish_removal(&ui);
                }
            }
        });
        let c = self.clone();
        state.on_undo_removal(move || {
            c.library_action(|lib| {
                if let Some(undo) = lib.removal_undo.last() {
                    lib.model.catalogue.undo_removal(undo)?;
                    lib.removal_undo.pop();
                    lib.model.reload()?;
                }
                Ok(())
            });
        });
        let c = self.clone();
        state.on_filter_by(move |filter| {
            c.library_action(|lib| lib.model.set_filter(filter as usize))
        });
        let c = self.clone();
        state.on_search(move |text| {
            c.library_action(|lib| {
                lib.model.search(text.as_str())?;
                lib.filter_edit_pending = None;
                if let Some(ui) = c.ui.upgrade() {
                    ui.global::<LibraryState>().set_message("".into());
                    ui.global::<LibraryState>()
                        .set_search_text(lib.model.query_text().into());
                }
                Ok(())
            })
        });
        let c = self.clone();
        state.on_search_edited(move |text| {
            if let (Some(ui), Some(lib)) = (c.ui.upgrade(), c.library.borrow_mut().as_mut()) {
                if lib.cancel.is_some() {
                    return;
                }
                match lib.model.preview_search(text.as_str()) {
                    Ok(()) => {
                        lib.filter_edit_pending = Some(std::time::Instant::now());
                        ui.global::<LibraryState>().set_message("".into());
                        lib.show(&ui, true);
                    }
                    Err(e) => ui
                        .global::<LibraryState>()
                        .set_message(e.to_string().into()),
                }
            }
        });
        let c = self.clone();
        state.on_filter_facet(move |_| {
            if let (Some(ui), Some(lib)) = (c.ui.upgrade(), c.library.borrow().as_ref()) {
                if let Err(e) = lib.filter_options(&ui) {
                    ui.global::<LibraryState>()
                        .set_message(e.to_string().into());
                }
            }
        });
        let c = self.clone();
        state.on_find_facet(move |term| {
            if let (Some(ui), Some(lib)) = (c.ui.upgrade(), c.library.borrow().as_ref()) {
                let term = term.to_ascii_lowercase();
                let names = [
                    "rating",
                    "flag",
                    "label",
                    "camera",
                    "lens",
                    "date",
                    "iso",
                    "aperture",
                    "shutter",
                    "focal length",
                    "file kind",
                    "edited",
                    "keyword",
                    "folder",
                ];
                if let Some(i) = names.iter().position(|name| name.starts_with(&term)) {
                    ui.global::<LibraryState>().set_facet(i as i32);
                    let _ = lib.filter_options(&ui);
                }
            }
        });
        let c = self.clone();
        state.on_date_range(move |a, b| {
            c.library_action(|lib| {
                lib.model.date_range(a, b)?;
                if let Some(ui) = c.ui.upgrade() {
                    ui.global::<LibraryState>()
                        .set_search_text(lib.model.query_text().into());
                }
                Ok(())
            })
        });
        let c = self.clone();
        state.on_toggle_chip(move |term, negated| {
            c.library_action(|lib| {
                lib.model.toggle_chip(term.as_str(), negated)?;
                if let Some(ui) = c.ui.upgrade() {
                    ui.global::<LibraryState>()
                        .set_search_text(lib.model.query_text().into());
                }
                Ok(())
            })
        });
        let c = self.clone();
        state.on_sort_by(move |sort| c.library_action(|lib| lib.model.sort_by(sort)));
        let c = self.clone();
        state.on_save_filter(move |name| {
            c.library_action(|lib| {
                lib.model
                    .catalogue
                    .save_filter(name.as_str(), &lib.model.snapshot_filter())?;
                if let Some(ui) = c.ui.upgrade() {
                    lib.filter_presets(&ui)?;
                }
                Ok(())
            })
        });
        let c = self.clone();
        state.on_open_filter(move |index, recent| {
            c.library_action(|lib| {
                let filter = if recent {
                    lib.model
                        .catalogue
                        .recent_filters()?
                        .get(index as usize)
                        .cloned()
                } else {
                    lib.model
                        .catalogue
                        .saved_filters()?
                        .get(index as usize)
                        .map(|(_, f)| f.clone())
                };
                if let Some(filter) = filter {
                    lib.model.apply_saved(&filter)?;
                    lib.model.remember_filter()?;
                    if let Some(ui) = c.ui.upgrade() {
                        let state = ui.global::<LibraryState>();
                        state.set_search_text(lib.model.query_text().into());
                        state.set_saved_open(false);
                    }
                }
                Ok(())
            })
        });
        let c = self.clone();
        state.on_scrub(move |fraction| c.library_motion(|model| model.scrub(fraction)));
        let c = self.clone();
        state.on_pan(move |fraction| c.library_motion(|model| model.pan(fraction)));
        let c = self.clone();
        state.on_select(move |index| {
            c.library_action(|lib| {
                if let Some(id) = lib.visible.get(index as usize).copied() {
                    lib.model.select_pointer(id, false, false);
                }
                Ok(())
            })
        });
        let c = self.clone();
        state.on_select_modified(move |index, shift, control| {
            let mut open = false;
            c.library_action(|lib| {
                if let Some(id) = lib.visible.get(index as usize).copied() {
                    lib.model.select_pointer(id, shift, control);
                }
                open = !shift && !control && lib.note_tile_click(index);
                Ok(())
            });
            if open {
                c.open_selected_photo();
            }
        });
        let c = self.clone();
        state.on_hover(move |index| {
            if let (Some(ui), Ok(borrow)) = (c.ui.upgrade(), c.library.try_borrow()) {
                if let Some(lib) = borrow.as_ref() {
                    lib.inspect(
                        &ui,
                        lib.visible
                            .get(index as usize)
                            .copied()
                            .or(lib.model.culler.selected),
                    );
                }
            }
        });
        let c = self.clone();
        state.on_import_folder(move |path| {
            if path.trim().is_empty() {
                return;
            }
            if let (Some(ui), Some(lib)) = (c.ui.upgrade(), c.library.borrow_mut().as_mut()) {
                lib.import(PathBuf::from(path.as_str()));
                ui.global::<LibraryState>().set_importing(true);
                ui.global::<LibraryState>()
                    .set_message("Preparing folder scan…".into());
                ui.invoke_focus_keys();
            }
        });
        let c = self.clone();
        state.on_cancel_import(move || {
            if let Some(cancel) = c
                .library
                .borrow()
                .as_ref()
                .and_then(|lib| lib.cancel.as_ref())
            {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        let c = self.clone();
        ui.on_roll_visible(move |first, count| {
            if let Ok(mut borrow) = c.library.try_borrow_mut() {
                if let Some(lib) = borrow.as_mut() {
                    if !lib.model.active {
                        lib.filmstrip_window(first.max(0) as usize, count.max(0) as usize);
                    }
                }
            }
        });
        let c = self.clone();
        state.on_open_photo(move || c.open_selected_photo());
    }

    /// Open the Library selection in Develop. Used by the Develop tab, the
    /// Library Develop button, Enter, double-click, the Workspace menu and F2.
    pub(super) fn open_selected_photo(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        if self.inner.borrow().shell.loading() {
            let selected = self.library.borrow().as_ref().and_then(|lib| {
                lib.model.selected().map(|photo| photo.file.path.clone())
            });
            let pending = self.pending_photo_path();
            if selected.is_some() && selected == pending {
                if ui.get_library_mode() {
                    self.toggle_library();
                }
                return;
            }
            ui.global::<LibraryState>()
                .set_message("Develop is still loading a photo".into());
            return;
        }
        let data = self.library.borrow_mut().as_mut().and_then(|lib| {
            let photo = lib.model.selected()?;
            let path = photo.file.path.clone();
            let mut ids = lib.model.deck();
            let selected: Vec<_> = lib.model.order.iter().filter(|id| lib.model.selection.contains(**id)).copied().collect();
            let burst = selected.len() <= 1 && ids.len() > 1;
            if selected.len() > 1 { ids = selected.clone(); }
            if ids.is_empty() {
                ids.push(photo.id);
            }
            let deck = ids
                .iter()
                .filter_map(|id| lib.model.photos.get(id))
                .map(|p| {
                    (
                        p.file.path.clone(),
                        lib.images.get(&p.id).cloned().unwrap_or_default(),
                    )
                })
                .collect::<Vec<_>>();
            lib.filmstrip = ids;
            lib.filmstrip_visible = lib.filmstrip.iter().take(4).copied().collect();
            let selected_paths = selected.iter().filter_map(|id| lib.model.photos.get(id))
                .map(|photo| photo.file.path.clone()).collect();
            Some((path, deck, selected_paths, burst))
        });
        if let Some((path, deck, selected, burst)) = data {
            let already_loaded = {
                let inner = self.inner.borrow();
                inner.history.is_some()
                    && inner.shell.active_path() == Some(path.as_path())
            };
            self.add_library_roll(deck, burst);
            self.set_roll_selection(selected);
            if ui.get_library_mode() {
                self.toggle_library();
            }
            if !already_loaded {
                self.load(&path);
            }
        } else if ui.get_library_mode() {
            self.toggle_library();
        }
    }

    fn pending_photo_path(&self) -> Option<PathBuf> {
        self.inner
            .borrow()
            .shell
            .pending_path()
            .map(Path::to_path_buf)
    }
    fn library_motion(&self, action: impl FnOnce(&mut LibraryModel)) {
        if let (Some(ui), Some(lib)) = (self.ui.upgrade(), self.library.borrow_mut().as_mut()) {
            if lib.cancel.is_some() {
                return;
            }
            lib.motion_pending = Some(std::time::Instant::now());
            action(&mut lib.model);
            let state = ui.global::<LibraryState>();
            state.set_position(
                lib.model.centre as f32 / lib.model.order.len().saturating_sub(1).max(1) as f32,
            );
            ui.invoke_focus_keys();
        }
    }
    fn library_action(
        &self,
        action: impl FnOnce(&mut LibraryController) -> lx_library::Result<()>,
    ) {
        if let (Some(ui), Some(lib)) = (self.ui.upgrade(), self.library.borrow_mut().as_mut()) {
            if lib.cancel.is_some() {
                return;
            }
            lib.motion_pending = Some(std::time::Instant::now());
            let previous = lib.model.selected().map(|photo| photo.file.path.clone());
            if let Err(error) = action(lib) {
                ui.global::<LibraryState>()
                    .set_message(error.to_string().into());
            }
            if previous.as_deref() != lib.model.selected().map(|photo| photo.file.path.as_path()) {
                self.edit_sync.borrow_mut().previous_library = previous;
            }
            lib.show(&ui, true);
            ui.invoke_focus_keys();
        }
    }
    pub(super) fn pump_library(&self) -> bool {
        let (Some(ui), mut borrow) = (self.ui.upgrade(), self.library.borrow_mut()) else {
            return false;
        };
        let Some(lib) = borrow.as_mut() else {
            return false;
        };
        let state = ui.global::<LibraryState>();
        let mut changed = false;
        if lib
            .filter_edit_pending
            .is_some_and(|started| started.elapsed() >= std::time::Duration::from_millis(300))
        {
            lib.filter_edit_pending = None;
            if let Err(e) = lib
                .model
                .remember_filter()
                .and_then(|_| lib.filter_presets(&ui))
            {
                state.set_message(e.to_string().into());
            }
        }
        while let Ok(event) = lib.rx.try_recv() {
            match event {
                Event::PreviewFailed(message) => state.set_message(message.into()),
                Event::Progress(n) => {
                    state.set_message(format!("Scanning folder · {n} files").into())
                }
                Event::Imported(result) => {
                    lib.cancel = None;
                    state.set_importing(false);
                    state.set_message(result.unwrap_or_else(|error| error).into());
                    if let Err(error) = lib.model.reload() {
                        state.set_message(error.to_string().into());
                    }
                    lib.attempted.clear();
                    lib.images.clear();
                    lib.thumbnail_paths.clear();
                    lib.request_pending = true;
                    changed = true;
                }
                Event::Thumbnail(thumb, pixels, targets) => {
                    lib.model.apply_signature(&thumb);
                    if let Ok(image) = Image::load_from_path(&thumb.path) {
                        for (id, epoch) in targets {
                            if lib.thumbnail_is_current(id, epoch, thumb.hash) {
                                lib.images.insert(id, image.clone());
                                if let Some(pixels) = &pixels {
                                    lib.thumbnail_paths.insert(id, (thumb.path.clone(), pixels.clone()));
                                }
                            }
                        }
                    }
                    changed = true;
                }
                Event::EditedThumbnail { id, epoch, hash, key, size: [w, h], rgba, pixels } => {
                    if lib.thumbnail_is_current(id, epoch, hash) {
                        lib.images.insert(id, Image::from_rgba8(
                            slint::SharedPixelBuffer::clone_from_slice(&rgba, w, h),
                        ));
                        lib.thumbnail_paths.insert(id, (key, pixels));
                        changed = true;
                    }
                }
                Event::ThumbnailsDone { ids, cancelled } => {
                    lib.busy = false;
                    lib.batch_cancel = None;
                    if cancelled {
                        for id in ids {
                            if !lib.images.contains_key(&id) {
                                lib.attempted.remove(&id);
                            }
                        }
                    }
                    lib.request_visible();
                }
            }
        }
        if self.edit_storage.borrow().is_idle() {
            lib.finish_removal(&ui);
        }
        if lib.model.active {
            changed |= lib.refresh_saved_edits(&ui);
        }
        if (changed || lib.motion_pending.is_some()) && lib.model.active {
            lib.show(&ui, lib.motion_pending.is_some());
        } else if changed {
            let photos = lib
                .filmstrip_visible
                .iter()
                .filter_map(|id| {
                    Some((
                        lib.model.photos.get(id)?.file.path.clone(),
                        lib.images.get(id)?.clone(),
                    ))
                })
                .collect::<Vec<_>>();
            if !photos.is_empty() {
                self.refresh_library_roll(photos);
            }
            lib.request_visible();
        }
        lib.request_visible();
        if lib.model.active
            && state.get_stage_width() > 0.
            && state.get_stage_height() > 0.
            && lib.viewport_size
                != [
                    state.get_stage_width().round() as u32,
                    state.get_stage_height().round() as u32,
                ]
        {
            lib.show(&ui, false);
        }
        lib.pump_viewport(&ui) || changed
    }
}

#[cfg(test)]
#[test]
fn old_edited_thumbnail_is_rejected_after_reimport() {
    let temp = crate::test_support::scratch("edited-thumbnail-");
    let source = temp.path().join("source");
    std::fs::create_dir(&source).unwrap();
    let mut catalogue = Catalogue::open(temp.path().join("catalogue")).unwrap();
    let mut record = lx_library::FileRecord {
        path: source.join("photo.jpg"),
        hash: blake3::hash(b"first source"),
        size: 12,
        mtime_ns: 1,
        metadata: lx_library::PhotoMetadata::default(),
    };
    let id = catalogue.import_records(&source, std::slice::from_ref(&record)).unwrap()[0];
    let mut library = LibraryController::new(catalogue).unwrap();
    let original_hash = record.hash;
    assert!(library.thumbnail_is_current(id, 0, original_hash));

    record.hash = blake3::hash(b"new source");
    let mut importer = Catalogue::open(temp.path().join("catalogue")).unwrap();
    assert_eq!(importer.import_records(&source, std::slice::from_ref(&record)).unwrap(), [id]);
    library.model.reload().unwrap();
    assert!(!library.thumbnail_is_current(id, 0, original_hash));
    assert!(library.thumbnail_is_current(id, 0, record.hash));
    library.edit_epochs.insert(id, 1);
    assert!(!library.thumbnail_is_current(id, 0, record.hash));
    assert!(library.thumbnail_is_current(id, 1, record.hash));
}

