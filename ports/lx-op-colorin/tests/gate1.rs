use lx_op_colorin::{commit, CommitRequest, MatrixSource, Normalize, ProfileKind};

fn bits(x: f32) -> u32 {
    x.to_bits()
}

fn from_ints(v: [i32; 9], den: f32) -> [f32; 9] {
    let mut m = [0.0; 9];
    for i in 0..9 {
        m[i] = v[i] as f32 / den;
    }
    m
}

fn piece(m: [f32; 9]) -> lx_op_colorin::Piece {
    commit(&CommitRequest {
        source: MatrixSource::XyzToCam(m),
        work: ProfileKind::LinRec2020,
        normalize: Normalize::Off,
        blue_mapping: false,
        matrix_correction_supported: true,
    })
}

fn expect(got: &[[f32; 3]; 3], exp: [u32; 9], label: &str) {
    let mut miss = 0;
    for r in 0..3 {
        for c in 0..3 {
            let g = bits(got[r][c]);
            let e = exp[r * 3 + c];
            if g != e {
                miss += 1;
                eprintln!("{label} [{r}][{c}] {:08x} != {e:08x}", g);
            }
        }
    }
    assert_eq!(miss, 0, "{label}");
}

#[test]
fn nikon_standard_matrix() {
    let m = from_ints([13389, -6049, -1441, -4544, 12757, 1969, 229, 498, 7390], 10000.0);
    let p = piece(m);
    expect(
        &p.camera_to_lab(),
        [
            0x3ef5e336, 0x3efb7de9, 0xbbed5fea, 0x3e35f3af, 0x3f809e33, 0xbe3ae54b, 0xbca91e14,
            0xbd4cc6e7, 0x3f654205,
        ],
        "nikon",
    );
}

#[test]
fn canon_standard_matrix_matches_installed_dll() {
    // `dt_colorspaces_create_xyzimatrix_profile` in the s4 libdarktable.dll
    // (called directly) returns these bits for the LibRaw EOS R6 integers.
    // The captured fixture differs in four elements:
    //   [0][2] 3db99480, [1][0] 3e853d4f, [1][1] 3f760969, [2][0] 3c05ec15.
    // A separate `-O3 -ffast-math` rebuild of the chromaticity loop reproduces
    // the fixture; the installed DLL does not. See docs/tasks/P4-19-result.md.
    let m = from_ints([8293, -1611, -1132, -4759, 12711, 2275, -1013, 2415, 5509], 10000.0);
    let p = piece(m);
    expect(
        &p.camera_to_lab(),
        [
            0x3f316c07, 0x3e38dce2, 0x3db99482, 0x3e853d4d, 0x3f76096a, 0xbe62a043, 0x3c05ebfd,
            0xbe91bea8, 0x3f8cfa25,
        ],
        "canon-dll",
    );
}

#[test]
fn synthetic_extremes() {
    let m = [1.2, -0.1, 0.02, 0.03, 0.9, 0.04, -0.02, 0.1, 1.1];
    let p = piece(m);
    expect(
        &p.camera_to_lab(),
        [
            0x3f6c4d7d, 0x3e00c413, 0xbdad4594, 0xbb88edbc, 0x3f89a685, 0xbd91d96d, 0x3bb477b2,
            0xbd6a3f24, 0x3f6067a8,
        ],
        "synth",
    );
}

#[test]
fn leica_embedded_d65() {
    // ColorMatrix2 / 4096, illuminant D65, calibration identity.
    let nums = [3301, -1140, -248, -2167, 5905, 226, -383, 1230, 2608];
    let m = from_ints(nums, 4096.0);
    let p = piece(m);
    expect(
        &p.camera_to_lab(),
        [
            0x3f21f107, 0x3e983061, 0x3d0cc984, 0x3e71a22c, 0x3f4d9ec7, 0xbd207520, 0xbc68fdf8,
            0xbe7b59e3, 0x3f8ad38b,
        ],
        "leica",
    );
}
