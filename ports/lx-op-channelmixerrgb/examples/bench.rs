//! Timing: the CAT16 arm at full resolution, one thread and the pool.
//!
//! Run with `cargo run --release --example bench -- 6064 4040` (the Nikon Z 6 II's active
//! area) and compare against `docs/bench/BASELINE.md`, which records darktable 5.6.2
//! full-resolution `channelmixerrgb` at 35 ms (OpenCL, p50) and 72 ms (CPU, p50).
use lx_op_channelmixerrgb::{process, Adaptation, CommitContext, Matrix, Params, Piece};

fn work_matrix_rec2020() -> (Matrix, Matrix) {
    // The linear Rec.2020 matrices the captures recorded.
    let m_in = [
        [0.673_474_8, 0.165_675_46, 0.125_049_73, 0.0],
        [0.279_040_55, 0.675_347_3, 0.045_612_1, 0.0],
        [-0.001_932_709_7, 0.029_981_442, 0.796_851_3, 0.0],
        [0.0, 0.0, 0.0, 0.0],
    ];
    let m_out = [
        [1.647_250_3, -0.393_625_86, -0.235_971_38, 0.0],
        [-0.682_616_65, 1.647_609_6, 0.012_813_048, 0.0],
        [0.029_678_674, -0.062_945_84, 1.253_884_9, 0.0],
        [0.0, 0.0, 0.0, 0.0],
    ];
    (m_in, m_out)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let w: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(6064);
    let h: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(4040);
    let n = w * h * 4;

    let params = Params::default();
    let piece: Piece = lx_op_channelmixerrgb::commit_params(&params, &CommitContext::synthetic());
    assert_eq!(piece.adaptation, Adaptation::Cat16);
    let (m_in, m_out) = work_matrix_rec2020();
    let profiles = lx_op_channelmixerrgb::Profiles { rgb_to_xyz: m_in, xyz_to_rgb: m_out };

    let mut input = vec![0.0f32; n];
    for (i, px) in input.chunks_exact_mut(4).enumerate() {
        let x = (i % w) as f32 / w as f32;
        let y = (i / w) as f32 / h as f32;
        px[0] = 0.18 * x;
        px[1] = 0.18 * y;
        px[2] = 0.18 * (1.0 - x);
        px[3] = 1.0;
    }
    let mut out = vec![0.0f32; n];

    let mut time = |threads: &str| -> f64 {
        std::env::set_var("LX_THREADS", threads);
        let mut best = f64::MAX;
        for _ in 0..5 {
            let t0 = std::time::Instant::now();
            process(&piece, &CommitContext::synthetic(), &profiles, &input, &mut out).expect("runs");
            best = best.min(t0.elapsed().as_secs_f64() * 1000.0);
        }
        best
    };
    let one = time("1");
    let pool = time("0");
    std::env::remove_var("LX_THREADS");
    println!("channelmixerrgb CAT16 {w}x{h} ({n} lanes)");
    println!("  LX_THREADS=1 : {one:.2} ms");
    println!("  pool         : {pool:.2} ms ({} workers)", lx_op_channelmixerrgb::kernel_threads());
    println!("  darktable best from docs/bench/BASELINE.md: 35 ms (OpenCL p50), 72 ms (CPU p50)");
    println!("  gap vs dt best: {:.2}x", one / 35.0);
}
