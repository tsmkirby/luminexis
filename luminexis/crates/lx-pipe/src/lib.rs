//! Registry of Rust ops that can replace a darktable module's CPU process,
//! and the native GPU editing pipe ([`gpu`]).
//!
//! Call [`apply_swap`] once the engine is up. `LX_SWAP` selects which ops
//! are installed: `off`, `all` (the default when the variable is unset), or a
//! comma-separated list such as `sharpen,exposure`. The host owns that call;
//! this crate does not start the engine.

pub mod defringe;
pub mod gpu;
pub mod masks;
pub mod sharpening;
pub mod raw_input;
pub mod raw_prefix;

use lx_dtbridge::{Engine, Error, ProcessArgs, ProcessOutcome};
use lx_op_exposure::{process as exposure_run, Data as ExposureData};
use lx_op_sharpen::{process, Data};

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
fn sharpen_process(mut args: ProcessArgs<'_>) -> ProcessOutcome {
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
mod exposure_layout {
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
fn exposure_process(args: ProcessArgs<'_>) -> ProcessOutcome {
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

#[cfg(test)]
mod tests {
    use super::*;
    use lx_dtbridge::Roi;
    use lx_op_sharpen::{commit, process as sharpen_run, Params};

    /// Build a committed `dt_iop_exposure_data_t` the way C lays it out.
    fn exposure_piece(mode: i32, black: f32, exposure: f32, percentile: f32, target: f32,
                      compensate: (i32, i32), deflicker: i32) -> Vec<u8> {
        use exposure_layout as l;
        let mut d = vec![0u8; l::BYTES];
        let mut put = |off: usize, bytes: [u8; 4]| d[off..off + 4].copy_from_slice(&bytes);
        put(l::MODE, mode.to_le_bytes());
        put(l::BLACK, black.to_le_bytes());
        put(l::EXPOSURE, exposure.to_le_bytes());
        put(l::DEFLICKER_PERCENTILE, percentile.to_le_bytes());
        put(l::DEFLICKER_TARGET_LEVEL, target.to_le_bytes());
        put(l::COMPENSATE_EXPOSURE_BIAS, compensate.0.to_le_bytes());
        put(l::COMPENSATE_HILITE_PRES, compensate.1.to_le_bytes());
        put(l::DEFLICKER, deflicker.to_le_bytes());
        d
    }

    #[test]
    fn parse_swap_modes() {
        assert_eq!(parse_swap("").unwrap(), vec!["sharpen", "exposure"]);
        assert_eq!(parse_swap("all").unwrap(), vec!["sharpen", "exposure"]);
        assert_eq!(parse_swap("ALL").unwrap(), vec!["sharpen", "exposure"]);
        assert!(parse_swap("off").unwrap().is_empty());
        assert!(parse_swap("OFF").unwrap().is_empty());
        assert_eq!(parse_swap("sharpen").unwrap(), vec!["sharpen"]);
        assert_eq!(parse_swap("exposure").unwrap(), vec!["exposure"]);
        assert_eq!(parse_swap("exposure,sharpen").unwrap(), vec!["exposure", "sharpen"]);
        assert_eq!(parse_swap("sharpen,exposure").unwrap(), vec!["sharpen", "exposure"]);
        assert_eq!(parse_swap("sharpen,sharpen").unwrap(), vec!["sharpen"]);
        assert_eq!(parse_swap(" sharpen , ").unwrap(), vec!["sharpen"]);
        assert_eq!(parse_swap(" exposure ").unwrap(), vec!["exposure"]);
        assert!(parse_swap("nope").is_err());
        assert!(parse_swap("off,sharpen").is_err());
    }

    #[test]
    fn committed_piece_matches_commit() {
        let params = Params { radius: 3.0, amount: 1.25, threshold: 0.5 };
        let mut src = vec![0.0f32; 18 * 18 * 4];
        for (i, px) in src.chunks_exact_mut(4).enumerate() {
            px[0] = (i % 7) as f32 * 3.0;
            px[1] = 1.0;
            px[2] = -1.0;
            px[3] = 0.25;
        }
        let mut via_commit = vec![0.0; src.len()];
        let mut via_piece = vec![0.0; src.len()];
        sharpen_run(&commit(&params), &src, 18, 18, 0.37, 1.0, &mut via_commit);
        sharpen_run(
            &Data::from_committed(2.5 * params.radius, params.amount, params.threshold),
            &src,
            18,
            18,
            0.37,
            1.0,
            &mut via_piece,
        );
        assert_eq!(via_commit, via_piece);
    }

    /// The exposure adapter's output must equal `commit_params` + `process` for
    /// the same params and image, including the bias compensations that only
    /// exist inside the committed struct.
    #[test]
    fn exposure_committed_piece_matches_commit() {
        use lx_op_exposure::{commit_params, process as exposure_run, ImageBias, Params as EParams};
        let image = ImageBias { exposure_bias: Some(0.5), highlight_preservation: 0.33 };
        for &(ev, black, cb, ch) in &[
            (-1.0f32, -0.000244140625f32, true, true),
            (0.7, -0.5, true, false),
            (2.0, 0.1, false, true),
            (0.0, 0.0, false, false),
        ] {
            let p = EParams { exposure: ev, black, compensate_exposure_bias: cb, ..EParams::default() };
            let p = EParams { compensate_hilite_pres: ch, ..p };
            let committed = commit_params(&p, image, true, 1, true);
            assert!(!committed.deflicker);
            let piece = exposure_piece(
                p.mode as i32,
                committed.black,
                committed.exposure,
                committed.deflicker_percentile,
                committed.deflicker_target_level,
                (p.compensate_exposure_bias as i32, p.compensate_hilite_pres as i32),
                committed.deflicker as i32,
            );
            let mut src = vec![0.0f32; 64];
            for (i, px) in src.chunks_exact_mut(4).enumerate() {
                px[0] = (i as f32 - 8.0) * 0.125;
                px[1] = 0.5;
                px[2] = -0.25;
                px[3] = 1.0;
            }
            let mut want = vec![0.0f32; src.len()];
            let mut got = vec![0.0f32; src.len()];
            exposure_run(&committed, &src, 16, 4, &mut want);
            let roi = Roi { x: 0, y: 0, width: 16, height: 1, scale: 1.0 };
            // Stock process scales the pipe's processed_maximum[0..3] by d->scale.
            let (_, scale) = lx_op_exposure::black_scale(&committed);
            let mut want_pipe = [1.0f32, 2.0, 3.0, 4.0];
            for v in want_pipe.iter_mut().take(3) {
                *v *= scale;
            }
            let mut got_pipe = [1.0f32, 2.0, 3.0, 4.0];
            let outcome = exposure_process(ProcessArgs {
                input: &src,
                output: &mut got,
                roi_in: roi,
                roi_out: roi,
                iscale: 1.0,
                channels: 4,
                data: &piece,
                pipe_state: &mut got_pipe,
            });
            assert_eq!(outcome, ProcessOutcome::Done);
            assert_eq!(want_pipe.map(f32::to_bits), got_pipe.map(f32::to_bits), "processed_maximum");
            assert_eq!(
                want.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                got.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                "exposure ev={ev} black={black}"
            );
        }
    }

    #[test]
    fn short_piece_data_copies_the_input() {
        let input = [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        let mut output = [0.0f32; 8];
        let mut pipe = [1.0f32; 4];
        let roi = Roi { x: 0, y: 0, width: 2, height: 1, scale: 1.0 };
        sharpen_process(ProcessArgs {
            input: &input,
            output: &mut output,
            roi_in: roi,
            roi_out: roi,
            iscale: 1.0,
            channels: 4,
            data: &[0, 1, 2],
            pipe_state: &mut pipe,
        });
        assert_eq!(output, input);
    }

    /// Deflicker would recompute the exposure from the raw histogram, which is
    /// not ported; the piece is declined so darktable runs its own process.
    #[test]
    fn deflicker_piece_falls_back_to_stock() {
        let piece = exposure_piece(1, -0.000244140625, 0.7, 50.0, -4.0, (1, 1), 1);
        let input = [0.25f32, 0.5, 0.75, 1.0, 2.0, 3.0, 4.0, 5.0];
        let mut output = [0.0f32; 8];
        let mut pipe = [1.0f32; 4];
        let roi = Roi { x: 0, y: 0, width: 2, height: 1, scale: 1.0 };
        let outcome = exposure_process(ProcessArgs {
            input: &input,
            output: &mut output,
            roi_in: roi,
            roi_out: roi,
            iscale: 1.0,
            channels: 4,
            data: &piece,
            pipe_state: &mut pipe,
        });
        assert_eq!(outcome, ProcessOutcome::FallBackToStock);
        // A declined piece must leave the pipe state to the stock process.
        assert_eq!(pipe, [1.0f32; 4]);
    }

    /// The same decline covers a `piece->data` too short to be the struct and a
    /// ROI that is not the identity.
    #[test]
    fn unreadable_or_resized_piece_falls_back_to_stock() {
        let input = [0.25f32, 0.5, 0.75, 1.0];
        let mut output = [0.0f32; 4];
        let mut pipe = [1.0f32; 4];
        let roi = Roi { x: 0, y: 0, width: 1, height: 1, scale: 1.0 };
        let wide = Roi { x: 0, y: 0, width: 2, height: 1, scale: 1.0 };
        let piece = exposure_piece(0, 0.0, 1.0, 50.0, -4.0, (0, 1), 0);
        let short = exposure_process(ProcessArgs {
            input: &input,
            output: &mut output,
            roi_in: roi,
            roi_out: roi,
            iscale: 1.0,
            channels: 4,
            data: &piece[..12],
            pipe_state: &mut pipe,
        });
        assert_eq!(short, ProcessOutcome::FallBackToStock);
        let resized = exposure_process(ProcessArgs {
            input: &input,
            output: &mut output,
            roi_in: wide,
            roi_out: roi,
            iscale: 1.0,
            channels: 4,
            data: &piece,
            pipe_state: &mut pipe,
        });
        assert_eq!(resized, ProcessOutcome::FallBackToStock);
    }
}

#[cfg(test)]
#[path = "../../../test-support/mod.rs"]
mod test_support;
