//! Thread invariance for `lx-op-demosaic-rcd`.
//!
//! Every kernel must produce the same bits whether the work runs on the caller (`LX_THREADS=1`)
//! or across the pool. The invariant is structural:
//!
//! - RCD's tiles are independent. A tile reads the global input and writes only its own
//!   interior, and neighbouring tiles meet exactly (`rowStart + 112 - 10 == rowStart + 92 + 10`),
//!   so the vertical bands partition the written rows and no band can see another's output.
//! - `rowStart` and `colStart` are multiples of the even stride 92, so the Bayer parity inside
//!   a tile is the global parity: a band boundary cannot re-phase the pattern.
//! - `lx-par`'s row banding inside PPG and the colour smoothing splits work by row only, and
//!   every loop indexes the global row and column.
//!
//! # One test, not four
//!
//! `lx_par` reads `LX_THREADS` on every call, so two tests flipping it concurrently would race
//! each other rather than test anything. Every kernel is exercised inside this one sequential
//! test.

use lx_op_demosaic_rcd::rcd::rcd_demosaic;
use lx_op_demosaic_rcd::*;

const RGGB: u32 = 0x94949494;
/// Big enough for six vertical and five horizontal RCD tiles, so internal seams and a partial
/// last tile are both in play.
const W: usize = 460;
const H: usize = 570;

fn with_threads<T>(threads: Option<&str>, f: impl FnOnce() -> T) -> T {
    match threads {
        Some(t) => std::env::set_var("LX_THREADS", t),
        None => std::env::remove_var("LX_THREADS"),
    }
    f()
}

/// A mosaic with structure at every scale: a ramp, a diagonal edge across a tile seam, near
/// black values that exercise the ratio floors, and a clipped square.
fn synthetic_mosaic(w: usize, h: usize) -> Vec<f32> {
    let mut px = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let site = (RGGB >> ((((y as i64) << 1 & 14) + (x as i64 & 1)) << 1) & 3) as f32;
            let mut v = 0.02 + (site + 1.0) / 128.0 + x as f32 / 2048.0 + y as f32 / 4096.0;
            if 2 * x as i64 - y as i64 > 17 {
                v += 0.30;
            }
            // A band of near-black samples, where the `eps` floors decide the gradients.
            if (150..200).contains(&y) && (60..140).contains(&x) {
                v *= 1e-5;
            }
            // A clipped square, so the scaler and the zero floor both matter.
            if (400..470).contains(&y) && (300..380).contains(&x) {
                v = 1.6;
            }
            px[y * w + x] = v;
        }
    }
    px
}

#[test]
fn every_kernel_is_identical_serial_and_banded() {
    let px = synthetic_mosaic(W, H);
    let roi = Roi::new(0, 0, W as i64, H as i64);
    let ctx = Ctx::full(RGGB);

    let rcd_run = |threads: Option<&str>| -> Vec<f32> {
        with_threads(threads, || {
            let mut out = vec![0f32; W * H * 4];
            rcd_demosaic(&mut out, &px, W, H, RGGB, 2.078125);
            out
        })
    };

    // Warm the pool so both runs compare two existing pools.
    let _ = rcd_run(None);
    let banded = rcd_run(None);
    let serial = rcd_run(Some("1"));

    let mut first = Vec::new();
    let mut diff = 0usize;
    for k in 0..W * H * 4 {
        if banded[k].to_bits() != serial[k].to_bits() {
            diff += 1;
            if first.len() < 8 {
                first.push(format!("lane {k} (row {}, col {}): serial {serial:?} banded {:?}", k / (W * 4), (k / 4) % W, banded[k]));
            }
        }
    }
    assert_eq!(diff, 0, "{diff} of {} lanes differ\n{first:#?}", W * H * 4);

    // And the banded run reproduces itself.
    assert_eq!(rcd_run(None), banded);

    // The comparison is only meaningful if the demosaic did something.
    let mut replaced = 0usize;
    for k in 0..W * H {
        if banded[k * 4 + 1].to_bits() != banded[k * 4].to_bits() {
            replaced += 1;
        }
    }
    assert!(replaced > W * H / 10, "only {replaced} pixels were reconstructed");

    // The whole module, including PPG's ring, `process`' dispatch and colour smoothing.
    let img = ImgFacts::default();
    let module_run = |params: &Params, threads: Option<&str>| -> Vec<f32> {
        with_threads(threads, || {
            let (d, _) = commit_params(params, &CommitCtx::bayer(RGGB));
            let mut out = vec![0f32; W * H * 4];
            process(&d, &ctx, &img, &roi, &px, &roi, &mut out).expect("process");
            out
        })
    };
    for params in [
        Params { demosaicing_method: method::RCD, ..Default::default() },
        Params { demosaicing_method: method::PPG, ..Default::default() },
        Params { demosaicing_method: method::RCD, color_smoothing: 2, ..Default::default() },
        Params { demosaicing_method: method::RCD, green_eq: greeneq::LOCAL, ..Default::default() },
        Params { demosaicing_method: method::PASSTHROUGH_COLOR, ..Default::default() },
    ] {
        let _ = module_run(&params, None);
        let a = module_run(&params, None);
        let b = module_run(&params, Some("1"));
        assert_eq!(
            a.iter().zip(&b).filter(|(x, y)| x.to_bits() != y.to_bits()).count(),
            0,
            "method {} / smoothing {} / green_eq {} changed with the pool width",
            params.demosaicing_method,
            params.color_smoothing,
            params.green_eq
        );
    }
    std::env::remove_var("LX_THREADS");

    println!(
        "thread invariance: {} RCD lanes and {} module configurations identical serial vs banded; \
         {replaced} pixels reconstructed",
        W * H * 4,
        5
    );
}

#[test]
fn every_cfa_decision_uses_the_global_coordinate() {
    // The failure this guards against: a band-local coordinate shifts the CFA phase, so the
    // first rows of every band after the first read the wrong colour, leaving a seam every
    // `TILEVALID` rows. The tile starts are multiples of 92 and 92 is even, so a row and the
    // same row two further on must resolve to the same colour.
    for j in [0i64, 1, 91, 92, 93, 184, 185, 459] {
        for i in [0i64, 1, 91, 92, 459] {
            let a = fc(RGGB, j, i);
            assert!(a < 3, "colour {a} at ({j},{i}) on a Bayer word");
            assert_eq!(a, fc(RGGB, j + 2, i), "row {j} and {} disagree at column {i}", j + 2);
        }
    }
    // RCD's tile geometry, and the property that makes the bands disjoint.
    assert_eq!(rcd::TILEVALID, 92);
    assert_eq!(rcd::TILEVALID % 2, 0, "an odd stride would re-phase the CFA");
    assert_eq!(rcd::TILESIZE - 2 * rcd::BORDER, rcd::TILEVALID);
    println!("cfa: decisions are a pure function of the global coordinate, stride 92 is even");
}
