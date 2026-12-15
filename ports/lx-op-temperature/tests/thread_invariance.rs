//! Direct proof that the temperature kernels are scheduling independent.
//!
//! The earlier P4-20 review found outputs that changed with the thread count because the
//! site was derived from a band-local index. Every kernel here indexes the global row and
//! column, so the band boundary cannot re-phase the CFA.
//!
//! This is the only test in this binary, so toggling `LX_THREADS` between runs cannot race
//! another test over the process-wide pool. `lx-par` checks the `1` override on every call,
//! so one process can exercise both modes.

use lx_op_temperature::*;

fn plane(width: usize, height: usize) -> Vec<f32> {
    (0..width * height)
        .map(|k| {
            let j = k / width;
            let i = k % width;
            (1.0 + (j % 7) as f32) * 1e-3 + (i % 11) as f32 * 1e-6
        })
        .collect()
}

fn run_bayer(width: usize, height: usize, threads: Option<&str>) -> Vec<u32> {
    match threads {
        Some(v) => std::env::set_var("LX_THREADS", v),
        None => std::env::remove_var("LX_THREADS"),
    }
    // A word whose upper two bytes are non-zero, so the four-row cycle is exercised and a
    // two-row mask would collide rows >= 2.
    let d = Data { coeffs: [1.9375, 1.0, 1.5625, 1.25], preset: 0 };
    let src = plane(width, height);
    let mut dst = vec![0.0f32; src.len()];
    process_bayer(&d, 0x0000_1616, width, &src, &mut dst);
    dst.iter().map(|x| x.to_bits()).collect()
}

fn run_xtrans(width: usize, height: usize, threads: Option<&str>) -> Vec<u32> {
    match threads {
        Some(v) => std::env::set_var("LX_THREADS", v),
        None => std::env::remove_var("LX_THREADS"),
    }
    let d = Data { coeffs: [1.9375, 1.0, 1.5625, 1.25], preset: 0 };
    let src = plane(width, height);
    let mut dst = vec![0.0f32; src.len()];
    let map = core::array::from_fn(|k| ((k * 3 + 1) % 4) as u8);
    process_xtrans(&d, &map, width, &src, &mut dst);
    dst.iter().map(|x| x.to_bits()).collect()
}

fn run_rgba(width: usize, height: usize, threads: Option<&str>) -> Vec<u32> {
    match threads {
        Some(v) => std::env::set_var("LX_THREADS", v),
        None => std::env::remove_var("LX_THREADS"),
    }
    let d = Data { coeffs: [1.9375, 1.0, 1.5625, 1.25], preset: 0 };
    let src = plane(width * height * 4, 1);
    let mut dst = vec![0.0f32; src.len()];
    process_rgba(&d, &src, &mut dst);
    dst.iter().map(|x| x.to_bits()).collect()
}

fn assert_mode_free(name: &str, f: impl Fn(usize, usize, Option<&str>) -> Vec<u32>) {
    let (w, h) = (1447usize, 509usize);
    let serial = f(w, h, Some("1"));
    let banded = f(w, h, None);
    let diffs = serial.iter().zip(&banded).filter(|(a, b)| a != b).count();
    assert_eq!(diffs, 0, "{name}: {diffs} of {} lanes differ serial vs banded", serial.len());
    let again = f(w, h, None);
    assert_eq!(banded, again, "{name}: banded output is not deterministic");
}

#[test]
fn kernels_are_identical_serial_and_banded() {
    assert_mode_free("bayer", run_bayer);
    assert_mode_free("xtrans", run_xtrans);
    assert_mode_free("rgba", run_rgba);
    std::env::remove_var("LX_THREADS");
}
