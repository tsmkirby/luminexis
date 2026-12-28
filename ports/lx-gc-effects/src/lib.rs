pub mod glow;
pub mod grain;
pub mod vignette;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VignetteStyle {
    #[default]
    HighlightPriority,
    ColourPriority,
    PaintOverlay,
}

impl VignetteStyle {
    pub const ALL: [Self; 3] = [
        Self::HighlightPriority,
        Self::ColourPriority,
        Self::PaintOverlay,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlowStyle {
    #[default]
    Diffusion,
    Bloom,
    Halation,
}

impl GlowStyle {
    pub const ALL: [Self; 3] = [Self::Diffusion, Self::Bloom, Self::Halation];
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Glow {
    pub amount: f32,
    pub size: f32,
    pub highlights: f32,
}

impl Default for Glow {
    fn default() -> Self {
        Self {
            amount: 0.0,
            size: 50.0,
            highlights: 50.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Values {
    pub vignette_style: VignetteStyle,
    pub vignette_amount: f32,
    pub midpoint: f32,
    pub roundness: f32,
    pub feather: f32,
    pub vignette_highlights: f32,
    pub grain_amount: f32,
    pub grain_size: f32,
    pub roughness: f32,
    pub glow_style: GlowStyle,
    pub glow: [Glow; 3],
}

impl Default for Values {
    fn default() -> Self {
        Self {
            vignette_style: VignetteStyle::default(),
            vignette_amount: 0.0,
            midpoint: 50.0,
            roundness: 0.0,
            feather: 50.0,
            vignette_highlights: 0.0,
            grain_amount: 0.0,
            grain_size: 25.0,
            roughness: 50.0,
            glow_style: GlowStyle::default(),
            glow: [
                Glow {
                    highlights: 100.0,
                    ..Glow::default()
                },
                Glow::default(),
                Glow::default(),
            ],
        }
    }
}

#[derive(Clone, Copy)]
pub enum Control {
    VignetteAmount,
    Midpoint,
    Roundness,
    Feather,
    VignetteHighlights,
    GrainAmount,
    GrainSize,
    Roughness,
    GlowAmount,
    GlowSize,
    GlowHighlights,
}

impl Control {
    pub const ALL: [Self; 11] = [
        Self::VignetteAmount,
        Self::Midpoint,
        Self::Roundness,
        Self::Feather,
        Self::VignetteHighlights,
        Self::GrainAmount,
        Self::GrainSize,
        Self::Roughness,
        Self::GlowAmount,
        Self::GlowSize,
        Self::GlowHighlights,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::VignetteAmount | Self::GrainAmount | Self::GlowAmount => "Amount",
            Self::Midpoint => "Midpoint",
            Self::Roundness => "Roundness",
            Self::Feather => "Feather",
            Self::VignetteHighlights | Self::GlowHighlights => "Highlights",
            Self::GrainSize | Self::GlowSize => "Size",
            Self::Roughness => "Roughness",
        }
    }

    pub fn min(self) -> f32 {
        match self {
            Self::VignetteAmount | Self::Roundness => -100.0,
            _ => 0.0,
        }
    }

    fn field(self, v: &mut Values) -> &mut f32 {
        match self {
            Self::VignetteAmount => &mut v.vignette_amount,
            Self::Midpoint => &mut v.midpoint,
            Self::Roundness => &mut v.roundness,
            Self::Feather => &mut v.feather,
            Self::VignetteHighlights => &mut v.vignette_highlights,
            Self::GrainAmount => &mut v.grain_amount,
            Self::GrainSize => &mut v.grain_size,
            Self::Roughness => &mut v.roughness,
            Self::GlowAmount => &mut v.glow[v.glow_style as usize].amount,
            Self::GlowSize => &mut v.glow[v.glow_style as usize].size,
            Self::GlowHighlights => &mut v.glow[v.glow_style as usize].highlights,
        }
    }

    pub fn get(self, mut v: Values) -> f32 {
        *self.field(&mut v)
    }

    pub fn set(self, v: &mut Values, value: f32) {
        if value.is_finite() {
            *self.field(v) = value.clamp(self.min(), 100.0).round();
        }
    }
}

impl Values {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn selected_glow(&self) -> Glow {
        self.glow[self.glow_style as usize]
    }

    pub fn needs_scene(&self) -> bool {
        self.selected_glow().amount > 0.0
            || (self.vignette_amount != 0.0
                && self.vignette_style == VignetteStyle::HighlightPriority)
    }

    pub fn normalized(mut self) -> Self {
        let style = self.glow_style;
        for style in GlowStyle::ALL {
            self.glow_style = style;
            for control in Control::ALL {
                let value = control.get(self);
                control.set(&mut self, value);
            }
        }
        self.glow_style = style;
        self
    }
}

impl Values {
    pub fn active(self) -> bool {
        self.needs_scene() || self.vignette_amount != 0. || self.grain_amount > 0.
    }
    pub fn group(self, i: usize) -> Self {
        let mut value = Self::default();
        value.copy_group(self, i);
        value
    }
    pub fn copy_group(&mut self, from: Self, i: usize) {
        match i {
            0 => {
                self.vignette_style = from.vignette_style;
                self.vignette_amount = from.vignette_amount;
                self.midpoint = from.midpoint;
                self.feather = from.feather;
                self.roundness = from.roundness;
                self.vignette_highlights = from.vignette_highlights;
            }
            1 => {
                self.grain_amount = from.grain_amount;
                self.grain_size = from.grain_size;
                self.roughness = from.roughness;
            }
            _ => {
                self.glow_style = from.glow_style;
                self.glow = from.glow;
            }
        }
    }
}
