use super::SemanticState;

/// Six primary controls, then three row-major output mixes in whole percent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Calibration(pub [i16; 15]);

impl Default for Calibration {
    fn default() -> Self {
        Self([0, 0, 0, 0, 0, 0, 100, 0, 0, 0, 100, 0, 0, 0, 100])
    }
}

impl Calibration {
    pub const LABELS: [&'static str; 15] = [
        "Red hue",
        "Red saturation",
        "Green hue",
        "Green saturation",
        "Blue hue",
        "Blue saturation",
        "Red from red",
        "Red from green",
        "Red from blue",
        "Green from red",
        "Green from green",
        "Green from blue",
        "Blue from red",
        "Blue from green",
        "Blue from blue",
    ];
    pub fn active(self) -> Option<[i16; 15]> {
        (self != Self::default()).then_some(self.0)
    }
    pub(crate) fn bounded(mut self) -> Self {
        for (i, x) in self.0.iter_mut().enumerate() {
            let limit = if i < 6 { 100 } else { 200 };
            *x = (*x).clamp(-limit, limit);
        }
        self
    }
    /// Largest remainders keep the rounded total exact. A zero sum or a
    /// scaled coefficient outside the slider range has no proportional fix.
    pub fn balanced(mut self, output: usize) -> Option<Self> {
        if output >= 3 {
            return None;
        }
        let start = 6 + 3 * output;
        let row = &mut self.0[start..start + 3];
        let total: i32 = row.iter().copied().map(i32::from).sum();
        if total == 0 {
            return None;
        }
        let mut remainder = [0; 3];
        for (i, x) in row.iter_mut().enumerate() {
            let n = i32::from(*x) * 100 * total.signum();
            if n.abs() > 200 * total.abs() {
                return None;
            }
            *x = n.div_euclid(total.abs()) as i16;
            remainder[i] = n.rem_euclid(total.abs());
        }
        for _ in row.iter().sum::<i16>()..100 {
            let i = (0..3).max_by_key(|&i| remainder[i]).unwrap();
            row[i] += 1;
            remainder[i] = -1;
        }
        Some(self)
    }
}
impl SemanticState {
    pub fn calibration(&self) -> Calibration {
        self.calibration
    }
    pub fn set_calibration(&mut self, value: Calibration) {
        let value = value.bounded();
        if self.calibration != value {
            self.calibration = value;
            self.version += 1;
        }
    }
}

#[test]
fn calibration_transfer() {
    use crate::{transfer::Group, transfer_selection::TransferSelection};
    let mut a = SemanticState::default();
    let mut c = Calibration::default();
    c.0[0] = -73;
    c.0[6..9].copy_from_slice(&[70, 70, -20]);
    c = c.balanced(0).unwrap();
    assert_eq!(c.0[6..9].iter().sum::<i16>(), 100);
    a.set_calibration(c);
    let saved = SemanticState::decode_edit(&a.encode_edit(None).unwrap(), None).unwrap();
    let mut b = SemanticState::default();
    let sel = TransferSelection::from_group_mask(Group::Calibration.bit());
    b.transfer_from(&saved, sel, None);
    assert_eq!(b.calibration(), c);
    c.0[9] = 50;
    a.set_calibration(c);
    b.transfer_from(&a, sel, Some(&saved));
    assert_eq!(b.calibration(), c);
    b.reset_all();
    let bytes = b.encode_edit(None).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("calibration"));
    assert_eq!(
        SemanticState::decode_edit(&bytes, None)
            .unwrap()
            .calibration()
            .active(),
        None
    );
    c.0[6..9].copy_from_slice(&[1, -1, 0]);
    assert!(c.balanced(0).is_none());
}
