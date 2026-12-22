//! Timestamp p50 for the remaining P7-17 speed rows. Headless; no original RAW
//! is rewritten. Color Balance RGB, base curve and shadhi use a deterministic
//! Leica-sized working image. X-Trans 3-pass times the X-T5 mosaic.

use lx_core::ImageF32;
use lx_pipe::gpu::{GpuPipe, Stage, XTrans, XTransMode};
use std::time::Duration;

const FULL_W: u32 = 5976;
const FULL_H: u32 = 3984;
const FIT_LONG: u32 = 1600;

fn fit_size(w: u32, h: u32) -> (u32, u32) {
    if w >= h {
        (FIT_LONG, (h * FIT_LONG).div_ceil(w))
    } else {
        ((w * FIT_LONG).div_ceil(h), FIT_LONG)
    }
}

fn rgba(w: u32, h: u32) -> Vec<f32> {
    let mut data = vec![0.0f32; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            data[i] = 0.08 + 0.7 * (x as f32 / w as f32);
            data[i + 1] = 0.10 + 0.6 * (y as f32 / h as f32);
            data[i + 2] = 0.12 + 0.4 * ((x + y) as f32 / (w + h) as f32);
            data[i + 3] = 1.0;
        }
    }
    data
}

fn downscale(src: &[f32], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<f32> {
    let mut out = vec![0.0f32; (dw * dh * 4) as usize];
    for y in 0..dh {
        for x in 0..dw {
            let sx = x * sw / dw;
            let sy = y * sh / dh;
            let si = ((sy * sw + sx) * 4) as usize;
            let di = ((y * dw + x) * 4) as usize;
            out[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    out
}

fn ms(t: Duration) -> f64 {
    t.as_secs_f64() * 1.0e3
}

fn p50(mut times: Vec<Duration>) -> f64 {
    times.sort_unstable();
    ms(times[times.len() / 2])
}

fn time_cbr(pipe: &mut GpuPipe, w: u32, h: u32, data: &[f32]) -> f64 {
    let image = ImageF32::new(w, h, 4, data.to_vec()).unwrap();
    pipe.upload_image(&image).unwrap();
    let profile = lx_op_colorbalancergb::WorkProfile::linear_rec2020();
    let mut params = lx_op_colorbalancergb::Params::default();
    params.contrast = 0.1;
    params.saturation_global = 0.05;
    pipe.set_colorbalance(&params, &profile);
    pipe.run().unwrap();
    let mut times = Vec::new();
    for run in 0..6 {
        params.saturation_global = 0.05 + ((run + 1) as f32) * 1.0e-4;
        pipe.set_colorbalance(&params, &profile);
        let report = pipe.run().unwrap();
        let elapsed = report
            .stage_gpu
            .iter()
            .find(|(s, _)| *s == Stage::ColorBalanceRgb)
            .unwrap_or_else(|| {
                panic!(
                    "CBR timestamp missing; stages={:?} gpu={:?}",
                    report.stages, report.stage_gpu
                )
            })
            .1;
        if run != 0 {
            times.push(elapsed);
        }
    }
    p50(times)
}

fn time_base(pipe: &mut GpuPipe, w: u32, h: u32, data: &[f32]) -> f64 {
    let image = ImageF32::new(w, h, 4, data.to_vec()).unwrap();
    pipe.upload_image(&image).unwrap();
    let mut base = lx_op_basecurve::Params::default();
    base.basecurve_nodes[0] = 6;
    for (node, (x, y)) in base.basecurve[0].iter_mut().zip([
        (0.0, 0.0),
        (0.005, 0.0025),
        (0.15, 0.3),
        (0.4, 0.7),
        (0.75, 0.95),
        (1.0, 1.0),
    ]) {
        *node = lx_op_basecurve::Node { x, y };
    }
    pipe.set_basecurve(&base).unwrap();
    pipe.run().unwrap();
    let mut times = Vec::new();
    for run in 0..6 {
        base.basecurve[0][2].y = 0.3 + ((run + 1) as f32) * 1.0e-6;
        pipe.set_basecurve(&base).unwrap();
        let report = pipe.run().unwrap();
        let elapsed = report
            .stage_gpu
            .iter()
            .find(|(s, _)| *s == Stage::BaseCurve)
            .unwrap()
            .1;
        if run != 0 {
            times.push(elapsed);
        }
    }
    p50(times)
}

fn time_shadhi(pipe: &mut GpuPipe, w: u32, h: u32, data: &[f32]) -> f64 {
    let params = lx_op_shadhi::commit(&lx_op_shadhi::Params {
        shadhi_algo: lx_op_shadhi::BILATERAL,
        ..Default::default()
    });
    let mut times = pipe.bench_shadhi(data, w, h, &params, 6).unwrap();
    times.remove(0);
    p50(times)
}

fn decode_xt5() -> (Vec<f32>, u32, u32, XTrans) {
    let path = std::path::Path::new(
        r"C:\Dev\LUMINEXIS_data\corpus\fujifilm\Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF",
    );
    let raw = rawler::decode_file(path).expect("decode X-T5");
    let rawler::RawImageData::Integer(samples) = &raw.data else {
        panic!("integer mosaic required")
    };
    let cfa = &raw.camera.cfa;
    assert_eq!((cfa.width, cfa.height, raw.cpp), (6, 6, 1));
    let cfa = std::array::from_fn(|y| std::array::from_fn(|x| cfa.color_at(y, x) as u8));
    let black = &raw.blacklevel;
    let white = raw.whitelevel.0[0] as f32;
    let input = samples
        .iter()
        .enumerate()
        .map(|(p, &sample)| {
            let y = p / raw.width;
            let x = p % raw.width;
            let b = black.levels[(y % black.height) * black.width + x % black.width].as_f32();
            (sample as f32 - b) / (white - b)
        })
        .collect();
    (input, raw.width as u32, raw.height as u32, cfa)
}

fn main() {
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    println!("{}", pipe.adapter_line());
    let full = rgba(FULL_W, FULL_H);
    let (fw, fh) = fit_size(FULL_W, FULL_H);
    let fit = downscale(&full, FULL_W, FULL_H, fw, fh);
    println!("CBR Fit {fw}x{fh} p50 {:.3} ms", time_cbr(&mut pipe, fw, fh, &fit));
    println!(
        "CBR full {FULL_W}x{FULL_H} p50 {:.3} ms",
        time_cbr(&mut pipe, FULL_W, FULL_H, &full)
    );
    if std::env::args().any(|a| a == "--cbr-only") {
        return;
    }
    println!(
        "basecurve fusion0 Fit {fw}x{fh} p50 {:.3} ms",
        time_base(&mut pipe, fw, fh, &fit)
    );
    println!(
        "shadhi bilateral Fit {fw}x{fh} p50 {:.3} ms",
        time_shadhi(&mut pipe, fw, fh, &fit)
    );
    println!(
        "shadhi bilateral full {FULL_W}x{FULL_H} p50 {:.3} ms",
        time_shadhi(&mut pipe, FULL_W, FULL_H, &full)
    );
    if std::env::args().any(|a| a == "--xtrans") {
        let (input, width, height, cfa) = decode_xt5();
        pipe.bench_xtrans(&input, width, height, &cfa, XTransMode::Markesteijn3, 1)
            .unwrap();
        let times = pipe
            .bench_xtrans(&input, width, height, &cfa, XTransMode::Markesteijn3, 5)
            .unwrap();
        println!(
            "X-Trans 3-pass full {width}x{height} p50 {:.3} ms",
            p50(times)
        );
    }
}
