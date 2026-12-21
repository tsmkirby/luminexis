use lx_op_demosaic_rcd::{method, process, Ctx, Data, ImgFacts, Roi};

const PHASES: [u32; 4] = [0x94949494, 0x61616161, 0x49494949, 0x16161616];
const CASES: [(i64, i64, i64, i64, f32); 4] = [
    (63, 47, 31, 23, 0.5),
    (62, 48, 23, 18, 0.371),
    (113, 91, 15, 12, 0.137),
    (83, 77, 7, 6, 0.081),
];

// Captured by cref/bayer_preview.py from libdarktable.dll, with exact
// agreement between both OpenMP worker counts.
const SHIPPED: [[u64; 5]; 4] = [
    [
        0x1dc315b28b84ea75,
        0x6ba26712daedaa75,
        0x3dd68eb89f4bea75,
        0xbc520b9bd656aa75,
        0xcca5f3f400c32ac3,
    ],
    [
        0x8d5d7b4c2fcb34a8,
        0xeed9a081a0a12317,
        0x218fb4d4be11bbcb,
        0x75d03515397cd4f7,
        0xd16f57c7b3f7f2e3,
    ],
    [
        0x41cee6f325d7a1db,
        0x6203e70ba2e3a398,
        0x98d31a8d26e34764,
        0x739913b3bc1e0c74,
        0x2b3d75616aa97e03,
    ],
    [
        0x5f90b111ca25cdfe,
        0x2109b788f01206af,
        0xe8b4f48ff4e357a3,
        0x5558b983593f0202,
        0x017dbb3a9c792495,
    ],
];

fn synthetic(w: i64, h: i64) -> Vec<f32> {
    (0..h)
        .flat_map(|y| {
            (0..w).map(move |x| ((17 * x + 31 * y + 7 * x * y) % 173 - 42) as f32 / 128.0)
        })
        .collect()
}

fn bit_digest(out: &[f32]) -> u64 {
    out.iter().fold(0xcbf29ce484222325u64, |hash, v| {
        (hash ^ u64::from(v.to_bits())).wrapping_mul(0x100000001b3)
    })
}

fn compare_oracle_bits(name: &str, out: &[f32]) {
    // Also verify individual lanes when the reference runner has produced the
    // binary fixtures. The pinned digest gates run in either configuration.
    let Some(directory) = std::env::var_os("LX_BAYER_ORACLE_BITS") else {
        return;
    };
    let file = std::path::Path::new(&directory).join(format!("{name}.f32"));
    let bytes = std::fs::read(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
    assert_eq!(bytes.len(), out.len() * 4, "{name}");
    for (index, (lane, bytes)) in out.iter().zip(bytes.chunks_exact(4)).enumerate() {
        assert_eq!(
            lane.to_bits(),
            u32::from_le_bytes(bytes.try_into().unwrap()),
            "{name}, lane {index}",
        );
    }
}

#[test]
fn rcd_dual_threshold_and_mask_match_shipped_darktable() {
    let shipped = [
        [
            0x273cb957c6c91d44,
            0xc6918e6cadd1f743,
            0x27336e34a6f7aca5,
            0xdc0b7f5f1738b968,
        ],
        [
            0xb8f052a816a25944,
            0xaba1b0f24b069730,
            0x498caa618a118f24,
            0x76475ee94c736576,
        ],
        [
            0x7397192c3d835b20,
            0x8cb3ddfb619d9eb1,
            0xa5535b08f94647c4,
            0xc49fc0ddf71d7cba,
        ],
        [
            0x6ce85abbb884ac68,
            0x3406693be610a219,
            0xae5493dbc6548449,
            0xc5a99eacca29e8ac,
        ],
    ];
    let (w, h) = (119, 95);
    let input = synthetic(w, h);
    let roi = Roi::new(0, 0, w, h);
    for (phase, filters) in PHASES.into_iter().enumerate() {
        for (case, (dual_thrs, white_balance, show_dual_mask)) in [
            (0.0, None, false),
            (0.2, None, false),
            (0.37, Some([2.2, 1.0, 1.6]), false),
            (0.0, Some([2.2, 1.0, 1.6]), true),
        ]
        .into_iter()
        .enumerate()
        {
            let data = Data {
                demosaicing_method: method::RCD_DUAL,
                dual_thrs,
                ..Data::default()
            };
            let ctx = Ctx {
                white_balance,
                show_dual_mask,
                ..Ctx::full(filters)
            };
            let mut out = vec![0.0; roi.samples() * 4];
            process(
                &data,
                &ctx,
                &ImgFacts::default(),
                &roi,
                &input,
                &roi,
                &mut out,
            )
            .unwrap();
            assert_eq!(
                bit_digest(&out),
                shipped[phase][case],
                "phase {phase}, dual case {case}"
            );
            compare_oracle_bits(&format!("dual-{phase}-{case}"), &out);
        }
    }
    println!(
        "16 RCD dual dispatches, {} lanes match the shipped digests",
        16 * roi.samples() * 4
    );
}

#[test]
fn vng_variants_match_shipped_darktable() {
    let shipped = [
        [0x66889100ade9803b, 0xe06bcfb87e5cf875],
        [0x14a632066c3433c5, 0x07e9ab171bb07875],
        [0xf6cea1a839357935, 0xd924a56298b67875],
        [0xeb000c66e518d03f, 0xdf94548d101cf875],
    ];
    let (w, h) = (119, 95);
    let input = synthetic(w as i64, h as i64);
    let mut out = vec![0.0; w * h * 4];
    for (phase, filters) in PHASES.into_iter().enumerate() {
        for (variant, linear_only) in [false, true].into_iter().enumerate() {
            lx_op_demosaic_xtrans::vng_bayer(&mut out, &input, w, h, filters, linear_only);
            assert_eq!(
                bit_digest(&out),
                shipped[phase][variant],
                "phase {phase}, linear-only {linear_only}"
            );
            compare_oracle_bits(&format!("vng-{phase}-{variant}"), &out);
        }
    }
    println!(
        "8 VNG4 dispatches, {} lanes match the shipped digests",
        8 * out.len()
    );
}

#[test]
fn full_size_matches_shipped_darktable() {
    let shipped = [
        [
            0xefac2bf4c6996269,
            0x62b02f8349e44269,
            0xc202678b55d37875,
            0x8c4e86eb906d7875,
        ],
        [
            0x7c93fa4fc2da29b5,
            0x54c3e08b9af389b5,
            0xc202678b55d37875,
            0x87441cdb23f57875,
        ],
        [
            0x4b33fa1761cce14d,
            0xd04c38bbcaab014d,
            0xc202678b55d37875,
            0x41f2ffe04b637875,
        ],
        [
            0xa865f56052b68bb9,
            0x03fda78a0f842bb9,
            0xc202678b55d37875,
            0x845784a5ddeb7875,
        ],
    ];
    let (w, h) = (119, 95);
    let input = synthetic(w, h);
    let roi = Roi::new(0, 0, w, h);
    let mut out = vec![0.0; roi.samples() * 4];
    for (phase, filters) in PHASES.into_iter().enumerate() {
        for (case, (mode, median_thrs)) in [
            (method::PPG, 0.0),
            (method::PPG, 0.25),
            (method::PASSTHROUGH_MONOCHROME, 0.0),
            (method::PASSTHROUGH_COLOR, 0.0),
        ]
        .into_iter()
        .enumerate()
        {
            let data = Data {
                demosaicing_method: mode,
                median_thrs,
                ..Data::default()
            };
            let outcome = process(
                &data,
                &Ctx::full(filters),
                &ImgFacts::default(),
                &roi,
                &input,
                &roi,
                &mut out,
            )
            .unwrap();
            assert_eq!(outcome.method, mode);
            assert_eq!(
                bit_digest(&out),
                shipped[phase][case],
                "phase {phase}, method {mode}, threshold {median_thrs}"
            );
            compare_oracle_bits(&format!("full-{phase}-{case}"), &out);
        }
    }
    println!(
        "16 full-size dispatches, {} lanes match the shipped digests",
        16 * out.len()
    );
}

#[test]
fn preview_matches_shipped_darktable() {
    let mut failures = Vec::new();
    let mut lanes = 0;
    for (case, (w, h, ow, oh, scale)) in CASES.into_iter().enumerate() {
        let input = synthetic(w, h);
        let ri = Roi::new(2, 4, w, h);
        let ro = Roi {
            scale,
            ..Roi::new(1, 3, ow, oh)
        };
        for (phase, filters) in PHASES.into_iter().enumerate() {
            let ctx = Ctx {
                preview_pipe: true,
                full_pipe: false,
                ..Ctx::full(filters)
            };
            for method in [
                method::RCD,
                method::PASSTHROUGH_MONOCHROME,
                method::PASSTHROUGH_COLOR,
            ] {
                let data = Data {
                    demosaicing_method: method,
                    ..Data::default()
                };
                let mut out = vec![f32::NAN; ro.samples() * 4];
                let result = process(
                    &data,
                    &ctx,
                    &ImgFacts::default(),
                    &ri,
                    &input,
                    &ro,
                    &mut out,
                )
                .unwrap();
                assert!(result.approximate_zoom);
                let digest = bit_digest(&out);
                let index = if method == method::RCD { phase } else { 4 };
                if digest != SHIPPED[case][index] {
                    failures.push((case, phase, method, digest));
                }
                let kind = if method == method::RCD {
                    "half"
                } else {
                    "mono"
                };
                compare_oracle_bits(&format!("{case}-{phase}-{kind}"), &out);
                lanes += out.len();
            }
        }
    }
    assert!(failures.is_empty(), "{failures:x?}");
    println!("48 preview dispatches, {lanes} lanes match the shipped digests");
}
