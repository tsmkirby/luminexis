//! P4-16 GPU quality and rotation on the headless baseline. Darktable's
//! GLib types are process-global, so this test has its own test executable.

use lx_app::display::{EncodeLut, encode_rgba8};
use lx_app::worker::FIT;
use lx_core::ImageF32;
use lx_dtbridge::{Engine, RenderSize};
use lx_op_exposure::Data as Exposure;
use lx_pipe::gpu::{ErrorStats, GpuPipe, compare_display, compare_linear};
use sha2::{Digest, Sha256};

fn encode(image: &ImageF32, lut: &EncodeLut) -> Vec<u8> {
    let mut bytes = vec![0; image.w as usize * image.h as usize * 4];
    encode_rgba8(image, lut, &mut bytes);
    bytes
}

fn passes_display_gate(diff: &ErrorStats) -> bool {
    diff.max_abs <= 1.0 && diff.p999 == 0.0 && diff.de_max_x100 <= 0.5 && diff.de_p999_x100 <= 0.1
}

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn gpu_suffix_at_fit_on_rotated_bridge_working_buffer() {
    if test_support::run_isolated() {
        return;
    }
    let raw = std::env::var_os("LX_P416_RAW").map_or_else(
        || {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../bench/work/corpus/d750.nef")
        },
        std::path::PathBuf::from,
    );
    let fixture = common::CopiedRaw::new(if raw.is_file() { raw } else { std::path::PathBuf::from(lx_app::DEFAULT_RAW) });
    let raw = fixture.path().to_owned();
    let hash = || Sha256::digest(std::fs::read(&raw).unwrap());
    let before = hash();
    let dir = lx_app::data_dir().join("p4-16-rotated");
    let paths = lx_app::default_paths();
    let engine = Engine::start(paths.runtime, dir.join("config"), dir.join("cache")).unwrap();
    let id = engine.load(&raw).unwrap();
    let size = RenderSize::Fit(FIT, FIT);
    let get = |field| engine.get_param(id, "sigmoid", field).unwrap() as f32;
    let sigmoid = lx_op_sigmoid::commit_params(&lx_op_sigmoid::Params {
        middle_grey_contrast: get("middle_grey_contrast"),
        contrast_skewness: get("contrast_skewness"),
        display_white_target: get("display_white_target"),
        display_black_target: get("display_black_target"),
        color_processing: get("color_processing") as i32,
        hue_preservation: get("hue_preservation"),
        red_inset: get("red_inset"),
        red_rotation: get("red_rotation"),
        green_inset: get("green_inset"),
        green_rotation: get("green_rotation"),
        blue_inset: get("blue_inset"),
        blue_rotation: get("blue_rotation"),
        purity: get("purity"),
        base_primaries: get("base_primaries") as i32,
    });
    // Use the selected corpus image's default orientation when requested.
    // The baseline corpus is landscape, so synthesize a clockwise edit.
    if std::env::var_os("LX_P416_KEEP_ORIENTATION").is_none() {
        engine.set_param(id, "flip", "orientation", 5.0).unwrap();
        engine.set_enabled(id, "flip", true).unwrap();
    }
    engine.set_enabled(id, "exposure", false).unwrap();
    let reference = engine.preview_render(id, size).unwrap();
    assert!(reference.h > reference.w, "expected a portrait Fit frame");
    assert_eq!(reference.h, FIT);
    engine.set_enabled(id, "sigmoid", false).unwrap();
    let working = engine.render_until(id, "pre:sigmoid", size).unwrap();
    let requested = engine.render_until(id, "pre:exposure", size).unwrap();
    assert!(
        requested != working,
        "pinned bridge order changed: revalidate the app split"
    );
    assert_eq!((working.w, working.h), (reference.w, reference.h));
    let count = working.data.len() / 4;
    let lut = EncodeLut::new();
    let mut gpu = GpuPipe::new().expect("P4-16 baseline GPU required");
    gpu.upload_image(&working).unwrap();
    let mut previous = None;
    for ev in [0.0, 0.25, 0.50, 0.75] {
        let exposure = Exposure::from_committed(0.0, ev, 50.0, -4.0, false);
        gpu.set_exposure(&exposure).unwrap();
        gpu.set_sigmoid(&sigmoid);
        gpu.run().unwrap();
        let display = gpu.read_display().unwrap();
        let mut exposed = vec![0.; working.data.len()];
        let mut mapped = vec![0.; working.data.len()];
        lx_op_exposure::process(&exposure, &working.data, count, 4, &mut exposed);
        lx_op_sigmoid::process(&sigmoid, &exposed, count, &mut mapped);
        let gpu_exposed = gpu.read_exposure().unwrap();
        assert!(
            exposed
                .iter()
                .zip(&gpu_exposed)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        assert_eq!(exposed.len(), gpu_exposed.len());
        let gpu_mapped = gpu.read_sigmoid().unwrap();
        let stats = compare_linear(&mapped, &gpu_mapped);
        stats.log("rotated sigmoid");
        assert!(stats.max_abs <= 1e-5 && stats.p999 <= 5e-6, "{stats:?}");
        assert!(
            stats.de_max_x100 <= 1.0 && stats.de_p999_x100 <= 0.1,
            "{stats:?}"
        );
        let gpu_linear_img = ImageF32::new(working.w, working.h, 4, gpu_mapped).unwrap();
        let cpu_encode = encode(&gpu_linear_img, &lut);
        assert_eq!(cpu_encode.as_slice().len(), display.len());
        let stats = compare_display(cpu_encode.as_slice(), &display);
        stats.log("rotated display twin");
        assert!(passes_display_gate(&stats), "{stats:?}");
        if ev == 0.0 {
            let bridge_bytes = encode(&reference, &lut);
            let stats = compare_display(bridge_bytes.as_slice(), &display);
            stats.log("rotated bridge versus GPU display");
            // Keep the full bridge-to-display gate as the acceptance
            // criterion. On the D750 this candidate is rejected even when
            // seeded with the correct oriented working image.
            if std::env::var_os("LX_P416_RAW").is_none() {
                assert!(!passes_display_gate(&stats), "{stats:?}");
            }
        }
        if let Some(previous) = previous {
            assert_ne!(previous, display);
        }
        previous = Some(display);
        assert_eq!(gpu.uploads(), 1);
    }
    drop(engine);
    assert_eq!(before, hash(), "source RAW changed");
}

mod common;
