use crate::export::{Result, Settings, Size};
use lx_core::ImageF32;
use lx_library::{Catalogue, Flag, ImportedXmp, PhotoId};
use lx_pipe::gpu::Core;
use lx_semantic::SemanticState;
use slint::wgpu_30::wgpu;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

mod gpu;
pub(crate) use gpu::Compositor;

const FADE: Duration = Duration::from_millis(450);

pub(crate) struct Playback {
    pub target: usize,
    pub shown: Option<usize>,
    pub paused: bool,
    len: usize,
    last_tick: Duration,
    dwell: Duration,
    fade: Option<Fade>,
}

struct Fade {
    to: usize,
    elapsed: Duration,
    held: bool,
}

impl Playback {
    pub fn new(len: usize, now: Duration) -> Self {
        Self {
            target: 0,
            shown: None,
            paused: false,
            len,
            last_tick: now,
            dwell: Duration::ZERO,
            fade: None,
        }
    }

    pub fn step(&mut self, direction: isize) {
        self.target = self
            .target
            .saturating_add_signed(direction)
            .min(self.len - 1);
        self.paused = true;
        self.dwell = Duration::ZERO;
        if let Some(fade) = &mut self.fade {
            fade.held = false;
        }
    }

    pub fn toggle_pause(&mut self, now: Duration) {
        self.last_tick = now;
        self.paused = !self.paused;
        if let Some(fade) = &mut self.fade {
            fade.held = self.paused;
        }
    }

    pub fn reset_frame(&mut self) {
        self.shown = None;
        self.fade = None;
        self.dwell = Duration::ZERO;
    }

    pub fn tick(&mut self, now: Duration, duration: Duration, ready: impl Fn(usize) -> bool) {
        let delta = now.saturating_sub(self.last_tick);
        self.last_tick = now;
        if let Some(fade) = &mut self.fade {
            if !fade.held {
                fade.elapsed += delta;
            }
            if fade.elapsed < FADE {
                return;
            }
            self.shown = Some(fade.to);
            self.fade = None;
            self.dwell = Duration::ZERO;
        } else if !self.paused && self.shown == Some(self.target) {
            self.dwell += delta;
            if self.dwell >= duration {
                if self.target + 1 < self.len {
                    self.target += 1;
                } else {
                    self.paused = true;
                    self.dwell = Duration::ZERO;
                }
            }
        }
        if self.shown != Some(self.target) && ready(self.target) {
            if self.shown.is_some() {
                self.fade = Some(Fade {
                    to: self.target,
                    elapsed: Duration::ZERO,
                    held: false,
                });
            } else {
                self.shown = Some(self.target);
            }
        }
    }

    pub fn presentation(&self) -> Option<(usize, usize, f32)> {
        let shown = self.shown?;
        Some(match &self.fade {
            Some(fade) => (
                shown,
                fade.to,
                fade.elapsed.as_secs_f32() / FADE.as_secs_f32(),
            ),
            None => (shown, shown, 0.),
        })
    }

    /// Keep the active fade, two forward slides and the previous slide resident.
    pub fn priority(&self) -> impl Iterator<Item = usize> + '_ {
        [
            Some(self.target),
            self.target.checked_add(1),
            self.target.checked_add(2),
            self.target.checked_sub(1),
            self.shown,
            self.fade.as_ref().map(|fade| fade.to),
        ]
        .into_iter()
        .flatten()
        .filter(|&index| index < self.len)
    }
}

/// Fisher–Yates using SplitMix64 to give the session a stable shuffled order.
pub(crate) fn shuffle<T>(slides: &mut [T], mut seed: u64) {
    for i in (1..slides.len()).rev() {
        seed = seed.wrapping_add(0x9e3779b97f4a7c15);
        let mut bits = seed;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d049bb133111eb);
        bits ^= bits >> 31;
        slides.swap(i, ((u128::from(bits) * (i as u128 + 1)) >> 64) as usize);
    }
}

pub(crate) struct SlideFrame {
    pub texture: wgpu::Texture,
    pub caption: String,
}

pub struct RenderRequest {
    pub(crate) catalogue: PathBuf,
    pub(crate) id: PhotoId,
    pub(crate) size: [u32; 2],
    pub(crate) core: Core,
    pub(crate) cancelled: Arc<AtomicBool>,
    pub(crate) reply: mpsc::Sender<Result<SlideFrame>>,
}

impl RenderRequest {
    fn check(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err("Slideshow render cancelled".into());
        }
        Ok(())
    }

    pub(crate) fn render(
        &self,
        render: impl FnOnce(PathBuf, Option<&SemanticState>, &Settings) -> Result<(ImageF32, Vec<u8>)>,
    ) -> Result<SlideFrame> {
        self.check()?;
        let catalogue = Catalogue::open(&self.catalogue)?;
        let photo = catalogue
            .photo(self.id)?
            .filter(|photo| photo.present)
            .ok_or("Photo is missing")?;
        let path = photo.file.path;
        if photo.file.hash != lx_library::hash_file(&path)? {
            return Err("Photo changed on disk".into());
        }
        let history = catalogue.load_edit_history(self.id, SemanticState::decode_edit)?;
        let mut edit = history
            .steps
            .iter()
            .find(|step| step.id == history.cursor && step.id > 0)
            .map(|step| step.state.clone());
        if let Some(state) = edit.as_mut() {
            if crate::auto_wb::resolve_path(&path, state).unwrap_or(false) {
                let _ = crate::auto_wb::persist_current(catalogue.store(), self.id, state);
            }
        }
        let filename = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        let title = ImportedXmp::sidecar(&path)
            .ok()
            .flatten()
            .and_then(|xmp| xmp.title);
        self.check()?;
        let settings = Settings {
            size: Size::Fit(self.size[0], self.size[1]),
            dont_enlarge: false,
            ..Default::default()
        };
        let (image, _) = render(path, edit.as_ref(), &settings)?;
        self.check()?;
        let rating = if photo.decision.flag == Flag::Reject {
            "Rejected".into()
        } else {
            format!("{} / 5 stars", photo.decision.rating)
        };
        let caption = [title, Some(filename), Some(rating)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ·  ");
        let texture = gpu::upload(&self.core, image)?;
        self.check()?;
        Ok(SlideFrame { texture, caption })
    }
}
