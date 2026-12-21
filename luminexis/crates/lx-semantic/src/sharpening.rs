//! Canonical capture sharpening in panel units.

use crate::SemanticState;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Amount,
    Radius,
    Detail,
    Masking,
}

impl Control {
    pub const ALL: [Self; 4] = [Self::Amount, Self::Radius, Self::Detail, Self::Masking];

    pub fn label(self) -> &'static str {
        match self {
            Self::Amount => "Amount",
            Self::Radius => "Radius",
            Self::Detail => "Detail",
            Self::Masking => "Masking",
        }
    }

    pub fn range(self) -> (f32, f32) {
        match self {
            Self::Amount => (0.0, 150.0),
            Self::Radius => (0.5, 3.0),
            Self::Detail | Self::Masking => (0.0, 100.0),
        }
    }

    pub fn default_value(self) -> f32 {
        lx_core::PENDING_REVIEW_SHARPENING_DEFAULTS[self as usize]
    }
}

/// Reuse this parameter group in local adjustment layers when their UI and
/// compositing are available. Masking here is the stage's own edge control.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Values {
    pub amount: f32,
    pub radius: f32,
    pub detail: f32,
    pub masking: f32,
}

impl Default for Values {
    fn default() -> Self {
        let [amount, radius, detail, masking] = lx_core::PENDING_REVIEW_SHARPENING_DEFAULTS;
        Self {
            amount,
            radius,
            detail,
            masking,
        }
    }
}

impl Values {
    pub fn get(self, control: Control) -> f32 {
        match control {
            Control::Amount => self.amount,
            Control::Radius => self.radius,
            Control::Detail => self.detail,
            Control::Masking => self.masking,
        }
    }

    pub(crate) fn set(&mut self, control: Control, value: f32) {
        let (min, max) = control.range();
        let field = match control {
            Control::Amount => &mut self.amount,
            Control::Radius => &mut self.radius,
            Control::Detail => &mut self.detail,
            Control::Masking => &mut self.masking,
        };
        *field = if value.is_finite() {
            value.clamp(min, max)
        } else {
            control.default_value()
        };
    }

    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl SemanticState {
    pub fn sharpening(&self) -> Values {
        self.sharpening
    }

    pub fn set_sharpening(&mut self, control: Control, value: f32) {
        let before = self.sharpening;
        self.sharpening.set(control, value);
        if self.sharpening != before {
            self.version += 1;
        }
    }

    /// Tags a render snapshot. Edit storage and history compare only Values.
    pub fn with_sharpening_preview(mut self, preview: Option<Control>) -> Self {
        self.sharpening_preview = preview;
        self
    }

    pub fn sharpening_preview(&self) -> Option<Control> {
        self.sharpening_preview
    }
}
