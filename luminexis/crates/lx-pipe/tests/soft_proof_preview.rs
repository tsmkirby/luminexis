use lx_cms::Profile;
use lx_op_colorout::{Intent, Piece, ProfileMode, ProfileType, commit_icc, process};
use lx_pipe::gpu::{GpuPipe, NativeOptions, Stage, compare_display};

fn piece(mode: ProfileMode, proof: &Profile) -> Piece {
    commit_icc(
        ProfileType::Srgb,
        &Profile::darktable_srgb_output(),
        Intent::RelativeColorimetric,
        mode,
        Some(proof),
    )
    .expect("CPU colorout proof transform")
}

fn narrow_proof() -> Profile {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../ports/fixtures/colorout/p434-proof-narrow.icc");
    Profile::from_file(path).expect("P4-34 narrow-gamut proof profile")
}

fn check(pipe: &mut GpuPipe, input: &[f32], w: u32, h: u32, piece: &Piece) {
    let mut output = vec![0.0; input.len()];
    process(piece, input, &mut output, 4, (w * h) as usize).unwrap();
    let cpu: Vec<u8> = output
        .chunks_exact(4)
        .flat_map(|p| {
            [
                lx_op_gamma::quantize(p[0]),
                lx_op_gamma::quantize(p[1]),
                lx_op_gamma::quantize(p[2]),
                255,
            ]
        })
        .collect();
    let gpu = pipe.eval_soft_proof(input, w, h, piece).unwrap();
    assert_eq!(cpu.len(), gpu.len());
    let stats = compare_display(&cpu, &gpu);
    stats.log(&format!("ICC mode {}, {w}x{h}", piece.mode));
    let worst = (stats.worst / 4) * 4;
    assert!(
        stats.max_abs <= 1.0,
        "Lab {:?} CPU {:?} GPU {:?}",
        &input[worst..worst + 4],
        &cpu[worst..worst + 4],
        &gpu[worst..worst + 4]
    );
    assert_eq!(stats.p999, 0.0);
    assert!(stats.de_max_x100 <= 0.5);
    assert!(stats.de_p999_x100 <= 0.1);
    if piece.mode == ProfileMode::Gamutcheck as i32 {
        let tables = piece.proof_preview_tables().unwrap();
        let warning = [
            lx_op_gamma::quantize(tables.alarm[0]),
            lx_op_gamma::quantize(tables.alarm[1]),
            lx_op_gamma::quantize(tables.alarm[2]),
            255,
        ];
        assert!(cpu.chunks_exact(4).any(|p| p == warning));
        for (a, b) in cpu.chunks_exact(4).zip(gpu.chunks_exact(4)) {
            assert_eq!(a == warning, b == warning, "gamut warning membership");
            assert_eq!(
                a == [0, 255, 255, 255],
                b == [0, 255, 255, 255],
                "cyan warning membership"
            );
        }
    }
}

#[test]
fn soft_proof_and_warning_match_cpu_display() {
    let (w, h) = (193, 131);
    let mut r = 123456789u32;
    let mut sample = |offset: f32, span: f32| {
        r = r.wrapping_mul(1664525).wrapping_add(1013904223);
        offset + span * (r >> 8) as f32 * (1.0 / 16777216.0)
    };
    let mut lab: Vec<_> = (0..w * h)
        .flat_map(|_| {
            [
                sample(-3.0, 106.0),
                sample(-140.0, 280.0),
                sample(-140.0, 280.0),
                1.0,
            ]
        })
        .collect();
    lab[..4].copy_from_slice(&[77.3843, 5.4766474, 17.229065, 0.0]);
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    for proof in [Profile::srgb(), narrow_proof()] {
        for mode in [ProfileMode::Softproof, ProfileMode::Gamutcheck] {
            check(&mut pipe, &lab, w, h, &piece(mode, &proof));
        }
    }
}

#[test]
#[ignore = "full Leica Lab capture and dedicated GPU memory required"]
fn soft_proof_full_leica() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../ports/lx-op-shadhi/target/cref/full/leica.lab.f32");
    let bytes = std::fs::read(path).expect("P4-77 Leica Lab capture");
    let lab: &[f32] = bytemuck::cast_slice(&bytes);
    let proof = narrow_proof();
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    for mode in [ProfileMode::Softproof, ProfileMode::Gamutcheck] {
        check(&mut pipe, lab, 5976, 3984, &piece(mode, &proof));
    }
}

#[test]
fn native_proof_toggle_replays_colorout_and_gamma() {
    let (w, h) = (65, 53);
    let mosaic: Vec<_> = (0..w * h)
        .map(|i| 0.01 + (i % 107) as f32 / 200.0)
        .collect();
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    pipe.upload_native_bayer(&mosaic, w, h, 0x94949494, 1.0, NativeOptions::default())
        .unwrap();
    pipe.run().unwrap();
    let before = pipe.read_display().unwrap();
    let proof = piece(ProfileMode::Gamutcheck, &Profile::srgb());
    pipe.set_native_soft_proof(Some(&proof)).unwrap();
    assert_eq!(pipe.run().unwrap().stages, [Stage::ColorOut, Stage::Gamma]);
    let warned = pipe.read_display().unwrap();
    assert_ne!(warned, before);
    pipe.set_native_proof_mode(ProfileMode::Softproof).unwrap();
    assert_eq!(pipe.run().unwrap().stages, [Stage::ColorOut, Stage::Gamma]);
    assert_ne!(pipe.read_display().unwrap(), warned);
    pipe.set_native_proof_mode(ProfileMode::Normal).unwrap();
    assert_eq!(pipe.run().unwrap().stages, [Stage::ColorOut, Stage::Gamma]);
    assert_eq!(pipe.read_display().unwrap(), before);
    pipe.set_native_proof_mode(ProfileMode::Gamutcheck).unwrap();
    pipe.run().unwrap();
    assert_eq!(pipe.read_display().unwrap(), warned);
    assert_eq!(pipe.uploads(), 1);
}
