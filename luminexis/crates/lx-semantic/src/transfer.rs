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
        !matches!(self, Self::Effects | Self::CropGeometry)
    }
}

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
            self.wb_preset,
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
            (Group::TonePresence, &[Contrast, Vibrance, Saturation][..]),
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
                self.wb_preset = source.wb_preset;
                self.values[idx(Temp)] = source.get(Temp);
                self.values[idx(Tint)] = source.get(Tint);
                self.copied_wb_base = match source.wb_preset {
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
