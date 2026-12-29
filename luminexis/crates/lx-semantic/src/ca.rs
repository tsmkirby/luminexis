//! Global Optics edits. Guide and mode use the darktable v1 enum values.
use crate::SemanticState;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChromaticAberration {
    pub raw: bool,
    pub amount: u8,
    pub radius: u16,
    pub guide: u8,
    pub mode: u8,
}

impl Default for ChromaticAberration {
    fn default() -> Self {
        Self {
            raw: false,
            amount: 0,
            radius: 5,
            guide: 1,
            mode: 0,
        }
    }
}

impl ChromaticAberration {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub(crate) fn normalized(mut self) -> Self {
        self.amount = self.amount.min(100);
        self.radius = self.radius.clamp(1, 500);
        if self.guide > 2 {
            self.guide = 1;
        }
        if self.mode > 2 {
            self.mode = 0;
        }
        self
    }
    pub fn strength(self) -> f64 {
        f64::from(self.amount) / 100.
    }
}

impl SemanticState {
    pub fn chromatic_aberration(&self) -> ChromaticAberration {
        self.ca
    }
    pub fn set_chromatic_aberration(&mut self, value: ChromaticAberration) {
        let value = value.normalized();
        if self.ca != value {
            self.ca = value;
            self.version += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer_selection::{SettingKind, TransferSelection, catalog};

    #[test]
    fn ca_saved_reset_and_opt_in_transfer() {
        let mut source = SemanticState::default();
        let v = ChromaticAberration {
            raw: true,
            amount: 50,
            radius: 9,
            guide: 2,
            mode: 1,
        };
        source.set_chromatic_aberration(v);
        assert_eq!(source.chromatic_aberration().strength(), 0.5);
        let saved = source.encode_edit(None).unwrap();
        let loaded = SemanticState::decode_edit(&saved, None).unwrap();
        assert_eq!(loaded.chromatic_aberration(), v);
        let slot = catalog()
            .iter()
            .position(|d| d.kind == SettingKind::ChromaticAberration)
            .unwrap();
        let mut to = SemanticState::default();
        let mut selection = TransferSelection::paste_previous();
        assert!(!selection.get(slot));
        to.transfer_from(&loaded, selection, None);
        assert_eq!(to.chromatic_aberration(), ChromaticAberration::default());
        selection.set(slot, true);
        to.transfer_from(&loaded, selection, None);
        assert_eq!(to.chromatic_aberration(), v);
        to.reset_all();
        assert_eq!(to.chromatic_aberration(), ChromaticAberration::default());
    }
}
