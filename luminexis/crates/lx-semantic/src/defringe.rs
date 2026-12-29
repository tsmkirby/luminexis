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
    Radius,
    Threshold,
}

impl Control {
    pub const ALL: [Self; 8] = [
        Self::PurpleAmount,
        Self::PurpleCenter,
        Self::PurpleWidth,
        Self::GreenAmount,
        Self::GreenCenter,
        Self::GreenWidth,
        Self::Radius,
        Self::Threshold,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Radius => "Radius",
            Self::Threshold => "Threshold",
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
            Self::Radius => 5.0,
            Self::Threshold | Self::PurpleAmount | Self::GreenAmount => 100.0,
            _ => 360.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Values {
    pub(crate) disabled: bool,
    radius: f32,
    threshold: f32,
    purple: [f32; 3],
    green: [f32; 3],
}

impl Default for Values {
    fn default() -> Self {
        Self {
            disabled: false, radius: 2., threshold: 13.,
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
        if control == Control::Radius { return self.radius; }
        if control == Control::Threshold { return self.threshold; }
        let i = control as usize;
        self.windows()[i / 3][i % 3]
    }

    pub fn enabled(self) -> bool {
        !self.disabled && (self.purple[0] > 0. || self.green[0] > 0.)
    }

    pub fn active(self) -> bool {
        self.enabled() && self.windows()
            .iter()
            .any(|[amount, _, width]| *amount > 0.0 && *width > 0.0)
    }

    pub(crate) fn set(&mut self, control: Control, value: f32) {
        let value = if value.is_finite() { value } else { Self::default().get(control) };
        match control {
            Control::Radius => { self.radius = value.clamp(0.5,5.); return; }
            Control::Threshold => { self.threshold = value.clamp(0.,100.); return; }
            _ => {}
        }
        let i = control as usize;
        let window = if i < 3 {
            &mut self.purple
        } else {
            &mut self.green
        };
        window[i % 3] = value.clamp(0., control.maximum());
    }

    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl SemanticState {
    pub fn defringe(&self) -> Values {
        self.defringe
    }

    pub fn enable_defringe(&mut self, on: bool) {
        let before = self.defringe;
        if on && before.purple[0] == 0. && before.green[0] == 0. {
            self.defringe.purple[0] = 100.;
            self.defringe.green[0] = 100.;
        }
        self.defringe.disabled = !on && (before.purple[0] > 0. || before.green[0] > 0.);
        if before != self.defringe { self.version += 1; }
    }

    pub fn clear_defringe(&mut self) {
        if !self.defringe.is_default() {
            self.defringe = Values::default();
            self.version += 1;
        }
    }

    pub fn set_defringe(&mut self, control: Control, value: f32) {
        let before = self.defringe;
        self.defringe.set(control, value);
        if self.defringe != before {
            self.version += 1;
        }
    }
}

#[test]
fn legacy_and_disabled_round_trip() {
    let v: Values = serde_json::from_str(r#"{"purple":[80,310,120],"green":[0,130,120]}"#).unwrap();
    assert!(v.active());
    assert_eq!((v.radius,v.threshold),(2.,13.));
    let mut state = SemanticState::default();
    state.enable_defringe(true);
    assert_eq!(state.defringe().windows().map(|w| w[0]),[100.;2]);
    state.set_defringe(Control::Radius,4.7);
    state.set_defringe(Control::Threshold,0.);
    state.enable_defringe(false);
    let mut restored = SemanticState::decode_edit(&state.encode_edit(None).unwrap(),None).unwrap();
    assert!(!restored.defringe().active());
    assert_eq!(restored.defringe(),state.defringe());
    restored.enable_defringe(true);
    assert_eq!(restored.defringe().get(Control::Radius),4.7);
    assert!(restored.defringe().active());
}
