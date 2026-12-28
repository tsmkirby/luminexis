use lx_gc_effects::{
    Values,
    grain::{Field, Plan},
};

#[test]
fn unit_composite_matches_scalar_special_values() {
    let plan = Plan::new(
        Values {
            grain_amount: 100.,
            ..Default::default()
        },
        72,
        [2880, 1620],
        [17, 31],
    );
    let mut input: Vec<_> = [-0., 0., 0.0031308, 0.5, 1., -1., f32::NAN, 2.]
        .into_iter()
        .flat_map(|x| [x, x, x, 1.])
        .collect();
    let mut reference = input.clone();
    plan.apply(&mut reference, 8, true);
    plan.preview(&mut input, 8, &mut Field::default());
    for (a, b) in input.iter().zip(reference) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}
