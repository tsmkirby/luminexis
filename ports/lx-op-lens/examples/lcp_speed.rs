//! Synthetic CPU lens-stage timing and deterministic output fingerprint.
use lx_op_lens::{
    lcp::{Lcp, Plane},
    LensCorrection, Pipe, Roi, DEFAULT_WARP_INTERPOLATOR,
};
use std::time::Instant;
fn main() {
    let dimensions = [1536, 1024];
    let plane = Plane {
        center: [767.5, 511.5],
        focal: [975., 975.],
        radial: [-0.15, 0.05, -0.02],
        tangent: [0.001, -0.002],
        scale: 1.,
    };
    let green = Plane {
        radial: [0.; 3],
        tangent: [0.; 2],
        ..plane
    };
    let ca = [
        Plane {
            scale: 1.002,
            ..green
        },
        green,
        Plane {
            scale: 0.998,
            ..green
        },
    ];
    let mut lens = LensCorrection::default();
    lens.lcp = Some(Lcp::new(dimensions, Some(plane), Some(ca), Some(plane)));
    let pipe = Pipe {
        dimensions,
        interpolation: DEFAULT_WARP_INTERPOLATOR,
        monochrome: false,
        mask_display: 0,
    };
    let roi = Roi::new(0, 0, 1536, 1024, 1.);
    let input: Vec<_> = (0..1536 * 1024 * 4)
        .map(|i| (i % 1021) as f32 / 1021.)
        .collect();
    let mut out = vec![0.; input.len()];
    let mut ms = vec![];
    for _ in 0..8 {
        let start = Instant::now();
        lens.process(pipe, Default::default(), 4, &input, roi, &mut out, roi)
            .unwrap();
        ms.push(start.elapsed().as_secs_f64() * 1000.);
    }
    ms.remove(0);
    ms.sort_by(f64::total_cmp);
    let hash = out.iter().fold(0xcbf29ce484222325u64, |h, x| {
        (h ^ x.to_bits() as u64).wrapping_mul(0x100000001b3)
    });
    println!(
        "workers {} hash {hash:016x} median {:.2} ms range {:.2}..{:.2}",
        lx_op_lens::kernel_threads(),
        ms[3],
        ms[0],
        ms[6]
    );
}
