use super::*;
use crate::library::{LibraryModel, View};
use crate::{LibraryState, LibraryTile, LibraryTributary};
use lx_library::{
    Catalogue, Exiv2, Flag, PhotoId, Thumbnail, ThumbnailCache, ThumbnailRenderer,
    ThumbnailRequest, ThumbnailSize,
};
use slint::Color;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};

enum Event {
    Progress(usize),
    Imported(Result<String, String>),
    Folder(Result<Option<PathBuf>, String>),
    Thumbnail(Thumbnail, Option<Arc<Vec<u8>>>),
    ThumbnailsDone { ids: Vec<PhotoId>, cancelled: bool },
}

struct Renderer {
    worker: mpsc::Sender<Req>,
}
impl ThumbnailRenderer for Renderer {
    fn render(&self, source: &Path, edge: u32) -> lx_library::Result<image::DynamicImage> {
        if matches!(
            source
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "jpg" | "jpeg" | "tif" | "tiff"
        ) {
            // A malformed raster must not fall through to native Magick decoders.
            return Ok(image::open(source)?.thumbnail(edge, edge));
        }
        let (reply, result) = mpsc::channel();
        self.worker.send(Req::LibraryThumbnail {
            path: source.to_owned(),
            edge,
            reply,
        })?;
        result.recv()?
    }
}

#[cfg(test)]
#[test]
fn corrupt_raster_thumbnail_does_not_enter_bridge() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("broken.jpg");
    std::fs::write(&source, b"not a JPEG").unwrap();
    let (worker, requests) = mpsc::channel();
    let renderer = Renderer { worker };
    // Keep the receiver disconnected from a real worker: a native fallback
    // would enqueue a request and block awaiting its response.
    std::thread::scope(|scope| {
        scope.spawn(move || {
            assert!(
                requests
                    .recv_timeout(std::time::Duration::from_secs(1))
                    .is_err()
            );
        });
        assert!(renderer.render(&source, 256).is_err());
        drop(renderer);
    });
}

fn exiv2() -> Exiv2 {
    Exiv2::new(
        std::env::var_os("LX_EXIV2")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\msys64\ucrt64\bin\exiv2.exe")),
    )
}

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
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    busy: bool,
    batch_cancel: Option<Arc<AtomicBool>>,
    request_pending: bool,
    cancel: Option<Arc<AtomicBool>>,
    choosing: bool,
    summary_revision: Option<u64>,
}

impl LibraryController {
    fn new(catalogue: Catalogue, worker: mpsc::Sender<Req>) -> lx_library::Result<Self> {
        let cache = ThumbnailCache::new(&catalogue, exiv2(), Arc::new(Renderer { worker }));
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
            tx,
            rx,
            busy: false,
            batch_cancel: None,
            request_pending: false,
            cancel: None,
            choosing: false,
            summary_revision: None,
        })
    }
    fn request_visible(&mut self) {
        if self.busy || !self.request_pending || self.cancel.is_some() {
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
                    requests.push(ThumbnailRequest {
                        file: photo.file.clone(),
                        size: ThumbnailSize::Grid,
                    });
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
        std::thread::spawn(move || {
            let visible = requests
                .into_iter()
                .take_while(|_| !cancel.load(Ordering::Relaxed));
            cache.visible_first(visible, [], 2, 4, |result| {
                if let Ok(thumbnail) = result {
                    let pixels = crate::library_viewport::decode_thumbnail(&thumbnail.path);
                    let _ = tx.send(Event::Thumbnail(thumbnail, pixels));
                }
            });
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
                    format!("Imported {} · {} unchanged", report.added, report.unchanged)
                })
            })();
            let _ = tx.send(Event::Imported(result.map_err(|e| e.to_string())));
        });
    }
    #[cfg(windows)]
    fn browse(&mut self) {
        if self.choosing || self.cancel.is_some() {
            return;
        }
        self.choosing = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            use std::os::windows::process::CommandExt;
            let result = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-STA", "-Command",
                    "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; $dialog = New-Object System.Windows.Forms.FolderBrowserDialog; $dialog.Description = 'Choose a folder of photos to reference'; $dialog.ShowNewFolderButton = $false; if ($dialog.ShowDialog() -eq 'OK') { [Console]::Write($dialog.SelectedPath) }; $dialog.Dispose()"])
                .creation_flags(0x08000000).output()
                .map_err(|e| e.to_string())
                .and_then(|output| {
                    if !output.status.success() { return Err(String::from_utf8_lossy(&output.stderr).into_owned()); }
                    let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                    Ok((!path.is_empty()).then(|| PathBuf::from(path)))
                });
            let _ = tx.send(Event::Folder(result));
        });
    }
    fn show(&mut self, ui: &MainWindow, request: bool) {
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
                    selected: selected == Some(tile.id),
                    rejected: photo.decision.flag == Flag::Reject,
                    image: self.images.get(&tile.id).cloned().unwrap_or_default(),
                    tint: tint(photo),
                }
            })
            .collect::<Vec<_>>();
        self.submit_viewport(ui, &items, started);
        state.set_tiles(ModelRc::new(VecModel::from(items)));
        state.set_tributaries(ModelRc::new(VecModel::from(tributaries)));
        state.set_view(match self.model.view {
            View::River => 0,
            View::Colour => 1,
            View::Lanes => 2,
            View::Grid => 3,
        });
        state.set_filter(self.model.filter as i32);
        let len = self.model.order.len();
        state.set_position(self.model.centre as f32 / len.saturating_sub(1).max(1) as f32);
        state.set_extent((self.model.zoom as f32 / len.max(1) as f32).min(1.));
        if self.summary_revision != Some(self.model.summary_revision) {
            self.summary_revision = Some(self.model.summary_revision);
            let mut reviewed = 0;
            let mut picks = 0;
            let mut rejects = 0;
            for photo in self.model.photos.values() {
                let d = &photo.decision;
                reviewed += usize::from(d.rating > 0 || d.flag != Flag::None);
                picks += usize::from(d.flag == Flag::Pick || d.rating >= 3);
                rejects += usize::from(d.flag == Flag::Reject);
            }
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
                    .order
                    .iter()
                    .filter(|id| self.model.photos[*id].colour.is_none())
                    .count() as i32,
            );
        }
        self.inspect(ui, selected);
        state.set_expanded(self.model.expanded.is_some());
        state.set_deck_count(self.model.filtered_deck_count() as i32);
        self.request_pending |= request;
        self.request_visible();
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
    pub fn install_library(&self, catalogue: Catalogue) -> lx_library::Result<()> {
        *self.library.borrow_mut() =
            Some(LibraryController::new(catalogue, self.worker.tx.clone())?);
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<LibraryState>().set_search_text("".into());
        }
        Ok(())
    }
    fn toggle_library(&self) {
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
            if self.library.borrow().is_none() {
                let catalogue = match &self.library_store {
                    Some(path) => Catalogue::open(path),
                    None => Catalogue::open_default(),
                };
                if let Err(error) = catalogue.and_then(|c| self.install_library(c)) {
                    ui.global::<LibraryState>()
                        .set_message(error.to_string().into());
                }
            }
            ui.set_library_mode(true);
            if let Some(lib) = self.library.borrow_mut().as_mut() {
                lib.model.active = true;
                lib.cancel_batch();
                lib.show(&ui, true);
            }
        }
        ui.invoke_focus_keys();
    }
    pub(super) fn wire_library(self: &Rc<Self>, ui: &MainWindow) {
        let state = ui.global::<LibraryState>();
        state.set_motion(ui.get_reduce_motion());
        let c = self.clone();
        ui.on_toggle_library(move || c.toggle_library());
        let c = self.clone();
        state.on_develop(move || c.toggle_library());
        let c = self.clone();
        state.on_key(move |key| {
            c.library_action(|lib| {
                lib.model.key(key.as_str())?;
                Ok(())
            })
        });
        let c = self.clone();
        state.on_filter_by(move |filter| {
            c.library_action(|lib| lib.model.set_filter(filter as usize))
        });
        let c = self.clone();
        state.on_search(move |text| c.library_action(|lib| lib.model.search(text.as_str())));
        let c = self.clone();
        state.on_scrub(move |fraction| c.library_motion(|model| model.scrub(fraction)));
        let c = self.clone();
        state.on_pan(move |fraction| c.library_motion(|model| model.pan(fraction)));
        let c = self.clone();
        state.on_select(move |index| {
            c.library_action(|lib| {
                if let Some(id) = lib.visible.get(index as usize).copied() {
                    lib.model.select(id);
                }
                Ok(())
            })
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
        state.on_browse_folder(move || {
            // The offscreen controller accepts path injection only.
            if c.offscreen {
                return;
            }
            #[cfg(windows)]
            if let Some(lib) = c.library.borrow_mut().as_mut() {
                lib.browse();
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
        state.on_open_photo(move || {
            if c.inner.borrow().shell.loading() {
                if let Some(ui) = c.ui.upgrade() {
                    ui.global::<LibraryState>()
                        .set_message("Develop is still loading a photo".into());
                }
                return;
            }
            let data = c.library.borrow_mut().as_mut().and_then(|lib| {
                let photo = lib.model.selected()?;
                let path = photo.file.path.clone();
                let mut ids = lib.model.deck();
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
                Some((path, deck))
            });
            if let Some((path, deck)) = data {
                c.add_library_roll(deck);
                c.toggle_library();
                c.load(&path);
            }
        });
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
            if let Err(error) = action(lib) {
                ui.global::<LibraryState>()
                    .set_message(error.to_string().into());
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
        while let Ok(event) = lib.rx.try_recv() {
            match event {
                Event::Progress(n) => {
                    state.set_message(format!("Scanning folder · {n} files").into())
                }
                Event::Folder(result) => {
                    lib.choosing = false;
                    match result {
                        Ok(Some(path)) => {
                            state.set_import_path(path.to_string_lossy().as_ref().into())
                        }
                        Ok(None) => {}
                        Err(error) => state.set_message(error.into()),
                    }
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
                Event::Thumbnail(thumb, pixels) => {
                    // Scan owns a write transaction. Avoid blocking the UI
                    // on that transaction. Cache hits will restore signatures
                    // after import completes.
                    if lib.cancel.is_none() {
                        if let Err(error) = lib.model.signature(&thumb) {
                            state.set_message(error.to_string().into());
                        }
                    }
                    if let Ok(image) = Image::load_from_path(&thumb.path) {
                        for id in lib
                            .visible
                            .iter()
                            .copied()
                            .chain(lib.model.culler.selected)
                            .chain(lib.filmstrip_visible.iter().copied())
                        {
                            if let Some(photo) = lib.model.photos.get(&id) {
                                if photo.file.hash == thumb.hash {
                                    lib.images.insert(id, image.clone());
                                    if let Some(pixels) = &pixels {
                                        lib.thumbnail_paths
                                            .insert(id, (thumb.path.clone(), pixels.clone()));
                                    }
                                }
                            }
                        }
                    }
                    changed = true;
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
