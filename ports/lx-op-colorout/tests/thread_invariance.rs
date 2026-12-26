//! Thread invariance for `lx-op-colorout`.
//!
//! `colorout` is pointwise and tiles its loop the same way `process` does (`COUT:521-546`), and every
//! output pixel is a function of one input pixel, so the pool width cannot change a value. This
//! states that as an equality over the capture corpus and over a full-resolution shape.

mod common;

use common::{dir, load};
use lx_op_colorout::{commit, process, ProfileType};

#[test]
fn the_pool_width_cannot_change_a_pixel() {
    let d = dir();
    let mut lanes = 0usize;
    let mut cases = 0usize;
    for stem in [
        "thread-tiles-and-lane-three-t1i0-257x193",
        "thread-tiles-and-lane-three-t1i1-257x193",
        "thread-tiles-and-lane-three-t26i0-257x193",
        "thread-tiles-and-lane-three-t4i0-257x193",
    ] {
        let path = d.join(format!("{stem}.json"));
        if !path.exists() {
            continue;
        }
        let v = load(&path);
        let n = (v["process"]["roi_out"]["w"].as_i64().unwrap() * v["process"]["roi_out"]["h"].as_i64().unwrap())
            as usize;
        let input = common::f32s(&d.join(format!("{stem}.in.f32")));
        let rest = stem.strip_prefix("thread-tiles-and-lane-three-t").unwrap();
        let kind = ProfileType::from_i32(rest.split('i').next().unwrap().parse().unwrap()).unwrap();
        let piece = match commit(kind, lx_op_colorout::Intent::Perceptual) {
            Ok(p) => p,
            Err(_) => continue,
        };
        let mut serial = vec![0.0f32; n * 4];
        let mut pooled = vec![0.0f32; n * 4];
        std::env::set_var("LX_THREADS", "1");
        process(&piece, &input, &mut serial, 4, n).unwrap();
        std::env::set_var("LX_THREADS", "0");
        process(&piece, &input, &mut pooled, 4, n).unwrap();
        for i in 0..n * 4 {
            assert_eq!(
                serial[i].to_bits(),
                pooled[i].to_bits(),
                "{stem}: lane {i} differs between the serial and pooled runs"
            );
        }
        lanes += n * 4;
        cases += 1;
    }
    eprintln!("colorout thread invariance: {cases} cases, {lanes} lanes identical");
    assert_eq!(cases, 4);
}

/// A full-resolution shape through each branch that has a CPU transform.
#[test]
fn a_full_resolution_shape_is_thread_invariant() {
    let (w, h) = (4097usize, 2731usize);
    let n = w * h;
    let input: Vec<f32> = (0..n * 4)
        .map(|i| {
            let k = i % 4;
            if k == 3 {
                (i % 97) as f32 / 97.0
            } else {
                ((i * 37) % 1009) as f32 / 1009.0 * 120.0 - 20.0
            }
        })
        .collect();
    for kind in [ProfileType::Srgb, ProfileType::LinRec2020] {
        let piece = commit(kind, lx_op_colorout::Intent::Perceptual).unwrap();
        let mut serial = vec![0.0f32; n * 4];
        let mut pooled = vec![0.0f32; n * 4];
        std::env::set_var("LX_THREADS", "1");
        process(&piece, &input, &mut serial, 4, n).unwrap();
        std::env::set_var("LX_THREADS", "0");
        process(&piece, &input, &mut pooled, 4, n).unwrap();
        assert_eq!(
            serial.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            pooled.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            "{kind:?}: serial and pooled differ"
        );
        eprintln!("  {kind:?} {w}x{h}: {} lanes identical", n * 4);
    }
    // The Lab identity is a copy, and so is the format guard's `min(channels, 4)` copy.
    let lab = lx_op_colorout::commit_lab();
    let mut serial = vec![0.0f32; n * 4];
    let mut pooled = vec![0.0f32; n * 4];
    std::env::set_var("LX_THREADS", "1");
    process(&lab, &input, &mut serial, 4, n).unwrap();
    std::env::set_var("LX_THREADS", "0");
    process(&lab, &input, &mut pooled, 4, n).unwrap();
    assert_eq!(
        serial.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        pooled.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        "Lab: serial and pooled differ"
    );
    std::env::set_var("LX_THREADS", "1");
}

/// A large picture takes the streamed route. Its pixels match the plain route's.
#[test]
fn a_large_picture_matches_its_strips() {
    let n = 5 * 1024 * 1024 + 3;
    let input: Vec<f32> = (0..n * 4).map(|i| ((i * 37) % 1009) as f32 / 10.0 - 20.0).collect();
    for profile in [ProfileType::Srgb, ProfileType::LinRec2020] {
        let piece = commit(profile, lx_op_colorout::Intent::Perceptual).unwrap();
        let mut whole = vec![7.0f32; n * 4 + 1];
        let mut parts = vec![7.0f32; n * 4 + 1];
        // Offset by one float, so the destination is not aligned either.
        process(&piece, &input, &mut whole[1..], 4, n).unwrap();
        for (src, dst) in input.chunks(4096).zip(parts[1..].chunks_mut(4096)) {
            process(&piece, src, dst, 4, src.len() / 4).unwrap();
        }
        assert!(whole.iter().zip(&parts).all(|(a, b)| a.to_bits() == b.to_bits()), "{profile:?}");
    }
}
