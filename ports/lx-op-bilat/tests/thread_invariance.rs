use lx_op_bilat::{process, Mode, Params};

#[test]
fn serial_and_six_worker_results_are_bit_identical() {
    let (w, h) = (521, 197);
    let input: Vec<f32> = (0..w * h)
        .flat_map(|i| {
            let x = i % w;
            let y = i / w;
            let l = (x * 17 + y * 79 + x * y % 97) % 191;
            [l as f32 * 0.75 - 12.0, x as f32 * 0.1, y as f32 * 0.2, 1.0]
        })
        .collect();
    let previous = std::env::var_os("LX_THREADS");
    for p in [
        Params::default(),
        Params {
            mode: Mode::Bilateral,
            sigma_r: 7.0,
            sigma_s: 9.0,
            ..Params::default()
        },
    ] {
        let run = |threads: &str| {
            std::env::set_var("LX_THREADS", threads);
            let mut result = vec![-123.0; input.len()];
            process(&input, &mut result, w, h, &p, 1.0, 0.6);
            result
        };
        let serial = run("1");
        let threaded = run("6");
        for (i, (a, b)) in serial.iter().zip(&threaded).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "mode {:?}, lane {i}", p.mode);
        }
    }
    match previous {
        Some(value) => std::env::set_var("LX_THREADS", value),
        None => std::env::remove_var("LX_THREADS"),
    }
}
