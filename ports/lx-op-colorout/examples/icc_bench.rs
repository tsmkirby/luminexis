#[path = "../../../bench/p469_icc/icc_bench_common.rs"]
mod common;

use lx_cms::{Flags, Format, Profile, Transform};
use lx_op_colorout::{commit_icc, process, Branch, Intent, ProfileMode, ProfileType};
use std::time::Instant;

fn main() {
    let v4 = common::profile("v4");
    let proof = common::profile("proof");
    let lifted = common::profile("lifted");
    let (input, mut output) = common::buffers("lab");
    common::header();

    for (name, profile, mode) in [
        ("colorout-v4-lut", &v4, ProfileMode::Normal),
        ("colorout-v4-softproof-bpc-on", &v4, ProfileMode::Softproof),
        ("colorout-v4-gamut-bpc-on", &v4, ProfileMode::Gamutcheck),
        ("colorout-lifted-bpc-off", &lifted, ProfileMode::Normal),
    ] {
        let start = Instant::now();
        let piece = commit_icc(
            ProfileType::File, profile, Intent::RelativeColorimetric, mode,
            (mode != ProfileMode::Normal).then_some(&proof),
        ).unwrap();
        let construction = start.elapsed();
        assert_eq!(piece.branch(4), Branch::Lcms);
        common::measure(name, construction, &input, &mut output, |src, dst| {
            process(&piece, src, dst, 4, src.len() / 4).unwrap();
        });
    }

    // Explicit BPC control, matching the lifted-bpc fixture in tests/icc.rs.
    let start = Instant::now();
    let transform = Transform::proofing(
        &Profile::lab(), Format::LabA, &lifted, Format::Rgba,
        lx_cms::Intent::RelativeColorimetric, Flags::BLACK_POINT_COMPENSATION,
        None, lx_cms::Intent::RelativeColorimetric, None,
    ).unwrap();
    let construction = start.elapsed();
    common::measure("colorout-lifted-bpc-on", construction, &input, &mut output, |src, dst| {
        transform.apply(src, dst).unwrap();
    });

    // Same proofing transform as the module, with BPC disabled.
    let start = Instant::now();
    let temporary = proof.temporary().unwrap();
    let transform = Transform::proofing(
        &Profile::lab(), Format::LabA, &v4, Format::Rgba,
        lx_cms::Intent::RelativeColorimetric, Flags::SOFT_PROOFING | Flags::NO_CACHE,
        Some(&temporary), lx_cms::Intent::RelativeColorimetric, None,
    ).unwrap();
    let construction = start.elapsed();
    common::measure("colorout-v4-softproof-bpc-off", construction, &input, &mut output, |src, dst| {
        transform.apply(src, dst).unwrap();
    });
}
