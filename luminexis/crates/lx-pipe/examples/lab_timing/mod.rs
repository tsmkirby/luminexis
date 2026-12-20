use lx_op_shadhi::{GAUSSIAN, Params, commit};
use lx_pipe::gpu::GpuPipe;
use std::{fs, path::Path};

const WIDTH: u32 = 5976;
const HEIGHT: u32 = 3984;

fn load_leica() -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../ports/lx-op-shadhi/target/cref/full/leica.lab.f32");
    let bytes = fs::read(path).expect("P4-77 full Leica Lab capture");
    assert_eq!(bytes.len(), (WIDTH * HEIGHT * 16) as usize);
    bytes
}

pub fn shadhi(algorithm: i32) {
    let bytes = load_leica();
    let input = bytemuck::cast_slice::<_, f32>(&bytes);
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let params = commit(&Params {
        shadhi_algo: algorithm,
        ..Default::default()
    });
    let times = pipe.bench_shadhi(input, WIDTH, HEIGHT, &params, 6).unwrap();
    let (mode, reference) = if algorithm == GAUSSIAN {
        ("Gaussian", 73)
    } else {
        ("bilateral", 56)
    };
    report(
        &pipe,
        &format!("Shadows and highlights {mode}"),
        reference,
        times,
    );
}

pub fn local_contrast(bilateral: bool) {
    use lx_op_bilat::{Mode, Params};
    let bytes = load_leica();
    let input = bytemuck::cast_slice::<_, f32>(&bytes);
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    let (params, label, reference) = if bilateral {
        (
            Params {
                mode: Mode::Bilateral,
                sigma_s: 50.0,
                sigma_r: 20.0,
                ..Params::default()
            },
            "Local contrast bilateral",
            34,
        )
    } else {
        (Params::default(), "Local Laplacian", 82)
    };
    let times = pipe
        .bench_local_contrast(input, WIDTH, HEIGHT, &params, 6)
        .unwrap();
    report(&pipe, label, reference, times);
}

pub fn soft_proof() {
    use lx_cms::Profile;
    use lx_op_colorout::{Intent, ProfileMode, ProfileType, commit_icc};

    let bytes = load_leica();
    let full = bytemuck::cast_slice::<_, f32>(&bytes);
    let fit_w = 1600;
    let fit_h = (HEIGHT * fit_w).div_ceil(WIDTH);
    let fit: Vec<f32> = (0..fit_h)
        .flat_map(|y| {
            (0..fit_w).flat_map(move |x| {
                let i = ((y * HEIGHT / fit_h) * WIDTH + x * WIDTH / fit_w) as usize * 4;
                full[i..i + 4].iter().copied()
            })
        })
        .collect();
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../ports/fixtures/colorout/p434-proof-narrow.icc");
    let proof = Profile::from_file(path).expect("narrow-gamut proof profile");
    let output = Profile::darktable_srgb_output();
    let mut pipe = GpuPipe::new().expect("headless wgpu device");
    println!(
        "Leica M10 proofing with the P4-34 narrow profile, {}",
        pipe.adapter_line()
    );
    for mode in [ProfileMode::Softproof, ProfileMode::Gamutcheck] {
        let piece = commit_icc(
            ProfileType::Srgb,
            &output,
            Intent::RelativeColorimetric,
            mode,
            Some(&proof),
        )
        .unwrap();
        for (input, w, h) in [(fit.as_slice(), fit_w, fit_h), (full, WIDTH, HEIGHT)] {
            let (setup, mut runs) = pipe.bench_soft_proof(input, w, h, &piece, 6).unwrap();
            runs.remove(0);
            let (mut gpu, mut wall): (Vec<_>, Vec<_>) = runs.into_iter().unzip();
            let samples = gpu.iter().map(|t| t.as_secs_f64() * 1000.0).collect::<Vec<_>>();
            gpu.sort_unstable();
            wall.sort_unstable();
            println!(
                "{mode:?} {w}x{h} GPU p50 {:.3} ms (n={}, samples {samples:.3?}), wall p50 {:.3} ms, table setup {:.3} ms",
                gpu[gpu.len() / 2].as_secs_f64() * 1000.0,
                gpu.len(),
                wall[wall.len() / 2].as_secs_f64() * 1000.0,
                setup.as_secs_f64() * 1000.0
            );
        }
    }
}

fn report(pipe: &GpuPipe, name: &str, reference: u32, mut times: Vec<std::time::Duration>) {
    times.remove(0);
    let samples = times
        .iter()
        .map(|t| t.as_secs_f64() * 1000.0)
        .collect::<Vec<_>>();
    times.sort_unstable();
    println!("Leica M10 {WIDTH}x{HEIGHT}, {}", pipe.adapter_line());
    println!(
        "{name} p50 {:.3} ms (n={}, samples {samples:.3?}), darktable OpenCL reference {reference} ms",
        times[times.len() / 2].as_secs_f64() * 1000.0,
        times.len()
    );
}
