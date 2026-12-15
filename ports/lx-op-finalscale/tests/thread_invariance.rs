//! Thread invariance: the pooled path must produce the same bits as the serial one.
//!
//! `dt_interpolation_resample` splits **output rows** across OpenMP threads, and every output pixel
//! starts from zero and reads only its own plan slice, so the pool width cannot change a value.
//! The port splits the same way (`par_bands_mut` over pixels, with each pixel's `meta` cursor
//! independent of its neighbours), and this test states that as an equality rather than an
//! expectation.
//!
//! `LX_THREADS` is read on every call, so one process can measure both modes.

mod common;

use common::{f32s, f32_of, interp_name, load};
use lx_op_finalscale::{distort_mask, process, Interpolator, Roi, Sampling};

fn roi(v: &serde_json::Value) -> Roi {
    Roi::new(
        v["x"].as_i64().unwrap() as i32,
        v["y"].as_i64().unwrap() as i32,
        v["w"].as_i64().unwrap() as i32,
        v["h"].as_i64().unwrap() as i32,
        f32_of(&v["scale"]),
    )
}

fn one_case(stem: &str) -> (Interpolator, Sampling, Vec<f32>, Roi, Vec<f32>, Roi) {
    let dir = common::dir("finalscale");
    let v = load(&dir.join(format!("{stem}.json")));
    let p = &v["process"];
    let itor = Interpolator::from_name(&interp_name(&v).unwrap()).unwrap();
    let pipe = p["pipe_type"].as_i64().unwrap_or(1) as i32;
    let input = f32s(&dir.join(format!("{stem}.in.f32")));
    (itor, Sampling::for_pipe(pipe), input, roi(&p["roi_in"]), vec![], roi(&p["roi_out"]))
}

/// 257x193 at 0.73 through all four kernels, plus the mask, plus a tile with odd origins: the
/// shapes the capture uses for the same question.
#[test]
fn the_pool_width_cannot_change_a_pixel() {
    let dir = common::dir("finalscale");
    let mut lanes = 0usize;
    let mut cases = 0usize;
    for stem in [
        "tap-generation-and-edge-replication-lanczos3-signed-0.73s27",
        "tap-generation-and-edge-replication-bicubic-x-0.73s27",
        "tap-generation-and-edge-replication-bilinear-signed-1.5s55",
        "tap-generation-and-edge-replication-lanczos2-constant-2s74",
        "allocation-and-special-values-NaN-1.5s49-none",
        "unity-copy-and-padding_lanczos3_1sEXPORT_o1_22x24",
    ] {
        if !dir.join(format!("{stem}.json")).exists() {
            continue;
        }
        let (itor, sampling, input, roi_in, _, roi_out) = one_case(stem);
        let n = roi_out.width.max(0) as usize * roi_out.height.max(0) as usize * 4;
        let mut serial = vec![0.0f32; n];
        let mut pooled = vec![0.0f32; n];
        std::env::set_var("LX_THREADS", "1");
        process(itor, sampling, &mut serial, &roi_out, &input, &roi_in).unwrap();
        std::env::set_var("LX_THREADS", "0");
        process(itor, sampling, &mut pooled, &roi_out, &input, &roi_in).unwrap();
        for i in 0..n {
            assert_eq!(
                serial[i].to_bits(),
                pooled[i].to_bits(),
                "{stem}: lane {i} differs between the serial and pooled runs"
            );
        }
        lanes += n;
        cases += 1;
    }
    eprintln!("finalscale thread invariance: {cases} cases, {lanes} lanes identical");
    assert!(cases >= 6);
}

/// The one-channel mask loop, whose inner horizontal sum is a four-lane reduction.
#[test]
fn the_mask_pool_width_cannot_change_a_value() {
    let dir = common::dir("finalscale");
    let mut lanes = 0usize;
    let mut cases = 0usize;
    for stem in [
        "mask-resample-lanczos3-signed-0.37-o3_5",
        "mask-resample-bicubic-NaN-Infs0.5-o0_0",
        "tile-seams-threading-and-devices-lanczos2-signeds0.73-o17_13",
        "tile-seams-threading-and-devices-bilinear-single-lanes0.125-o18_14",
    ] {
        let inp = dir.join(format!("{stem}.mask_in.f32"));
        if !inp.exists() {
            continue;
        }
        let v = load(&dir.join(format!("{stem}.json")));
        let itor = Interpolator::from_name(&interp_name(&v).unwrap()).unwrap();
        let (roi_in, roi_out) = (roi(&v["roi_in"]), roi(&v["roi_out"]));
        let input = f32s(&inp);
        let n = roi_out.width.max(0) as usize * roi_out.height.max(0) as usize;
        let mut serial = vec![0.0f32; n];
        let mut pooled = vec![0.0f32; n];
        std::env::set_var("LX_THREADS", "1");
        distort_mask(itor, &mut serial, &roi_out, &input, &roi_in).unwrap();
        std::env::set_var("LX_THREADS", "0");
        distort_mask(itor, &mut pooled, &roi_out, &input, &roi_in).unwrap();
        for i in 0..n {
            assert_eq!(
                serial[i].to_bits(),
                pooled[i].to_bits(),
                "{stem}: value {i} differs between the serial and pooled runs"
            );
        }
        lanes += n;
        cases += 1;
    }
    eprintln!("finalscale mask thread invariance: {cases} cases, {lanes} values identical");
    assert!(cases >= 3);
}

/// A synthetic full-resolution shape: 4097x2731 through each kernel, serial against pooled. This
/// is the case a real export hits, and it is large enough that the pool actually splits it.
#[test]
fn a_full_resolution_shape_is_thread_invariant() {
    let (w, h) = (4097i32, 2731i32);
    let mut input = vec![0.0f32; w as usize * h as usize * 4];
    for (i, v) in input.iter_mut().enumerate() {
        *v = ((i * 37 % 1009) as f32) / 1009.0;
    }
    let roi_in = Roi::new(0, 0, w, h, 1.0);
    let roi_out = Roi::new(0, 0, 2049, 1366, 0.5);
    for itor in Interpolator::ALL {
        let n = roi_out.width as usize * roi_out.height as usize * 4;
        let mut serial = vec![0.0f32; n];
        let mut pooled = vec![0.0f32; n];
        std::env::set_var("LX_THREADS", "1");
        process(itor, Sampling::Export, &mut serial, &roi_out, &input, &roi_in).unwrap();
        std::env::set_var("LX_THREADS", "0");
        process(itor, Sampling::Export, &mut pooled, &roi_out, &input, &roi_in).unwrap();
        assert_eq!(
            serial.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            pooled.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            "{}: serial and pooled differ",
            itor.name()
        );
        eprintln!("  {} 4097x2731 -> 2049x1366: {} lanes identical", itor.name(), n);
    }
    std::env::set_var("LX_THREADS", "1");
}
