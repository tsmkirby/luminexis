use super::*;
use crate::library::LibrarySnapshot;
use crate::{ImportSourceRow, ImportState, ImportTile, SlideshowState};
use lx_library::{
    Catalogue, ImportFile, ImportItem, ImportMode, ImportNaming, ImportPreview, ImportReport,
    ImportSource,
};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

#[cfg(windows)]
mod picker;

const PAGE: usize = 24;
const EDGE: u32 = 180;

type Outcome<T> = Result<T, String>;

enum Event {
    Scanned(Outcome<ImportPreview>),
    ScanProgress(usize),
    Imported(Outcome<ImportReport>, Option<Outcome<LibrarySnapshot>>),
    CopyProgress(usize, usize),
    Chosen(i32, Outcome<Vec<PathBuf>>),
    Cards(Vec<ImportSource>),
    Thumb(u64, usize, image::RgbaImage),
}

struct Job(Arc<AtomicBool>);
impl Default for Job {
    fn default() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub(super) struct ImportController {
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    sources: Vec<ImportSource>,
    cards: Vec<ImportSource>,
    items: Vec<ImportItem>,
    selected: HashSet<usize>,
    visible: Vec<usize>,
    tiles: Rc<VecModel<ImportTile>>,
    page: usize,
    thumb_revision: u64,
    thumbs: Option<Job>,
    scan: Option<Job>,
    commit: Option<Job>,
    refresh_at: Option<Instant>,
    store: Option<PathBuf>,
    preview_current: bool,
    finding_cards: bool,
    choosing: bool,
}

impl Default for ImportController {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            sources: Vec::new(),
            cards: Vec::new(),
            items: Vec::new(),
            selected: HashSet::new(),
            visible: Vec::new(),
            tiles: Rc::new(VecModel::default()),
            page: 0,
            thumb_revision: 0,
            thumbs: None,
            scan: None,
            commit: None,
            refresh_at: None,
            store: None,
            preview_current: false,
            finding_cards: false,
            choosing: false,
        }
    }
}

fn message(state: &ImportState<'_>, text: impl Into<SharedString>) {
    state.set_status(text.into());
}

fn report_message(report: &ImportReport) -> String {
    let mut text = format!(
        "{} · {} added · {} duplicates skipped",
        if report.cancelled {
            "Cancelled"
        } else {
            "Finished"
        },
        report.imported,
        report.duplicates,
    );
    if let Some(issue) = report.issues.first() {
        text.push_str(&format!(" · {} issues · {issue}", report.issues.len()));
    }
    text
}

fn readable_size(bytes: u64) -> String {
    let mut size = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if size < 1024. || unit == "TiB" {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{size:.1} {unit}")
            };
        }
        size /= 1024.;
    }
    unreachable!()
}

fn thumbnail(
    file: &ImportFile,
    exiv: &lx_library::Exiv2,
    store: &Path,
) -> Option<image::RgbaImage> {
    let embedded = exiv
        .import_thumbnail(&file.path, EDGE, file.metadata.orientation, store)
        .ok()
        .flatten();
    embedded
        .or_else(|| {
            if lx_library::is_jpeg(&file.path)
                || file.path.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff")
                })
            {
                let image = image::open(&file.path).ok()?;
                Some(lx_library::orient(image, file.metadata.orientation).thumbnail(EDGE, EDGE))
            } else {
                None
            }
        })
        .map(|img| img.into_rgba8())
}

impl ImportController {
    fn source_labels(&self, state: &ImportState<'_>) {
        state.set_sources(ModelRc::new(VecModel::from(
            self.sources
                .iter()
                .map(|source| {
                    let path = source.path.to_string_lossy();
                    let name = source.path.file_name().map(|name| name.to_string_lossy());
                    let label = name.as_deref().unwrap_or(&path);
                    ImportSourceRow {
                        label: if source.card {
                            format!("{label} · DCIM").into()
                        } else {
                            label.into()
                        },
                        path: path.as_ref().into(),
                    }
                })
                .collect::<Vec<_>>(),
        )));
    }

    fn add(&mut self, state: &ImportState<'_>, paths: impl IntoIterator<Item = ImportSource>) {
        let mut changed = false;
        for source in paths {
            if let Some(existing) = self.sources.iter_mut().find(|old| old.path == source.path) {
                changed |= source.card && !existing.card;
                existing.card |= source.card;
            } else {
                self.sources.push(source);
                changed = true;
            }
        }
        if changed {
            self.source_labels(state);
            self.schedule(state);
        }
    }

    fn schedule(&mut self, state: &ImportState<'_>) {
        if let Some(job) = &self.scan {
            job.0.store(true, Ordering::Relaxed);
        }
        self.refresh_at = Some(Instant::now() + Duration::from_millis(90));
        self.preview_current = false;
        state.set_ready(false);
        state.set_scanning(true);
        state.set_progress(-1.);
        message(state, "Preparing source preview…");
    }

    fn cards(&mut self) {
        if self.finding_cards {
            return;
        }
        self.finding_cards = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Event::Cards(lx_library::mounted_import_sources()));
        });
    }

    fn sort(&mut self, state: &ImportState<'_>) {
        self.visible = (0..self.items.len())
            .filter(|&index| state.get_show_imported() || !self.items[index].already_imported())
            .collect();
        let by_name = state.get_by_name();
        let keys: Vec<_> = self
            .items
            .iter()
            .map(|item| {
                let file = item.preview(false);
                (
                    file.metadata.capture_us.is_none(),
                    file.metadata.capture_us,
                    lx_library::source_name(&file.path).to_lowercase(),
                    &file.path,
                )
            })
            .collect();
        self.visible.sort_unstable_by(|&a, &b| {
            let a = &keys[a];
            let b = &keys[b];
            if by_name {
                (&a.2, a.3).cmp(&(&b.2, b.3))
            } else {
                a.cmp(b)
            }
        });
        self.page = 0;
        self.show_page(state);
    }

    fn show_page(&mut self, state: &ImportState<'_>) {
        let pages = self.visible.len().div_ceil(PAGE);
        self.page = self.page.min(pages.saturating_sub(1));
        let start = self.page * PAGE;
        let end = (start + PAGE).min(self.visible.len());
        let jpeg = state.get_prefer_jpeg();
        let mut requests = Vec::with_capacity(PAGE);
        let tiles: Vec<_> = self.visible[start..end]
            .iter()
            .enumerate()
            .map(|(row, &index)| {
                let item = &self.items[index];
                let file = item.preview(jpeg);
                requests.push((row, file.clone()));
                ImportTile {
                    index: index as i32,
                    name: lx_library::source_name(&file.path).into(),
                    kind: if item.members.len() == 2 {
                        if jpeg {
                            "RAW + JPEG · JPEG"
                        } else {
                            "RAW + JPEG · RAW"
                        }
                    } else if file.imported {
                        "Already imported"
                    } else {
                        ""
                    }
                    .into(),
                    selected: self.selected.contains(&index),
                    imported: item.already_imported(),
                    partial: !item.already_imported()
                        && item.members.iter().any(|file| file.imported),
                    image: Image::default(),
                }
            })
            .collect();
        self.tiles.set_vec(tiles);
        state.set_page_label(if pages == 0 {
            "0 photos".into()
        } else {
            format!("{}–{} of {}", start + 1, end, self.visible.len()).into()
        });
        state.set_can_prev(self.page > 0);
        state.set_can_next(self.page + 1 < pages);
        self.summary(state);
        self.thumbs = None;
        self.thumb_revision += 1;
        if requests.is_empty() {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        let job = Job::default();
        let cancel = job.0.clone();
        self.thumbs = Some(job);
        let revision = self.thumb_revision;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let exiv = library::exiv2();
            for (row, file) in requests {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                if let Some(image) = thumbnail(&file, &exiv, &store) {
                    if tx.send(Event::Thumb(revision, row, image)).is_err() {
                        break;
                    }
                }
            }
        });
    }

    fn selection_changed(&self, state: &ImportState<'_>) {
        for row in 0..self.tiles.row_count() {
            let mut tile = self.tiles.row_data(row).unwrap();
            let selected = self.selected.contains(&(tile.index as usize));
            if tile.selected != selected {
                tile.selected = selected;
                self.tiles.set_row_data(row, tile);
            }
        }
        self.summary(state);
    }

    fn naming(state: &ImportState<'_>) -> ImportNaming {
        ImportNaming {
            folders: state.get_folders().into(),
            filename: state.get_filename().into(),
        }
    }

    fn summary(&self, state: &ImportState<'_>) {
        let mut bytes = 0u64;
        let mut count = 0;
        for &index in &self.selected {
            for file in self.items[index]
                .members
                .iter()
                .filter(|file| !file.imported)
            {
                count += 1;
                bytes += file.size as u64;
            }
        }
        let imported = self
            .items
            .iter()
            .filter(|item| item.already_imported())
            .count();
        state.set_imported_count(imported as i32);
        let files = if count == 1 { "file" } else { "files" };
        state.set_summary(
            format!(
                "{} selected · {count} {files} · {}",
                self.selected.len(),
                readable_size(bytes)
            )
            .into(),
        );
        let example = self
            .visible
            .iter()
            .find(|index| self.selected.contains(index))
            .or_else(|| self.visible.first())
            .map(|&index| self.items[index].preview(state.get_prefer_jpeg()));
        let error = example
            .map(|file| Self::naming(state).relative(file, 1))
            .transpose();
        let valid = error.is_ok();
        state.set_example(
            match error {
                Ok(Some(path)) => path.display().to_string(),
                Ok(None) => "Add photos to see a path example".into(),
                Err(error) => error.to_string(),
            }
            .into(),
        );
        state.set_valid_template(valid);
        state.set_ready(
            self.preview_current
                && count > 0
                && (!state.get_copy_mode()
                    || (valid
                        && !state.get_destination().trim().is_empty()
                        && (!state.get_backup_enabled() || !state.get_backup().trim().is_empty()))),
        );
    }
}

impl Controller {
    pub(super) fn wire_import(self: &Rc<Self>, ui: &MainWindow) {
        let state = ui.global::<ImportState>();
        state.set_tiles(ModelRc::from(self.import.borrow().tiles.clone()));
        let c = self.clone();
        state.on_open(move || c.open_import());
        let c = self.clone();
        state.on_close(move || {
            if let Some(ui) = c.ui.upgrade() {
                let state = ui.global::<ImportState>();
                let mut import = c.import.borrow_mut();
                if import.commit.is_none() {
                    import.refresh_at = None;
                    if let Some(job) = &import.scan {
                        job.0.store(true, Ordering::Relaxed);
                    }
                    import.thumbs = None;
                    import.thumb_revision += 1;
                    state.set_opened(false);
                    ui.invoke_focus_keys();
                }
            }
        });
        let c = self.clone();
        state.on_cancel(move || {
            if let Some(ui) = c.ui.upgrade() {
                let state = ui.global::<ImportState>();
                let mut import = c.import.borrow_mut();
                if let Some(job) = import.commit.as_ref().or(import.scan.as_ref()) {
                    job.0.store(true, Ordering::Relaxed);
                    message(&state, "Cancelling…");
                } else {
                    state.set_scanning(false);
                    message(&state, "Preview cancelled");
                }
                import.refresh_at = None;
            }
        });
        let c = self.clone();
        state.on_add_source(move |path, card| {
            if let Some(ui) = c.ui.upgrade() {
                let state = ui.global::<ImportState>();
                if state.get_opened() && !state.get_working() && !path.is_empty() {
                    c.import.borrow_mut().add(
                        &state,
                        [ImportSource {
                            path: PathBuf::from(path.as_str()),
                            card,
                        }],
                    );
                }
            }
        });
        let c = self.clone();
        state.on_drop_path(move |path| {
            if let Some(ui) = c.ui.upgrade() {
                let state = ui.global::<ImportState>();
                if !state.get_opened() {
                    c.open_import();
                }
                state.invoke_add_source(path, false);
            }
        });
        let c = self.clone();
        state.on_remove_source(move |index| {
            if let Some(ui) = c.ui.upgrade() {
                let state = ui.global::<ImportState>();
                let mut import = c.import.borrow_mut();
                if !state.get_working() && (index as usize) < import.sources.len() {
                    import.sources.remove(index as usize);
                    import.source_labels(&state);
                    import.schedule(&state);
                }
            }
        });
        let c = self.clone();
        state.on_add_card(move |index| {
            if let Some(ui) = c.ui.upgrade() {
                let state = ui.global::<ImportState>();
                let mut import = c.import.borrow_mut();
                if let Some(card) = import.cards.get(index as usize).cloned() {
                    if !state.get_working() {
                        import.add(&state, [card]);
                    }
                }
            }
        });
        let c = self.clone();
        state.on_refresh_cards(move || c.import.borrow_mut().cards());
        let c = self.clone();
        state.on_choose(move |kind| {
            let mut import = c.import.borrow_mut();
            if c.offscreen || import.choosing || import.commit.is_some() {
                return;
            }
            #[cfg(windows)]
            {
                use slint::winit_030::{
                    WinitWindowAccessor,
                    winit::raw_window_handle::{HasWindowHandle, RawWindowHandle},
                };
                let owner =
                    c.ui.upgrade()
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
                import.choosing = true;
                let tx = import.tx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(Event::Chosen(kind, picker::pick(kind, owner)));
                });
            }
        });
        let c = self.clone();
        state.on_rescan(move || {
            if let Some(ui) = c.ui.upgrade() {
                let state = ui.global::<ImportState>();
                if !state.get_working() {
                    c.import.borrow_mut().schedule(&state);
                }
            }
        });
        let c = self.clone();
        state.on_reorder(move || {
            if let Some(ui) = c.ui.upgrade() {
                c.import.borrow_mut().sort(&ui.global::<ImportState>());
            }
        });
        let c = self.clone();
        state.on_change_page(move |delta| {
            if let Some(ui) = c.ui.upgrade() {
                let mut import = c.import.borrow_mut();
                import.page = import.page.saturating_add_signed(delta as isize);
                import.show_page(&ui.global::<ImportState>());
            }
        });
        let c = self.clone();
        state.on_toggle(move |index| {
            if let Some(ui) = c.ui.upgrade() {
                let state = ui.global::<ImportState>();
                let mut import = c.import.borrow_mut();
                let index = index as usize;
                if !state.get_working()
                    && import
                        .items
                        .get(index)
                        .is_some_and(|item| !item.already_imported())
                {
                    if !import.selected.remove(&index) {
                        import.selected.insert(index);
                    }
                    import.selection_changed(&state);
                }
            }
        });
        let c = self.clone();
        state.on_select(move |all| {
            if let Some(ui) = c.ui.upgrade() {
                let mut import = c.import.borrow_mut();
                let state = ui.global::<ImportState>();
                if state.get_working() {
                    return;
                }
                import.selected = if all {
                    import
                        .visible
                        .iter()
                        .copied()
                        .filter(|&i| !import.items[i].already_imported())
                        .collect()
                } else {
                    HashSet::new()
                };
                import.selection_changed(&state);
            }
        });
        let c = self.clone();
        state.on_options_changed(move || {
            if let Some(ui) = c.ui.upgrade() {
                c.import.borrow().summary(&ui.global::<ImportState>());
            }
        });
        let c = self.clone();
        state.on_start(move || c.start_import());
    }

    pub(super) fn open_import(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let state = ui.global::<ImportState>();
        if state.get_opened() {
            return;
        }
        if ui.get_slideshow_mode() {
            ui.global::<SlideshowState>().invoke_close();
        }
        let mut import = self.import.borrow_mut();
        import.store = self.library_store.borrow().clone();
        state.set_opened(true);
        ui.invoke_focus_import();
        if !self.offscreen {
            import.cards();
        }
        if import.sources.is_empty() {
            message(&state, "");
            import.summary(&state);
        } else {
            import.schedule(&state);
        }
    }

    fn start_import(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let state = ui.global::<ImportState>();
        let mut import = self.import.borrow_mut();
        if !state.get_opened() || !state.get_ready() || state.get_scanning() || state.get_working()
        {
            return;
        }
        let items: Vec<_> = import
            .visible
            .iter()
            .filter(|index| import.selected.contains(index))
            .map(|&index| import.items[index].clone())
            .collect();
        let mode = if state.get_copy_mode() {
            ImportMode::Copy {
                destination: state.get_destination().as_str().into(),
                backup: state
                    .get_backup_enabled()
                    .then(|| state.get_backup().as_str().into()),
                naming: ImportController::naming(&state),
            }
        } else {
            ImportMode::InPlace
        };
        let Some(store) = self.library_store.borrow().clone() else {
            message(&state, "No catalogue store is configured");
            return;
        };
        let job = Job::default();
        let cancel = job.0.clone();
        import.commit = Some(job);
        state.set_working(true);
        state.set_progress(0.);
        state.set_last_result("".into());
        message(&state, "Preparing import…");
        let tx = import.tx.clone();
        let refresh_library = self.library.borrow().is_some();
        std::thread::spawn(move || {
            let result = Catalogue::open(store)
                .map_err(|e| e.to_string())
                .map(|mut catalogue| {
                    let result = catalogue
                        .commit_import(&items, &mode, &library::exiv2(), &cancel, |n, total| {
                            let _ = tx.send(Event::CopyProgress(n, total));
                        })
                        .map_err(|e| e.to_string());
                    let snapshot = result
                        .as_ref()
                        .ok()
                        .filter(|r| refresh_library && r.imported + r.duplicates > 0)
                        .map(|_| LibrarySnapshot::load(&catalogue).map_err(|e| e.to_string()));
                    (result, snapshot)
                });
            let (report, snapshot) = result.unwrap_or_else(|error| (Err(error), None));
            let _ = tx.send(Event::Imported(report, snapshot));
        });
    }

    pub(super) fn pump_import(&self) -> bool {
        let Some(ui) = self.ui.upgrade() else {
            return false;
        };
        let state = ui.global::<ImportState>();
        let mut import = self.import.borrow_mut();
        let mut changed = false;
        for _ in 0..32 {
            let Ok(event) = import.rx.try_recv() else {
                break;
            };
            changed = true;
            match event {
                Event::ScanProgress(n)
                    if !import
                        .scan
                        .as_ref()
                        .is_some_and(|job| job.0.load(Ordering::Relaxed)) =>
                {
                    message(&state, format!("Reading photo metadata · {n} photos"))
                }
                Event::ScanProgress(_) => {}
                Event::Scanned(result) => {
                    let discard = import
                        .scan
                        .take()
                        .is_some_and(|job| job.0.load(Ordering::Relaxed));
                    if import.refresh_at.is_none() {
                        state.set_scanning(false);
                        state.set_progress(0.);
                    }
                    if discard || !state.get_opened() {
                        if state.get_opened() && import.refresh_at.is_none() {
                            message(&state, "Preview cancelled");
                        }
                        continue;
                    }
                    match result {
                        Ok(preview) if !preview.cancelled => {
                            let choices: HashMap<_, _> = import
                                .items
                                .iter()
                                .enumerate()
                                .flat_map(|(i, item)| {
                                    item.members.iter().map(move |file| (file, i))
                                })
                                .map(|(file, i)| (file.path.clone(), import.selected.contains(&i)))
                                .collect();
                            import.items = preview.items;
                            import.preview_current = true;
                            import.selected = import
                                .items
                                .iter()
                                .enumerate()
                                .filter(|(_, item)| {
                                    !item.already_imported()
                                        && item.members.iter().filter(|file| !file.imported).any(
                                            |file| choices.get(&file.path).copied().unwrap_or(true),
                                        )
                                })
                                .map(|(i, _)| i)
                                .collect();
                            import.sort(&state);
                            message(
                                &state,
                                match preview.issues.first() {
                                    Some(issue) => {
                                        format!("{} source issues · {issue}", preview.issues.len())
                                    }
                                    None if import.sources.is_empty() => String::new(),
                                    None if import.items.is_empty() => {
                                        "No supported photos found".into()
                                    }
                                    None => String::new(),
                                },
                            );
                        }
                        Ok(_) => message(&state, "Preview cancelled"),
                        Err(error) => message(&state, error),
                    }
                }
                Event::CopyProgress(n, total)
                    if !import
                        .commit
                        .as_ref()
                        .is_some_and(|job| job.0.load(Ordering::Relaxed)) =>
                {
                    state.set_progress(n as f32 / total.max(1) as f32);
                    message(
                        &state,
                        if n < total {
                            format!("Importing · {n} of {total} files")
                        } else {
                            "Updating catalogue…".into()
                        },
                    );
                }
                Event::CopyProgress(_, _) => {}
                Event::Imported(result, snapshot) => {
                    import.commit = None;
                    state.set_working(false);
                    state.set_progress(0.);
                    let mut text = match result {
                        Ok(report) => {
                            import.schedule(&state);
                            report_message(&report)
                        }
                        Err(error) => {
                            message(&state, "");
                            error
                        }
                    };
                    match snapshot {
                        Some(Ok(snapshot)) => self.refresh_after_import(&ui, snapshot),
                        Some(Err(error)) => {
                            text.push_str(&format!(" · Library refresh failed: {error}"))
                        }
                        None => {}
                    }
                    state.set_last_result(text.into());
                }
                Event::Chosen(kind, result) => {
                    import.choosing = false;
                    if !state.get_opened() {
                        continue;
                    }
                    match result {
                        Ok(paths) if kind <= 1 => import.add(
                            &state,
                            paths
                                .into_iter()
                                .map(|path| ImportSource { path, card: false }),
                        ),
                        Ok(paths) => {
                            if let Some(path) = paths.first() {
                                let value = path.to_string_lossy().as_ref().into();
                                if kind == 2 {
                                    state.set_destination(value);
                                } else {
                                    state.set_backup(value);
                                }
                                import.summary(&state);
                            }
                        }
                        Err(error) => message(&state, error),
                    }
                }
                Event::Cards(cards) => {
                    import.finding_cards = false;
                    let labels = cards
                        .iter()
                        .map(|source| {
                            format!(
                                "{} {}",
                                source.path.display(),
                                if source.card {
                                    "· DCIM"
                                } else {
                                    "· Removable drive"
                                }
                            )
                            .into()
                        })
                        .collect::<Vec<SharedString>>();
                    import.cards = cards;
                    state.set_cards(ModelRc::new(VecModel::from(labels)));
                }
                Event::Thumb(revision, row, image) if revision == import.thumb_revision => {
                    if let Some(mut tile) = import.tiles.row_data(row) {
                        tile.image = Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
                            image.as_raw(),
                            image.width(),
                            image.height(),
                        ));
                        import.tiles.set_row_data(row, tile);
                    }
                }
                Event::Thumb(..) => {}
            }
        }
        if import.scan.is_none() && import.refresh_at.is_some_and(|when| Instant::now() >= when) {
            import.refresh_at = None;
            let Some(store) = self.library_store.borrow().clone() else {
                state.set_scanning(false);
                message(&state, "No catalogue store is configured");
                return true;
            };
            let job = Job::default();
            let cancel = job.0.clone();
            import.scan = Some(job);
            let sources = import.sources.clone();
            let recursive = state.get_recursive();
            let tx = import.tx.clone();
            std::thread::spawn(move || {
                let result = Catalogue::open(store)
                    .and_then(|catalogue| {
                        catalogue.preview_import(
                            &sources,
                            recursive,
                            &library::exiv2(),
                            &cancel,
                            |n| {
                                let _ = tx.send(Event::ScanProgress(n));
                            },
                        )
                    })
                    .map_err(|e| e.to_string());
                let _ = tx.send(Event::Scanned(result));
            });
            changed = true;
        }
        changed
    }
}
