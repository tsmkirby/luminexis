use lx_semantic::{ControlId, SemanticState, presence};

fn values(blob: &[u8]) -> Vec<f32> {
    blob.chunks_exact(4)
        .map(|word| f32::from_le_bytes(word.try_into().unwrap()))
        .collect()
}

#[test]
fn texture_changes_the_luma_curve_only() {
    let positive = presence::edit(ControlId::Texture, 100.0).unwrap();
    let negative = presence::edit(ControlId::Texture, -100.0).unwrap();
    assert!(positive.luma_only && negative.luma_only);
    assert_eq!(positive.operation, "atrous");
    let plus = values(&positive.params);
    let minus = values(&negative.params);
    assert_eq!(&plus[31..37], &[0.5, 0.63, 0.7, 0.5, 0.5, 0.5]);
    assert_eq!(&minus[31..37], &[0.5, 0.37, 0.3, 0.5, 0.5, 0.5]);
    assert_eq!(&plus[37..], &minus[37..]);
    assert_eq!(&plus[37..49], &[0.5; 12]);
    assert_eq!(&plus[49..61], &[0.0; 12]);
}

#[test]
fn clarity_and_dehaze_parameters_and_clamping() {
    for value in [-100.0, 100.0] {
        let clarity = presence::edit(ControlId::Clarity, value).unwrap();
        let dehaze = presence::edit(ControlId::Dehaze, value).unwrap();
        assert_eq!(&clarity.params[0..4], &1_i32.to_le_bytes());
        assert_eq!(clarity.operation, "bilat");
        assert_eq!(
            values(&clarity.params[4..]),
            [0.5, 0.5, 0.75 * (value / 100.0) as f32, 0.35]
        );
        assert_eq!(dehaze.operation, "hazeremoval");
        assert_eq!(&dehaze.params[8..], &[0, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(
            values(&dehaze.params[..8]),
            [0.8 * (value / 100.0) as f32, 0.5]
        );
        assert_eq!(
            dehaze.params,
            presence::edit(ControlId::Dehaze, value * 2.0)
                .unwrap()
                .params
        );
    }
}

#[test]
fn neutral_has_no_history_instances_and_values_round_trip() {
    let root = SemanticState::default();
    assert_eq!(presence::edits(&root).count(), 0);
    let mut state = root.clone();
    for (id, value) in presence::IDS.into_iter().zip([-71.0, 3.5, 100.0]) {
        state.set(id, value);
    }
    assert_eq!(presence::edits(&state).count(), 3);
    let saved =
        SemanticState::decode_edit(&state.encode_edit(Some(&root)).unwrap(), Some(&root)).unwrap();
    for id in presence::IDS {
        assert_eq!(saved.get(id), state.get(id));
        state.set(id, 0.0);
    }
    assert!(!presence::active(&state));
    assert_eq!(presence::edits(&state).count(), 0);
}
