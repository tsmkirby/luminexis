//! Exercise the base instance with real camera defaults and real Bayer/X-Trans pixels.
use lx_history::Instance;
use lx_op_denoiseprofile as denoise;
use lx_pipe::{
    raw_input,
    raw_prefix::{StockCache, render_stock, render_stock_cached},
};
use sha2::{Digest, Sha256};
use std::path::Path;

#[test]
fn independent_wavelet_thresholds_and_cached_pixels() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/fullcorpus/rawspeed");
    let db = denoise::ProfileDatabase::shipped();
    for file in [
        "sony/Sony_-_DSLR-A200_-_12bit_12bit_compressed_(3_2).ARW",
        "fujifilm/Fujifilm_-_X100T_-_14bit_14bit_uncompressed_(3_2).RAF",
    ] {
        let path = root.join(file);
        let hash = || Sha256::digest(std::fs::read(&path).unwrap());
        let before = hash();
        let source = raw_input::open(&path, lx_par::threads()).unwrap();
        let m = &source.metadata;
        let camera = denoise::Camera {
            maker: &m.camera_make,
            model: &m.camera_model,
            iso: m.iso,
            highlight_preservation_ev: m.highlight_preservation_ev,
        };
        let mut history = source.history(Default::default()).unwrap();
        let id = Instance::base("denoiseprofile");
        let defaults = denoise::Params::for_image(Some(&db), camera);
        let geom = denoise::Geometry::full_frame(
            source.input.width as usize,
            source.input.height as usize,
        );
        for axis in 0..2 {
            let mut last = -1.;
            for value in 0..=100 {
                let mut amounts = [50, 50];
                amounts[axis] = value;
                history.profiled_noise = Some(amounts);
                let params = history.effective(&id).unwrap().params;
                if value == 50 {
                    assert_eq!(params, defaults.to_history());
                }
                let params =
                    denoise::Params::from_history(denoise::HISTORY_VERSION, &params, None).unwrap();
                let committed = denoise::commit(&params, Some(&db), camera);
                assert_eq!(
                    (committed.mode, committed.wavelet_color_mode),
                    (denoise::WAVELETS, denoise::Y0U0V0)
                );
                let (denoise::gpu::Filter::Wavelets(bands), _) =
                    denoise::gpu::prepare(&committed, geom)
                else {
                    panic!("expected wavelets")
                };
                let current = bands[0].adjustment[axis];
                assert!(current > last);
                last = current;
                for band in &bands {
                    let [y, u, v, _] = band.adjustment;
                    assert_eq!(u, v);
                    assert_eq!(if axis == 0 { u } else { y }, 8.);
                    assert_eq!(band.adjustment[axis], current);
                }
                if value % 25 == 0 {
                    eprintln!(
                        "{} {amounts:?} adjustment {:?}",
                        m.noise_description(),
                        bands[0].adjustment
                    );
                }
            }
        }
        let mut cache = StockCache::default();
        let fit = Some([961, 641]);
        for pair in [[50, 50], [0, 50], [100, 50], [50, 0], [50, 100], [50, 50]] {
            history.profiled_noise = Some(pair);
            let actual = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
            let expected = render_stock(&source, &history, fit).unwrap();
            let max = actual
                .data
                .iter()
                .zip(&expected.data)
                .map(|(a, b)| (a - b).abs())
                .fold(0f32, f32::max);
            assert_eq!((actual.w, actual.h), (expected.w, expected.h));
            eprintln!(
                "{} workers={} {pair:?} cached vs fresh {max:e} digest={:x}",
                m.noise_description(),
                lx_par::threads(),
                Sha256::digest(bytemuck::cast_slice(&actual.data))
            );
            assert!(max <= 1e-5);
            assert_eq!(cache.demosaic_renders, 1);
        }
        assert_eq!(before, hash());
    }
}

#[test]
fn resident_noise_restarts() {
    use lx_pipe::{gpu::GpuPipe, raw_prefix::NativeGpuSourceCache};
    let mut pipe = GpuPipe::new().unwrap();
    for file in [
        "sony/Sony_-_DSLR-A200_-_12bit_12bit_compressed_(3_2).ARW",
        "fujifilm/Fujifilm_-_X100T_-_14bit_14bit_uncompressed_(3_2).RAF",
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../bench/work/fullcorpus/rawspeed")
            .join(file);
        let hash = || Sha256::digest(std::fs::read(&path).unwrap());
        let before = hash();
        let source = raw_input::open(&path, lx_par::threads()).unwrap();
        let mut history = source.history(Default::default()).unwrap();
        let mut cache = NativeGpuSourceCache::default();
        let mut runs = None;
        let fit = Some([961, 641]);
        for pair in [
            Some([50, 50]),
            Some([0, 50]),
            Some([50, 0]),
            Some([50, 50]),
            None,
        ] {
            history.profiled_noise = pair;
            let expected = render_stock(&source, &history, fit).unwrap();
            let (w, h) = cache
                .render_resident_display(
                    &mut pipe,
                    &source,
                    &history,
                    fit,
                    false,
                    Default::default(),
                )
                .unwrap();
            assert_eq!((w, h), (expected.w, expected.h));
            let data = pipe.read_native_linear_rec2020().unwrap().data;
            assert_eq!(data.len(), expected.data.len());
            let max = data
                .iter()
                .zip(&expected.data)
                .map(|(a, b)| (a - b).abs())
                .fold(0f32, f32::max);
            let code = |v: f32| (v.clamp(0., 1.) * 65535.).round() as i32;
            let delta = data
                .iter()
                .zip(&expected.data)
                .map(|(&a, &b)| (code(a) - code(b)).abs())
                .max()
                .unwrap();
            eprintln!("{file} {pair:?} cpu vs resident max={max:e} codes={delta}");
            assert!(max <= 1e-5 || delta <= 1);
            if pair.is_some() {
                assert_eq!(
                    *runs.get_or_insert(cache.camera_renders()),
                    cache.camera_renders()
                );
            }
        }
        assert_eq!(before, hash());
    }
}
#[test]
#[ignore = "read-only scan of local RAW corpus"]
fn noise_iso_inventory() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work");
    let mut pending = vec![root.join("corpus"), root.join("fullcorpus")];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().is_some_and(|s| s == "json") {
                continue;
            }
            let digest = || Sha256::digest(std::fs::read(&path).unwrap());
            let before = digest();
            match raw_input::open(&path, lx_par::threads()) {
                Ok(source) => eprintln!(
                    "ISO {} {} {}",
                    source.metadata.iso,
                    source.metadata.camera_model,
                    path.display()
                ),
                Err(e) => eprintln!("unreadable {} {e}", path.display()),
            }
            assert_eq!(before, digest());
        }
    }
}

#[test]
fn noise_unity_bands_and_pan() {
    use lx_pipe::{
        gpu::GpuPipe,
        raw_prefix::{NativeGpuDisplay, NativeGpuSourceCache},
    };
    let mut pipe = GpuPipe::new().unwrap();
    for file in [
        "sony/Sony_-_DSLR-A200_-_12bit_12bit_compressed_(3_2).ARW",
        "fujifilm/Fujifilm_-_X100T_-_14bit_14bit_uncompressed_(3_2).RAF",
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../bench/work/fullcorpus/rawspeed")
            .join(file);
        let hash = || Sha256::digest(std::fs::read(&path).unwrap());
        let before = hash();
        let source = raw_input::open(&path, lx_par::threads()).unwrap();
        let mut history = source.history(Default::default()).unwrap();
        history.profiled_noise = Some([35, 27]);
        let expected = render_stock(&source, &history, None).unwrap();
        let mut cache = NativeGpuSourceCache::default();
        let display = NativeGpuDisplay {
            scale: NativeGpuDisplay::PHOTO_SCALE,
            ..Default::default()
        };
        let (export, _) = cache
            .render_export_linear(&mut pipe, &source, &history, false, display, None)
            .unwrap();
        assert_eq!((export.w, export.h), (expected.w, expected.h));
        let check = |actual: &[f32], x: usize, y: usize, w: usize| {
            let mut max = 0f32;
            let mut code = 0;
            let quant = |v: f32| (v.clamp(0., 1.) * 65535.).round() as i32;
            for (dy, row) in actual.chunks_exact(4 * w).enumerate() {
                let at = ((dy + y) * expected.w as usize + x) * 4;
                for (&a, &b) in row.iter().zip(&expected.data[at..]) {
                    max = max.max((a - b).abs());
                    code = code.max((quant(a) - quant(b)).abs());
                }
            }
            eprintln!("{file} at {x},{y} width {w} max {max:e} codes {code}");
            assert!(max <= 1e-5 || code <= 1);
        };
        check(&export.data, 0, 0, export.w as usize);
        drop(export);
        let grid = if source.input.filters == 9 { 96 } else { 736 };
        for (x, y) in [(0, 0), (grid, grid)] {
            let inner = [x + 400, y + 400, 384, 320];
            let (_, read) = cache
                .resident_detail(
                    &mut pipe,
                    &source,
                    &history,
                    [x, y, 1472, 1472],
                    inner,
                    display,
                )
                .unwrap();
            let detail = read().unwrap();
            assert_eq!((detail.w, detail.h), (384, 320));
            check(&detail.data, inner[0] as usize, inner[1] as usize, 384);
            assert!(pipe.native_frame_size().unwrap().0 < 1472);
        }
        assert_eq!(hash(), before);
    }
}
