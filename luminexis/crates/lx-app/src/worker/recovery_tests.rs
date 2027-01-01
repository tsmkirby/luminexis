use super::*;
use lx_pipe::gpu::allocation::{CheckedBuffer, inject_oom};
use slint::{ComponentHandle, wgpu_30::wgpu};

#[test]
fn same_size_stays_on_cpu_until_size_changes() {
    let fit = Picture::Fit((640, 480));
    let mut recovery = Recovery {
        blocked: vec![fit.clone()],
        ..Default::default()
    };
    assert!(recovery.cpu(&fit));
    // The other pictures of a zoomed drag come and go in between.
    let detail = Picture::Detail(Some(([400., 300.], 1., false)));
    assert!(!recovery.cpu(&detail));
    assert!(!recovery.cpu(&Picture::Thumbnails(640, 480)));
    assert!(recovery.cpu(&fit));
    recovery.block(&detail);
    let wheel = Picture::Detail(Some(([400., 300.], 1., true)));
    assert!(!recovery.cpu(&wheel));
    recovery.block(&wheel);
    assert!(recovery.cpu(&detail) && recovery.cpu(&wheel));
    assert!(recovery.cpu(&fit) && recovery.cpu(&detail));
    assert!(!recovery.cpu(&Picture::Fit((641, 480))));
    assert!(!recovery.cpu(&fit));
    recovery.permanent = true;
    assert!(recovery.cpu(&Picture::Fit((641, 480))));
}

#[test]
fn oom_at_allocation_replays_offscreen_jobs() {
    let _quiet = crate::heavy_test();
    if crate::test_support::run_isolated_with(|command| {
        command
            .env("LX_TEST_RENDER_ENGINE", "native-vulkan")
            .env_remove("LX_GPU");
    }) {
        return;
    }
    let raw = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef");
    let hash = lx_library::hash_file(&raw).unwrap();
    let h = crate::headless::GpuHeadless::new().unwrap();
    let mut document = Some(native::Document::open(&raw).unwrap());
    let state = document.as_ref().unwrap().baseline.clone();
    let mut gpu = Some(native_gpu::PreparedGpu::rebuild(h.core.clone()).unwrap());
    let mut hybrid = Hybrid::new();
    let mut thumbs = mask_thumbnails::Thumbnails::default();
    let mut recovery = Recovery::default();
    let lut = EncodeLut::new();
    let q = RenderReq { rev: 1, full: true };
    let mut tries: usize;
    macro_rules! job {
        ($key:expr, $failures:expr, $work:expr) => {{
            tries = 0;
            let value = gpu_job!(recovery, $key, gpu, hybrid, document, thumbs, {
                tries += 1;
                if tries <= $failures {
                    inject_oom(1);
                }
                $work
            });
            assert_eq!(tries, $failures + 1);
            assert!(!recovery.permanent);
            value
        }};
    }
    let fit = (512, 384);
    let canvas = job!(
        Picture::Fit(fit),
        1,
        document
            .as_mut()
            .unwrap()
            .canvas(&mut hybrid, gpu.as_mut(), &state, q, &lut, fit)
    )
    .unwrap();
    assert!(canvas.info.gpu);
    let image = canvas.photo.linear();
    let check = |image: &ImageF32| {
        assert!(image.data.iter().all(|x| x.is_finite()));
        assert!(image.data.chunks_exact(4).any(|p| p[0] != image.data[0]));
    };
    check(&image);
    let view = DetailView {
        loupe: None,
        center: [0.5; 2],
        scale: 1.,
        stage: [400., 300.],
        zooming: false, live: false,
    };
    let (photo, _, texture) = job!(
        Picture::Detail(Some((view.stage, 1., false))),
        1,
        document
            .as_mut()
            .unwrap()
            .develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut)
    )
    .unwrap();
    assert!(texture.is_some());
    check(&photo.linear());

    let settings = crate::export::Settings {
        size: crate::export::Size::Percent(50.),
        ..Default::default()
    };
    let (export, _) = job!(
        Picture::Export(raw.clone(), settings.size, false),
        1,
        document.as_mut().unwrap().export_opened(
            Some(&state),
            &settings,
            gpu.as_mut().map(|g| &mut g.pipe)
        )
    )
    .unwrap();
    check(&export);
    assert_eq!(document.as_ref().unwrap().gpu_resizes(), 1);

    let layers = [lx_semantic::masks::Layer::new(1)];
    let key = Picture::Thumbnails(image.w, image.h);
    let first = job!(key, 1, thumbs.render(image.clone(), &layers, None, &lut));
    let MaskThumbnail::Texture(texture) = &first.images[0] else {
        panic!("expected GPU retry")
    };
    let pixels = crate::loupe::readback(&h.core, texture).unwrap();
    assert!(pixels.chunks_exact(4).any(|p| p[0] != pixels[0]));
    let fallback = job!(key, 2, thumbs.render(image.clone(), &layers, None, &lut));
    let MaskThumbnail::Pixels(cpu) = &fallback.images[0] else {
        panic!("expected CPU replay")
    };
    assert!(
        cpu.as_bytes()
            .iter()
            .zip(&pixels)
            .all(|(a, b)| a.abs_diff(*b) <= 1)
    );
    let blocked = job!(key, 0, thumbs.render(image.clone(), &layers, None, &lut));
    assert!(matches!(blocked.images[0], MaskThumbnail::Pixels(_)));
    let next = job!(
        Picture::Fit(fit),
        0,
        document
            .as_mut()
            .unwrap()
            .canvas(&mut hybrid, gpu.as_mut(), &state, q, &lut, fit)
    )
    .unwrap();
    assert!(next.info.gpu);
    assert_eq!(canvas.hash, next.hash);

    // A zoomed view that never fits, taking turns with Fit as in a drag: it fails
    // only once, Fit stays on the GPU and its pipe is not built again.
    let zoom = Picture::Detail(Some((view.stage, 1., true)));
    let blocked = job!(zoom, 2, document.as_mut().unwrap()
        .develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut)).unwrap();
    assert!(blocked.2.is_none());
    for turn in 0..3 {
        let frame = job!(Picture::Fit(fit), 0, document.as_mut().unwrap()
            .canvas(&mut hybrid, gpu.as_mut(), &state, q, &lut, fit)).unwrap();
        assert!(frame.info.gpu, "turn {turn}");
        assert_eq!(canvas.hash, frame.hash);
        assert!(recovery.rebuild.is_none());
        let again = job!(zoom, 0, document.as_mut().unwrap()
            .develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut)).unwrap();
        assert!(again.2.is_none() && recovery.parked.is_some(), "turn {turn}");
        check(&again.0.linear());
    }

    let device = h.core.device.clone();
    let fired = std::rc::Rc::new(Cell::new(false));
    let seen = fired.clone();
    h.ui.window()
        .set_rendering_notifier(move |phase, _| {
            if matches!(phase, slint::RenderingState::BeforeRendering) && !seen.replace(true) {
                inject_oom(1);
                assert!(
                    crate::library_viewport::catch_shared_gpu(|| device.checked_buffer(
                        &wgpu::BufferDescriptor {
                            label: Some("paint upload"),
                            size: 4,
                            mapped_at_creation: true,
                            usage: wgpu::BufferUsages::COPY_SRC,
                        }
                    ))
                    .is_err()
                );
            }
        })
        .unwrap();
    h.repaint().unwrap();
    assert!(fired.get());
    assert!(!crate::software_present::lost());
    assert!(h.capture_rgb().unwrap().windows(2).any(|p| p[0] != p[1]));
    // A real wgpu validation error must not latch on the first occurrence.
    let mut invalid = true;
    let validated = gpu_job!(recovery, Picture::Other, gpu, hybrid, document, thumbs, {
        if !std::mem::take(&mut invalid) {
            Some(!cpu_replay())
        } else {
            let _ = h.core.device.checked_buffer(&wgpu::BufferDescriptor {
                label: Some("invalid alignment"),
                size: 3,
                mapped_at_creation: true,
                usage: wgpu::BufferUsages::COPY_SRC,
            });
            None
        }
    });
    assert_eq!(validated, Some(true));
    assert!(!recovery.permanent);
    h.core.device.destroy();
    assert!(crate::software_present::lost());
    for bounds in [(512, 384), (448, 320)] {
        let frame = gpu_job!(
            recovery,
            Picture::Fit(bounds),
            gpu,
            hybrid,
            document,
            thumbs,
            {
                document.as_mut().unwrap().canvas(
                    &mut hybrid,
                    gpu.as_mut(),
                    &state,
                    q,
                    &lut,
                    bounds,
                )
            }
        )
        .unwrap();
        assert!(recovery.permanent && !frame.info.gpu);
        check(&frame.photo.linear());
    }
    assert_eq!(lx_library::hash_file(&raw).unwrap(), hash);
}
