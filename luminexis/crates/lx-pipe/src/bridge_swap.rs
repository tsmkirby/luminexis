//! Test-only process-swap adapters for the darktable oracle.
//!
//! Production Native rendering calls the Rust ports directly. These hooks
//! remain so live oracle tests can still install the same CPU processes
//! inside the pinned darktable pipe.

use lx_dtbridge::{Engine, Error, ProcessArgs, ProcessOutcome};
use lx_op_exposure::{process as exposure_run, Data as ExposureData};
use lx_op_sharpen::{process, Data};
use lx_pipe::gpu;

/// darktable op name for the sharpen module.
pub const SHARPEN: &str = "sharpen";

/// darktable op name for the exposure module.
pub const EXPOSURE: &str = "exposure";

/// Ops this crate knows how to swap, in install order.
pub fn known_ops() -> &'static [&'static str] {
    &[SHARPEN, EXPOSURE]
}

/// Parse `LX_SWAP`. An empty string and `all` select every known op.
/// `off` selects none. Anything else is a comma-separated op list.
pub fn parse_swap(spec: &str) -> Result<Vec<&'static str>, String> {
    let spec = spec.trim();
    if spec.is_empty() || spec.eq_ignore_ascii_case("all") {
        return Ok(known_ops().to_vec());
    }
    if spec.eq_ignore_ascii_case("off") {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in spec.split(',') {
        let name = part.trim();
        if name.is_empty() {
            continue;
        }
        match known_ops().iter().copied().find(|op| *op == name) {
            Some(op) if !out.contains(&op) => out.push(op),
            Some(_) => {}
            None => return Err(format!("unknown op in LX_SWAP: {name}")),
        }
    }
    Ok(out)
}

/// Read `LX_SWAP` (default `all`) and install that set. Ops that are not
/// selected are unswapped.
pub fn apply_swap(engine: &Engine) -> Result<(), Error> {
    let spec = std::env::var("LX_SWAP").unwrap_or_else(|_| "all".to_string());
    apply_swap_spec(engine, &spec)
}

/// Replace the decoded X-Trans reconstruction inside the bridge's RAW graph.
/// The switch is based on the current piece's CFA and committed module method.
pub fn install_xtrans(
    engine: &Engine,
    shared_core: impl Fn() -> Option<gpu::Core> + Send + Sync + 'static,
) -> Result<bool, Error> {
    install_xtrans_hook(engine, shared_core, false)
}

/// The bridge's reduced 1-pass path keeps the full RGB mosaic on the CPU
/// before resampling. Develop uses it for the default Fit to avoid a full
/// frame GPU readback and lazy shader compilation on the first open.
pub fn install_xtrans_for_develop(
    engine: &Engine,
    shared_core: impl Fn() -> Option<gpu::Core> + Send + Sync + 'static,
) -> Result<bool, Error> {
    install_xtrans_hook(engine, shared_core, true)
}

fn install_xtrans_hook(
    engine: &Engine,
    shared_core: impl Fn() -> Option<gpu::Core> + Send + Sync + 'static,
    prefer_cpu_fit: bool,
) -> Result<bool, Error> {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Mutex;
    let state = Mutex::new((None::<gpu::GpuPipe>, false));
    let trace = std::env::var_os("LX_XTRANS_TRACE").is_some();
    engine.swap_xtrans(Box::new(move |args| {
        let Some(payload) = args.data.get(..40) else {
            return ProcessOutcome::FallBackToStock;
        };
        let Some(mut mode) = gpu::XTransMode::from_method(i32_le(&payload[..4])) else {
            return ProcessOutcome::FallBackToStock;
        };
        if prefer_cpu_fit && mode == gpu::XTransMode::Markesteijn1
            && args.data.get(60..64).is_some_and(|scaled| i32_le(scaled) != 0)
        {
            return ProcessOutcome::FallBackToStock;
        }
        let mut dual = lx_op_demosaic_xtrans::DualOptions::DEFAULT;
        if matches!(mode, gpu::XTransMode::FdcHybrid | gpu::XTransMode::Dual) {
            let Some(config) = args.data.get(40..60) else {
                return ProcessOutcome::FallBackToStock;
            };
            if mode == gpu::XTransMode::FdcHybrid && i32_le(&config[..4]) != 0 {
                mode = gpu::XTransMode::FdcPure;
            } else if mode == gpu::XTransMode::Dual {
                dual.threshold = f32_le(&config[4..8]);
                dual.white_balance = Some(std::array::from_fn(|c| f32_le(&config[8 + c * 4..12 + c * 4])));
            }
        }
        let cfa = std::array::from_fn(|y| std::array::from_fn(|x| payload[4 + y * 6 + x]));
        let mut state = state.lock().unwrap_or_else(|err| err.into_inner());
        let (pipe, stopped) = &mut *state;
        if *stopped {
            return ProcessOutcome::FallBackToStock;
        }
        let run = catch_unwind(AssertUnwindSafe(|| {
            if pipe.is_none() {
                *pipe = Some(match shared_core() {
                    Some(core) => gpu::GpuPipe::with_core(core)?,
                    None => gpu::GpuPipe::new()?,
                });
            }
            let pipe = pipe.as_mut().unwrap();
            let uses_gpu = mode != gpu::XTransMode::FdcHybrid || pipe.supports_fdc_hybrid_gpu();
            pipe.eval_xtrans_into_configured(
                args.input, args.roi_in.width as u32, args.roi_in.height as u32,
                &cfa, mode, dual, args.output,
            ).map(|()| uses_gpu)
        }));
        match run {
            Ok(Ok(uses_gpu)) => {
                if trace {
                    let backend = if uses_gpu { "GPU" } else { "CPU fallback" };
                    eprintln!("[lx-pipe] X-Trans {backend} {mode:?} {}x{}", args.roi_in.width, args.roi_in.height);
                }
                ProcessOutcome::Done
            }
            error => {
                *stopped = true;
                match error {
                    Ok(Err(err)) => eprintln!("[lx-pipe] X-Trans GPU stopped: {err}"),
                    _ => eprintln!("[lx-pipe] X-Trans GPU stopped after a panic"),
                }
                ProcessOutcome::FallBackToStock
            }
        }
    }))
}

/// The ops `LX_SWAP` selects, as one log token (`none` when it selects none),
/// or `error: ...` when the spec is invalid. For diagnostics only.
pub fn swap_report() -> String {
    let spec = std::env::var("LX_SWAP").unwrap_or_else(|_| "all".to_string());
    match parse_swap(&spec) {
        Ok(ops) if ops.is_empty() => "none".to_string(),
        Ok(ops) => ops.join(","),
        Err(err) => format!("error({err})"),
    }
}

/// Install `spec`, unswapping any known op it does not name.
pub fn apply_swap_spec(engine: &Engine, spec: &str) -> Result<(), Error> {
    let want = parse_swap(spec).map_err(Error::Message)?;
    for op in known_ops() {
        if !want.contains(op) {
            engine.unswap_process(op)?;
        }
    }
    for op in want {
        install(engine, op)?;
    }
    Ok(())
}

/// Install one known op. Replacing an existing swap for that op is allowed.
pub fn install(engine: &Engine, op: &str) -> Result<(), Error> {
    match op {
        SHARPEN => engine.swap_process(SHARPEN, Box::new(sharpen_process)),
        EXPOSURE => engine.swap_process(EXPOSURE, Box::new(exposure_process)),
        other => Err(Error::Message(format!("lx-pipe has no swap for {other}"))),
    }
}

/// `piece->data` is `dt_iop_sharpen_data_t`: three little-endian f32s,
/// radius already scaled by 2.5 in `commit_params` (`sharpen.c:369-378`).
pub fn sharpen_process(mut args: ProcessArgs<'_>) -> ProcessOutcome {
    const BYTES: usize = 12;
    let same_roi = args.roi_in.width == args.roi_out.width && args.roi_in.height == args.roi_out.height;
    if args.channels != 4 || args.data.len() < BYTES || !same_roi || args.roi_out.width < 0 || args.roi_out.height < 0
    {
        copy_through(&args.input, &mut args.output);
        return ProcessOutcome::Done;
    }
    let radius = f32_le(&args.data[0..4]);
    let amount = f32_le(&args.data[4..8]);
    let threshold = f32_le(&args.data[8..12]);
    let data = Data::from_committed(radius, amount, threshold);
    let width = args.roi_out.width as usize;
    let height = args.roi_out.height as usize;
    process(
        &data,
        args.input,
        width,
        height,
        args.roi_in.scale,
        args.iscale,
        args.output,
    );
    ProcessOutcome::Done
}

/// Byte offsets inside the committed `dt_iop_exposure_data_t` (`exposure.c:104-109`):
/// `params` is the 28-byte v7 param block (`exposure.c:66-75`), then the
/// `deflicker` int, `black` and `scale` (`:108-110`). Offsets 32 and 36 hold
/// `d->black` and `d->scale`, which `_process_common_setup` writes at process
/// time; they are never read here. Some fields are documented but unused, so
/// the module allows dead code.
#[allow(dead_code)]
pub mod exposure_layout {
    /// `params.mode` (int). Not read: C's process never uses it.
    pub const MODE: usize = 0;
    /// `params.black` (f32), copied verbatim by `commit_params` (`:611`).
    pub const BLACK: usize = 4;
    /// `params.exposure` (f32), bias- and highlight-compensated by commit (`:612,620-627`).
    pub const EXPOSURE: usize = 8;
    /// `params.deflicker_percentile` (f32) (`:613`).
    pub const DEFLICKER_PERCENTILE: usize = 12;
    /// `params.deflicker_target_level` (f32) (`:614`).
    pub const DEFLICKER_TARGET_LEVEL: usize = 16;
    /// `params.compensate_exposure_bias` (gboolean, int). Not copied into the
    /// internal struct by commit; never read back.
    pub const COMPENSATE_EXPOSURE_BIAS: usize = 20;
    /// `params.compensate_hilite_pres` (gboolean, int). Same: never read back.
    pub const COMPENSATE_HILITE_PRES: usize = 24;
    /// `deflicker` (int), set by `commit_params` (`:629-641`).
    pub const DEFLICKER: usize = 28;
    /// `sizeof(dt_iop_exposure_data_t)`: the param block, `deflicker`, then
    /// `black` and `scale` at 32 and 36.
    pub const BYTES: usize = 40;
}

/// The exposure port is a pure pointwise map: read the committed values and
/// recompute `black`/`scale` exactly as `_process_common_setup` does
/// (`exposure.c:507-508`). `d->black` / `d->scale` at offsets 32 and 36 are
/// process-time outputs, so they are deliberately not read here.
///
/// Deflicker is not ported. When `piece->data`'s `deflicker` flag is set, the
/// stock process ignores the committed exposure and derives one from the raw
/// histogram (`exposure.c:474-506`), which this crate cannot reproduce, so the
/// piece is declined and darktable's own `process_plain` runs for it.
pub fn exposure_process(args: ProcessArgs<'_>) -> ProcessOutcome {
    use exposure_layout as l;
    let same_roi = args.roi_in.width == args.roi_out.width && args.roi_in.height == args.roi_out.height;
    if args.data.len() < l::BYTES || !same_roi || args.roi_out.width < 0 || args.roi_out.height < 0 {
        return ProcessOutcome::FallBackToStock;
    }
    if i32_le(&args.data[l::DEFLICKER..l::DEFLICKER + 4]) != 0 {
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| {
            eprintln!("[lx-pipe] exposure deflicker is not ported; such pieces run darktable's own process");
        });
        return ProcessOutcome::FallBackToStock;
    }
    let black = f32_le(&args.data[l::BLACK..l::BLACK + 4]);
    let exposure = f32_le(&args.data[l::EXPOSURE..l::EXPOSURE + 4]);
    let percentile = f32_le(&args.data[l::DEFLICKER_PERCENTILE..l::DEFLICKER_PERCENTILE + 4]);
    let target = f32_le(&args.data[l::DEFLICKER_TARGET_LEVEL..l::DEFLICKER_TARGET_LEVEL + 4]);
    let data = ExposureData::from_committed(black, exposure, percentile, target, false);
    let pixels = args.roi_out.width as usize * args.roi_out.height as usize;
    exposure_run(&data, args.input, pixels, args.channels as usize, args.output);
    // `exposure.c:564-565`: the stock process scales the pipe's
    // processed_maximum by d->scale after writing the pixels, for the three
    // colour channels only. Downstream modules (highlights, demosaic, colorin)
    // read it, so the swapped path must do the same.
    let (_, scale) = lx_op_exposure::black_scale(&data);
    for channel in args.pipe_state.iter_mut().take(3) {
        *channel *= scale;
    }
    ProcessOutcome::Done
}

fn f32_le(bytes: &[u8]) -> f32 {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(bytes);
    f32::from_le_bytes(buf)
}

fn i32_le(bytes: &[u8]) -> i32 {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(bytes);
    i32::from_le_bytes(buf)
}

fn copy_through(input: &[f32], output: &mut [f32]) {
    let n = input.len().min(output.len());
    output[..n].copy_from_slice(&input[..n]);
}
