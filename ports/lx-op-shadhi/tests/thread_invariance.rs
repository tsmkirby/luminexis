use lx_op_shadhi::{commit, process, Params, BILATERAL, GAUSSIAN};

#[test]
fn thread_invariance() {
    let (w, h) = (521, 197);
    let input: Vec<f32> = (0..w * h)
        .flat_map(|i| {
            let r = (i * 719 % 997) as f32 / 997.0;
            [r * 150.0 - 20.0, r * 200.0 - 100.0, 100.0 - r * 200.0, r]
        })
        .collect();
    let original = std::env::var_os("LX_THREADS");
    for algorithm in [GAUSSIAN, BILATERAL] {
        for order in [0, 1, 2] {
            let d = commit(&Params {
                shadhi_algo: algorithm,
                order,
                radius: 13.0,
                flags: 255,
                ..Params::default()
            });
            let mut parallel = vec![0.0; input.len()];
            let mut serial = vec![0.0; input.len()];
            std::env::set_var("LX_THREADS", "6");
            process(&d, &input, w, h, 0.75, 1.5, &mut parallel);
            std::env::set_var("LX_THREADS", "1");
            process(&d, &input, w, h, 0.75, 1.5, &mut serial);
            assert!(
                parallel
                    .iter()
                    .zip(&serial)
                    .all(|(a, b)| a.to_bits() == b.to_bits()),
                "algorithm={algorithm}, order={order}"
            );
        }
    }
    if let Some(value) = original {
        std::env::set_var("LX_THREADS", value);
    } else {
        std::env::remove_var("LX_THREADS");
    }
}
