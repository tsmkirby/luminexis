#[path = "../../../bench/p469_icc/icc_bench_common.rs"]
mod common;

use lx_cms::{Format, Intent};
use std::time::Instant;

fn main() {
    let profile = common::profile("v4");
    let (input, mut output) = common::buffers("rgb");
    common::header();

    let start = Instant::now();
    let piece = lx_op_colorin::commit_icc(
        &profile, Format::Rgba, None, Intent::RelativeColorimetric, false, false,
    ).unwrap();
    let construction = start.elapsed();
    assert!(!piece.matrix_valid && !piece.lab_copy);
    common::measure("colorin-v4-lut", construction, &input, &mut output, |src, dst| {
        assert!(piece.process(src, dst, [1.0; 4]));
    });
}
