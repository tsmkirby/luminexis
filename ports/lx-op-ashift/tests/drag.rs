//! Isolated CPU sampler cost only. No RAW decoding, postprocessing, or UI.
//! Run with --release --ignored --nocapture, LX_THREADS=1 and 32 separately.
use lx_op_ashift::{Data, Roi, DEFAULT_WARP_FILTER};
use std::time::Instant;

#[test]
#[ignore = "45 MP synthetic geometry drag, approximately a minute"]
fn ashift_drag_benchmark() {
    let (w, h) = (8256, 5504);
    let steps = std::env::var("LX_ASHIFT_STEPS")
        .map_or(300, |x| x.parse::<usize>().unwrap())
        .max(7);
    for scale in [1620. / 5504., 1.] {
        let input = Roi::new(
            0,
            0,
            (w as f32 * scale) as i32,
            (h as f32 * scale) as i32,
            scale,
        );
        let mut src = vec![0.; input.samples() * 4];
        lx_par::par_bands_mut(&mut src, 4, 1024, |start, band| {
            for (i, x) in band.iter_mut().enumerate() {
                *x = (((start * 4 + i) as u32).wrapping_mul(2654435761) >> 8) as f32 / 16777216.;
            }
        });
        let mut dst = vec![0.; 2880 * 1620 * 4];
        for angle in [true, false] {
            let mut times = Vec::with_capacity(steps);
            let mut size = (0, 0);
            for i in 0..=steps {
                let value = ((i % 31) as f32 - 15.) / 15.;
                let t = Instant::now();
                let data = Data {
                    rotation: if angle { value * 12. } else { 6. },
                    lens_shift_v: if angle { 0.1 } else { value * 0.32 },
                    lens_shift_h: -0.08,
                    shear: 0.03,
                    focal_length: 28.,
                    orthocorrection: 0.,
                    aspect: 1.,
                    crop: [0., 1., 0., 1.],
                };
                let crop = data
                    .warp(w, h)
                    .unwrap()
                    .automatic_crop(Some([w as f32, h as f32]))
                    .unwrap();
                let warp = Data { crop, ..data }.warp(w, h).unwrap();
                let full = warp.output();
                let width = ((full.width as f32 * scale) as i32).min(2880);
                let height = ((full.height as f32 * scale) as i32).min(1620);
                let out = Roi::new(
                    ((full.width as f32 * scale) as i32 - width) / 2,
                    ((full.height as f32 * scale) as i32 - height) / 2,
                    width,
                    height,
                    scale,
                );
                warp.process(&src, input, &mut dst, out, DEFAULT_WARP_FILTER)
                    .unwrap();
                std::hint::black_box(&dst);
                if i > 0 {
                    times.push(t.elapsed().as_secs_f64() * 1000.)
                }
                size = (width, height);
            }
            times.sort_by(f64::total_cmp);
            println!("{} workers, scale {scale}, angle={angle}, last size {size:?}, {steps} samples, median {:.2} ms [{:.2},{:.2}], buffers {} bytes",lx_par::threads(),times[steps/2],times[0],times[steps-1],(src.len()+dst.len())*4);
        }
    }
}
