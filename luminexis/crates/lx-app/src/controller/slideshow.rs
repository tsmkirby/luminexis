use super::Controller;
use crate::{
    MainWindow, SlideshowState,
    export::Result,
    library_viewport::engine_core,
    slideshow::{Compositor, Playback, RenderRequest, SlideFrame, shuffle},
    worker::Req,
};
use lx_library::PhotoId;
use slint::{Color, ComponentHandle, Image};
use std::{
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
pub(super) struct Workspace {
    session: Option<Session>,
    epoch: Option<Instant>,
    mock_time: Option<Duration>,
}

impl Workspace {
    pub(super) fn playing(&self) -> bool { self.session.is_some() }

    fn now(&self) -> Duration {
        self.mock_time
            .or_else(|| self.epoch.map(|epoch| epoch.elapsed()))
            .unwrap_or_default()
    }
}

struct Pending {
    index: usize,
    cancelled: Arc<AtomicBool>,
    reply: mpsc::Receiver<Result<SlideFrame>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

struct Session {
    catalogue: PathBuf,
    slides: Vec<PhotoId>,
    playback: Playback,
    size: [u32; 2],
    saved_edits: Option<mpsc::Receiver<()>>,
    was_fullscreen: bool,
    compositor: Compositor,
    prefetch: Prefetch,
    last_frame: Option<(usize, usize, f32, Color)>,
}

#[derive(Default)]
struct Prefetch {
    pending: Option<Pending>,
    ready: HashMap<usize, SlideFrame>,
    failed: HashMap<usize, String>,
}

impl Session {
    fn reset_size(&mut self, size: [u32; 2]) {
        self.size = size;
        self.prefetch = Prefetch::default();
        self.last_frame = None;
        self.playback.reset_frame();
    }

    fn prefetch(&mut self, send: &mpsc::Sender<Req>) {
        let Some(index) = self.prefetch.next_request(&self.playback) else {
            return;
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let (reply, receive) = mpsc::channel();
        let request = RenderRequest {
            catalogue: self.catalogue.clone(),
            id: self.slides[index],
            size: self.size,
            core: self.compositor.core.clone(),
            cancelled: cancelled.clone(),
            reply,
        };
        if send.send(Req::SlideshowFrame(Box::new(request))).is_ok() {
            self.prefetch.pending = Some(Pending {
                index,
                cancelled,
                reply: receive,
            });
        } else {
            self.prefetch
                .failed
                .insert(index, "Render worker stopped".into());
        }
    }
}

impl Prefetch {
    fn collect(&mut self) {
        let Some(pending) = &self.pending else { return };
        let result = match pending.reply.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Render worker stopped".into()),
        };
        let index = pending.index;
        self.pending = None;
        match result {
            Ok(frame) => {
                self.ready.insert(index, frame);
            }
            Err(error) => {
                self.failed.insert(index, error.to_string());
            }
        }
    }

    fn next_request(&mut self, playback: &Playback) -> Option<usize> {
        self.ready
            .retain(|index, _| playback.priority().any(|keep| *index == keep));
        self.failed
            .retain(|index, _| playback.priority().any(|keep| *index == keep));
        let next = playback
            .priority()
            .find(|i| !self.ready.contains_key(i) && !self.failed.contains_key(i));
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| Some(pending.index) != next)
        {
            self.pending = None;
        }
        next.filter(|_| self.pending.is_none())
    }
}

#[test]
fn skip_cancels_pending_prefetch_and_prioritizes_the_target() {
    let mut playback = Playback::new(8, Duration::ZERO);
    playback.shown = Some(0);
    let (stale_reply, reply) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let mut prefetch = Prefetch {
        pending: Some(Pending {
            index: 1,
            cancelled: cancelled.clone(),
            reply,
        }),
        ..Default::default()
    };
    playback.step(1);
    assert!(prefetch.next_request(&playback).is_none());
    assert!(!cancelled.load(Ordering::Relaxed));
    playback.step(1);
    assert_eq!(prefetch.next_request(&playback), Some(2));
    assert!(cancelled.load(Ordering::Relaxed));
    assert!(stale_reply.send(Err("stale render".into())).is_err());
    assert_eq!(playback.shown, Some(0));
}

impl Controller {
    pub(super) fn wire_slideshow(self: &Rc<Self>, ui: &MainWindow) {
        let view = ui.global::<SlideshowState>();
        let ctrl = self.clone();
        view.on_open(move |play| ctrl.open_slideshow(play));
        let ctrl = self.clone();
        view.on_play(move || ctrl.start_slideshow());
        let ctrl = self.clone();
        view.on_close(move || ctrl.close_slideshow());
        let ctrl = self.clone();
        view.on_pause(move || {
            let mut workspace = ctrl.slideshow.borrow_mut();
            let now = workspace.now();
            if let Some(session) = &mut workspace.session {
                session.playback.toggle_pause(now);
            }
            drop(workspace);
            ctrl.pump_slideshow();
        });
        let ctrl = self.clone();
        view.on_step(move |step| {
            if let Some(session) = &mut ctrl.slideshow.borrow_mut().session {
                session.playback.step(step.signum() as isize);
            }
            ctrl.pump_slideshow();
        });
    }

    fn open_slideshow(&self, play: bool) {
        let Some(ui) = self.ui.upgrade() else { return };
        let view = ui.global::<SlideshowState>();
        let library_error = self.ensure_library().err();
        let (collection, selected) = self.library.borrow().as_ref().map_or((0, 0), |library| {
            let model = &library.model;
            (
                model.order.len(),
                model
                    .order
                    .iter()
                    .filter(|id| model.selection.contains(**id))
                    .count(),
            )
        });
        view.set_collection_count(collection as i32);
        view.set_selection_count(selected as i32);
        view.set_collection(selected == 0);
        view.set_message(match library_error {
            Some(error) => error.to_string().into(),
            None if collection == 0 => "Add photos to the current Library collection".into(),
            None => "".into(),
        });
        ui.set_slideshow_mode(true);
        ui.set_cmd_open(false);
        ui.set_settings_open(false);
        ui.invoke_focus_keys();
        if play && collection != 0 {
            self.start_slideshow();
        }
    }

    fn start_slideshow(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let view = ui.global::<SlideshowState>();
        if !ui.get_slideshow_mode() || view.get_playing() {
            return;
        }
        let mut workspace = self.slideshow.borrow_mut();
        let library = self.library.borrow();
        let Some(library) = library.as_ref() else {
            return;
        };
        let model = &library.model;
        let mut slides: Vec<_> = model
            .order
            .iter()
            .copied()
            .filter(|id| view.get_collection() || model.selection.contains(*id))
            .collect();
        if slides.is_empty() {
            return;
        }
        let Some(core) = engine_core() else {
            view.set_message("Slideshow playback needs the wgpu renderer".into());
            return;
        };
        let saved_edits = match self.edit_storage.borrow().fence() {
            Ok(fence) => fence,
            Err(error) => {
                view.set_message(error.into());
                return;
            }
        };
        if view.get_shuffled() {
            let seed = workspace.mock_time.unwrap_or_else(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
            });
            shuffle(&mut slides, seed.as_nanos() as u64);
        }
        workspace.epoch = Some(Instant::now());
        let was_fullscreen = ui.window().is_fullscreen();
        if !self.offscreen {
            ui.window().set_fullscreen(true);
        }
        view.set_playing(true);
        view.set_paused(false);
        view.set_caption_text("".into());
        view.set_message("Preparing slideshow…".into());
        view.set_frame_id(0);
        view.set_slide_number(0);
        view.set_slide_count(slides.len() as i32);
        workspace.session = Some(Session {
            catalogue: model.catalogue.store().to_owned(),
            playback: Playback::new(slides.len(), workspace.now()),
            slides,
            size: [0; 2],
            was_fullscreen,
            saved_edits: Some(saved_edits),
            compositor: match crate::library_viewport::catch_shared_gpu(|| Compositor::new(core)) {
                Ok(compositor) => compositor,
                Err(error) => {
                    view.set_message(error.into());
                    view.set_playing(false);
                    return;
                }
            },
            prefetch: Prefetch::default(),
            last_frame: None,
        });
        ui.invoke_focus_keys();
    }

    fn close_slideshow(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        if let Some(session) = self.slideshow.borrow_mut().session.take() {
            if !self.offscreen {
                ui.window().set_fullscreen(session.was_fullscreen);
            }
        }
        let view = ui.global::<SlideshowState>();
        view.set_playing(false);
        view.set_frame(Image::default());
        ui.set_slideshow_mode(false);
        ui.invoke_focus_keys();
    }

    pub(crate) fn slideshow_mock_time(&self, time: Duration) {
        self.slideshow.borrow_mut().mock_time = Some(time);
        self.pump_slideshow();
    }

    pub(super) fn pump_slideshow(&self) -> bool {
        let mut workspace = self.slideshow.borrow_mut();
        let now = workspace.now();
        let Some(session) = &mut workspace.session else {
            return false;
        };
        let Some(ui) = self.ui.upgrade() else {
            return false;
        };
        let view = ui.global::<SlideshowState>();
        if let Some(fence) = &session.saved_edits {
            match fence.try_recv() {
                Ok(()) => session.saved_edits = None,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => {
                    view.set_message("Could not finish saving edits".into());
                    return false;
                }
            }
        }
        let size = ui.window().size();
        let size = [size.width, size.height];
        if size.contains(&0) {
            return false;
        }
        if size.iter().any(|side| {
            *side
                > session
                    .compositor
                    .core
                    .device
                    .limits()
                    .max_texture_dimension_2d
        }) {
            view.set_message("This screen exceeds the GPU texture size limit".into());
            return false;
        }
        if session.size != size {
            session.reset_size(size);
            view.set_frame(Image::default());
            view.set_caption_text("".into());
            view.set_slide_number(0);
        }
        session.prefetch.collect();
        let duration = Duration::from_secs(view.get_seconds().clamp(1, 60) as u64);
        session.playback.tick(now, duration, |index| {
            session.prefetch.ready.contains_key(&index)
        });
        session.prefetch(&self.worker.tx);
        let target = session.playback.target;
        let message = if let Some(error) = session.prefetch.failed.get(&target) {
            session.playback.paused = true;
            format!(
                "Slide {}: {error} · Use the arrow keys to continue",
                target + 1
            )
        } else if !session.prefetch.ready.contains_key(&target) {
            format!(
                "Preparing slide {} of {}…",
                target + 1,
                session.slides.len()
            )
        } else {
            String::new()
        };
        if view.get_message() != message.as_str() {
            view.set_message(message.into());
        }
        if view.get_paused() != session.playback.paused {
            view.set_paused(session.playback.paused);
        }
        let Some((shown, next, progress)) = session.playback.presentation() else {
            return false;
        };
        let backdrop = view.get_backdrop();
        let key = (shown, next, progress, backdrop);
        if session.last_frame == Some(key) {
            return false;
        }
        let current = &session.prefetch.ready[&shown];
        let incoming = &session.prefetch.ready[&next];
        let caption = if progress >= 0.5 { next } else { shown };
        if view.get_slide_number() != caption as i32 + 1 {
            view.set_caption_text(session.prefetch.ready[&caption].caption.as_str().into());
            view.set_slide_number(caption as i32 + 1);
        }
        if let Ok(Some(texture)) = crate::library_viewport::catch_shared_gpu(|| {
            session.compositor.present(
                size,
                &current.texture,
                &incoming.texture,
                progress,
                backdrop,
            )
        }) {
            view.set_frame(
                Image::try_from(texture).expect("slideshow uses a Slint-compatible texture"),
            );
        }
        session.last_frame = Some(key);
        view.set_frame_id(view.get_frame_id().wrapping_add(1));
        ui.window().request_redraw();
        true
    }
}
