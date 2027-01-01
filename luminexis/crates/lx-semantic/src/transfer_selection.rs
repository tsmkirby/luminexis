//! Per-setting chooser for Copy Settings, Sync Settings and Auto Sync.

use crate::{
    ControlId, RenderingCharacter, RenderingParam,
    mixer, ControlId::*,
};
use super::transfer::Group;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    Control(ControlId),
    Look,
    ToneCurve,
    Noise,
    Calibration(usize),
    Effect(usize),
    LensProfile,
    CameraProfile,
    WhiteBalance,
    MixerHue,
    MixerSaturation,
    MixerLuminance,
    Grading,
    Sharpening,
    Defringe,
    ChromaticAberration,
    HotPixels,
    RenderingCharacter,
    Masks,
    Retouch,
    CropGeometry,
    Angle,
    Vertical,
    Horizontal,
    Shear,
    KeepInside,
    PerspectiveGuides,

}

#[derive(Clone, Debug)]
pub struct SettingDescriptor {
    pub group: Group,
    pub label: String,
    pub kind: SettingKind,
}

static RENDERING_PARAMS: OnceLock<Vec<RenderingParam>> = OnceLock::new();

pub fn rendering_params() -> &'static [RenderingParam] {
    RENDERING_PARAMS.get_or_init(|| {
        RenderingCharacter::ALL
            .into_iter()
            .flat_map(|c| c.params().iter().copied())
            .collect()
    })
}

static CATALOG: OnceLock<Vec<SettingDescriptor>> = OnceLock::new();

pub fn catalog() -> &'static [SettingDescriptor] {
    CATALOG.get_or_init(|| {
        let mut out = Vec::new();
        let light = [Exposure, Highlights, Shadows, Whites, Blacks];
        for id in light {
            out.push(SettingDescriptor {
                group: Group::Light,
                label: spec_label(id).into(),
                kind: SettingKind::Control(id),
            });
        }
        for id in [Contrast, Vibrance, Saturation, Texture, Clarity, Structure, Dehaze] {
            out.push(SettingDescriptor {
                group: Group::TonePresence,
                label: spec_label(id).into(),
                kind: SettingKind::Control(id),
            });
        }
        out.push(SettingDescriptor {
            group: Group::Colour,
            label: "White balance".into(),
            kind: SettingKind::WhiteBalance,
        });
        out.push(SettingDescriptor {
            group: Group::Colour,
            label: "Mixer hue".into(),
            kind: SettingKind::MixerHue,
        });
        out.push(SettingDescriptor {
            group: Group::Colour,
            label: "Mixer saturation".into(),
            kind: SettingKind::MixerSaturation,
        });
        out.push(SettingDescriptor {
            group: Group::Colour,
            label: "Mixer luminance".into(),
            kind: SettingKind::MixerLuminance,
        });
        out.push(SettingDescriptor {
            group: Group::Colour,
            label: "Color grading".into(),
            kind: SettingKind::Grading,
        });
        out.push(SettingDescriptor {
            group: Group::Detail,
            label: "Sharpening".into(),
            kind: SettingKind::Sharpening,
        });
        out.push(SettingDescriptor {
            group: Group::Optics,
            label: "Defringe".into(),
            kind: SettingKind::Defringe,
        });
        out.push(SettingDescriptor {
            group: Group::Rendering,
            label: "Rendering character".into(),
            kind: SettingKind::RenderingCharacter,
        });
        out.push(SettingDescriptor {
            group: Group::Masks,
            label: "Masks".into(),
            kind: SettingKind::Masks,
        });
        out.push(SettingDescriptor {
            group: Group::CropGeometry,
            label: "Crop and orientation".into(),
            kind: SettingKind::CropGeometry,
        });
        out.push(SettingDescriptor {
            group: Group::Colour,
            label: "Camera profile".into(),
            kind: SettingKind::CameraProfile,
        });
        out.push(SettingDescriptor {
            group: Group::Optics,
            label: "Lens profile".into(),
            kind: SettingKind::LensProfile,
        });
        out.push(SettingDescriptor {group: Group::Colour,label:"Look".into(),kind:SettingKind::Look});
        out.push(SettingDescriptor { group: Group::ToneCurve, label: "Tone Curve".into(), kind: SettingKind::ToneCurve });
        out.push(SettingDescriptor { group: Group::Noise, label: "Noise".into(), kind: SettingKind::Noise });
        for (i,label) in crate::Calibration::LABELS.iter().enumerate() {
            out.push(SettingDescriptor { group: Group::Calibration, label: (*label).into(), kind: SettingKind::Calibration(i) });
        }
        // Append so existing saved selections retain their bit positions.
        for (label, kind) in [
            ("Angle", SettingKind::Angle),
            ("Vertical", SettingKind::Vertical),
            ("Horizontal", SettingKind::Horizontal),
            ("Shear", SettingKind::Shear),
            ("Keep inside photo", SettingKind::KeepInside),
            ("Perspective guides", SettingKind::PerspectiveGuides),
        ] {
            out.push(SettingDescriptor { group: Group::CropGeometry, label: label.into(), kind });
        }
        for (i,label) in ["Vignette","Grain","Glow"].into_iter().enumerate() {
            out.push(SettingDescriptor { group: Group::Effects, label: label.into(), kind: SettingKind::Effect(i) });
        }
        out.push(SettingDescriptor { group: Group::Optics, label: "Chromatic aberration".into(), kind: SettingKind::ChromaticAberration });
        out.push(SettingDescriptor { group: Group::Detail, label: "Hot pixels".into(), kind: SettingKind::HotPixels });
        out.push(SettingDescriptor { group: Group::Retouch, label: "Heal and clone".into(), kind: SettingKind::Retouch });
        out
    })
}

fn spec_label(id: ControlId) -> &'static str {
    crate::spec(id).label
}

pub fn mixer_channel(kind: SettingKind) -> Option<mixer::MixerChannel> {
    match kind {
        SettingKind::MixerHue => Some(mixer::MixerChannel::Hue),
        SettingKind::MixerSaturation => Some(mixer::MixerChannel::Sat),
        SettingKind::MixerLuminance => Some(mixer::MixerChannel::Lum),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct TransferSelection {
    words: [u64; 3],
}

const WORDS: usize = 3;

impl TransferSelection {
    pub const fn empty() -> Self {
        Self { words: [0; WORDS] }
    }

    pub fn all_available() -> Self {
        let mut s = Self::empty();
        for (i, d) in catalog().iter().enumerate() {
            if d.group.available() {
                s.set(i, true);
            }
        }
        s
    }

    /// Groups used by **Paste Previous** and **Reset Settings** (unchanged batch defaults).
    pub fn paste_previous() -> Self {
        let mut s = Self::empty();
        for (i, d) in catalog().iter().enumerate() {
            if matches!(d.kind, SettingKind::Look | SettingKind::HotPixels | SettingKind::RenderingCharacter | SettingKind::Defringe | SettingKind::ChromaticAberration) || matches!(d.group, Group::Retouch | Group::Masks | Group::CropGeometry | Group::Effects) {
                continue;
            }
            if d.group.available() {
                s.set(i, true);
            }
        }
        s
    }

    pub fn from_group_mask(groups: u16) -> Self {
        let mut s = Self::empty();
        for (i, d) in catalog().iter().enumerate() {
            if d.group.available() && groups & d.group.bit() != 0 {
                s.set(i, true);
            }
        }
        s
    }

    pub fn group_mask(self) -> u16 {
        let mut mask = 0;
        for group in Group::ALL {
            if self.group_all(group) {
                mask |= group.bit();
            }
        }
        mask
    }

    pub fn any(self) -> bool {
        self.words.iter().any(|w| *w != 0)
    }

    pub fn is_empty(self) -> bool {
        !self.any()
    }

    pub fn get(self, index: usize) -> bool {
        let (word, bit) = word_bit(index);
        self.words[word] & (1 << bit) != 0
    }

    pub fn set(&mut self, index: usize, on: bool) {
        let (word, bit) = word_bit(index);
        if on {
            self.words[word] |= 1 << bit;
        } else {
            self.words[word] &= !(1 << bit);
        }
    }

    pub fn set_group(&mut self, group: Group, on: bool) {
        for (i, d) in catalog().iter().enumerate() {
            if d.group == group {
                self.set(i, on);
            }
        }
    }

    pub fn group_all(self, group: Group) -> bool {
        catalog()
            .iter()
            .enumerate()
            .filter(|(_, d)| d.group == group)
            .all(|(i, _)| self.get(i))
    }

    pub fn group_none(self, group: Group) -> bool {
        catalog()
            .iter()
            .enumerate()
            .filter(|(_, d)| d.group == group)
            .all(|(i, _)| !self.get(i))
    }

    pub fn group_mixed(self, group: Group) -> bool {
        !self.group_none(group) && !self.group_all(group)
    }

    pub fn selected_indices(self) -> impl Iterator<Item = usize> + Clone {
        (0..catalog().len()).filter(move |i| self.get(*i))
    }
}

fn word_bit(index: usize) -> (usize, u32) {
    (index / 64, (index % 64) as u32)
}

pub fn group_settings(group: Group) -> impl Iterator<Item = usize> + Clone {
    catalog()
        .iter()
        .enumerate()
        .filter(move |(_, d)| d.group == group)
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ControlId::Exposure;

    #[test]
    fn paste_previous_skips_crop_and_masks() {
        let paste = TransferSelection::paste_previous();
        assert!(!paste.group_all(Group::CropGeometry));
        assert!(!paste.group_all(Group::Masks));
        assert!(paste.group_all(Group::Light));
    }

    #[test]
    fn check_all_and_none() {
        let all = TransferSelection::all_available();
        assert!(all.any());
        assert!(all.group_all(Group::Light));
        assert!(all.group_all(Group::CropGeometry));
        let none = TransferSelection::empty();
        assert!(!none.any());
        assert!(none.group_none(Group::Light));
    }

    #[test]
    fn mixed_group_state() {
        let mut sel = TransferSelection::empty();
        assert!(sel.group_none(Group::Light));
        for (i, d) in catalog().iter().enumerate() {
            if matches!(d.kind, SettingKind::Control(Exposure)) {
                sel.set(i, true);
                break;
            }
        }
        assert!(sel.group_mixed(Group::Light));
        assert!(!sel.group_all(Group::Light));
    }
}
