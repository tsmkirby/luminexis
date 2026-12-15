//! Gate 3: pixels, bit for bit, at tolerance 0.
//!
//! Every `orientation-all-eight_*` capture is reproduced from its own `.in.f32` through
//! [`lx_op_flip::process`] and [`lx_op_flip::distort_mask`], and every `tiling-and-opencl` tile through
//! the same `process` on the rectangle the tile was handed.
//!
//! # The two things this gate is careful about
//!
//! * **Lane bits, not values.** Each lane is compared as a `u32` bit pattern, so a NaN payload and a
//!   signed zero have to come through unchanged - which is what the source's `memcpy(bpp)` does.
//! * **Tiles reflect their own rectangle.** The source reflects within `roi_in`, so a tile whose
//!   derived extent is smaller than the frame is *not* a crop of the full-frame output. Each tile
//!   capture records that comparison in `vs_full_frame` beside a `.oracle_full_crop.f32`, and this gate
//!   asserts the port reproduces the recorded verdict rather than assuming the two agree.

mod common;

use lx_op_flip::{distort_mask, process, Rect};

#[test]
fn every_orientation_reproduces_the_captured_planes() {
    let dir = common::fixtures();
    let mut cases = 0;
    let mut plane_lanes = 0usize;
    let mut mask_lanes = 0usize;
    for (stem, v) in common::cases() {
        if !stem.starts_with("orientation-all-eight_") {
            continue;
        }
        let o = v["stored_orientation"].as_i64().unwrap() as i32;
        let rect = Rect::new(
            v["process"]["roi_in"]["w"].as_i64().unwrap() as i32,
            v["process"]["roi_in"]["h"].as_i64().unwrap() as i32,
        );
        // The buffer the capture supplied is the ROI it reports; a flip never invents a larger one.
        assert_eq!(v["process"]["supplied_input_wh"][0].as_i64().unwrap(), rect.width as i64);
        assert_eq!(v["process"]["supplied_input_wh"][1].as_i64().unwrap(), rect.height as i64);

        let out = rect.swapped(o);
        let (ow, oh) = (out.width as usize, out.height as usize);
        assert_eq!(v["process"]["roi_out"]["w"].as_i64().unwrap() as usize, ow);
        assert_eq!(v["process"]["roi_out"]["h"].as_i64().unwrap() as usize, oh);

        let input = common::f32s(&dir.join(format!("{stem}.in.f32")));
        let want = common::f32s(&dir.join(format!("{stem}.out.f32")));
        assert_eq!(input.len(), (rect.width as usize) * (rect.height as usize) * 4, "{stem} input");
        assert_eq!(want.len(), ow * oh * 4, "{stem} output extent");
        let mut got = vec![0.0f32; want.len()];
        process(o, rect, 4, &input, &mut got).expect("buffers match the ROI");
        assert_eq!(
            got.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            want.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "{stem} orientation {o} RGBA"
        );
        plane_lanes += want.len();

        let mask_in = common::f32s(&dir.join(format!("{stem}.mask_in.f32")));
        let mask_want = common::f32s(&dir.join(format!("{stem}.mask_out.f32")));
        assert_eq!(mask_in.len(), (rect.width as usize) * (rect.height as usize), "{stem} mask in");
        assert_eq!(mask_want.len(), ow * oh, "{stem} mask extent");
        let mut mask_got = vec![0.0f32; mask_want.len()];
        distort_mask(o, rect, &mask_in, &mut mask_got).expect("buffers match the ROI");
        assert_eq!(
            mask_got.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            mask_want.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "{stem} orientation {o} one-lane mask"
        );
        mask_lanes += mask_want.len();
        cases += 1;
    }
    assert_eq!(cases, 40, "8 orientations x 5 dimensions");
    // 1x1, 1x7, 7x1, 5x3 and 4x6 over eight orientations: 1 + 7 + 7 + 15 + 24 pixels each.
    assert_eq!(plane_lanes, 8 * (1 + 7 + 7 + 15 + 24) * 4);
    assert_eq!(mask_lanes, 8 * (1 + 7 + 7 + 15 + 24));
}

#[test]
fn every_tile_reproduces_its_own_capture_and_its_recorded_full_frame_verdict() {
    let dir = common::fixtures();
    let mut tiles = 0;
    let mut equal = 0;
    let mut differing = 0;
    for (stem, v) in common::cases() {
        if !stem.starts_with("tiling-and-opencl-") || stem.contains("__opencl") {
            continue;
        }
        // The case name is the only place the tile captures record the orientation
        // (`...-o5y_5x3_t1_2`); the piece itself stores it and the harness does not re-emit it.
        let o = common::orientation_from_case(&stem);
        // The rectangle `process` is handed is the tile's own derived `roi_in`, i.e. the input
        // buffer's extent - not the frame's.
        let rect = Rect::new(
            v["process"]["roi_in"]["w"].as_i64().unwrap() as i32,
            v["process"]["roi_in"]["h"].as_i64().unwrap() as i32,
        );
        assert_eq!(
            v["process"]["supplied_input_wh"][0].as_i64().unwrap() as i32,
            rect.width,
            "{stem} supplied width"
        );
        assert_eq!(
            v["process"]["supplied_input_wh"][1].as_i64().unwrap() as i32,
            rect.height,
            "{stem} supplied height"
        );
        let input = common::f32s(&dir.join(format!("{stem}.in.f32")));
        let want = common::f32s(&dir.join(format!("{stem}.out.f32")));
        assert_eq!(input.len(), (rect.width as usize) * (rect.height as usize) * 4, "{stem} input");
        let mut got = vec![0.0f32; want.len()];
        process(o, rect, 4, &input, &mut got).expect("buffers match the ROI");
        assert_eq!(
            got.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            want.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "{stem} orientation {o} tile"
        );

        // The same rectangle of the full-frame output is captured beside every non-full-frame tile.
        // The port must agree with the recorded verdict, which is the source's TILING_FULL_ROI
        // property measured; the full-frame tiles have no crop because they *are* the frame.
        let crop_path = dir.join(format!("{stem}.oracle_full_crop.f32"));
        if crop_path.exists() {
            let crop = common::f32s(&crop_path);
            let observed = got.len() == crop.len()
                && got.iter().zip(&crop).all(|(a, b)| a.to_bits() == b.to_bits());
            let recorded = v["vs_full_frame"]["bitwise_equal"].as_bool().expect("bitwise_equal");
            assert_eq!(
                observed, recorded,
                "{stem}: the port says equal={observed}, the capture recorded {recorded}"
            );
            if observed {
                equal += 1;
            } else {
                differing += 1;
            }
        }
        tiles += 1;
    }
    assert_eq!(tiles, 56, "8 orientations x {{full, t0_0, t1_2}} x 2 frames, plus 8 t3_5 on the wide one");
    assert_eq!(equal, 21, "the CPU census P4-34 recorded");
    assert_eq!(differing, 19, "reflected tiles whose extent is smaller than the frame");
    assert_eq!(equal + differing, 40, "every tile with a full-frame crop has a verdict");
}

#[test]
fn the_opencl_half_is_the_same_permutation_on_the_faces_it_shares() {
    // The device kernel maps the same permutation with one packed float4 per pixel and guards both the
    // padded work items and the destination. Where the capture's CL output equals its CPU twin the
    // port must too; where it differs, the difference is the device's own and is recorded per row. The
    // port has no GPU path, so this test states the split rather than asserting device parity.
    let dir = common::fixtures();
    let mut same = 0;
    let mut differs = 0;
    for (stem, _v) in common::cases() {
        let Some(base) = stem.strip_suffix("__opencl") else { continue };
        let cpu = common::f32s(&dir.join(format!("{base}.out.f32")));
        let gpu = common::f32s(&dir.join(format!("{stem}.out.f32")));
        assert_eq!(cpu.len(), gpu.len(), "{stem} buffer sizes");
        if cpu.iter().zip(&gpu).all(|(a, b)| a.to_bits() == b.to_bits()) {
            same += 1;
        } else {
            differs += 1;
        }
    }
    assert_eq!(same, 36, "the CL half agrees with the CPU half on the non-swapping orientations");
    assert_eq!(differs, 20, "and differs on the swapping ones, in the capture as recorded");
}
