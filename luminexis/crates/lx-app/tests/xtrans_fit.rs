//! Exact Fit comparison using the shipped demosaic on the bridge's actual RAW ROI.
use lx_dtbridge::{Engine, ProcessOutcome, RenderSize};
use lx_pipe::gpu::{GpuPipe, XTransMode};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
#[ignore = "requires LX_RUNTIME with the X-Trans bridge, LX_DATA, and LX_XTRANS_RAW"]
fn markesteijn_3pass_fit_matches_stock() {
    if test_support::run_isolated() {
        return;
    }
    let paths = lx_app::default_paths();
    let raw = std::env::var_os("LX_XTRANS_RAW").expect("X-T5 RAF path");
    let engine = Engine::start(&paths.runtime, &paths.config, &paths.cache).unwrap();
    let id = engine.load(raw).unwrap();
    let method = XTransMode::Markesteijn3.method();
    engine
        .set_param(id, "demosaic", "demosaicing_method", f64::from(method))
        .unwrap();
    let size = RenderSize::Fit(1600, 1600);
    let stock = engine.preview_render(id, size).unwrap();
    assert_eq!((stock.w, stock.h), (1600, 1066));
    assert!(
        !engine.can_prefetch_full(id).unwrap(),
        "large detail export should wait for a request"
    );

    let pipe = Mutex::new(GpuPipe::new().unwrap());
    let processed = Arc::new(AtomicBool::new(false));
    let called = processed.clone();
    assert!(
        engine
            .swap_xtrans(Box::new(move |args| {
                assert_eq!(
                    i32::from_le_bytes(args.data[..4].try_into().unwrap()),
                    method
                );
                let cfa =
                    std::array::from_fn(|y| std::array::from_fn(|x| args.data[4 + y * 6 + x]));
                pipe.lock()
                    .unwrap()
                    .eval_xtrans_into(
                        args.input,
                        args.roi_in.width as u32,
                        args.roi_in.height as u32,
                        &cfa,
                        XTransMode::Markesteijn3,
                        args.output,
                    )
                    .unwrap();
                called.store(true, Ordering::Relaxed);
                ProcessOutcome::Done
            }))
            .unwrap()
    );
    let native = engine.preview_render(id, size).unwrap();
    assert!(
        processed.load(Ordering::Relaxed),
        "native kernel must execute successfully"
    );
    assert_eq!(
        (native.w, native.h, native.data.len()),
        (stock.w, stock.h, stock.data.len())
    );
    let different = stock
        .data
        .iter()
        .zip(&native.data)
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    assert_eq!(different, 0, "differing Fit lanes");
}
