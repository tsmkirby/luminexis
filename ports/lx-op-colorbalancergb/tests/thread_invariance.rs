//! `colorbalancergb` pixels are independent, so lx-par band boundaries must not affect output.
//! Keep both thread configurations in this one test because `LX_THREADS` is process-wide.

use lx_op_colorbalancergb::{process, Params, WorkProfile};

fn render(threads: Option<&str>) -> Vec<u32> {
    match threads {
        Some(value) => std::env::set_var("LX_THREADS", value),
        None => std::env::remove_var("LX_THREADS"),
    }

    // Width and height span many lx-par bands. Position-dependent, non-neutral RGB values
    // exercise the pixel path while preserving the production per-pixel arithmetic.
    let (w, h) = (1447usize, 509usize);
    let mut input = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            input.extend_from_slice(&[
                ((x * 17 + y * 3) % 4093) as f32 / 997.0,
                ((x * 5 + y * 19) % 4001) as f32 / 1231.0,
                ((x * 11 + y * 7) % 4051) as f32 / 1597.0,
                1.0,
            ]);
        }
    }
    let params = Params::default();
    let profile = WorkProfile::linear_rec2020();
    process(&input, w, h, &params, &profile)
        .into_iter()
        .map(f32::to_bits)
        .collect()
}

#[test]
fn output_is_identical_serial_and_banded() {
    let serial = render(Some("1"));
    let banded = render(None);
    assert_eq!(serial, banded, "serial and banded output differ");
    assert_eq!(banded, render(None), "banded output is not reproducible");
    std::env::remove_var("LX_THREADS");
}
