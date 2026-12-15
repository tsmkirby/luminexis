//! Full-resolution timing for `lx-op-crop`, printed for `docs/tasks/P4-40-result.md`.
//!
//! `docs/bench/BASELINE.md` table B has no row for crop: it covers exposure, sharpen, colorbalancergb,
//! colorequal, sigmoid, colorin, demosaic, highlights and channelmixerrgb. There is therefore no
//! darktable "best" figure for this module, and this test prints the two thread modes so the number in
//! the result file is reproducible rather than quoted.
//!
//! The geometry is the full-res Leica M10 frame table B uses (5976x3984, four lanes), through a crop
//! that keeps three quarters of each axis, so the copy is the row branch and the memory traffic is the
//! realistic one.
//!
//! Each mode reports the **median of five**, not the best: a single-threaded 380 MB copy on a shared
//! machine is bimodal (page faults and turbo both move it by 2x), and a best-of-N hides that.

use lx_op_crop::{copy_image_roi, Data, Roi};

const W: i32 = 5976;
const H: i32 = 3984;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

#[test]
fn full_resolution_timing() {
    let piece = Data { aspect: 0.0, cx: 0.0, cy: 0.0, cw: 0.75, ch: 0.75, ratio_n: -1, ratio_d: -1 };
    let frame = Roi::with_scale(0, 0, W, H, 1.0);
    let out = lx_op_crop::modify_roi_out(&piece, &frame, lx_op_crop::Pipe::from_bits(2));
    let input = vec![0.25f32; (W * H * 4) as usize];
    let mut output = vec![0.0f32; (out.width * out.height * 4) as usize];
    let mut full_out = vec![0.0f32; (W * H * 4) as usize];

    println!(
        "crop, full resolution {W}x{H} RGBA -> {}x{} (median of 5 per mode)",
        out.width, out.height
    );

    let mut crop = |threads: &str| -> f64 {
        std::env::set_var("LX_THREADS", threads);
        let mut times = Vec::with_capacity(5);
        for _ in 0..5 {
            let t0 = std::time::Instant::now();
            let b = copy_image_roi(4, &input, &frame, &mut output, &out).unwrap();
            times.push(t0.elapsed().as_secs_f64() * 1000.0);
            assert!(matches!(
                b,
                lx_op_crop::CopyBranch::Contiguous | lx_op_crop::CopyBranch::Rows
            ));
        }
        median(times)
    };
    let one = crop("1");
    let many = crop("0");
    println!("  row crop {:.1}x{:.1}: 1 thread {one:.1} ms, pool {many:.1} ms, ratio {:.2}",
        out.width as f32 / W as f32, out.height as f32 / H as f32, one / many);

    let mut identity = |threads: &str| -> f64 {
        std::env::set_var("LX_THREADS", threads);
        let mut times = Vec::with_capacity(5);
        for _ in 0..5 {
            let t0 = std::time::Instant::now();
            copy_image_roi(4, &input, &frame, &mut full_out, &frame).unwrap();
            times.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        median(times)
    };
    let i1 = identity("1");
    let i2 = identity("0");
    println!("  identity {W}x{H}: 1 thread {i1:.1} ms, pool {i2:.1} ms, ratio {:.2}", i1 / i2);

    // The point maps at the count a corner-drag overlay presents, with a box that actually offsets.
    let offset_piece = Data { aspect: 0.0, cx: 0.13, cy: 0.27, cw: 0.81, ch: 0.92, ratio_n: 0, ratio_d: 0 };
    let mut pts = vec![1.5f32; 4096 * 2];
    std::env::set_var("LX_THREADS", "1");
    let mut fs = Vec::new();
    let mut bs = Vec::new();
    for _ in 0..5 {
        let t0 = std::time::Instant::now();
        lx_op_crop::distort_transform(&offset_piece, &frame, lx_op_crop::Pipe::from_bits(1), &mut pts);
        fs.push(t0.elapsed().as_secs_f64() * 1000.0);
        let t0 = std::time::Instant::now();
        lx_op_crop::distort_backtransform(&offset_piece, &frame, lx_op_crop::Pipe::from_bits(1), &mut pts);
        bs.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "  point maps, 4096 pairs: forward {:.3} ms, backward {:.3} ms (single thread, median)",
        median(fs),
        median(bs)
    );

    std::env::remove_var("LX_THREADS");
}
