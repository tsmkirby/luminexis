//! Gate 3: pixels, bit for bit, at tolerance 0.
//!
//! Crop's `process` and `distort_mask` are `dt_iop_copy_image_roi` (`IBUF:186-238`): a lane move with a
//! zero-fill fallback, no arithmetic. The captures therefore separate the three branches by which
//! inputs they change, and this gate asserts both the buffers and the branch the source takes.
//!
//! # The three branches, and what the capture can distinguish
//!
//! * **Equal extents** copy the local buffer contiguously whatever the global origins are, so the
//!   capture's `equal extents with origins differing` case is the input repeated verbatim - and the copy
//!   must ignore the origins entirely to produce it.
//! * **A contained row crop** with a non-negative offset copies whole rows at `dx`/`dy`.
//! * **A padded fallback** copies per pixel and zero-fills the samples the input rectangle lacks,
//!   which is the only branch that can write a zero into a buffer that had none.

mod common;

use lx_op_crop::{copy_image_roi, process, CopyBranch, Roi};

#[test]
fn every_cpu_copy_capture_is_reproduced_lane_for_lane() {
    let dir = common::fixtures();
    let mut cases = 0;
    let mut contiguous = 0;
    let mut rows_branch = 0;
    let mut per_pixel = 0;
    for stem in [
        "roi-copy-mask-and-device-equal_extents_with_origins_differing",
        "roi-copy-mask-and-device-valid_contained_row_crop_with_nonnegative_offset",
        "roi-copy-mask-and-device-padded_per-pixel_fallback_with_unavailable_right_or_bottom_samples",
    ] {
        let v = common::load(&dir.join(format!("{stem}.json")));
        let input_rect: Vec<i64> = v["input_rect"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
        let output_rect: Vec<i64> = v["output_rect"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
        let roi_in = Roi::new(input_rect[0] as i32, input_rect[1] as i32, input_rect[2] as i32, input_rect[3] as i32);
        let roi_out = Roi::new(output_rect[0] as i32, output_rect[1] as i32, output_rect[2] as i32, output_rect[3] as i32);

        let input = common::f32s(&dir.join(format!("{stem}.in.f32")));
        let want = common::f32s(&dir.join(format!("{stem}.out.f32")));
        assert_eq!(input.len(), (roi_in.width * roi_in.height * 4) as usize, "{stem} input extent");
        assert_eq!(want.len(), (roi_out.width * roi_out.height * 4) as usize, "{stem} output extent");
        let mut got = vec![0.0f32; want.len()];
        let branch = process(&input, &roi_in, &mut got, &roi_out).expect("buffers match the ROI");
        assert_eq!(
            common::bit_vec(&got),
            common::bit_vec(&want),
            "{stem} RGBA ({branch:?})"
        );

        // The mask is the same copy with one lane, and the capture prefilled it with a canary, so it is
        // also the check that the port writes every lane.
        let mask_in = common::f32s(&dir.join(format!("{stem}.mask_in.f32")));
        let mask_want = common::f32s(&dir.join(format!("{stem}.mask_out.f32")));
        assert_eq!(mask_in.len(), (roi_in.width * roi_in.height) as usize, "{stem} mask input extent");
        let mut mask_got = vec![0.0f32; mask_want.len()];
        let mask_branch =
            lx_op_crop::distort_mask(&mask_in, &roi_in, &mut mask_got, &roi_out).expect("buffers match");
        assert_eq!(mask_branch, branch, "{stem}: the two planes take the same branch");
        assert_eq!(common::bit_vec(&mask_got), common::bit_vec(&mask_want), "{stem} mask");

        match branch {
            CopyBranch::Contiguous => contiguous += 1,
            CopyBranch::Rows => rows_branch += 1,
            CopyBranch::PerPixel => per_pixel += 1,
        }
        cases += 1;
    }
    assert_eq!(cases, 3, "the plan's three copy modes");
    assert_eq!(contiguous, 1);
    assert_eq!(rows_branch, 1);
    assert_eq!(per_pixel, 1);
}

#[test]
fn the_equal_extent_branch_ignores_both_origins() {
    // The capture's first case: a 6x4 buffer declared at (11,7) in and (3,2) out. Contiguous, and the
    // result is the input verbatim - which is only true if neither origin is consulted.
    let dir = common::fixtures();
    let stem = "roi-copy-mask-and-device-equal_extents_with_origins_differing";
    let input = common::f32s(&dir.join(format!("{stem}.in.f32")));
    let want = common::f32s(&dir.join(format!("{stem}.out.f32")));
    assert_eq!(common::bit_vec(&input), common::bit_vec(&want), "the capture itself is a copy");

    let roi_in = Roi::new(11, 7, 6, 4);
    let roi_out = Roi::new(3, 2, 6, 4);
    let mut got = vec![0.0f32; want.len()];
    assert_eq!(process(&input, &roi_in, &mut got, &roi_out), Ok(CopyBranch::Contiguous));
    assert_eq!(common::bit_vec(&got), common::bit_vec(&want));
}

#[test]
fn the_padded_branch_zero_fills_exactly_what_the_input_lacks() {
    // The third case: a 5x4 input written into an 8x6 output at (2,2). Everything right of column 2 and
    // below row 1 is unavailable, so those samples are zero; the top-left triangle of the output is
    // covered and must be a copy.
    let dir = common::fixtures();
    let stem = "roi-copy-mask-and-device-padded_per-pixel_fallback_with_unavailable_right_or_bottom_samples";
    let input = common::f32s(&dir.join(format!("{stem}.in.f32")));
    let want = common::f32s(&dir.join(format!("{stem}.out.f32")));
    let roi_in = Roi::new(0, 0, 5, 4);
    let roi_out = Roi::new(2, 2, 8, 6);
    let mut got = vec![0.0f32; want.len()];
    assert_eq!(process(&input, &roi_in, &mut got, &roi_out), Ok(CopyBranch::PerPixel));
    assert_eq!(common::bit_vec(&got), common::bit_vec(&want));

    let zeros = want.iter().filter(|v| v.to_bits() == 0).count();
    assert!(zeros > 0, "the branch's whole point is the zero-fill");
    // Every lane the input can supply is a copy at the stated offset: `irow = row + dy` with
    // `dy = out.y - in.y = 2`, so out(row,col) reads in(row+2, col+2) while that is inside 5x4.
    for row in 0..2usize {
        for col in 0..3usize {
            let d = (row * 8 + col) * 4;
            let s = ((row + 2) * 5 + (col + 2)) * 4;
            assert_eq!(
                got[d..d + 4].iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                input[s..s + 4].iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                "covered sample out({row},{col}) from in({},{})",
                row + 2,
                col + 2
            );
        }
    }
    // The far columns and rows have no input sample at all and must be exactly zero, not a canary.
    for row in 0..6usize {
        for col in 3..8usize {
            let d = (row * 8 + col) * 4;
            assert_eq!(got[d..d + 4], [0.0; 4], "unavailable out({row},{col})");
        }
    }
    for row in 2..6usize {
        for col in 0..3usize {
            let d = (row * 8 + col) * 4;
            assert_eq!(got[d..d + 4], [0.0; 4], "unavailable out({row},{col})");
        }
    }
}

#[test]
fn every_tile_capture_is_reproduced() {
    // The tile captures hand `process` the rectangle its own `modify_roi_in` derived, with the output
    // origin at (0,0) and equal extents - so the contiguous branch runs and the two buffers coincide.
    let dir = common::fixtures();
    let mut cases = 0;
    for stem in [
        "tile-boundaries-and-malformed-state-full",
        "tile-boundaries-and-malformed-state-split_at_odd_origins",
        "tile-boundaries-and-malformed-state-export_aligned_edge_tile",
    ] {
        let v = common::load(&dir.join(format!("{stem}.json")));
        let pin = common::roi(&v["process"]["roi_in"]);
        let pout = common::roi(&v["process"]["roi_out"]);
        let input = common::f32s(&dir.join(format!("{stem}.in.f32")));
        let want = common::f32s(&dir.join(format!("{stem}.out.f32")));
        assert_eq!(input.len(), (pin.width * pin.height * 4) as usize, "{stem} input");
        let mut got = vec![0.0f32; want.len()];
        let branch = process(&input, &pin, &mut got, &pout).expect("buffers match the ROI");
        assert_eq!(common::bit_vec(&got), common::bit_vec(&want), "{stem} ({branch:?})");
        assert_eq!(branch, CopyBranch::Contiguous, "{stem}: a tile hands the matching extents");
        cases += 1;
    }
    assert_eq!(cases, 3);
}

#[test]
fn the_row_branch_is_taken_only_when_the_extent_tests_pass() {
    // A 12x9 input into a 7x5 output at (2,1): `12-2 >= 7` and `9-1 >= 5`, so whole rows are copied.
    let input: Vec<f32> = (0..12 * 9 * 4).map(|i| i as f32).collect();
    let roi_in = Roi::new(0, 0, 12, 9);
    let roi_out = Roi::new(2, 1, 7, 5);
    let mut out = vec![0.0f32; 7 * 5 * 4];
    assert_eq!(process(&input, &roi_in, &mut out, &roi_out), Ok(CopyBranch::Rows));

    // One row lower and the height test fails (`9-6 >= 5` is false), so the per-pixel path takes over.
    let roi_out = Roi::new(2, 5, 7, 5);
    let mut out = vec![0.0f32; 7 * 5 * 4];
    assert_eq!(process(&input, &roi_in, &mut out, &roi_out), Ok(CopyBranch::PerPixel));
}

#[test]
fn a_one_lane_copy_shares_the_code_with_four() {
    // `distort_mask` passes ch = 1 and `process` ch = 4; both go through the same helper, so a
    // single-lane buffer permutes exactly as the first lane of a four-lane one at the same geometry.
    let roi_in = Roi::new(0, 0, 4, 3);
    let roi_out = Roi::new(1, 1, 2, 2);
    let plane: Vec<f32> = (0..4 * 3 * 4).map(|i| i as f32).collect();
    let mut plane_out = vec![0.0f32; 2 * 2 * 4];
    let mut one = vec![0.0f32; 4 * 3];
    for i in 0..4 * 3 {
        one[i] = plane[i * 4];
    }
    let mut one_out = vec![0.0f32; 2 * 2];
    assert_eq!(process(&plane, &roi_in, &mut plane_out, &roi_out), Ok(CopyBranch::Rows));
    assert_eq!(
        copy_image_roi(1, &one, &roi_in, &mut one_out, &roi_out),
        Ok(CopyBranch::Rows)
    );
    for i in 0..4 {
        assert_eq!(one_out[i].to_bits(), plane_out[i * 4].to_bits(), "sample {i}");
    }
}
