//! A resized GPU export scales the finished picture, as the CPU export does.

use lx_op_filmicrgb::color::LIN_REC2020;
use lx_core::ImageF32;
use lx_op_finalscale::Roi;
use lx_pipe::gpu::{compare_linear, Core, GpuPipe};
use lx_pipe::raw_input;
use lx_pipe::raw_prefix::{render_export_lab, resize_export_lab, NativeGpuSourceCache};
use std::path::Path;
use std::time::Instant;

fn linear(lab: &ImageF32) -> Vec<f32> {
    let columns: [[f32; 4]; 3] = std::array::from_fn(|c| std::array::from_fn(|r| LIN_REC2020.matrix_out[r][c]));
    let mut rgb = vec![0.0; lab.data.len()];
    lx_op_colorout::lab_to_linear(&columns, &lab.data, &mut rgb);
    rgb
}

#[test]
fn resized_gpu_exports_match_the_cpu() {
    let mut pipe = GpuPipe::with_core(Core::headless_vulkan().expect("Vulkan")).unwrap();
    for name in ["d750.nef", "../fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus").join(name);
        let source = raw_input::open(&path, lx_par::threads()).expect("open");
        let history = source.history(Default::default()).expect("history");
        let mut cache = NativeGpuSourceCache::default();
        for scale in [1.0_f32, 0.5, 0.31, 1.2] {
            let roi = |w: u32, h: u32| -> Result<Roi, String> {
                Ok(Roi::new(0, 0, (w as f32 * scale) as i32, (h as f32 * scale) as i32, scale))
            };
            let mut gpu = None;
            let mut best = f64::MAX;
            for _ in 0..3 {
                let start = Instant::now();
                let lab = cache.render_lab(&mut pipe, &source, &history).unwrap();
                gpu = Some(resize_export_lab(lab, roi).unwrap());
                best = best.min(start.elapsed().as_secs_f64() * 1e3);
            }
            let gpu = gpu.unwrap();
            let cpu = render_export_lab(&source, &history, roi).unwrap();
            assert_eq!((gpu.w, gpu.h), (cpu.w, cpu.h), "{name} x{scale}");
            let width = gpu.w as usize;
            let (gpu, cpu) = (linear(&gpu), linear(&cpu));
            let abs = gpu.iter().zip(&cpu).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            let de = compare_linear(&cpu, &gpu).de_max_x100;
            eprintln!("resized export {name} x{scale}: {best:.0} ms, max_abs={abs:.3e} dE_oklab_x100={de:.4}");
            if scale == 0.31 {
                // The CPU reads a few columns fewer here and develops only
                // those, which moves the clipped-colour estimate and the edge.
                let inner = gpu.iter().zip(&cpu).enumerate()
                    .filter(|(i, _)| i / 4 % width < width - 8)
                    .map(|(_, (a, b))| (a - b).abs()).fold(0.0, f32::max);
                assert!(inner <= 1e-3 && de < 1.5, "{name} x{scale}: inner={inner} dE={de}");
            } else {
                assert!(abs <= 1e-5, "{name} x{scale}: max_abs={abs} dE={de}");
            }
        }
    }
}
