//! Direct proof that the port is scheduling independent.
//!
//! The earlier P4-20 review found the outputs changed with the thread count because the
//! kernels derived the CFA site from a *band-local* index: `lx-par` splits work into
//! bands, so each band restarted its local row/column at zero and the pattern re-phased at
//! every boundary. Every kernel here indexes the global row and column instead.
//!
//! This test is the only one in this binary, so flipping `LX_THREADS` between runs cannot
//! race with another test that shares the process-wide pool.

use lx_op_rawprepare::*;

/// A wide band-visible plane: wide enough that `lx-par` splits it even on a small machine,
/// and with a crop whose parity differs from zero so a re-phased site is detectable.
fn fixture_plane(width: usize, height: usize) -> (Vec<u16>, Vec<f32>) {
    let mut src = vec![0u16; width * height];
    for j in 0..height {
        for i in 0..width {
            // A value that differs per site and per position, so any site or index error
            // changes the result rather than cancelling out.
            src[j * width + i] = (100 + (j % 4) * 37 + i * 3) as u16;
        }
    }
    let mut dst = vec![0.0f32; width * height];
    let _ = &mut dst;
    (src, dst)
}

fn run(width: usize, height: usize, threads: Option<&str>) -> Vec<u32> {
    let (src, mut dst) = fixture_plane(width, height);
    match threads {
        Some(v) => std::env::set_var("LX_THREADS", v),
        None => std::env::remove_var("LX_THREADS"),
    }
    let params = Params {
        crop: [1, 3, 2, 5],
        black: [512, 1024, 1536, 2048],
        white: 14008,
        flat_field: FLAT_FIELD_OFF,
    };
    let d = commit_params(&params, 0x94949494, false, [width as u32, height as u32], &[]);
    // A one-column, three-row crop origin leaves `width - 1` columns per row, so the last
    // row of the plane cannot supply a whole output row and the port stops one short.
    let call = Call::new(width, height, width, [1, 3]);
    let rows = process_u16(&d, &call, &src, &Ctx::plain(), &mut dst);
    assert_eq!(rows, height - 4, "unexpected readable row count");
    dst.iter().map(|x| x.to_bits()).collect()
}

#[test]
fn output_is_identical_serial_and_banded() {
    // 1447 x 509 is prime-ish in both directions and far larger than any band, so the
    // banded run has many boundaries; one odd crop axis shifts the CFA phase.
    let (w, h) = (1447usize, 509usize);
    let serial = run(w, h, Some("1"));
    let banded = run(w, h, None);
    assert_eq!(serial.len(), banded.len());
    let diffs = serial
        .iter()
        .zip(&banded)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .count();
    assert_eq!(diffs, 0, "{diffs} of {} samples differ between serial and banded", serial.len());

    // And the banded run must be reproducible across repeats.
    let banded2 = run(w, h, None);
    assert_eq!(banded, banded2, "banded output is not deterministic");
    std::env::remove_var("LX_THREADS");
}
