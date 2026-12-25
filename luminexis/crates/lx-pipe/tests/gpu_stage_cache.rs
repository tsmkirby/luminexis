//! Later-stage GPU edits must reuse the camera and pre-colorin checkpoints.

use lx_pipe::gpu::{compare_linear, Core, GpuPipe};
use lx_pipe::raw_input::open;
use lx_pipe::raw_prefix::{render_stock, NativeGpuDisplay, NativeGpuSession, NativeGpuSourceCache};
use sha2::{Digest, Sha256};
use std::path::Path;

const D750: &str = concat!(env!("CARGO_MANIFEST_DIR"), r"\..\..\..\bench\work\corpus\d750.nef");

fn hash_file(path: &Path) -> String {
    format!("{:X}", Sha256::digest(std::fs::read(path).unwrap()))
}

fn max_abs(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

#[test]
fn contrast_edit_reuses_gpu_camera_and_matches_cpu() {
    let path = Path::new(D750);
    assert_eq!(
        hash_file(path),
        "F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665"
    );
    let source = open(path, lx_par::threads()).unwrap();
    let mut history = source.history(Default::default()).unwrap();
    let mut pipe = GpuPipe::with_core(Core::headless_vulkan().expect("Vulkan")).unwrap();
    if let Some(task) = pipe.start_native_develop_prewarm() {
        task.join().unwrap();
    }
    let fit = Some([1169, 782]);
    let mut session = NativeGpuSession::new(&mut pipe, &source);
    let first = session.render(&history, fit, None).unwrap();
    let camera_after_first = session.camera_renders();
    assert!(camera_after_first >= 1);

    if history.get_param("sigmoid", "middle_grey_contrast").is_ok() {
        history.set_param("sigmoid", "middle_grey_contrast", 1.8).unwrap();
    } else {
        history.set_param("colorbalancergb", "contrast", 0.2).unwrap();
    }
    let cached = session.render(&history, fit, None).unwrap();
    assert_eq!(
        session.camera_renders(),
        camera_after_first,
        "contrast must not rebuild the GPU camera RGB checkpoint"
    );
    let cpu = render_stock(&source, &history, fit).unwrap();
    let abs = max_abs(&cached.data, &cpu.data);
    let stats = compare_linear(&cpu.data, &cached.data);
    stats.log("cached stage");
    let de = stats.de_max_x100;
    eprintln!("cached GPU contrast vs CPU: max_abs={abs} dE={de}");
    assert!(
        abs <= 1e-5 || de < 0.5,
        "cached GPU contrast exceeded perceptual parity: max_abs={abs} dE={de}"
    );
    assert_ne!(first.data, cached.data);

    history.set_param("exposure", "exposure", 1.2).unwrap();
    let exposed = session.render(&history, fit, None).unwrap();
    assert_eq!(
        session.camera_renders(),
        camera_after_first,
        "exposure must not rebuild the GPU camera RGB checkpoint"
    );
    let cpu_exposed = render_stock(&source, &history, fit).unwrap();
    let abs = max_abs(&exposed.data, &cpu_exposed.data);
    let stats = compare_linear(&cpu_exposed.data, &exposed.data);
    stats.log("cached stage");
    let de = stats.de_max_x100;
    eprintln!("cached GPU exposure vs CPU: max_abs={abs} dE={de}");
    assert!(
        abs <= 1e-5 || de < 0.5,
        "cached GPU exposure exceeded perceptual parity: max_abs={abs} dE={de}"
    );
    assert_eq!(hash_file(path), "F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665");
}

/// Sharpening at zero leaves the grade as the only reason to enter Lab. The
/// render worker used to panic there when no earlier stage had to run.
#[test]
fn a_grade_alone_renders_again_on_a_resident_graph() {
    let path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), r"\..\..\..\bench\work\corpus\d750.nef"));
    let source = open(path, lx_par::threads()).unwrap();
    let history = source.history(Default::default()).unwrap();
    let mut pipe = GpuPipe::with_core(Core::headless_vulkan().expect("Vulkan")).unwrap();
    let mut cache = NativeGpuSourceCache::default();
    let fit = Some([1169, 782]);
    let mut render = |radius| {
        let mut grade = lx_grade::GradeV1::default();
        grade.handles[1].hue = 40.0;
        grade.handles[1].radius = radius;
        let display = NativeGpuDisplay { sharpening: None, grade, scale: 1.0 };
        cache.render_shared_display(&mut pipe, &source, &history, fit, display).unwrap()
    };
    let plain = render(0.0);
    let first = render(0.1);
    assert_ne!(plain.data, first.data);
    for radius in [0.2, 0.3, 0.2] {
        assert_ne!(first.data, render(radius).data);
    }
    assert_eq!(first.data, render(0.1).data);
}
