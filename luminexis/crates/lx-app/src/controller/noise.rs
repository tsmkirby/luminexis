use super::{Controller, MainWindow};
use lx_semantic::{Noise, NoiseMode};
use slint::ComponentHandle;
use std::{cell::Cell, rc::Rc, time::Instant};

impl Controller {
    pub(super) fn show_noise(ui: &MainWindow, noise: Noise) {
        ui.set_noise_mode(noise.mode as i32);
        ui.set_ai_tier(noise.tier.into());
        ui.set_ai_luma_summary((noise.ai_luma.map(i32::from).unwrap_or(ui.get_ai_default()) + 50) / 100);
        ui.set_ai_color_summary(noise.ai_color.into());
        ui.set_noise_count(
            i32::from(noise.mode != NoiseMode::Off)
                + i32::from(noise.luminance != 50)
                + i32::from(noise.color != 50)
                + i32::from(noise.ai_color != 100)
                + i32::from(noise.tier != 1)
                + i32::from(
                    noise
                        .ai_luma
                        .is_some_and(|v| i32::from(v) != ui.get_ai_default()),
                ),
        );
        if noise.mode == NoiseMode::Ai {
            ui.set_noise_luminance(
                (noise.ai_luma.map(i32::from).unwrap_or(ui.get_ai_default()) + 50) / 100,
            );
            ui.set_noise_color(noise.ai_color.into());
            return;
        }
        ui.set_noise_luminance(noise.luminance.into());
        ui.set_noise_color(noise.color.into());
    }

    pub(super) fn wire_noise(self: &Rc<Self>, ui: &MainWindow) {
        self.wire_ai_noise(ui);
        let start = Rc::new(Cell::new(None));
        let c = self.clone();
        let drag = start.clone();
        ui.on_noise_select(move |mode| {
            if !c.ui.upgrade().is_some_and(|ui| ui.get_noise_raw()) {
                return;
            }
            drag.set(None);
            let Some(ui) = c.ui.upgrade() else { return };
            if mode == 2 {
                c.request_ai_noise(&ui, ui.get_ai_tier() as u8);
                return;
            }
            c.stop_ai_noise(&ui, "");
            c.edit(|state| {
                let mut noise = state.noise();
                match mode {
                    -1 => noise = Noise::default(),
                    0 => noise.mode = NoiseMode::Off,
                    1 => noise.mode = NoiseMode::Profiled,
                    _ => return,
                }
                state.set_noise(noise);
            });
        });
        let c = self.clone();
        let drag = start.clone();
        ui.on_noise_adjust(move |i, value, commit| {
            if !c.is_loaded() || !value.is_finite() {
                return;
            }
            let mut noise = c.inner.borrow().state.noise();
            if noise.mode == NoiseMode::Off {
                return;
            }
            if !commit && drag.get().is_none() {
                drag.set(Some(noise));
            }
            let value = value.round().clamp(0., 100.) as u8;
            match i {
                0 if noise.mode == NoiseMode::Ai => noise.ai_luma = Some(u16::from(value) * 100),
                1 if noise.mode == NoiseMode::Ai => noise.ai_color = value,
                0 => noise.luminance = value,
                1 => noise.color = value,
                _ => return,
            }
            if commit {
                drag.set(None);
                c.edit(|state| state.set_noise(noise));
            } else {
                c.noise_live(noise);
            }
        });
        let c = self.clone();
        ui.on_noise_cancel(move || {
            if let Some(noise) = start.take() {
                c.noise_live(noise);
            }
        });
        let weak = ui.as_weak();
        ui.on_noise_typed(move |i, text| {
            if let Some(ui) = weak.upgrade()
                && let Ok(v) = text.trim().parse()
            {
                ui.invoke_noise_adjust(i, v, true);
            }
        });
    }

    fn noise_live(&self, noise: Noise) {
        self.inner.borrow_mut().state.set_noise(noise);
        self.sync_slider(Instant::now());
        if let Some(ui) = self.ui.upgrade() {
            Self::show_noise(&ui, noise);
        }
    }
}

use crate::ai_denoise as ai;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[derive(Default)]
pub(super) struct Panel {
    pub(super) restoring: Option<u8>,
    starting: Noise,
    notice: Option<String>,
    path: Option<PathBuf>,
    job: Option<Job>,
}
struct Job {
    stop: Arc<AtomicBool>,
    progress: mpsc::Receiver<String>,
    done: mpsc::Receiver<Result<(), String>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Controller {
    fn wire_ai_noise(self: &Rc<Self>, ui: &MainWindow) {
        ui.set_ai_cache(ai::limit() as i32);
        let weak = ui.as_weak();
        ui.on_ai_cache_selected(move |gb| {
            if !(0..=1000).contains(&gb) {
                return;
            }
            let dir = ai::folder();
            if std::fs::create_dir_all(&dir)
                .and_then(|_| std::fs::write(dir.join("limit-gb"), gb.to_string()))
                .is_ok()
            {
                if let Some(ui) = weak.upgrade() {
                    ui.set_ai_cache(gb)
                }
                std::thread::spawn(move || ai::trim(&dir, gb as u64 * 1_000_000_000));
            }
        });
        let c = self.clone();
        ui.on_ai_action(move |action| {
            let Some(ui) = c.ui.upgrade() else { return };
            match action {
                0..=2 => c.request_ai_noise(&ui, action as u8),
                3 if !ui.get_ai_license().is_empty() => c.start_ai_noise(&ui),
                -1 => c.stop_ai_noise(
                    &ui,
                    if ui.get_ai_running() {
                        "Cancelled"
                    } else {
                        "Model download declined"
                    },
                ),
                _ => {}
            }
        });
    }

    pub(super) fn stop_ai_noise(&self, ui: &MainWindow, note: &str) {
        let restoring = if note.is_empty() {
            None
        } else {
            self.ai_noise.borrow().restoring
        };
        *self.ai_noise.borrow_mut() = Panel {
            restoring,
            ..Default::default()
        };
        ui.set_ai_license("".into());
        ui.set_ai_pending(-1);
        ui.set_ai_running(false);
        ui.set_ai_note(note.into());
    }

    pub(super) fn check_ai_state(&self, noise: Noise) {
        let panel = self.ai_noise.borrow();
        let stale = match panel.restoring {
            Some(t) => !ai::wanted(noise) || noise.tier != t,
            None => panel.path.is_some() && panel.starting != noise,
        };
        drop(panel);
        if stale && let Some(ui) = self.ui.upgrade() {
            self.stop_ai_noise(&ui, "");
        }
    }

    pub(super) fn restore_ai_noise(&self, tier: u8) {
        let Some(ui) = self.ui.upgrade() else { return };
        let noise = self.inner.borrow().state.noise();
        if !ai::wanted(noise)
            || noise.tier != tier
            || !ui.get_noise_raw()
            || self.ai_noise.borrow().restoring == Some(tier)
            || self.ai_noise.borrow().path.is_some()
        {
            return;
        }
        let Some(path) = self.inner.borrow().shell.active_path().map(PathBuf::from) else {
            return;
        };
        *self.ai_noise.borrow_mut() = Panel {
            path: Some(path),
            starting: noise,
            restoring: Some(tier),
            ..Default::default()
        };
        ui.set_ai_pending(tier.into());
        self.start_ai_noise(&ui);
    }

    pub(super) fn request_ai_noise(&self, ui: &MainWindow, t: u8) {
        if !self.is_loaded() || !ui.get_noise_raw() {
            return;
        }
        self.stop_ai_noise(ui, "");
        let Some(path) = self.inner.borrow().shell.active_path().map(PathBuf::from) else {
            return;
        };
        self.ai_noise.borrow_mut().path = Some(path);
        self.ai_noise.borrow_mut().starting = self.inner.borrow().state.noise();
        ui.set_ai_pending(t.into());
        match ai::model(ai::tier(t), ui.get_ai_xtrans()).and_then(|m| Ok((m, ai::notice(m)?))) {
            Ok((m, Some(note))) => {
                ui.set_ai_size(format!("{:.1} MB", m.bytes() as f64 / 1e6).into());
                ui.set_ai_license_name(m.license.name.into());
                // Reflow printed paragraphs only for display. Consent still uses the original bytes.
                let text = note
                    .split("\n\n")
                    .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "))
                    .collect::<Vec<_>>()
                    .join("\n\n");
                ui.set_ai_license(text.into());
                self.ai_noise.borrow_mut().notice = Some(note);
            }
            Ok((_, None)) => self.start_ai_noise(ui),
            Err(e) => self.stop_ai_noise(ui, &e),
        }
    }

    fn start_ai_noise(&self, ui: &MainWindow) {
        let mut panel = self.ai_noise.borrow_mut();
        let Some(source) = self.auto_wb.sensor.borrow().upgrade() else {
            drop(panel);
            self.stop_ai_noise(ui, "Photo is no longer open");
            return;
        };
        let consent = panel.notice.take();
        ui.set_ai_license("".into());
        ui.set_ai_running(true);
        ui.set_ai_note("Preparing RAW…".into());
        let tier = ui.get_ai_pending() as u8;
        let key = ai::PairKey::new(&source, tier, self.inner.borrow().state.chromatic_aberration().raw);
        let stop = Arc::new(AtomicBool::new(false));
        let (send, progress) = mpsc::channel();
        let (finish, done) = mpsc::channel();
        panel.job = Some(Job {
            stop: stop.clone(),
            progress,
            done,
        });
        let render = self.worker.tx.clone();
        std::thread::spawn(move || {
            if ai::small_card(lx_ai::runtime::webgpu_card_memory()) {
                let (release, ready) = mpsc::channel();
                if render
                    .send(crate::worker::Req::ReleaseAiSpare(release))
                    .is_ok()
                {
                    let _ = ready.recv();
                }
            }
            drop(render);
            let result = ai::prepare(&source, key, consent.as_deref(), &stop, &|line| {
                let _ = send.send(line);
            })
            .map(|pair| {
                if !stop.load(Ordering::Relaxed) {
                    ai::publish(&source, key, pair);
                }
            });
            let _ = finish.send(result);
        });
    }

    pub(super) fn pump_ai_noise(&self) {
        let panel = self.ai_noise.borrow();
        let Some(path) = &panel.path else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        let stale = {
            let inner = self.inner.borrow();
            inner.shell.loading()
                || inner.shell.active_path() != Some(path.as_path())
                || if let Some(t) = panel.restoring {
                    let n = inner.state.noise();
                    !ai::wanted(n) || n.tier != t
                } else {
                    inner.state.noise() != panel.starting
                }
        };
        if stale {
            drop(panel);
            self.stop_ai_noise(&ui, "");
            return;
        }
        let Some(job) = &panel.job else { return };
        if let Some(note) = job.progress.try_iter().last() {
            ui.set_ai_note(note.into());
        }
        let result = match job.done.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("AI denoise stopped".to_owned()),
            Ok(r) => r,
        };
        let restoring = panel.restoring.is_some() || (ai::wanted(panel.starting) && panel.starting.tier == ui.get_ai_pending() as u8);
        drop(panel);
        let tier = ui.get_ai_pending() as u8;
        match result {
            Err(e) if restoring && e == ai::NEED_MODEL => {
                self.request_ai_noise(&ui, tier);
                self.ai_noise.borrow_mut().restoring = Some(tier);
            }
            Err(e) => self.stop_ai_noise(&ui, &e),
            Ok(()) => {
                let note = ui.get_ai_note();
                self.stop_ai_noise(
                    &ui,
                    if note.starts_with("Runs on") {
                        note.as_str()
                    } else {
                        "Saved AI result"
                    },
                );
                if restoring {
                    self.ai_noise.borrow_mut().restoring = None;
                    {
                        let mut inner = self.inner.borrow_mut();
                        inner.last_sent = None;
                        inner.shown_state = None;
                    }
                    self.invalidate_ai_detail(&ui);
                    self.sync_render(true, Instant::now());
                    self.show_all();
                    return;
                }
                self.edit(|state| {
                    let mut n = state.noise();
                    n.mode = NoiseMode::Ai;
                    n.tier = tier;
                    n.ai_luma.get_or_insert(ui.get_ai_default() as u16);
                    state.set_noise(n);
                });
            }
        }
    }
}
