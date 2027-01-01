//! Synthetic, full-scale default spot. Includes source choice and replay.
use lx_gc_retouch::{Image, Patch, Retouch};
use std::time::Instant;
fn main() {
    let (w, h) = (8256, 5504);
    let mut data = vec![0.; 4 * w * h];
    for (i, p) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let v = ((i as u32).wrapping_mul(2654435761) >> 12) as f32 / 1048576.;
        p.copy_from_slice(&[v, 0.8 * v, 0.9 * v, 1.]);
    }
    let mut image = Image {
        w,
        h,
        data: &mut data,
    };
    let mut samples = Vec::new();
    for i in 0..17 {
        let mut edit = Retouch::default();
        edit.patches.push(Patch {
            points: vec![[0.25 + i as f32 * 0.026, 0.33]],
            ..Default::default()
        });
        let start = Instant::now();
        edit.patches[0].choose_source(&image);
        edit.apply(&mut image);
        std::hint::black_box(&image);
        if i > 1 {
            samples.push(start.elapsed());
        }
    }
    samples.sort();
    println!(
        "{} workers, median {:?}, range {:?} to {:?}",
        lx_par::threads(),
        samples[7],
        samples[0],
        samples[14]
    );
}
