use super::*;
use lx_mask::{Shape, Stroke};
use lx_semantic::masks::Source;

/// Run alone with gpu-memory-test, LX_TEST_POOL_NAN=1 and two camera paths.
/// Keep one pipe across documents, including a return to the first camera.
#[test]
#[ignore = "large offscreen Vulkan drag, LX_CA_PHOTO and LX_CA_SECOND"]
fn overlay_drag_matches_fresh_camera() {
    let paths = ["LX_CA_PHOTO", "LX_CA_SECOND"]
        .map(|key| std::path::PathBuf::from(std::env::var_os(key).expect(key)));
    let hashes = paths.each_ref().map(|p| lx_library::hash_file(p).unwrap());
    assert_ne!(hashes[0], hashes[1]);
    let _shared = crate::library_viewport::offscreen_core().unwrap();
    let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
    let mut hybrid = Hybrid::new();
    let lut = EncodeLut::new();
    let bounds = (5090, 2942);
    for (pass, path) in [&paths[0], &paths[1], &paths[0]].into_iter().enumerate() {
        let mut doc = Document::open(path).unwrap();
        let (w, h) = doc.extent();
        let fit = (bounds.0 as f32 / w as f32).min(bounds.1 as f32 / h as f32);
        let kinds = if pass == 0 { 3 } else { 1 };
        for kind in 0..kinds {
            let mut state = doc.baseline.clone();
            set_case(&mut state, "radial");
            let component = &mut state.mask_layers[0].components[0];
            if kind == 1 {
                component.source = Source::Geometry {
                    shape: Shape::Linear {
                        from: [0.25, 0.4],
                        to: [0.7, 0.6],
                    },
                };
            } else if kind == 2 {
                component.source = Source::Geometry {
                    shape: Shape::Brush {
                        strokes: vec![Stroke {
                            points: vec![[0.3, 0.3], [0.5, 0.5], [0.7, 0.4]],
                            radius: 0.11,
                            ..Default::default()
                        }],
                    },
                };
            }
            for (stop, scale) in [0., fit * 1.2, fit * 2., 1.].into_iter().enumerate() {
                for step in 0..if pass == 0 { 3 } else { 1 } {
                    state.set(ControlId::Exposure, [0.2, 0.55, -0.25][step]);
                    state.mask_layers[0].opacity = if step == 2 { 0.65 } else { 1. };
                    let mut s = state.clone();
                    if kind == 0 && step == 2 {
                        let mut geometry = s.geometry();
                        geometry.crop = [0.04, 0.03, 0.95, 0.94];
                        geometry.quarter_turns = 1;
                        s.set_geometry(geometry);
                    }
                    if step == 2 && kind == 1 {
                        set_case(&mut s, "straight dehaze");
                    }
                    if step == 2 && kind == 2 {
                        set_case(&mut s, "clarity noise");
                    }
                    let label = format!("photo {pass} mask {kind} stop {stop} step {step}");
                    let mut fresh = Document::open(path).unwrap();
                    let (actual, expected) = if stop == 0 {
                        let q = RenderReq {
                            rev: 1,
                            full: false,
                        };
                        let f = doc
                            .canvas(&mut hybrid, Some(&mut gpu), &s, q, &lut, bounds)
                            .unwrap();
                        assert!(
                            f.photo.is_resident()
                                && f.texture.is_some()
                                && f.info.readback_bytes == 0,
                            "{label}"
                        );
                        let expected = fresh.frame(&s, q, &lut, bounds).unwrap();
                        (f.photo.linear(), expected.photo.linear())
                    } else {
                        let view = DetailView {
                            scale,
                            stage: [5090., 2942.],
                            center: [0.5; 2],
                            loupe: None,
                            live: true,
                            zooming: false,
                        };
                        let (frame, region, texture) = doc
                            .develop_view(&mut hybrid, Some(&mut gpu), &s, view, &lut)
                            .unwrap();
                        if step != 2 {
                            assert!(texture.is_some() && frame.is_resident(), "{label}");
                        }
                        let (reference, other, _) = fresh
                            .develop_view(
                                &mut Hybrid::new(),
                                Some(&mut gpu),
                                &s,
                                DetailView {
                                    live: false,
                                    ..view
                                },
                                &lut,
                            )
                            .unwrap();
                        assert_eq!(region.map(|r| r.norm), other.map(|r| r.norm), "{label}");
                        (frame.linear(), reference.linear())
                    };
                    additions_close(&actual, &expected, &label);
                }
            }
        }
    }
    assert_eq!(
        hashes,
        paths.each_ref().map(|p| lx_library::hash_file(p).unwrap())
    );
}
