//! The guided filter stays full-frame so its Gaussian and regression windows
//! see their complete neighborhoods. The independent finish stage is lx-par
//! banded and uses global pixel coordinates.

use lx_op_colorequal::{commit_params, process, Params, WORK_REC2020};

fn render(threads: Option<&str>) -> Vec<u32> {
    match threads {
        Some(value) => std::env::set_var("LX_THREADS", value),
        None => std::env::remove_var("LX_THREADS"),
    }
    let (w, h) = (1_153usize, 19usize);
    let mut input = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            input.extend_from_slice(&[
                ((x * 17 + y * 3) % 4093) as f32 / 997.0,
                ((x * 5 + y * 19) % 4001) as f32 / 1_231.0,
                ((x * 11 + y * 7) % 4051) as f32 / 1_597.0,
                ((x + y) % 11) as f32 / 10.0,
            ]);
        }
    }
    let params = Params {
        threshold: 0.1, smoothing_hue: 1.0, contrast: 0.0, white_level: 1.0,
        chroma_size: 1.5, param_size: 1.0, use_filter: 1,
        saturation: [1.0; 8], hue: [0.0; 8], brightness: [1.0; 8], hue_shift: 0.0,
    };
    let data = commit_params(&params, Some(&WORK_REC2020));
    let mut output = vec![0.0; input.len()];
    assert!(process(&data, Some(&WORK_REC2020), &input, &mut output, w as i32, h as i32, 1.0, false));
    output.into_iter().map(f32::to_bits).collect()
}

#[test]
fn serial_and_banded_processing_are_bit_exact() {
    let serial = render(Some("1"));
    for threads in ["8", "32"] {
        assert_eq!(serial, render(Some(threads)), "{threads} workers");
    }
    let banded = render(None);
    assert_eq!(serial, banded, "serial and banded output differ");
    assert_eq!(banded, render(None), "banded output is not reproducible");
    std::env::remove_var("LX_THREADS");
}
