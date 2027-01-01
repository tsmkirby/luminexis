//! Native GPU editing pipe, RAW input, and prefix rendering.
//!
//! Process-swap adapters for the darktable oracle live in test-only code.

pub mod cancel;
pub mod defringe;
pub mod gpu;
pub mod masks;
pub mod near_mixer;
pub mod sharpening;
pub mod raw_input;
pub mod raw_prefix;
pub mod wb_menu;

#[cfg(test)]
extern crate self as lx_pipe;

#[cfg(test)]
#[path = "bridge_swap.rs"]
mod bridge_swap;

#[cfg(test)]
mod tests {
    use super::bridge_swap::*;
    use lx_dtbridge::{ProcessArgs, ProcessOutcome, Roi};
    use lx_op_sharpen::{commit, process as sharpen_run, Data, Params};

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
