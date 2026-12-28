use lx_profiles::*;
#[test]
fn look_inventory() {
    let Some(root) = std::env::var_os("LX_LOOK_INVENTORY") else {
        return;
    };
    let mut files: Vec<_> = walkdir::WalkDir::new(root)
        .into_iter()
        .map(Result::unwrap)
        .filter(|p| {
            p.path()
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("xmp"))
        })
        .map(|p| p.into_path())
        .collect();
    files.sort();
    let digest = || {
        look_hash(
            &files
                .iter()
                .flat_map(|p| look_hash(&std::fs::read(p).unwrap()))
                .collect::<Vec<_>>(),
        )
    };
    let before = digest();
    let mut counts = [0; 3];
    let mut keys = std::collections::BTreeMap::new();
    let mut reasons = std::collections::BTreeMap::new();
    for file in &files {
        let b = std::fs::read(file).unwrap();
        match parse_look(&b) {
            Err(LookError::NotALook) => continue,
            Ok(l) if PreparedLook::parse(&b, false).is_ok() => {
                counts[usize::from(!l.unsupported.is_empty())] += 1;
                for key in l.unsupported {
                    *keys.entry(key).or_insert(0) += 1;
                }
            }
            _ => {
                counts[2] += 1;
                let reason = match PreparedLook::parse(&b, false) {
                    Err(LookError::Unsupported(s)) => s,
                    _ => "invalid",
                };
                *reasons.entry(reason).or_insert(0) += 1;
            }
        }
    }
    assert_eq!(before, digest());
    eprintln!(
        "{} {} {counts:?} {keys:?} {reasons:?}",
        files.len(),
        hex_hash(&before)
    );
}

#[test]
fn tetrahedra_and_amount_reference() {
    let lut = parse_cube(
        b"LUT_3D_SIZE 2
DOMAIN_MIN -1 -1 -1
DOMAIN_MAX 1 1 1
0 0 0
1 0 0
0 1 0
0.8 0.9 0
0 0 1
1 0.2 1
0 0.9 1
1 1 1",
    )
    .unwrap();
    let mut max = 0f64;
    for i in 0..1000 {
        let input = [i % 10, (i / 10) % 10, i / 100].map(|n| n as f32 / 4. - 1.1);
        let q = input.map(|v| ((v as f64 + 1.) / 2.).clamp(0., 1.));
        let mut axes = [0, 1, 2];
        axes.sort_by(|&a, &b| q[b].total_cmp(&q[a]));
        let [x, y, z] = axes;
        let weights = [1. - q[x], q[x] - q[y], q[y] - q[z], q[z]];
        let ids = [0, 1 << x, 7 - (1 << z), 7];
        let result = apply_amount(input, lut.sample(input), 1.75);
        for c in 0..3 {
            let expected: f64 = (0..4)
                .map(|j| weights[j] * lut.samples[ids[j]][c] as f64)
                .sum();
            max = max.max((result[c] as f64 - (1.75 * expected - 0.75 * input[c] as f64)).abs());
        }
    }
    eprintln!("tetrahedra max {max:e}");
    assert!(max < 1e-5);
    for n in 0..256 {
        let v = n as f32 / 255.;
        let [r, g, b] = lut.sample([v; 3]);
        assert!((r - g).abs().max((g - b).abs()) < 1e-6);
    }
}
#[test]
fn curve_reference_and_flags() {
    let xml=br#"<root xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" xmlns:rdf="urn:rdf"
        crs:PresetType="Look" crs:SupportsAmount="True" crs:Amount="0.8" crs:Contrast2012="10">
        <crs:ToneCurvePV2012><rdf:Seq><rdf:li>0,0</rdf:li><rdf:li>128,64</rdf:li><rdf:li>255,255</rdf:li></rdf:Seq></crs:ToneCurvePV2012></root>"#;
    let l = parse_look(xml).unwrap();
    assert_eq!(l.unsupported, ["Contrast2012"]);
    assert_eq!(l.tone_curve.unwrap().len(), 3);
    let p = PreparedLook::parse(xml, false).unwrap();
    assert_eq!(p.amount(None), 0.8);
    let mut max = 0f64;
    for i in 0..256 {
        let x = i as f64 / 255.;
        let e = if x <= 0.0031308 {
            12.92 * x
        } else {
            1.055 * x.powf(1. / 2.4) - 0.055
        };
        let c = if e <= 128. / 255. {
            e / 2.
        } else {
            (64. + (e * 255. - 128.) * 191. / 127.) / 255.
        };
        let y = if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        };
        for v in p.pixel([x as f32; 3], 1.4, true) {
            max = max.max((v as f64 - (x + (y - x) * 1.4).clamp(0., 1.)).abs())
        }
    }
    eprintln!("curve max {max:e}");
    assert!(max < 1e-5);
    let locked =
        PreparedLook::parse(br#"<x PresetType="Look" SupportsAmount="False"/>"#, false).unwrap();
    assert_eq!(locked.amount(Some(0.)), 1.);
}
#[test]
fn cube_limits_and_refusals() {
    let text = format!("LUT_3D_SIZE 65\n{}", "0 0 0\n".repeat(65 * 65 * 65));
    assert_eq!(parse_cube(text.as_bytes()).unwrap().size, 65);
    assert!(parse_cube(b"LUT_3D_SIZE 66").is_err());
    assert!(parse_cube(b"LUT_1D_SIZE 2\nDOMAIN_MAX 0 1 1\n0 0 0\n1 1 1").is_err());
    for xml in [
        br#"<x PresetType="Look" ProfileGainTableMap="x"/>"#.as_slice(),
        br#"<x PresetType="Look" Adaptive="true"/>"#,
    ] {
        assert!(matches!(parse_look(xml), Err(LookError::Unsupported(_))));
    }
}
#[test]
fn creative_lanes() {
    for bytes in [
        b"LUT_1D_SIZE 3
0 0 0
0.2 0.4 0.3
1 1 1"
            .as_slice(),
        b"LUT_3D_SIZE 2
0 0 0
1 0 0
0 1 0
1 1 0
0 0 1
1 0 1
0 1 1
0.8 0.9 1",
    ] {
        let l = PreparedLook::parse(bytes, true).unwrap();
        if std::env::var_os("LX_LOOK_KERNEL_MS").is_some() {
            let input: Vec<_> = (0..4 * 1024 * 1024)
                .map(|i| ((i * 137) % 997) as f32 / 997.)
                .collect();
            let mut dst = input.clone();
            let mut times = Vec::new();
            for _ in 0..9 {
                dst.copy_from_slice(&input);
                let start = std::time::Instant::now();
                lx_par::par_bands_mut(&mut dst, 4, 1024, |_, band| l.strip(band, 1.5, true));
                times.push(start.elapsed().as_secs_f64() * 1000.);
            }
            times.sort_by(f64::total_cmp);
            let fingerprint = dst
                .iter()
                .fold(0u64, |a, v| a.rotate_left(9) ^ (v.to_bits() as u64));
            eprintln!("{} workers {times:?} {fingerprint:x}", lx_par::threads());
        }
        let mut v: Vec<_> = (0..4101 * 4)
            .map(|i| ((i * 137) % 997) as f32 / 997.)
            .collect();
        v[0] = f32::NAN;
        v[1] = -0.;
        let mut expected = v.clone();
        l.strip(&mut v, 0., true);
        assert!(
            v.iter()
                .zip(&expected)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        for px in expected.chunks_exact_mut(4) {
            l.strip(px, 1.5, true);
        }
        l.strip(&mut v, 1.5, true);
        assert!(v.iter().zip(&expected).all(|(a, b)| (a - b).abs() <= 1e-5));
    }
}
