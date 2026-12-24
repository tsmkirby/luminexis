//! Transfer editable settings while keeping the destination photo's defaults.

use super::*;

#[derive(Clone, Copy)]
pub enum Group {
    Light,
    TonePresence,
    Colour,
    Detail,
    Optics,
    Effects,
    Rendering,
    Masks,
    CropGeometry,
}

impl Group {
    pub const ALL: [Self; 9] = [
        Self::Light,
        Self::TonePresence,
        Self::Colour,
        Self::Detail,
        Self::Optics,
        Self::Effects,
        Self::Rendering,
        Self::Masks,
        Self::CropGeometry,
    ];

    pub const fn bit(self) -> u16 {
        1 << self as u16
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::TonePresence => "Tone / Presence",
            Self::Colour => "Colour",
            Self::Detail => "Detail",
            Self::Optics => "Optics",
            Self::Effects => "Effects",
            Self::Rendering => "Rendering character",
            Self::Masks => "Masks / Local layers",
            Self::CropGeometry => "Crop and geometry",
        }
    }

    pub fn available(self) -> bool {
        !matches!(self, Self::Effects)
    }
}

/// Crop and masks belong to one photo, so a batch copies them only when ticked
/// (LUMINEXIS_README.md, batch sync defaults).
pub const DEFAULT_GROUPS: u16 = Group::Light.bit()
    | Group::TonePresence.bit()
    | Group::Colour.bit()
    | Group::Detail.bit()
    | Group::Optics.bit()
    | Group::Rendering.bit();

impl SemanticState {
    pub fn same_transfer_bases(&self, other: &Self) -> bool {
        self.copied_exposure_base == other.copied_exposure_base
            && self.copied_wb_base == other.copied_wb_base
    }

    pub(crate) fn wb_writes(&self) -> Vec<NativeWrite> {
        if let Some(xy) = self.copied_wb_base {
            let (x, y) = if self.get(Temp) == 0.0 && self.get(Tint) == 0.0 {
                xy
            } else {
                wb::shift_xy(xy, self.get(Temp), self.get(Tint))
            };
            return [("illuminant", 7.0), ("x", x), ("y", y)]
                .into_iter()
                .map(|(field, value)| NativeWrite {
                    module: "channelmixerrgb",
                    field,
                    value,
                })
                .collect();
        }
        wb::compose_wb(
            &self.wb_preset,
            self.get(Temp),
            self.get(Tint),
            self.as_shot_xy,
            self.auto_xy,
        )
    }

    /// `before` limits Auto Sync to settings changed by the committed edit.
    pub fn transfer_from(&mut self, source: &Self, groups: u16, before: Option<&Self>) {
        let selected = |group: Group| groups & group.bit() != 0;
        for (group, ids) in [
            (
                Group::Light,
                &[Exposure, Highlights, Shadows, Whites, Blacks][..],
            ),
            (
                Group::TonePresence,
                &[Contrast, Vibrance, Saturation, Texture, Clarity, Dehaze][..],
            ),
        ] {
            if selected(group) {
                for &id in ids {
                    if before.is_none_or(|old| {
                        old.get(id) != source.get(id)
                            || (id == Exposure
                                && old.copied_exposure_base != source.copied_exposure_base)
                    }) {
                        self.set(id, source.get(id));
                        if id == Exposure {
                            let base = source
                                .copied_exposure_base
                                .unwrap_or(source.baseline.exposure);
                            let copied = (base != self.baseline.exposure).then_some(base);
                            if self.copied_exposure_base != copied {
                                self.copied_exposure_base = copied;
                                self.version += 1;
                            }
                        }
                    }
                }
            }
        }
        let previous = self.clone();
        if selected(Group::Colour) {
            if before.is_none_or(|old| {
                old.wb_preset != source.wb_preset
                    || old.copied_wb_base != source.copied_wb_base
                    || old.get(Temp) != source.get(Temp)
                    || old.get(Tint) != source.get(Tint)
            }) {
                self.wb_preset = source.wb_preset.clone();
                self.values[idx(Temp)] = source.get(Temp);
                self.values[idx(Tint)] = source.get(Tint);
                // The target keeps its own loaded temperature params, so pasting a camera preset and then
                // returning to As Shot restores this photo's coefficients, not the source photo's.
                self.copied_wb_base = match &source.wb_preset {
                    WbPreset::AsShot | WbPreset::Auto => {
                        let base = source.copied_wb_base.unwrap_or_else(|| {
                            source.wb_preset.xy(source.as_shot_xy, source.auto_xy)
                        });
                        let target = self.wb_preset.xy(self.as_shot_xy, self.auto_xy);
                        (base != target).then_some(base)
                    }
                    _ => None,
                };
            }
            for id in mixer::IDS {
                if before.is_none_or(|old| old.mixer(id) != source.mixer(id)) {
                    self.set_mixer(id, source.mixer(id));
                }
            }
            if before.is_none_or(|old| !old.same_grading(source)) {
                self.grades = source.grades;
                self.live = source.live;
                self.wheel = source.wheel;
            }
        }
        if selected(Group::Detail) {
            for id in sharpening::Control::ALL {
                if before.is_none_or(|old| old.sharpening.get(id) != source.sharpening.get(id)) {
                    self.sharpening.set(id, source.sharpening.get(id));
                }
            }
        }
        if selected(Group::Optics) {
            for id in defringe::Control::ALL {
                if before.is_none_or(|old| old.defringe.get(id) != source.defringe.get(id)) {
                    self.defringe.set(id, source.defringe.get(id));
                }
            }
        }
        if selected(Group::Rendering) {
            if before.is_none_or(|old| old.character != source.character) {
                self.character = source.character;
            }
            for p in RenderingCharacter::ALL.into_iter().flat_map(|c| c.params()) {
                if before.is_none_or(|old| old.rendering_value(p) != source.rendering_value(p)) {
                    self.set_rendering(p, source.rendering_value(p));
                }
            }
        }
        if selected(Group::Masks) && before.is_none_or(|old| old.mask_layers != source.mask_layers)
        {
            self.mask_layers.clone_from(&source.mask_layers);
        }
        if selected(Group::CropGeometry) && before.is_none_or(|old| old.geometry != source.geometry) {
            self.set_geometry(source.geometry);
        }
        if *self != previous && self.version == previous.version {
            self.version += 1;
        }
    }
}

#[test]
fn neutral_source_settings_keep_absolute_white_balance_and_exposure() {
    let mut source = SemanticState::default();
    source.baseline.exposure = 1.25;
    source.as_shot_xy = (0.3, 0.32);
    let root = SemanticState::default();
    let mut target = root.clone();
    target.transfer_from(&source, Group::Light.bit() | Group::Colour.bit(), None);
    let saved = target.encode_edit(Some(&root)).unwrap();
    let mut restored = SemanticState::decode_edit(&saved, Some(&root)).unwrap();
    assert_eq!(
        restored.compose(),
        vec![
            NativeWrite {
                module: "exposure",
                field: "exposure",
                value: 1.25
            },
            NativeWrite {
                module: "channelmixerrgb",
                field: "illuminant",
                value: 7.0
            },
            NativeWrite {
                module: "channelmixerrgb",
                field: "x",
                value: 0.3
            },
            NativeWrite {
                module: "channelmixerrgb",
                field: "y",
                value: 0.32
            },
        ]
    );
    restored.reset_wb();
    restored.reset(Exposure);
    assert!(restored.compose().is_empty());
    assert_eq!(restored.baseline, root.baseline);
    assert_eq!(restored.as_shot_xy, root.as_shot_xy);
}

#[test]
fn auto_sync_applies_changed_fields_only() {
    let mut before = SemanticState::default();
    before.set(Highlights, -5.0);
    let mut source = before.clone();
    source.set(Exposure, 2.0);
    let mut target = SemanticState::default();
    target.set(Highlights, 15.0);
    target.mask_layers.push(masks::Layer::new(1));
    target.transfer_from(&source, DEFAULT_GROUPS, Some(&before));
    assert_eq!(target.get(Highlights), 15.0);
    assert_eq!(target.get(Exposure), 2.0);
    assert_eq!(target.mask_layers.len(), 1);
}

/// Presence (Texture, Clarity, Dehaze) belongs to the Tone / Presence group: the
/// chooser has always listed it there, but the transfer skipped the three
/// controls, so Copy Settings and Sync dropped them silently.
#[test]
fn presence_controls_travel_with_tone_and_presence() {
    let mut source = SemanticState::default();
    source.set(Texture, 35.0);
    source.set(Clarity, -20.0);
    source.set(Dehaze, 60.0);
    let mut target = SemanticState::default();
    target.transfer_from(&source, Group::TonePresence.bit(), None);
    assert_eq!(target.get(Texture), 35.0);
    assert_eq!(target.get(Clarity), -20.0);
    assert_eq!(target.get(Dehaze), 60.0);
    // Presence composes through `presence::edits` rather than the scalar table.
    let modules: Vec<_> = super::presence::edits(&target)
        .map(|edit| edit.operation)
        .collect();
    assert_eq!(modules, ["atrous", "bilat", "hazeremoval"]);
    // Another group leaves them alone.
    let mut other = SemanticState::default();
    other.transfer_from(&source, Group::Detail.bit(), None);
    assert_eq!(other.get(Texture), 0.0);
}

/// Crop and geometry is a real editable value on the state now, so the chooser
/// offers it and a transfer carries the crop, the aspect lock and the rotation.
/// The default groups still leave it out, because a batch must not move one
/// photo's framing onto another.
#[test]
fn crop_and_geometry_is_available_and_transfers() {
    use geometry::{Aspect, Edit};
    assert!(Group::CropGeometry.available());
    assert_eq!(DEFAULT_GROUPS & Group::CropGeometry.bit(), 0);
    assert_eq!(DEFAULT_GROUPS & Group::Masks.bit(), 0);
    let mut edit = Edit::default();
    edit.set_crop([0.125, 0.25, 0.875, 0.75]);
    edit.aspect = Aspect::FourFive;
    edit.locked = true;
    edit.turn(true);
    edit.flip(true);
    let mut source = SemanticState::default();
    source.set_geometry(edit);
    let mut target = SemanticState::default();
    assert_ne!(target.geometry(), edit);
    target.transfer_from(&source, Group::CropGeometry.bit(), None);
    assert_eq!(target.geometry(), edit);
    // Auto Sync only moves a geometry that the committed edit changed.
    let before = target.clone();
    let mut moved = target.clone();
    let mut turned = edit;
    turned.turn(false);
    moved.set_geometry(turned);
    let mut destination = SemanticState::default();
    destination.set_geometry(edit);
    destination.transfer_from(&moved, Group::CropGeometry.bit(), Some(&before));
    assert_eq!(destination.geometry(), turned);
    let unchanged = destination.clone();
    destination.transfer_from(&before, Group::CropGeometry.bit(), Some(&before));
    assert_eq!(destination.geometry(), unchanged.geometry());
}

/// A plain Paste carries the default groups, and the default groups never
/// move a crop. The destination keeps its own framing, before and after the
/// source's crop changes.
#[test]
fn a_default_paste_leaves_the_destination_crop_alone() {
    use geometry::{Aspect, Edit};
    let mut own = Edit::default();
    own.set_crop([0.2, 0.2, 0.8, 0.8]);
    own.aspect = Aspect::Square;
    let mut destination = SemanticState::default();
    destination.set_geometry(own);
    let mut source = SemanticState::default();
    source.set(ControlId::Exposure, 0.75);
    let mut theirs = Edit::default();
    theirs.set_crop([0.01, 0.02, 0.5, 0.6]);
    theirs.turn(true);
    source.set_geometry(theirs);

    // Plain paste.
    let mut pasted = destination.clone();
    pasted.transfer_from(&source, DEFAULT_GROUPS, None);
    assert_eq!(pasted.geometry(), own, "a default paste moved the crop");
    assert_eq!(pasted.get(ControlId::Exposure), 0.75, "the default paste dropped Exposure");

    // Auto Sync with the default groups: the source's crop and Exposure both
    // changed inside the committed edit; only Exposure travels.
    let mut before = source.clone();
    before.set_geometry(Edit::default());
    before.set(ControlId::Exposure, 0.25);
    let mut synced = destination.clone();
    synced.transfer_from(&source, DEFAULT_GROUPS, Some(&before));
    assert_eq!(synced.geometry(), own, "Auto Sync with the default groups moved the crop");
    assert_eq!(synced.get(ControlId::Exposure), 0.75);

    // Ticking the group is the only way it moves.
    let mut ticked = destination.clone();
    ticked.transfer_from(&source, DEFAULT_GROUPS | Group::CropGeometry.bit(), None);
    assert_eq!(ticked.geometry(), theirs);
}

/// A camera preset travels through copy/paste with its own gains, and returning to As Shot puts the loaded
/// temperature params back.
#[test]
fn camera_preset_survives_copy_paste_and_resets_to_the_loaded_temperature() {
    use wb::{CameraWb, WbMenu, WbRow, WbTuning};

    let row = WbRow {
        name: "daylight".into(),
        label: "Daylight".into(),
        default_tuning: 0,
        tunings: vec![
            WbTuning { tuning: -1, gains: [1.5, 1.0, 2.0, 0.0], xy: (0.3, 0.32) },
            WbTuning { tuning: 0, gains: [1.868164, 1.0, 1.535156, 0.0], xy: (0.31, 0.33) },
            WbTuning { tuning: 1, gains: [1.9, 1.0, 1.5, 0.0], xy: (0.315, 0.335) },
        ],
    };
    let menu = WbMenu::from_rows(vec![row], Some([2.0, 1.0, 1.5, 0.0]));
    let mut source = SemanticState::default();
    source.wb_menu = menu.clone();
    let index = menu.choices().iter().position(|choice| choice.label == "Daylight").unwrap();
    source.set_preset(menu.choice(index).unwrap().preset.clone());
    // A fine-tune step keeps the row and moves the gains.
    let tuned = source.tune_preset(1).expect("next tuning");
    let wb::WbPreset::Camera(wb) = &tuned else { panic!() };
    assert_eq!(wb.tuning, 1);
    assert_eq!(wb.gains[0], 1.9);
    assert_eq!(wb.position, menu.position(&tuned).unwrap() as i32 + 5);

    // The composed writes are the temperature module's coefficients and its combo position.
    let writes = source.compose();
    let field = |name: &str| writes.iter().find(|w| w.field == name).map(|w| w.value);
    assert!(writes.iter().all(|w| w.module == "temperature"), "{writes:?}");
    assert_eq!(field("red"), Some(1.9));
    assert_eq!(field("green"), Some(1.0));
    assert_eq!(field("blue"), Some(1.5));
    assert_eq!(field("various"), Some(0.0));
    assert_eq!(field("preset"), Some(f64::from(wb.position)));
    assert!(source.required_modules().contains(&"temperature"), "{:?}", source.required_modules());

    // Copy/paste into a fresh target carries the preset, and the target keeps its own loaded temperature.
    let mut target = SemanticState::default();
    target.temperature_baseline = TemperatureParams { gains: [1.1, 1.0, 1.2, 0.0], preset: 0 };
    target.transfer_from(&source, Group::Colour.bit(), None);
    assert_eq!(target.wb_preset, tuned);
    assert_eq!(target.temperature_baseline.gains, [1.1, 1.0, 1.2, 0.0]);
    assert_eq!(target.compose(), source.compose());

    // Undo/paste back to As Shot restores the loaded temperature params exactly.
    let mut applied = Vec::new();
    target.compose_restoring(&mut applied);
    target.reset_wb();
    let restore = target.compose_restoring(&mut applied);
    let restored = |name: &str| restore.iter().find(|w| w.field == name).map(|w| w.value);
    assert_eq!(restored("red"), Some(1.1));
    assert_eq!(restored("blue"), Some(1.2));
    assert_eq!(restored("preset"), Some(0.0));
    assert!(restore.iter().all(|w| w.module == "temperature"), "{restore:?}");
}

/// The stored edit round-trips a camera preset, its menu and the temperature baseline.
#[test]
fn stored_edit_round_trips_a_camera_preset() {
    use wb::{WbMenu, WbRow, WbTuning};
    let menu = WbMenu::from_rows(
        vec![WbRow {
            name: "daylight".into(),
            label: "Daylight".into(),
            default_tuning: 0,
            tunings: vec![
                WbTuning { tuning: 0, gains: [1.868164, 1.0, 1.535156, 0.0], xy: (0.31, 0.33) },
                WbTuning { tuning: 1, gains: [1.9, 1.0, 1.5, 0.0], xy: (0.315, 0.335) },
            ],
        }],
        Some([2.0, 1.0, 1.5, 0.0]),
    );
    let mut state = SemanticState::default();
    state.wb_menu = menu;
    state.temperature_baseline = TemperatureParams { gains: [1.05, 1.0, 1.15, 0.0], preset: 0 };
    let index = state.wb_menu.choices().iter().position(|c| c.label == "Daylight").unwrap();
    state.set_preset(state.wb_menu.choice(index).unwrap().preset.clone());
    state.tune_preset(1).expect("tuning");

    let bytes = state.encode_edit(None).unwrap();
    let restored = SemanticState::decode_edit(&bytes, None).unwrap();
    assert_eq!(restored.wb_preset, state.wb_preset);
    assert_eq!(restored.temperature_baseline, state.temperature_baseline);
    assert_eq!(restored.wb_menu, state.wb_menu);
    assert_eq!(restored.compose(), state.compose());
}
