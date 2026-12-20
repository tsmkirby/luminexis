use lx_cms::{Flags, Format, Profile, Transform};
use lx_op_colorout::{commit_icc, process, Intent, ProfileMode, ProfileType};
use std::{fs, path::Path, time::Instant};

fn floats(path: &Path) -> Vec<f32> {
    fs::read(path)
        .unwrap()
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect()
}

#[test]
fn dll_capture_exact() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/p469_icc/lcms2-fixtures");
    let cases: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("cases.json")).unwrap()).unwrap();
    let rgb = floats(&root.join("rgb.f32"));
    let lab = floats(&root.join("lab.f32"));
    let proof = Profile::from_file(root.join("proof.icc")).unwrap();
    let rec2020 = Profile::from_file(root.join("rec2020.icc")).unwrap();
    let mut failures = 0;
    assert_eq!(lx_cms::version(), 2200);
    for case in cases.as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let profile =
            Profile::from_file(root.join(format!("{}.icc", case["profile"].as_str().unwrap())))
                .unwrap();
        let i = case["intent"].as_u64().unwrap() as usize;
        let intent = [
            Intent::Perceptual,
            Intent::RelativeColorimetric,
            Intent::Saturation,
            Intent::AbsoluteColorimetric,
        ][i];
        let cms_intent = [
            lx_cms::Intent::Perceptual,
            lx_cms::Intent::RelativeColorimetric,
            lx_cms::Intent::Saturation,
            lx_cms::Intent::AbsoluteColorimetric,
        ][i];
        let flags = case["flags"].as_u64().unwrap();
        let input = if case["direction"] == "in" {
            &rgb
        } else {
            &lab
        };
        let mut actual = vec![0.0; input.len()];
        let mut best = u128::MAX;
        let xyz = case["profile"] == "xyz";
        if case["direction"] == "in" {
            let blue = case["blue"].as_bool().unwrap();
            let norm = case["norm"].as_str().map(|_| &rec2020);
            let corr = case["corr"]
                .as_array()
                .map(|v| std::array::from_fn(|i| v[i].as_f64().unwrap() as f32))
                .unwrap_or([1.0; 4]);
            let piece = lx_op_colorin::commit_icc(
                &profile,
                if xyz { Format::XyzA } else { Format::Rgba },
                norm,
                cms_intent,
                blue,
                blue,
            )
            .unwrap();
            for _ in 0..5 {
                let t = Instant::now();
                assert!(piece.process(input, &mut actual, corr));
                best = best.min(t.elapsed().as_nanos());
            }
        } else if matches!(flags, 0x2000 | 0x4040) {
            let temporary = proof.temporary().unwrap();
            let (flags, proof) = if flags == 0x2000 {
                (Flags::BLACK_POINT_COMPENSATION, None)
            } else {
                (Flags::SOFT_PROOFING | Flags::NO_CACHE, Some(&temporary))
            };
            let transform = Transform::proofing(
                &Profile::lab(),
                Format::LabA,
                &profile,
                Format::Rgba,
                cms_intent,
                flags,
                proof,
                lx_cms::Intent::RelativeColorimetric,
                None,
            )
            .unwrap();
            for _ in 0..5 {
                let t = Instant::now();
                transform.apply(input, &mut actual).unwrap();
                best = best.min(t.elapsed().as_nanos());
            }
        } else {
            let mode = if flags & 0x1000 != 0 || case["post_only"] == true {
                ProfileMode::Gamutcheck
            } else if flags != 0 {
                ProfileMode::Softproof
            } else {
                ProfileMode::Normal
            };
            let piece = commit_icc(
                if xyz {
                    ProfileType::Xyz
                } else {
                    ProfileType::File
                },
                &profile,
                intent,
                mode,
                (flags != 0).then_some(&proof),
            )
            .unwrap();
            for _ in 0..5 {
                let t = Instant::now();
                process(&piece, input, &mut actual, 4, input.len() / 4).unwrap();
                best = best.min(t.elapsed().as_nanos());
            }
        }
        let expected = floats(&root.join(format!("{name}.f32")));
        assert_eq!(actual.len(), expected.len());
        let differing = actual
            .iter()
            .zip(&expected)
            .filter(|(a, b)| a.to_bits() != b.to_bits())
            .count();
        let maximum = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        eprintln!("{name}: {differing} lanes differ, max_abs={maximum}, rust_ns={best}, module_ns={} dll_ns={}", case["module_ns"], case["dll_ns"]);
        failures += differing;
    }
    assert_eq!(failures, 0, "bitwise discrepancies against darktable DLL");
    assert_ne!(
        fs::read(root.join("lifted-out-1.f32")).unwrap(),
        fs::read(root.join("lifted-bpc-1.f32")).unwrap(),
        "BPC must affect the lifted-black control"
    );
    let cyan = floats(&root.join("rec2020-gamut-no-proof.f32"));
    assert_eq!(
        cyan.chunks_exact(4)
            .filter(|p| *p == [0., 1., 1., 0.])
            .count(),
        2676
    );
}
