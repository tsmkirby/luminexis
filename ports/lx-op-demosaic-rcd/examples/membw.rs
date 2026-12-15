//! What does this machine's memory system deliver for the shapes RCD writes?
//!
//! P4-51's gap to 43 ms is a factor of two, and the first question is whether the tile loop is
//! compute bound at this pool width or has already hit the memory system. Each case is a pure
//! store or copy over the same 5976x3984 buffers, banded through `lx_par` exactly as
//! `rcd_demosaic` bands its output, so the numbers are comparable to `examples/poolbench`.
//!
//! `LX_THREADS=N cargo run --release --example membw`

use lx_par::par_bands_mut;
use std::time::Instant;

const W: usize = 5976;
const H: usize = 3984;
const PLANE: usize = W * H;

fn p50(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn time<F: FnMut()>(mut f: F) -> f64 {
    f();
    let mut t = Vec::new();
    for _ in 0..5 {
        let s = Instant::now();
        f();
        t.push(s.elapsed().as_secs_f64() * 1e3);
    }
    p50(t)
}

fn gb(ms: f64, bytes: f64) -> f64 {
    bytes / (ms * 1e6)
}

fn main() {
    let width = std::env::var("LX_THREADS").unwrap_or_else(|_| "0".into());
    let mut out = vec![0f32; PLANE * 4];
    let mut src = vec![0f32; PLANE];
    for (i, v) in src.iter_mut().enumerate() {
        *v = (i % 251) as f32;
    }

    // 1. The four-lane store RCD's write-back performs: 380 MB written, nothing read.
    let t_lanes = time(|| {
        par_bands_mut(&mut out, W * 4, 4, |_r0, band| {
            for v in band.iter_mut() {
                *v = 1.0f32;
            }
        });
    });

    // 2. The same plane, one lane in four: what the alpha clear costs.
    let t_lane3 = time(|| {
        par_bands_mut(&mut out, W * 4, 4, |_r0, band| {
            for lane in band.chunks_mut(4) {
                lane[3] = 0.0;
            }
        });
    });

    // 3. Read one plane, write four lanes: RCD's whole traffic per pixel.
    let t_rw = time(|| {
        let src = &src[..];
        par_bands_mut(&mut out, W * 4, 4, |r0, band| {
            for (r, ob) in band.chunks_mut(W * 4).enumerate() {
                let ib = &src[(r0 + r) * W..(r0 + r + 1) * W];
                for c in 0..W {
                    let v = ib[c];
                    let o = &mut ob[c * 4..c * 4 + 4];
                    o[0] = v;
                    o[1] = v;
                    o[2] = v;
                    o[3] = 0.0;
                }
            }
        });
    });

    // 4. The same, four lanes at a time: does the compiler's vector store change anything?
    let t_rw4 = time(|| {
        let src = &src[..];
        par_bands_mut(&mut out, W * 4, 4, |r0, band| {
            for (r, ob) in band.chunks_mut(W * 4).enumerate() {
                let ib = &src[(r0 + r) * W..(r0 + r + 1) * W];
                for (o, v) in ob.chunks_exact_mut(4).zip(ib.iter()) {
                    o.copy_from_slice(&[*v, *v, *v, 0.0]);
                }
            }
        });
    });

    println!(
        "LX_THREADS={width:<3} 4-lane store {t_lanes:6.1} ms ({:5.1} GB/s)   lane-3 clear {t_lane3:6.1} ms \
         ({:5.1} GB/s)   read1/write4 {t_rw:6.1} ms ({:5.1} GB/s total)   vectorised {t_rw4:6.1} ms ({:5.1} GB/s total)",
        gb(t_lanes, PLANE as f64 * 16.0),
        gb(t_lane3, PLANE as f64 * 4.0),
        gb(t_rw, PLANE as f64 * 20.0),
        gb(t_rw4, PLANE as f64 * 20.0)
    );
}
