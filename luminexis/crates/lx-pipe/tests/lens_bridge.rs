//! Compare full darktable exports with only the lens process swapped.
use lx_dtbridge::{Engine, ProcessOutcome, RenderSize};
use lx_lensfun::Database;
use lx_op_lens::{
    DEFAULT_WARP_INTERPOLATOR, LensCorrection, LensParams, PARAM_BYTES, Pipe, Roi, VignetteDisplay,
    embedded::{ExifPass, extract_embedded},
};
use lx_pipe::gpu::GpuPipe;
use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

#[allow(dead_code)]
#[path = "../examples/lens_raw/mod.rs"]
mod lens_raw;

#[test]
#[ignore = "staged darktable bridge with Lensfun database, full-resolution local RAWs and XMPs"]
fn lens_darktable_full_exports() {
    let root = lens_raw::root();
    let scratch = root.join("target/p486-dt-bridge");
    let runtime = scratch.join("runtime");
    let tick = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let target = scratch.join(format!("run-{}-{}", std::process::id(), tick.as_nanos()));
    let config = target.join("config");
    fs::create_dir_all(&config).unwrap();
    fs::write(
        config.join("darktablerc"),
        "plugins/lighttable/export/pixel_interpolator_warp=bicubic\nwrite_sidecar_files=never\n",
    )
    .unwrap();
    let engine = Engine::start(runtime, config, target.join("cache")).unwrap();
    let mut db = Database::default();
    assert!(db.load_directory(root.join("bench/work/lensfun-db/version_1")));
    let db = Arc::new(db);
    let gpu = Arc::new(Mutex::new(GpuPipe::new().expect("headless wgpu device")));
    let bench = root.join("ports/lx-op-lens/target/bench");
    for case in lens_raw::CASES {
        let original = lens_raw::raw_path(case);
        let copy = target.join(format!(
            "{case}.{}",
            original.extension().unwrap().to_string_lossy()
        ));
        fs::copy(&original, &copy)
            .unwrap_or_else(|e| panic!("copy {} to {}: {e}", original.display(), copy.display()));
        let id = engine.load(&copy).unwrap();
        engine
            .apply_xmp(id, bench.join(format!("{case}-native.xmp")))
            .unwrap();
        let stock = engine.render(id, RenderSize::Full).unwrap();
        let data = fs::read(bench.join(format!("{case}-params.bin"))).unwrap();
        let params = LensParams::from_bytes(&data[..PARAM_BYTES]).unwrap();
        let record = extract_embedded(&copy, ExifPass::Additional).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let declined = Arc::new(AtomicUsize::new(0));
        engine
            .swap_process(
                "lens",
                Box::new({
                    let gpu = Arc::clone(&gpu);
                    let db = Arc::clone(&db);
                    let calls = Arc::clone(&calls);
                    let declined = Arc::clone(&declined);
                    move |args| {
                        let i = args.roi_in;
                        let o = args.roi_out;
                        // This oracle renders the full export. Declining tiled pieces
                        // prevents inferring incorrect full-frame calibration sizes.
                        if args.channels != 4
                            || o.x != 0
                            || o.y != 0
                            || o.scale != 1.0
                            || i.scale != o.scale
                        {
                            eprintln!("{case}: declined lens ROI {i:?} -> {o:?}");
                            declined.fetch_add(1, Ordering::Relaxed);
                            return ProcessOutcome::FallBackToStock;
                        }
                        let dimensions = [o.width, o.height];
                        let input = Roi::new(i.x, i.y, i.width, i.height, i.scale);
                        let output = Roi::new(o.x, o.y, o.width, o.height, o.scale);
                        let pipe = Pipe {
                            dimensions,
                            interpolation: DEFAULT_WARP_INTERPOLATOR,
                            monochrome: false,
                            mask_display: 0,
                        };
                        let mut lens = LensCorrection::default();
                        lens.commit(
                            &db,
                            &params,
                            &mut LensParams::default(),
                            record.as_ref(),
                            dimensions,
                            false,
                        );
                        let corrected = gpu
                            .lock()
                            .unwrap()
                            .eval_lens(
                                args.input,
                                &lens,
                                pipe,
                                VignetteDisplay::default(),
                                input,
                                output,
                            )
                            .unwrap();
                        args.output.copy_from_slice(&corrected);
                        calls.fetch_add(1, Ordering::Relaxed);
                        ProcessOutcome::Done
                    }
                }),
            )
            .unwrap();
        let replaced = engine.render(id, RenderSize::Full).unwrap();
        engine.unswap_process("lens").unwrap();
        assert!(
            calls.load(Ordering::Relaxed) > 0,
            "{case}: full lens invocation"
        );
        assert_eq!(
            declined.load(Ordering::Relaxed),
            0,
            "{case}: stock fallback"
        );
        assert_eq!(
            (stock.w, stock.h, stock.channels),
            (replaced.w, replaced.h, replaced.channels)
        );
        let mut max = 0.0f32;
        let mut changed = 0;
        for (a, b) in stock
            .data
            .chunks_exact(stock.channels as usize)
            .zip(replaced.data.chunks_exact(stock.channels as usize))
        {
            for (&a, &b) in a[..3].iter().zip(&b[..3]) {
                if a.to_bits() != b.to_bits() {
                    let error = (a - b).abs();
                    assert!(error.is_finite(), "{case}: non-finite export difference");
                    max = max.max(error);
                    changed += 1;
                }
            }
        }
        eprintln!(
            "{case} darktable export {}x{}, {changed} changed RGB words, max {max:e}",
            stock.w, stock.h
        );
        assert!(
            max <= 1e-5,
            "{case}: darktable export max absolute error {max:e}"
        );
    }
}
