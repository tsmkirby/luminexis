//! P4-74 device timing using normalized real raw mosaics from p471_raw_dump.
use lx_op_finalscale::{Interpolator, Roi};
use lx_pipe::gpu::GpuPipe;
use std::time::Duration;

fn report(label: &str, samples: &[Duration]) {
    let mut ms: Vec<_> = samples.iter().skip(1).map(|d| d.as_secs_f64()*1000.0).collect();
    ms.sort_by(f64::total_cmp);
    println!("{label}: p50 {:.3} ms ({ms:?})", ms[ms.len()/2]);
}

fn main() {
    let path = std::env::args().nth(1).expect("normalized raw dump");
    let bytes = std::fs::read(&path).unwrap();
    let w = u32::from_le_bytes(bytes[..4].try_into().unwrap());
    let h = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let filters = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let mosaic: Vec<f32> = bytes[12..].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    drop(bytes);
    let mut pipe = GpuPipe::new().unwrap();
    pipe.set_memory_budget(8_000_000_000);
    println!("{} {w}x{h}", pipe.adapter_line());
    if w == 5976 {
        println!("clipped {}", mosaic.iter().filter(|&&v| v >= 0.987).count());
        pipe.set_highlights_profiling(true);
        let (total, reduce) = pipe.bench_opposed_mosaic(&mosaic, w, h, 6).unwrap();
        report("opposed", &total);
        report("ordered reduce", &reduce);
        pipe.set_highlights_profiling(false);
        use lx_op_highlights::{mode, process, Ctx, Data, Params, Roi, opposed::OpposedCache};
        let data = Data { params: Params { mode: mode::OPPOSED, clip: 1.0, ..Params::default() } };
        let ctx = Ctx::mosaic(0x94949494);
        let roi = Roi::new(0, 0, i64::from(w), i64::from(h));
        let mut cpu = vec![0.0; mosaic.len()];
        process(&data, &ctx, &mut OpposedCache::cold(), &roi, &mosaic, &roi, &mut cpu).unwrap();
        let gpu = pipe.eval_highlights(&mosaic, &data, &ctx, &roi, &roi).unwrap();
        let mismatches = cpu.iter().zip(&gpu).filter(|(a,b)| a.to_bits() != b.to_bits()).count();
        println!("opposed real full-frame bit mismatches: {mismatches}");
        assert_eq!(mismatches, 0);
        pipe.reclaim_idle();
    }
    let filters = (0..16).fold(0u32, |acc, i| {
        let c = (filters >> (2*i)) & 3;
        acc | (if c == 3 {1} else {c}) << (2*i)
    });
    let mut rgba = vec![0.0; mosaic.len()*4];
    lx_op_demosaic_rcd::rcd::rcd_demosaic(&mut rgba, &mosaic, w as usize, h as usize, filters, 1.0);
    drop(mosaic);
    report("gamma", &pipe.bench_gamma(&rgba,w,h,6).unwrap());
    pipe.reclaim_idle();
    let ri = Roi::new(0,0,w as i32,h as i32,1.0);
    for scale in [0.5, 2048.0/w as f32] {
        let ro = Roi::new(0,0,(w as f32*scale) as i32,(h as f32*scale) as i32,scale);
        for kernel in Interpolator::ALL {
            let samples = pipe.bench_finalscale(&rgba,ri,ro,kernel,6).unwrap();
            report(&format!("finalscale {} {}x{}",kernel.name(),ro.width,ro.height), &samples);
            pipe.reclaim_idle();
        }
    }
}

