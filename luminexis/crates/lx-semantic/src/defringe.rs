//! Global Optics defringe in panel units.

use crate::SemanticState;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    PurpleAmount,
    PurpleCenter,
    PurpleWidth,
    GreenAmount,
    GreenCenter,
    GreenWidth,
}

impl Control {
    pub const ALL: [Self; 6] = [
        Self::PurpleAmount,
        Self::PurpleCenter,
        Self::PurpleWidth,
        Self::GreenAmount,
        Self::GreenCenter,
        Self::GreenWidth,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::PurpleAmount => "Purple amount",
            Self::PurpleCenter => "Purple hue",
            Self::PurpleWidth => "Purple hue range",
            Self::GreenAmount => "Green amount",
            Self::GreenCenter => "Green hue",
            Self::GreenWidth => "Green hue range",
        }
    }

    pub fn maximum(self) -> f32 {
        match self {
            Self::PurpleAmount | Self::GreenAmount => 100.0,
            _ => 360.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Values {
    purple: [f32; 3],
    green: [f32; 3],
}

impl Default for Values {
    fn default() -> Self {
        Self {
            purple: [0.0, 310.0, 120.0],
            green: [0.0, 130.0, 120.0],
        }
    }
}

impl Values {
    pub fn windows(self) -> [[f32; 3]; 2] {
        [self.purple, self.green]
    }

    pub fn get(self, control: Control) -> f32 {
        let i = control as usize;
        self.windows()[i / 3][i % 3]
    }

    pub fn active(self) -> bool {
        self.windows()
            .iter()
            .any(|[amount, _, width]| *amount > 0.0 && *width > 0.0)
    }

    pub(crate) fn set(&mut self, control: Control, value: f32) {
        let i = control as usize;
        let window = if i < 3 {
            &mut self.purple
        } else {
            &mut self.green
        };
        window[i % 3] = if value.is_finite() {
            value.clamp(0.0, control.maximum())
        } else {
            Self::default().get(control)
        };
    }

    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl SemanticState {
    pub fn defringe(&self) -> Values {
        self.defringe
    }

    pub fn set_defringe(&mut self, control: Control, value: f32) {
        let before = self.defringe;
        self.defringe.set(control, value);
        if self.defringe != before {
            self.version += 1;
        }
    }
}
