use super::{Controller, RowData};
use super::photo_controls::TileBatch;
use crate::MainWindow;
use crate::worker::Req;
use lx_semantic::RenderingCharacter as Character;
use lx_semantic::rendering::SIGMOID;
use slint::{Image, Model, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::Instant;

pub(super) struct Compare {
    pub batch: TileBatch<4>,
    hovered: Option<usize>,
    focused: Option<usize>,
}

impl Compare {
    pub fn selection(&self) -> Option<usize> {
        self.hovered.or(self.focused)
    }

    pub fn image(&self) -> Option<Image> {
        self.batch.image(self.selection()?)
    }
}

#[derive(Clone, Copy)]
pub(super) enum RenderingTarget {
    Compare(Option<usize>),
    Advanced(Option<usize>),
}

impl RenderingTarget {
    pub fn find(text: &str) -> Option<Self> {
        let query = text.trim().to_ascii_lowercase();
        match query.as_str() {
            "compare characters" | "compare renderings" | "rendering" => return Some(Self::Compare(None)),
            "agx" => return Some(Self::Compare(Some(0))),
            "sigmoid" => return Some(Self::Compare(Some(1))),
            "filmic" | "filmic rgb" | "filmicrgb" => return Some(Self::Compare(Some(2))),
            "base curve" | "basecurve" => return Some(Self::Compare(Some(3))),
            "advanced" | "rendering advanced" | "sigmoid advanced" => return Some(Self::Advanced(None)),
            _ => {}
        }
        let qualified = query.strip_prefix("sigmoid ");
        SIGMOID.iter().position(|p| {
            p.key == query || p.field == query
                || p.label.eq_ignore_ascii_case(qualified.unwrap_or(&query))
                    && (qualified.is_some() || !p.label.eq_ignore_ascii_case("Contrast"))
        }).map(|n| Self::Advanced(Some(n)))
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Compare(None) => "Open Compare characters",
            Self::Compare(Some(n)) => Character::ALL[n].label(),
            Self::Advanced(None) => "Open Rendering Advanced",
            Self::Advanced(Some(n)) => SIGMOID[n].label,
        }
    }
}

impl Controller {
    pub(super) fn wire_rendering(self: &Rc<Self>, ui: &MainWindow) {
        let choices = |n: usize| ModelRc::new(VecModel::from(
            SIGMOID[n].choices.iter().map(|&name| SharedString::from(name)).collect::<Vec<_>>(),
        ));
        ui.set_sigmoid_processing_choices(choices(2));
        ui.set_sigmoid_primaries_choices(choices(4));
        let c = self.clone();
        ui.on_compare_open_requested(move || c.open_compare(None));
        let c = self.clone();
        ui.on_compare_close_requested(move || c.close_compare());
        let c = self.clone();
        ui.on_compare_hover(move |n, entered| c.hover_compare(n as usize, entered));
        let c = self.clone();
        ui.on_compare_move(move |delta| c.move_compare(delta));
        let c = self.clone();
        ui.on_compare_apply(move |n| c.apply_compare(n as usize));
        let c = self.clone();
        ui.on_rendering_live(move |n, v| c.adjust_rendering(n as usize, v as f64, false));
        let c = self.clone();
        ui.on_rendering_commit(move |n, v| c.adjust_rendering(n as usize, v as f64, true));
        let c = self.clone();
        ui.on_rendering_reset(move |n| c.reset_rendering(n as usize));
        let c = self.clone();
        ui.on_rendering_typed(move |n, t| c.type_rendering(n as usize, t.as_str()));
    }

    pub fn open_compare(&self, focus: Option<usize>) {
        if !self.is_loaded() {
            return;
        }
        self.close_variation(false);
        self.close_compare();
        let rev = self.worker.strip_rev.fetch_add(1, Ordering::Relaxed) + 1;
        let state = self.state();
        let states = Character::ALL.map(|c| {
            let mut candidate = state.clone();
            candidate.set_character(c);
            candidate
        });
        let batch = TileBatch::new(Character::ALL.map(|c| c.label().to_owned()));
        let tiles = batch.tiles.clone();
        self.inner.borrow_mut().compare = Some(Compare {
            batch,
            hovered: None,
            focused: focus.filter(|&n| n < Character::ALL.len()),
        });
        if let Some(ui) = self.ui.upgrade() {
            ui.set_compare_tiles(ModelRc::from(tiles));
            ui.set_compare_open(true);
            ui.set_mini_open(false);
            ui.invoke_focus_keys();
        }
        self.refresh_canvas();
        let _ = self.worker.tx.send(Req::Variants { rev, states: Vec::from(states) });
    }

    pub fn close_compare(&self) {
        if self.inner.borrow_mut().compare.take().is_none() {
            return;
        }
        self.worker.strip_rev.fetch_add(1, Ordering::Relaxed);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_compare_open(false);
            ui.set_compare_tiles(ModelRc::default());
        }
        self.refresh_canvas();
    }

    fn hover_compare(&self, n: usize, entered: bool) {
        if n >= Character::ALL.len() { return; }
        if let Some(compare) = &mut self.inner.borrow_mut().compare {
            if entered {
                compare.hovered = Some(n);
            } else if compare.hovered == Some(n) {
                compare.hovered = None;
            }
        }
        self.refresh_canvas();
    }

    fn move_compare(&self, delta: i32) {
        let mut inner = self.inner.borrow_mut();
        let first = Character::ALL.iter().position(|&c| c == inner.state.character()).unwrap();
        if let Some(compare) = &mut inner.compare {
            let current = compare.selection().unwrap_or(first);
            compare.hovered = None;
            compare.focused = Some((current as i32 + delta).rem_euclid(Character::ALL.len() as i32) as usize);
        }
        drop(inner);
        self.refresh_canvas();
    }

    pub fn compare_hashes(&self) -> [Option<u64>; 4] {
        self.inner.borrow().compare.as_ref().map_or([None; 4], |c| c.batch.hashes)
    }

    pub fn apply_compare(&self, n: usize) {
        if self.inner.borrow().compare.is_some() {
            if let Some(&character) = Character::ALL.get(n) {
                self.set_character(character);
            }
        }
    }

    pub fn set_character(&self, character: Character) {
        self.edit(|state| state.set_character(character));
    }

    pub(super) fn activate_rendering_target(&self, target: RenderingTarget) -> bool {
        match target {
            RenderingTarget::Compare(focus) => self.open_compare(focus),
            RenderingTarget::Advanced(param) => {
                self.close_compare();
                if param.is_some() && self.state().character() != Character::Sigmoid {
                    self.open_compare(Some(1));
                    return false;
                }
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_rendering_open(true);
                    ui.set_advanced_open(true);
                    ui.invoke_focus_rendering(param.map_or(-1, |n| n as i32));
                }
            }
        }
        true
    }

    fn adjust_rendering(&self, n: usize, v: f64, commit: bool) {
        let Some(p) = SIGMOID.get(n) else { return };
        if !self.is_loaded() || self.state().character() != Character::Sigmoid { return; }
        self.inner.borrow_mut().state.set_rendering(p, v / p.display_factor);
        if commit {
            self.commit_current();
        } else {
            self.sync_render(false, Instant::now());
            self.show_all();
        }
    }

    fn reset_rendering(&self, n: usize) {
        if let Some(p) = SIGMOID.get(n) {
            self.edit(|state| state.reset_rendering(p));
        }
    }

    fn type_rendering(&self, n: usize, text: &str) {
        let Some(p) = SIGMOID.get(n) else { return };
        let text = text.trim().trim_end_matches(p.units).trim();
        if let Some(choice) = p.choices.iter().position(|c| c.eq_ignore_ascii_case(text)) {
            self.adjust_rendering(n, choice as f64, true);
        } else if let Ok(v) = text.parse::<f64>() {
            self.adjust_rendering(n, v, true);
        }
        self.show_all();
    }

    pub(super) fn show_rendering(&self, state: &lx_semantic::SemanticState, ui: &MainWindow) {
        let active = state.character();
        ui.set_character_name(active.label().into());
        ui.set_character_index(Character::ALL.iter().position(|&c| c == active).unwrap() as i32);
        for (n, p) in SIGMOID.iter().enumerate() {
            let value = state.rendering_value(p);
            let neutral = state.rendering_neutral(p);
            let factor = p.display_factor;
            let display = value * factor;
            let text = if let Some(name) = p.choices.get(value as usize) {
                SharedString::from(*name)
            } else {
                let s = format!("{display:.4}");
                format!("{}{}", s.trim_end_matches('0').trim_end_matches('.'), p.units).into()
            };
            let row = RowData {
                label: p.label.into(), minimum: (p.min * factor) as f32,
                maximum: (p.max * factor) as f32, neutral: (neutral * factor) as f32,
                step: (p.step * factor) as f32, units: p.units.into(),
                value: display as f32, text, changed: value != neutral,
            };
            if n < self.rendering_rows.row_count() {
                self.rendering_rows.set_row_data(n, row);
            } else {
                self.rendering_rows.push(row);
            }
        }
    }
}
