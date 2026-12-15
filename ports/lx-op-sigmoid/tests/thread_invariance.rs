//! Exact output comparison between serial and lx-par banded execution.
//! Keep this as one test because LX_THREADS is process-wide.
use lx_op_sigmoid::{commit_params, process, Params};

#[test]
fn both_processing_modes_are_bit_identical_serial_and_banded() {
    const W: usize = 521;
    const H: usize = 197;
    let mut input = vec![0.0f32; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let k = (y * W + x) * 4;
            let v = 0.02 + 4.0 * (x as f32 / W as f32) * (y as f32 / H as f32);
            input[k] = v;
            input[k + 1] = v * (0.6 + 0.4 * x as f32 / W as f32);
            input[k + 2] = v * (0.3 + 0.7 * y as f32 / H as f32);
            input[k + 3] = ((x + 3 * y) % 17) as f32 / 16.0;
        }
    }

    for color_processing in [0, 1] {
        let data = commit_params(&Params { color_processing, hue_preservation: 63.0,
            red_inset: 0.02, green_inset: 0.01, blue_rotation: 0.015, ..Params::default() });
        std::env::remove_var("LX_THREADS");
        let mut banded = vec![0.0f32; input.len()];
        process(&data, &input, W * H, &mut banded);

        std::env::set_var("LX_THREADS", "1");
        let mut serial = vec![0.0f32; input.len()];
        process(&data, &input, W * H, &mut serial);
        let differences = banded.iter().zip(&serial)
            .filter(|(a, b)| a.to_bits() != b.to_bits()).count();
        assert_eq!(differences, 0, "mode {color_processing}: {differences} output lanes differ");
    }
    std::env::remove_var("LX_THREADS");
}
