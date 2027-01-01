//! Transfer editable settings while keeping the destination photo's defaults.

use super::*;
use super::transfer_selection::{SettingKind, TransferSelection, catalog, rendering_params};

pub use super::transfer_selection::{catalog as transfer_catalog};

/// Settings carried by **Paste Previous** and **Reset Settings**.
pub fn paste_previous_selection() -> TransferSelection {
    TransferSelection::paste_previous()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    ToneCurve,
    Noise,
    Calibration,
    Retouch,
}

impl Group {
    pub const ALL: [Self; 13] = [
        Self::Light,
        Self::TonePresence,
        Self::Colour,
        Self::Detail,
        Self::Optics,
        Self::Effects,
        Self::Rendering,
        Self::Masks,
        Self::CropGeometry,
        Self::ToneCurve,
        Self::Noise,
        Self::Calibration,
        Self::Retouch,
    ];

    pub const fn bit(self) -> u16 {
        1 << self as u16
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Calibration => "Colour Calibration",
            Self::Noise => "Noise",
            Self::ToneCurve => "Tone Curve",
            Self::Light => "Light",
            Self::TonePresence => "Tone / Presence",
            Self::Colour => "Colour",
            Self::Detail => "Detail",
            Self::Optics => "Optics",
            Self::Effects => "Effects",
            Self::Rendering => "Rendering character",
            Self::Retouch => "Heal and clone",
            Self::Masks => "Masks / Local layers",
            Self::CropGeometry => "Crop and geometry",
        }
    }

    pub fn available(self) -> bool {
        true
    }
}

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
    pub fn transfer_from(&mut self, source: &Self, selection: TransferSelection, before: Option<&Self>) {
        let previous = self.clone();
        for (i, d) in catalog().iter().enumerate() {
            if !selection.get(i) {
                continue;
            }
            match d.kind {
                SettingKind::Effect(i) => {
                    if before.is_none_or(|old| old.effects.group(i) != source.effects.group(i)) {
                        self.effects.copy_group(source.effects, i);
                    }
                }
                SettingKind::Calibration(i) => {
                    let mut edit = self.calibration();
                    if before.is_none_or(|old| old.calibration.0[i] != source.calibration.0[i]) {
                        edit.0[i] = source.calibration.0[i];
                        self.set_calibration(edit);
                    }
                }
                SettingKind::Noise => {
                    if before.is_none_or(|old| old.noise != source.noise) {
                        self.set_noise(source.noise);
                    }
                }
                SettingKind::ToneCurve => {
                    if before.is_none_or(|old| old.tone_curve != source.tone_curve) {
                        self.set_tone_curve(source.tone_curve);
                    }
                }
                SettingKind::Look => {
                    if before.is_none_or(|old| old.look!=source.look) { self.look=source.look; }
                }
                SettingKind::LensProfile => {
                    if before.is_none_or(|old| old.lens_profile != source.lens_profile || old.lens_options!=source.lens_options)
                        && (source.lens_profile.is_none() || !source.lens_options.manual || self.lens_name.trim().is_empty()
                            || self.lens_name.trim().eq_ignore_ascii_case(source.lens_name.trim())) {
                        self.lens_options=source.lens_options;
                        self.lens_profile = source.lens_profile;
                    }
                }
                SettingKind::CameraProfile => {
                    if before.is_none_or(|old| old.camera_profile != source.camera_profile
                        || old.camera_profile_curve != source.camera_profile_curve) {
                        self.camera_profile = source.camera_profile;
                        self.camera_profile_curve = source.camera_profile_curve;
                    }
                }
                SettingKind::Control(id) => {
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
                SettingKind::WhiteBalance => {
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
                            WbPreset::Auto => {
                                // Each photo keeps its own Auto outcome. A target that has never
                                // estimated Auto stays NotEstimated so the first render can fill it.
                                if previous.wb_preset != WbPreset::Auto {
                                    self.auto_xy = None;
                                    self.auto_wb = AutoWb::NotEstimated;
                                }
                                None
                            }
                            WbPreset::AsShot => {
                                let base = source.copied_wb_base.unwrap_or(source.as_shot_xy);
                                let target = self.as_shot_xy;
                                (base != target).then_some(base)
                            }
                            _ => None,
                        };
                    }
                }
                SettingKind::MixerHue
                | SettingKind::MixerSaturation
                | SettingKind::MixerLuminance => {
                    let channel = super::transfer_selection::mixer_channel(d.kind).unwrap();
                    for &id in mixer::IDS.iter().filter(|id| id.channel == channel) {
                        if before.is_none_or(|old| old.mixer(id) != source.mixer(id)) {
                            self.set_mixer(id, source.mixer(id));
                        }
                    }
                }
                SettingKind::Grading => {
                    if before.is_none_or(|old| !old.same_grading(source)) {
                        self.grades = source.grades;
                        self.live = source.live;
                        self.wheel = source.wheel;
                    }
                }
                SettingKind::Sharpening => {
                    for id in sharpening::Control::ALL {
                        if before.is_none_or(|old| old.sharpening.get(id) != source.sharpening.get(id)) {
                            self.sharpening.set(id, source.sharpening.get(id));
                        }
                    }
                }
                SettingKind::HotPixels => {
                    if before.is_none_or(|old| old.hot_pixels != source.hot_pixels) {
                        self.set_hot_pixels(source.hot_pixels);
                    }
                }
                SettingKind::ChromaticAberration => {
                    if before.is_none_or(|old| old.ca != source.ca) {
                        self.ca = source.ca;
                    }
                }
                SettingKind::Defringe => {
                    if before.is_none_or(|old| old.defringe.disabled != source.defringe.disabled) {
                        self.defringe.disabled = source.defringe.disabled;
                    }
                    for id in defringe::Control::ALL {
                        if before.is_none_or(|old| old.defringe.get(id) != source.defringe.get(id)) {
                            self.defringe.set(id, source.defringe.get(id));
                        }
                    }
                }
                SettingKind::RenderingCharacter => {
                    if before.is_none_or(|old| old.character != source.character) {
                        self.character = source.character;
                    }
                    for p in rendering_params() {
                        if before.is_none_or(|old| old.rendering_value(p) != source.rendering_value(p)) {
                            self.set_rendering_verbatim(p, source.rendering_value(p));
                        }
                    }
                }
                SettingKind::Retouch => {
                    if before.is_none_or(|old| old.retouch != source.retouch) {
                        self.retouch.clone_from(&source.retouch);
                    }
                }
                SettingKind::Masks => {
                    if before.is_none_or(|old| old.mask_layers != source.mask_layers) {
                        self.mask_layers.clone_from(&source.mask_layers);
                    }
                }
                SettingKind::CropGeometry => {
                    let base = |s: &SemanticState| crate::geometry::Edit {
                        angle: self.geometry.angle, vertical: self.geometry.vertical,
                        horizontal: self.geometry.horizontal, shear: self.geometry.shear,
                        keep_inside: self.geometry.keep_inside, ..s.geometry
                    };
                    if before.is_none_or(|old| base(old) != base(source)) {
                        self.set_geometry(base(source));
                    }
                }
                SettingKind::Angle => {
                    if before.is_none_or(|old| old.geometry.angle != source.geometry.angle) {
                        self.geometry.angle = source.geometry.angle;
                    }
                }
                SettingKind::Vertical => {
                    if before.is_none_or(|old| old.geometry.vertical != source.geometry.vertical) {
                        self.geometry.vertical = source.geometry.vertical;
                    }
                }
                SettingKind::Horizontal => {
                    if before.is_none_or(|old| old.geometry.horizontal != source.geometry.horizontal) {
                        self.geometry.horizontal = source.geometry.horizontal;
                    }
                }
                SettingKind::Shear => {
                    if before.is_none_or(|old| old.geometry.shear != source.geometry.shear) {
                        self.geometry.shear = source.geometry.shear;
                    }
                }
                SettingKind::PerspectiveGuides => {
                    if before.is_none_or(|old| old.guides != source.guides) {
                        self.guides.clone_from(&source.guides);
                    }
                }
                SettingKind::KeepInside => {
                    if before.is_none_or(|old| old.geometry.keep_inside != source.geometry.keep_inside) {
                        self.geometry.keep_inside = source.geometry.keep_inside;
                    }
                }

            }
        }
        if *self != previous && self.version == previous.version {
            self.version += 1;
        }
    }
}

#[test]
fn repairs_roundtrip_and_transfer_only_when_selected() {
    let root = SemanticState::default();
    let bytes = root.encode_edit(Some(&root)).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("retouch"));
    let mut source = root.clone();
    source.set_retouch(retouch::Retouch {
        enabled: false,
        patches: vec![retouch::Patch {
            method: retouch::Method::Clone, points: vec![[0.25, 0.3]],
            source: Some([-0.1, 0.02]), opacity: 0.7, seed: 13, ..Default::default()
        }],
    });
    let saved = source.encode_edit(Some(&root)).unwrap();
    let reopened = SemanticState::decode_edit(&saved, Some(&root)).unwrap();
    assert_eq!(source.retouch(), reopened.retouch());
    for before in [None, Some(&root)] {
        let mut target = root.clone();
        target.transfer_from(&source, paste_previous_selection(), before);
        assert_eq!(target.retouch(), root.retouch());
        target.transfer_from(&source, TransferSelection::from_group_mask(Group::Retouch.bit()), before);
        assert_eq!(target.retouch(), source.retouch());
    }
}

#[test]
fn picked_light_survives_copy_sync_offsets_and_storage() {
    let root = SemanticState::default();
    let mut source = root.clone();
    source.set_preset(WbPreset::Picked(0.48,0.39));
    let selection = TransferSelection::from_group_mask(Group::Colour.bit());
    for before in [None,Some(&root)] {
        let mut target = root.clone();
        target.as_shot_xy = (0.36,0.32);
        target.transfer_from(&source,selection,before);
        assert_eq!(target.wb_writes(),source.wb_writes());
        assert_eq!(target.wb_preset,source.wb_preset);
        let bytes = target.encode_edit(Some(&root)).unwrap();
        let mut restored = SemanticState::decode_edit(&bytes,Some(&root)).unwrap();
        assert_eq!(restored.wb_writes(),source.wb_writes());
        restored.set(Temp,10.);
        assert_ne!(restored.wb_writes(),source.wb_writes());
        restored.reset(Temp);
        assert_eq!(restored.wb_writes(),source.wb_writes());
    }
}

#[test]
fn neutral_source_settings_keep_absolute_white_balance_and_exposure() {
    let mut source = SemanticState::default();
    source.baseline.exposure = 1.25;
    source.as_shot_xy = (0.3, 0.32);
    let root = SemanticState::default();
    let mut target = root.clone();
    target.transfer_from(
        &source,
        TransferSelection::from_group_mask(Group::Light.bit() | Group::Colour.bit()),
        None,
    );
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
    target.transfer_from(&source, TransferSelection::paste_previous(), Some(&before));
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
    source.set(Structure, 30.0);
    source.set(Dehaze, 60.0);
    let mut target = SemanticState::default();
    target.transfer_from(&source, TransferSelection::from_group_mask(Group::TonePresence.bit()), None);
    assert_eq!(target.get(Texture), 35.0);
    assert_eq!(target.get(Clarity), -20.0);
    assert_eq!(target.get(Structure), 30.0);
    assert_eq!(target.get(Dehaze), 60.0);
    // Presence composes through `presence::edits` rather than the scalar table.
    let modules: Vec<_> = super::presence::edits(&target)
        .map(|edit| edit.operation)
        .collect();
    assert_eq!(modules, ["atrous", "bilat", "hazeremoval"]);
    // Another group leaves them alone.
    let mut other = SemanticState::default();
    other.transfer_from(&source, TransferSelection::from_group_mask(Group::Detail.bit()), None);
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
    let paste = TransferSelection::paste_previous();
    assert!(!paste.group_all(Group::CropGeometry));
    assert!(!paste.group_all(Group::Masks));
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
    target.transfer_from(&source, TransferSelection::from_group_mask(Group::CropGeometry.bit()), None);
    assert_eq!(target.geometry(), edit);
    // Auto Sync only moves a geometry that the committed edit changed.
    let before = target.clone();
    let mut moved = target.clone();
    let mut turned = edit;
    turned.turn(false);
    moved.set_geometry(turned);
    let mut destination = SemanticState::default();
    destination.set_geometry(edit);
    destination.transfer_from(
        &moved,
        TransferSelection::from_group_mask(Group::CropGeometry.bit()),
        Some(&before),
    );
    assert_eq!(destination.geometry(), turned);
    let unchanged = destination.clone();
    destination.transfer_from(
        &before,
        TransferSelection::from_group_mask(Group::CropGeometry.bit()),
        Some(&before),
    );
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
    pasted.transfer_from(&source, TransferSelection::paste_previous(), None);
    assert_eq!(pasted.geometry(), own, "a default paste moved the crop");
    assert_eq!(pasted.get(ControlId::Exposure), 0.75, "the default paste dropped Exposure");

    // Auto Sync with the default groups: the source's crop and Exposure both
    // changed inside the committed edit; only Exposure travels.
    let mut before = source.clone();
    before.set_geometry(Edit::default());
    before.set(ControlId::Exposure, 0.25);
    let mut synced = destination.clone();
    synced.transfer_from(&source, TransferSelection::paste_previous(), Some(&before));
    assert_eq!(synced.geometry(), own, "Auto Sync with the default groups moved the crop");
    assert_eq!(synced.get(ControlId::Exposure), 0.75);

    // Ticking the group is the only way it moves.
    let mut ticked = destination.clone();
    ticked.transfer_from(
        &source,
        TransferSelection::from_group_mask(TransferSelection::paste_previous().group_mask()
            | Group::CropGeometry.bit()),
        None,
    );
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
    target.transfer_from(&source, TransferSelection::from_group_mask(Group::Colour.bit()), None);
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

fn transfer_fixture_source() -> SemanticState {
    use mixer::{Band, MixerChannel, MixerId};
    let mut s = SemanticState::default();
    s.effects.vignette_amount=-50.; s.effects.grain_amount=35.; s.effects.glow[0].amount=45.;
    s.calibration.0 = [37; 15];
    s.noise.mode = NoiseMode::Profiled;
    s.tone_curve.parametric.lights = 42.;
    s.set_look(Some(LookEdit{hash:[2;32],cube:true,amount:Some(141.),base:Some([3;32])}));
    s.set_lens_profile(Some([8;32]));
    s.set_camera_profile(Some([7;32]));
    s.set(Exposure, 1.1);
    s.set(Highlights, -11.0);
    s.set(Shadows, 12.0);
    s.set(Whites, 5.0);
    s.set(Blacks, -6.0);
    s.set(Contrast, 41.0);
    s.set(Vibrance, 21.0);
    s.set(Saturation, 18.0);
    s.set(Texture, 14.0);
    s.set(Clarity, -19.0);
    s.set(Structure, 45.0);
    s.set(Dehaze, 61.0);
    s.set(Temp, 9.0);
    s.set(Tint, 4.0);
    s.set_mixer(MixerId::new(Band::Red, MixerChannel::Hue), 3.0);
    s.set_mixer(MixerId::new(Band::Blue, MixerChannel::Sat), 7.0);
    s.set_mixer(MixerId::new(Band::Green, MixerChannel::Lum), 2.0);
    s.set_live_wheel_grade(
        GradeRange::Shadows,
        Grade {
            hue: 12.0,
            chroma: 0.08,
            luminance: -0.03,
        },
    );
    s.set_sharpening(sharpening::Control::Amount, 45.0);
    s.set_sharpening(sharpening::Control::Radius, 1.2);
    s.set_hot_pixels(2);
    s.set_defringe(defringe::Control::PurpleAmount, 0.4);
    s.set_chromatic_aberration(ca::ChromaticAberration {
        raw: true, amount: 50, radius: 8, guide: 2, mode: 1,
    });
    s.set_character(RenderingCharacter::AgX);
    if let Some(p) = RenderingCharacter::AgX.params().first() {
        s.set_rendering(p, 0.75);
    }
    s.retouch.patches.push(retouch::Patch {
        points: vec![[0.3, 0.2]], source: Some([0.08, 0.01]), ..Default::default()
    });
    s.mask_layers.push(masks::Layer::new(7));
    let mut geo = geometry::Edit::default();
    geo.set_crop([0.11, 0.12, 0.88, 0.87]);
    geo.turn(true);
    geo.angle = 3.2;
    geo.vertical = -41.;
    geo.horizontal = 17.;
    geo.shear = 8.;
    geo.keep_inside = false;
    s.set_perspective_guides(vec![geometry::Guide {
        points: [[0.1, 0.2], [0.1, 0.8]], vertical: true,
    }]);
    s.set_geometry(geo);
    s
}

fn transfer_fixture_target() -> SemanticState {
    use mixer::{Band, MixerChannel, MixerId};
    let mut t = SemanticState::default();
    t.set(Exposure, 0.3);
    t.set(Highlights, 5.0);
    t.set(Shadows, -8.0);
    t.set(Whites, -3.0);
    t.set(Blacks, 4.0);
    t.set(Contrast, -12.0);
    t.set(Vibrance, -6.0);
    t.set(Saturation, 11.0);
    t.set(Texture, -9.0);
    t.set(Clarity, 7.0);
    t.set(Structure, -23.0);
    t.set(Dehaze, -4.0);
    t.set(Temp, -5.0);
    t.set(Tint, -2.0);
    t.set_mixer(MixerId::new(Band::Orange, MixerChannel::Hue), -4.0);
    t.set_mixer(MixerId::new(Band::Cyan, MixerChannel::Sat), 2.0);
    t.set_mixer(MixerId::new(Band::Magenta, MixerChannel::Lum), 1.0);
    t.set_live_wheel_grade(
        GradeRange::Highlights,
        Grade {
            hue: -8.0,
            chroma: 0.02,
            luminance: 0.04,
        },
    );
    t.set_sharpening(sharpening::Control::Amount, 12.0);
    t.set_sharpening(sharpening::Control::Radius, 0.6);
    t.set_defringe(defringe::Control::PurpleAmount, 0.1);
    t.set_character(RenderingCharacter::Filmic);
    if let Some(p) = RenderingCharacter::Filmic.params().first() {
        t.set_rendering(p, 0.2);
    }
    t.mask_layers.push(masks::Layer::new(3));
    let mut geo = geometry::Edit::default();
    geo.set_crop([0.2, 0.25, 0.7, 0.75]);
    t.set_geometry(geo);
    t
}

/// Every stored setting that belongs to one row, read directly from the state.
#[cfg(test)]
fn stored(s: &SemanticState, kind: SettingKind) -> String {
    let mixer = |channel| -> Vec<f64> {
        mixer::IDS.iter().filter(|id| id.channel == channel).map(|&id| s.mixer(id)).collect()
    };
    match kind {
        SettingKind::Control(id) => format!("{}", s.get(id)),
        SettingKind::WhiteBalance => format!("{:?} {} {}", s.wb_preset, s.get(Temp), s.get(Tint)),
        SettingKind::MixerHue => format!("{:?}", mixer(mixer::MixerChannel::Hue)),
        SettingKind::MixerSaturation => format!("{:?}", mixer(mixer::MixerChannel::Sat)),
        SettingKind::MixerLuminance => format!("{:?}", mixer(mixer::MixerChannel::Lum)),
        SettingKind::Grading => format!("{:?} {:?} {:?}", s.grades, s.live, s.wheel),
        SettingKind::Sharpening => format!("{:?}", sharpening::Control::ALL.map(|id| s.sharpening.get(id))),
        SettingKind::Defringe => format!("{:?}", defringe::Control::ALL.map(|id| s.defringe.get(id))),
        SettingKind::RenderingCharacter => format!(
            "{:?} {:?}",
            s.character,
            rendering_params().iter().map(|p| s.rendering_value(p)).collect::<Vec<_>>()
        ),
        SettingKind::Retouch => format!("{:?}", s.retouch),
        SettingKind::Masks => format!("{:?}", s.mask_layers),
        SettingKind::Effect(i) => format!("{:?}",s.effects.group(i)),
        SettingKind::Calibration(i) => s.calibration.0[i].to_string(),
        SettingKind::HotPixels => s.hot_pixels.to_string(),
        SettingKind::ChromaticAberration => format!("{:?}", s.ca),
        SettingKind::Noise => format!("{:?}", s.noise),
        SettingKind::ToneCurve => format!("{:?}", s.tone_curve),
        SettingKind::Look => format!("{:?}",s.look),
        SettingKind::LensProfile => format!("{:?}", s.lens_profile),
        SettingKind::CameraProfile => format!("{:?}", s.camera_profile),
        SettingKind::CropGeometry => format!("{:?}", (s.geometry.crop, s.geometry.aspect,
            s.geometry.locked, s.geometry.quarter_turns, s.geometry.mirror)),
        SettingKind::Angle => s.geometry.angle.to_string(),
        SettingKind::Vertical => s.geometry.vertical.to_string(),
        SettingKind::Horizontal => s.geometry.horizontal.to_string(),
        SettingKind::Shear => s.geometry.shear.to_string(),
        SettingKind::PerspectiveGuides => format!("{:?}", s.guides),
        SettingKind::KeepInside => s.geometry.keep_inside.to_string(),

    }
}

#[test]
fn each_row_setting_transfers_alone() {
    let source = transfer_fixture_source();
    let mut target = transfer_fixture_target();
    target.wb_preset = WbPreset::Auto;
    for (i, row) in catalog().iter().enumerate() {
        assert_ne!(stored(&source, row.kind), stored(&target, row.kind), "{} fixture", row.label);
        let mut selection = TransferSelection::empty();
        selection.set(i, true);
        let mut result = target.clone();
        result.transfer_from(&source, selection, None);
        for other in catalog() {
            let from = if other.kind == row.kind { &source } else { &target };
            assert_eq!(stored(&result, other.kind), stored(from, other.kind), "copying {} / {}", row.label, other.label);
        }
    }
}

#[test]
fn auto_sync_with_only_exposure_selected_ignores_contrast() {
    let mut before = SemanticState::default();
    before.set(Contrast, -10.0);
    let mut source = before.clone();
    source.set(Exposure, 1.5);
    source.set(Contrast, 30.0);
    let mut target = SemanticState::default();
    target.set(Contrast, -10.0);
    let mut sel = TransferSelection::empty();
    for (i, d) in catalog().iter().enumerate() {
        if matches!(d.kind, SettingKind::Control(Exposure)) {
            sel.set(i, true);
            break;
        }
    }
    target.transfer_from(&source, sel, Some(&before));
    assert_eq!(target.get(Exposure), 1.5);
    assert_eq!(target.get(Contrast), -10.0);
}

#[test]
fn camera_profile_round_trip_and_sync() {
    let mut source = SemanticState::default();
    source.set_camera_profile(Some([42;32]));
    let restored = SemanticState::decode_edit(&source.encode_edit(None).unwrap(), None).unwrap();
    let mut target = SemanticState::default();
    let mut selection = TransferSelection::empty();
    selection.set(catalog().iter().position(|d| d.kind == SettingKind::CameraProfile).unwrap(), true);
    target.transfer_from(&restored, selection, None);
    assert_eq!(target.camera_profile, Some([42;32]));
    assert!(target.camera_profile_curve);
    source.set_camera_profile_curve(false);
    let off = SemanticState::decode_edit(&source.encode_edit(None).unwrap(), None).unwrap();
    target.transfer_from(&off, selection, Some(&restored));
    assert!(!target.camera_profile_curve);
    target.set_camera_profile(Some([43;32]));
    assert!(target.camera_profile_curve);
    target.reset_all();
    assert!(!target.camera_profile_curve);
    assert_eq!(target.camera_profile, None);
}

#[test]
fn lens_profile_round_trip_and_sync() {
    let mut source = SemanticState::default();
    source.set_lens_profile(Some([42;32]));
    let restored = SemanticState::decode_edit(&source.encode_edit(None).unwrap(), None).unwrap();
    let mut target = SemanticState::default();
    let mut selection = TransferSelection::empty();
    selection.set(catalog().iter().position(|d| d.kind == SettingKind::LensProfile).unwrap(), true);
    target.transfer_from(&restored, selection, None);
    assert_eq!(target.lens_profile, Some([42;32]));
    target.reset_all();
    assert_eq!(target.lens_profile, None);
}

#[test]
fn look_and_manual_lens_transfer() {
    let mut s=SemanticState::default();
    s.lens_name="Lens A".into();
    s.set_lens_profile(Some([3;32]));
    s.set_lens_options(LensOptions{manual:true,distortion:false,..Default::default()});
    s.set_look(Some(LookEdit{hash:[2;32],cube:true,amount:Some(175.),base:Some([3;32])}));
    let restored=SemanticState::decode_edit(&s.encode_edit(None).unwrap(),None).unwrap();
    assert_eq!(s.look,restored.look);
    assert_eq!(s.lens_options,restored.lens_options);
    let mut target=SemanticState::default();
    target.lens_name="Lens B".into();
    target.transfer_from(&restored,TransferSelection::paste_previous(),None);
    assert_eq!(target.look,None);assert_eq!(target.lens_profile,None);
    for name in ["","Lens A"]{
        target.lens_name=name.into();
        target.transfer_from(&restored,TransferSelection::all_available(),None);
        assert_eq!(target.look,s.look);assert_eq!(target.lens_options,s.lens_options);
        assert_eq!(target.lens_profile,s.lens_profile);
        target.reset_all();assert_eq!(target.look,None);assert_eq!(target.lens_options,LensOptions::default());
    }
}
