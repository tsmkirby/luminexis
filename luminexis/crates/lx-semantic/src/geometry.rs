//! Crop edges are fractions of the oriented frame, independent of render size.

use serde::{Deserialize, Serialize};

use crate::SemanticState;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Aspect {
    #[default]
    Free,
    Original,
    Square,
    FourFive,
    ThreeTwo,
    SixteenNine,
    Custom {
        width: u16,
        height: u16,
    },
}

impl Aspect {
    pub fn ratio(self, original: f32) -> Option<f32> {
        Some(match self {
            Self::Free => return None,
            Self::Original => original,
            Self::Square => 1.0,
            Self::FourFive => 4.0 / 5.0,
            Self::ThreeTwo => 3.0 / 2.0,
            Self::SixteenNine => 16.0 / 9.0,
            Self::Custom { width, height } => f32::from(width.max(1)) / f32::from(height.max(1)),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub crop: [f32; 4],
    pub aspect: Aspect,
    pub locked: bool,
    pub quarter_turns: u8,
    pub mirror: bool,
    pub angle: f32,
    pub vertical: f32,
    pub horizontal: f32,
    pub shear: f32,
    pub keep_inside: bool,
}

impl Default for Edit {
    fn default() -> Self {
        Self {
            crop: Self::FULL,
            aspect: Aspect::Free,
            locked: false,
            quarter_turns: 0,
            mirror: false,
            angle: 0.,
            vertical: 0.,
            horizontal: 0.,
            shear: 0.,
            keep_inside: true,
        }
    }
}

impl Edit {
    pub const FULL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn warped(self) -> bool {
        [self.angle, self.vertical, self.horizontal, self.shear].into_iter().any(|v| v != 0.)
    }

    pub fn changes_pixels(self) -> bool {
        self.crop != Self::FULL || self.quarter_turns != 0 || self.mirror || self.warped()
    }

    pub fn set_crop(&mut self, [left, top, right, bottom]: [f32; 4]) {
        const MIN_SIZE: f32 = 0.01;
        if [left, top, right, bottom].into_iter().all(f32::is_finite) {
            let left = left.clamp(0.0, 1.0 - MIN_SIZE);
            let top = top.clamp(0.0, 1.0 - MIN_SIZE);
            self.crop = [
                left,
                top,
                right.clamp(left + MIN_SIZE, 1.0),
                bottom.clamp(top + MIN_SIZE, 1.0),
            ];
        }
    }

    pub(crate) fn normalized(mut self) -> Self {
        self.quarter_turns %= 4;
        for (field, limit) in [(&mut self.angle,45.), (&mut self.vertical,100.),
            (&mut self.horizontal,100.), (&mut self.shear,100.)] {
            *field = if field.is_finite() { field.clamp(-limit, limit) } else { 0. };
        }
        let crop = std::mem::replace(&mut self.crop, Self::FULL);
        self.set_crop(crop);
        self
    }

    pub fn turn(&mut self, clockwise: bool) {
        let [left, top, right, bottom] = self.crop;
        if clockwise {
            self.quarter_turns = (self.quarter_turns + 1) % 4;
            self.crop = [1.0 - bottom, left, 1.0 - top, right];
        } else {
            self.quarter_turns = (self.quarter_turns + 3) % 4;
            self.crop = [top, 1.0 - right, bottom, 1.0 - left];
        }
    }

    pub fn flip(&mut self, vertical: bool) {
        let [left, top, right, bottom] = self.crop;
        self.mirror = !self.mirror;
        self.quarter_turns = ((if vertical { 6 } else { 4 }) - self.quarter_turns) % 4;
        self.crop = if vertical {
            [left, 1.0 - bottom, right, 1.0 - top]
        } else {
            [1.0 - right, top, 1.0 - left, bottom]
        };
    }
}

/// Normalized points before the perspective warp, orientation and crop.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guide {
    pub points: [[f32; 2]; 2],
    pub vertical: bool,
}

impl SemanticState {
    pub fn perspective_guides(&self) -> &[Guide] { &self.guides }

    pub fn set_perspective_guides(&mut self, guides: Vec<Guide>) {
        if self.guides != guides {
            self.guides = guides;
            self.version += 1;
        }
    }

    pub fn geometry(&self) -> Edit {
        self.geometry
    }

    pub fn set_geometry(&mut self, edit: Edit) {
        let edit = edit.normalized();
        if self.geometry != edit {
            self.geometry = edit;
            self.version += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_persistence_preserves_fractional_edit_and_reads_older_snapshots() {
        let mut state = SemanticState::default();
        let older = state.encode_edit(None).unwrap();
        assert!(
            !std::str::from_utf8(&older)
                .unwrap()
                .contains("\"geometry\"")
        );
        assert_eq!(
            SemanticState::decode_edit(&older, None).unwrap().geometry(),
            Edit::default()
        );

        let mut edit = Edit::default();
        edit.set_crop([0.125, 0.25, 0.875, 0.75]);
        edit.aspect = Aspect::FourFive;
        edit.locked = true;
        edit.angle = -4.3;
        edit.vertical = 83.;
        edit.horizontal = -36.;
        edit.shear = 12.;
        edit.keep_inside = false;
        edit.turn(true);
        edit.flip(true);
        state.set_geometry(edit);
        let bytes = state.encode_edit(None).unwrap();
        let saved = SemanticState::decode_edit(&bytes, None).unwrap();
        assert_eq!(saved.geometry(), edit);
        assert_eq!(saved.version(), state.version());
    }
}
