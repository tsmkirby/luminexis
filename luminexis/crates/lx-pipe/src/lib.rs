//! Registry of Rust ops that can replace a darktable module's CPU process.
//!
//! Call [`apply_swap`] once the engine is up. `LX_SWAP` selects which ops
//! are installed: `off`, `all` (the default when the variable is unset), or a
//! comma-separated list such as `sharpen`. The host owns that call; this crate
//! does not start the engine.

use lx_dtbridge::{Engine, Error, ProcessArgs};
use lx_op_sharpen::{process, Data};

/// darktable op name for the sharpen module.
pub const SHARPEN: &str = "sharpen";

/// Ops this crate knows how to swap, in install order.
pub fn known_ops() -> &'static [&'static str] {
    &[SHARPEN]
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
        other => Err(Error::Message(format!("lx-pipe has no swap for {other}"))),
    }
}

/// `piece->data` is `dt_iop_sharpen_data_t`: three little-endian f32s,
/// radius already scaled by 2.5 in `commit_params` (`sharpen.c:369-378`).
fn sharpen_process(mut args: ProcessArgs<'_>) {
    const BYTES: usize = 12;
    let same_roi = args.roi_in.width == args.roi_out.width && args.roi_in.height == args.roi_out.height;
    if args.channels != 4 || args.data.len() < BYTES || !same_roi || args.roi_out.width < 0 || args.roi_out.height < 0
    {
        copy_through(&args.input, &mut args.output);
        return;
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
}

fn f32_le(bytes: &[u8]) -> f32 {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(bytes);
    f32::from_le_bytes(buf)
}

fn copy_through(input: &[f32], output: &mut [f32]) {
    let n = input.len().min(output.len());
    output[..n].copy_from_slice(&input[..n]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use lx_dtbridge::Roi;
    use lx_op_sharpen::{commit, process, Params};

    #[test]
    fn parse_swap_modes() {
        assert_eq!(parse_swap("").unwrap(), vec!["sharpen"]);
        assert_eq!(parse_swap("all").unwrap(), vec!["sharpen"]);
        assert_eq!(parse_swap("ALL").unwrap(), vec!["sharpen"]);
        assert!(parse_swap("off").unwrap().is_empty());
        assert!(parse_swap("OFF").unwrap().is_empty());
        assert_eq!(parse_swap("sharpen").unwrap(), vec!["sharpen"]);
        assert_eq!(parse_swap("sharpen,sharpen").unwrap(), vec!["sharpen"]);
        assert_eq!(parse_swap(" sharpen , ").unwrap(), vec!["sharpen"]);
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
        process(&commit(&params), &src, 18, 18, 0.37, 1.0, &mut via_commit);
        process(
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

    #[test]
    fn short_piece_data_copies_the_input() {
        let input = [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        let mut output = [0.0f32; 8];
        let roi = Roi { x: 0, y: 0, width: 2, height: 1, scale: 1.0 };
        sharpen_process(ProcessArgs {
            input: &input,
            output: &mut output,
            roi_in: roi,
            roi_out: roi,
            iscale: 1.0,
            channels: 4,
            data: &[0, 1, 2],
        });
        assert_eq!(output, input);
    }
}
