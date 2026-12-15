//! CPU port of `process_clip` (`iop/highlights.c:707-757`).
//!
//! Two branches. `filters == 0` clips all four lanes pointwise with `fminf` over the
//! *output* window. A mosaic clips the single lane by its `fcol` site, mapping each output
//! coordinate into the input ROI and writing zero outside it.

use crate::{fcol, Ctx, Data, Error, Roi};
use lx_par::par_bands_mut;

/// `process_clip` (HL:707-757).
///
/// `input` is one `f32` per `roi_in` sample for a mosaic and four per sample for a
/// filterless buffer; `output` follows `roi_out` the same way.
pub fn process_clip(
    _d: &Data,
    ctx: &Ctx,
    roi_in: &Roi,
    input: &[f32],
    roi_out: &Roi,
    output: &mut [f32],
    clip: f32,
) -> Result<(), Error> {
    let ch = if ctx.filters != 0 { 1 } else { 4 };
    let wi = roi_in.width.max(0) as usize;
    let hi = roi_in.height.max(0) as usize;
    let wo = roi_out.width.max(0) as usize;
    let ho = roi_out.height.max(0) as usize;
    if input.len() < wi * hi * ch || output.len() < wo * ho * ch {
        return Err(Error::BufferTooSmall);
    }
    if wo == 0 || ho == 0 {
        return Ok(());
    }

    if ch == 4 {
        // (HL:720-726) `msize` is the *output* window's sample count times `ch`, so the loop
        // clips `roi_out` and never reads `roi_in`. Lane 3 is clipped on the CPU even though
        // the OpenCL `highlights_4f_clip` kernel preserves it.
        par_bands_mut(output, wo * 4, 4, |g0, band| {
            for (k, o) in band.iter_mut().enumerate() {
                *o = clip.min(input[g0 + k]);
            }
        });
        return Ok(());
    }

    // (HL:729-738) the mosaic thresholds, with the as-shot/D65 ratio applied to the first
    // three lanes when temperature is on and late correction is enabled - the inverse of the
    // reference correction opposed applies.
    let mut clips = [clip; 4];
    if ctx.temperature_enabled && ctx.late_correction {
        for c in 0..3 {
            clips[c] = clip * (ctx.as_shot[c] / ctx.d65[c]) as f32;
        }
    }
    par_bands_mut(output, wo, 4, |j0, band| {
        for (r, row) in band.chunks_mut(wo).enumerate() {
            let irow = (j0 + r) as i64 + roi_out.y - roi_in.y;
            for (col, o) in row.iter_mut().enumerate() {
                let icol = col as i64 + roi_out.x - roi_in.x;
                *o = if icol >= 0 && irow >= 0 && irow < hi as i64 && icol < wi as i64 {
                    let c = fcol(ctx.filters, &ctx.xtrans, irow, icol);
                    input[irow as usize * wi + icol as usize].min(clips[c])
                } else {
                    0.0
                };
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mode, Ctx, Params};

    fn roi(w: i64, h: i64) -> Roi {
        Roi { x: 0, y: 0, width: w, height: h, scale: 1.0 }
    }

    #[test]
    fn four_lane_branch_clips_every_lane_including_alpha() {
        let d = Data { params: Params { mode: mode::CLIP, ..Params::default() } };
        let ctx = Ctx::mosaic(0);
        let r = roi(2, 2);
        let input = [0.5f32, 2.0, 0.25, 3.0, 1.0, 1.0, 1.0, 9.0, 0.0, 0.5, 2.0, 0.0, 0.75, 0.25, 0.125, 0.5];
        let mut out = [0.0f32; 16];
        process_clip(&d, &ctx, &r, &input, &r, &mut out, 1.0).unwrap();
        assert_eq!(
            out,
            [0.5, 1.0, 0.25, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5, 1.0, 0.0, 0.75, 0.25, 0.125, 0.5]
        );
    }

    #[test]
    fn mosaic_branch_selects_the_site_threshold_and_zeroes_out_of_bounds() {
        let d = Data { params: Params { mode: mode::CLIP, ..Params::default() } };
        // Late correction on: the mosaic branch divides the ratio the other way round.
        let mut ctx = Ctx::mosaic(0x94949494);
        ctx.late_correction = true;
        ctx.d65 = [2.0, 1.0, 1.0, 1.0];
        ctx.as_shot = [1.0, 1.0, 2.0, 1.0];
        let r = roi(4, 4);
        let input = [5.0f32; 16];
        let mut out = [0.0f32; 16];
        process_clip(&d, &ctx, &r, &input, &r, &mut out, 1.0).unwrap();
        // R threshold = 1 * (1/2) = 0.5; G = 1 * 1 = 1; B = 1 * 2 = 2.
        assert_eq!(out[0], 0.5, "R at (0,0)");
        assert_eq!(out[1], 1.0, "G at (0,1)");
        assert_eq!(out[4], 1.0, "G at (1,0)");
        assert_eq!(out[5], 2.0, "B at (1,1)");

        // A shifted output ROI puts the first two columns outside roi_in: they are zero.
        let out_roi = Roi { x: -2, y: 0, width: 4, height: 2, scale: 1.0 };
        let mut out2 = vec![7.0f32; 8];
        process_clip(&d, &ctx, &r, &input, &out_roi, &mut out2, 1.0).unwrap();
        assert_eq!(&out2[0..2], &[0.0, 0.0], "x = -2 and -1 are outside roi_in");
        assert_eq!(out2[2], 0.5, "x = 0 is R on row 0");
    }

    #[test]
    fn temperature_off_ignores_the_late_correction_ratio() {
        let d = Data { params: Params { mode: mode::CLIP, ..Params::default() } };
        let mut ctx = Ctx::mosaic(0x94949494);
        ctx.temperature_enabled = false;
        ctx.late_correction = true;
        ctx.d65 = [2.0, 1.0, 1.0, 1.0];
        ctx.as_shot = [1.0, 1.0, 2.0, 1.0];
        let r = roi(2, 2);
        let input = [5.0f32; 4];
        let mut out = [0.0f32; 4];
        process_clip(&d, &ctx, &r, &input, &r, &mut out, 1.0).unwrap();
        assert_eq!(out, [1.0; 4]);
    }
}
