//! Presence controls map to native history parameters for global and masked edits.

use crate::{ControlId, ControlSpec, Scope, SemanticState};

pub const IDS: [ControlId; 3] = [ControlId::Texture, ControlId::Clarity, ControlId::Dehaze];

pub(super) const fn spec(id: ControlId, key: &'static str, label: &'static str) -> ControlSpec {
    ControlSpec {
        id,
        key,
        label,
        min: -100.0,
        max: 100.0,
        neutral: 0.0,
        units: "slider",
        step: 1.0,
        fine_step: 0.1,
        strip_step: 25.0,
        scope: Scope::GlobalAndLocal,
        bindings: &[],
        interacts: &[],
    }
}

pub struct Edit {
    pub operation: &'static str,
    pub params: Vec<u8>,
    /// The Lab L-channel blend retains the original chroma.
    pub luma_only: bool,
}

pub fn active(state: &SemanticState) -> bool {
    IDS.into_iter().any(|id| state.get(id) != 0.0)
}

pub fn edits(state: &SemanticState) -> impl Iterator<Item = Edit> + '_ {
    IDS.into_iter().filter_map(|id| edit(id, state.get(id)))
}

pub fn edit(id: ControlId, value: f64) -> Option<Edit> {
    if !value.is_finite() || value == 0.0 {
        return None;
    }
    let amount = value.clamp(-100.0, 100.0) as f32 / 100.0;
    let (operation, params, luma_only) = match id {
        ControlId::Texture => {
            let mut params = 3_i32.to_le_bytes().to_vec();
            for _ in 0..5 {
                params.extend((0..6).flat_map(|i| (i as f32 / 5.0).to_le_bytes()));
            }
            for weight in [0.0, 0.65, 1.0, 0.0, 0.0, 0.0] {
                params.extend((0.5 + weight * amount * 0.20).to_le_bytes());
            }
            params.extend([0.5_f32; 12].into_iter().flat_map(f32::to_le_bytes));
            params.extend([0.0_f32; 12].into_iter().flat_map(f32::to_le_bytes));
            params.extend(1.0_f32.to_le_bytes());
            ("atrous", params, true)
        }
        ControlId::Clarity => {
            let mut params = 1_i32.to_le_bytes().to_vec(); // local Laplacian
            params.extend(
                [0.5, 0.5, amount * 0.75, 0.35]
                    .into_iter()
                    .flat_map(f32::to_le_bytes),
            );
            ("bilat", params, false)
        }
        ControlId::Dehaze => {
            let mut params = Vec::from((amount * 0.8).to_le_bytes());
            params.extend(0.5_f32.to_le_bytes());
            params.extend(0_i32.to_le_bytes()); // compatibility
            params.extend(1_i32.to_le_bytes()); // adaptive
            ("hazeremoval", params, false)
        }
        _ => return None,
    };
    Some(Edit {
        operation,
        params,
        luma_only,
    })
}
