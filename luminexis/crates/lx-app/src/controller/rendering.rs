use super::{Controller, RowData};
use super::photo_controls::TileBatch;
use crate::MainWindow;
use crate::worker::Req;
use lx_semantic::RenderingCharacter as Character;
use lx_semantic::rendering::SIGMOID;
use slint::{Model, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::Instant;

pub(super) struct Compare {
    pub batch: TileBatch<4>,
    focused: Option<usize>,
}

impl Compare {
    pub fn selection(&self) -> Option<usize> {
        self.focused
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
            "compare" | "characters" | "compare characters" | "compare renderings" | "rendering" => return Some(Self::Compare(None)),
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
        ui.on_compare_open_requested(move || {
            if c.inner.borrow().compare.is_some() { c.close_compare(); }
            else { c.open_compare(None); }
        });
        let c = self.clone();
        ui.on_character_selected(move |n| {
            if let Some(&character) = Character::ALL.get(n as usize) { c.set_character(character); }
        });
        let c = self.clone();
        ui.on_compare_close_requested(move || c.close_compare());
        let c = self.clone();
        ui.on_compare_move(move |delta| c.move_compare(delta));
        let c = self.clone();
        ui.on_compare_apply(move |n| c.apply_compare(n as usize));
        let c = self.clone();
        ui.on_reset_character(move || c.edit(|s| {
            for p in s.character().params() { s.reset_rendering(p); }
        }));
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
        if self.auto_wb_pending() {
            return;
        }
        self.clear_harmony_preview();
        self.clear_river();
        self.clear_range();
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


    fn move_compare(&self, delta: i32) {
        let mut inner = self.inner.borrow_mut();
        let first = Character::ALL.iter().position(|&c| c == inner.state.character()).unwrap();
        if let Some(compare) = &mut inner.compare {
            let current = compare.selection().unwrap_or(first);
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
                self.close_compare();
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
                    if param.is_some_and(|n| n < 4) { ui.set_basic_open(true); }
                    ui.invoke_focus_rendering(param.map_or(-1, |n| n as i32));
                }
            }
        }
        true
    }

    fn adjust_rendering(&self, n: usize, v: f64, commit: bool) {
        let Some(p) = self.state().character().params().get(n) else { return };
        if !self.is_loaded() || !reason(&self.state(), p).is_empty() { return; }
        let native = self.state().rendering_from_display(p, v);
        self.inner.borrow_mut().state.set_rendering(p, native);
        if commit {
            self.commit_current();
        } else {
            self.sync_render(false, Instant::now());
            self.show_all();
        }
    }

    fn reset_rendering(&self, n: usize) {
        if let Some(p) = self.state().character().params().get(n) {
            self.edit(|state| {
                state.set_rendering(p, state.rendering_neutral(p));
                state.reset_rendering(p);
            });
        }
    }

    fn type_rendering(&self, n: usize, text: &str) {
        let Some(p) = self.state().character().params().get(n) else { return };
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
        while self.rendering_rows.row_count() > active.params().len() {
            self.rendering_rows.remove(self.rendering_rows.row_count()-1);
        }
        let mut section = None;
        for (n, p) in active.params().iter().enumerate() {
            let value = state.rendering_value(p);
            let neutral = state.rendering_neutral(p);
            let factor = p.display_factor;
            let display = state.rendering_to_display(p, value);
            let (lo, hi) = p.soft_limits();
            let text = if let Some(name) = p.choices.get(value as usize) {
                SharedString::from(*name)
            } else {
                let s = format!("{display:.*}", if display.abs() < 1. { 4 } else { 2 });
                format!("{}{}", s.trim_end_matches('0').trim_end_matches('.'), p.units).into()
            };
            let row = RowData {
                label: short_label(p).into(), minimum: state.rendering_to_display(p, lo.min(value)) as f32,
                maximum: state.rendering_to_display(p, hi.max(value)) as f32, neutral: state.rendering_to_display(p, neutral) as f32,
                step: if p.field=="curve_pivot_x" {0.1} else {(p.step * factor) as f32}, units: p.units.into(),
                value: display as f32, text, changed: value != neutral,
            };
            // As in darktable, a control another one switches off is hidden.
            let shown = p.section.is_some() && reason(state, p).is_empty();
            let heading = if shown && !p.basic() && section != p.section {
                section = p.section;
                heading(p.section.unwrap_or_default())
            } else { "" };
            let row = crate::MapperRow {
                data: row, basic: p.basic(), shown, heading: heading.into(),
                choices: self.rendering_rows.row_data(n)
                    .filter(|r| r.choices.iter().eq(p.choices.iter().copied()))
                    .map(|r| r.choices).unwrap_or_else(|| ModelRc::new(VecModel::from(
                        p.choices.iter().map(|&c| SharedString::from(c)).collect::<Vec<_>>()))),
            };
            match self.rendering_rows.row_data(n) {
                None => self.rendering_rows.push(row),
                Some(current) if current != row => self.rendering_rows.set_row_data(n, row),
                _ => {}
            }
        }
    }
}

fn heading(section: &'static str) -> &'static str {
    match section {
        "Input exposure range" => "Exposure range",
        "Basic curve parameters" => "Curve pivot",
        "Advanced curve parameters" => "Curve ends",
        // Base curve's only other group repeats the character's name.
        "Curve" => "",
        other => other,
    }
}

/// The panel is narrow. Search and transfer keep the full names.
fn short_label(p: &lx_semantic::RenderingParam) -> &'static str {
    match p.label {
        "White relative exposure" => "White exposure",
        "Black relative exposure" => "Black exposure",
        "Dynamic range scaling" => "Range scaling",
        "Pivot relative exposure" => "Pivot exposure",
        "Pivot target output" => "Pivot output",
        "Keep the pivot on the diagonal" => "Pivot on diagonal",
        "Curve y gamma" => "Curve gamma",
        "Disable adjustments" => "Bypass primaries",
        "Master purity boost" => "Master purity",
        "Master rotation reversal" => "Master rotation",
        "Red purity boost" => "Red purity",
        "Green purity boost" => "Green purity",
        "Blue purity boost" => "Blue purity",
        "Red reverse rotation" => "Red rotation",
        "Green reverse rotation" => "Green rotation",
        "Blue reverse rotation" => "Blue rotation",
        "Middle gray luminance" => "Middle gray",
        "Enable highlight reconstruction" => "Rebuild highlights",
        "Structure ↔ texture" => "Texture balance",
        "Bloom ↔ reconstruct" => "Detail balance",
        "Gray ↔ colorful details" => "Color balance",
        "Shadows ↔ highlights balance" => "Tonal balance",
        "Extreme luminance saturation" => "Extreme saturation",
        "Target black luminance" => "Target black",
        "Target white luminance" => "Target white",
        "Preserve chrominance" => "Preserve color",
        "Contrast in highlights" => "Highlight contrast",
        "Contrast in shadows" => "Shadow contrast",
        "Use custom middle-gray values" => "Custom middle gray",
        "Auto adjust hardness" => "Auto hardness",
        "Iterations of high-quality reconstruction" => "Rebuild passes",
        "Add noise in highlights" => "Highlight noise",
        "Type of noise" => "Noise type",
        other => other,
    }
}

fn reason(state: &lx_semantic::SemanticState, p: &lx_semantic::RenderingParam) -> &'static str {
    let value = |f: &str| p.character.param(f).map_or(0., |q| state.rendering_value(q));
    match p.field {
        "preserve_color" => if value("version") == 4. { "Managed by color science v7" } else { "" },
        _ if p.character == Character::Sigmoid && (p.field == "hue_preservation" || p.section == Some("Primaries")) && value("color_processing") != 0. => "Select Per channel processing",
        "reconstruct_threshold"|"reconstruct_feather"|"high_quality_reconstruction"|"noise_level"|"noise_distribution"
            if value("enable_highlight_reconstruction")==0. => "Enable highlight reconstruction",
        "noise_distribution" if value("noise_level")==0. => "Increase highlight noise",
        _ if p.character==Character::AgX && p.section==Some("After tone mapping") && value("disable_primaries_adjustments")!=0. => "Enable primary adjustments",
        _ if p.visible(value) => "",
        _ => match p.gate.unwrap().0 {
            "auto_gamma" => "Turn off diagonal pivot",
            "custom_grey" => "Enable custom middle gray",
            "auto_hardness" => "Turn off auto hardness",
            "exposure_fusion" => "Select two or three exposures",
            "disable_primaries_adjustments" => "Enable primary adjustments",
            "completely_reverse_primaries" => "Turn off Reverse all",
            _ => "Enable highlight reconstruction",
        }
    }
}
