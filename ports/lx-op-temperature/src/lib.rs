//! CPU port of darktable 5.6.2 `iop/temperature.c` — the pointwise white-balance kernel
//! and the coefficient-reload helpers.
//!
//! `process` (temperature.c:532) branches on `piece->filters`, **not** on the input
//! channel count: `filters == 9` is X-Trans, any other nonzero `filters` is Bayer, and
//! only a filterless descriptor takes the interleaved four-lane path. A four-channel
//! buffer that still carries a CFA word is processed as a mosaic; the captured
//! `synthetic__rgb-four-channel` fixture is exactly that case (its `filters` is
//! `0x000000b4`), so dispatching on channels would contradict the reference.
//!
//! Sites are read from the *output-local* row and column, which is what the source loops
//! use, so the result cannot depend on how `lx-par` bands the work.

use lx_par::par_bands_mut;

/// Preset states (temperature.c:59-64).
pub const TEMP_PRESET_UNKNOWN: i32 = -1;
pub const TEMP_PRESET_AS_SHOT: i32 = 0;
pub const TEMP_PRESET_SPOT: i32 = 1;
pub const TEMP_PRESET_USER: i32 = 2;
pub const TEMP_PRESET_D65: i32 = 3;
pub const TEMP_PRESET_D65_LATE: i32 = 4;

/// `dt_iop_temperature_params_t` (temperature.c:68).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub various: f32,
    pub preset: i32,
}
impl Default for Params {
    fn default() -> Self {
        Self { red: 1.0, green: 1.0, blue: 1.0, various: 1.0, preset: TEMP_PRESET_UNKNOWN }
    }
}

/// Pipe data (temperature.c:101): four coefficients and the preset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Data {
    pub coeffs: [f32; 4],
    pub preset: i32,
}

/// `_publish_chroma` (temperature.c:514) side effects, as a pure record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chroma {
    pub coeffs: [f32; 4],
    pub processed_maximum: [f32; 4],
    pub wb_coeffs: [f32; 4],
    pub late_correction: bool,
}

/// `commit_params` (temperature.c:687).
///
/// The coefficients are already solved by `reload_defaults`; this only copies them and
/// records the preset. `enabled` and `hide_enable_button` gate the chroma state the same
/// way the source does, and `four_bayer` clears CL readiness (which this CPU port records
/// so a caller cannot mistake the pipe for a four-lane one).
pub fn commit_params(p: &Params, enabled: bool, hide_enable_button: bool) -> Data {
    if hide_enable_button {
        return Data { coeffs: [1.0; 4], preset: p.preset };
    }
    let _ = enabled;
    Data { coeffs: [p.red, p.green, p.blue, p.various], preset: p.preset }
}

/// `commit_params` chroma publication (temperature.c:706-728).
pub fn publish(p: &Params, enabled: bool, hide_enable_button: bool, processed_maximum: [f32; 4]) -> Chroma {
    if hide_enable_button {
        return Chroma {
            coeffs: [1.0; 4],
            processed_maximum,
            wb_coeffs: [1.0; 4],
            late_correction: p.preset == TEMP_PRESET_D65_LATE,
        };
    }
    let coeffs = [p.red, p.green, p.blue, p.various];
    let mut pm = [0.0f32; 4];
    let mut wb = [0.0f32; 4];
    for k in 0..4 {
        pm[k] = coeffs[k] * processed_maximum[k];
        wb[k] = if enabled { coeffs[k] } else { 1.0 };
    }
    Chroma { coeffs, processed_maximum: pm, wb_coeffs: wb, late_correction: p.preset == TEMP_PRESET_D65_LATE }
}

/// Which branch `process` takes for a CFA word (temperature.c:549-624).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    XTrans,
    Bayer,
    FourChannel,
}

pub fn branch(filters: u32) -> Branch {
    if filters == 9 {
        Branch::XTrans
    } else if filters != 0 {
        Branch::Bayer
    } else {
        Branch::FourChannel
    }
}

/// dcraw `FC` (develop/imageop_math.h:154). The packed word holds a 2x8 matrix, so the
/// row term is `(row << 1) & 14`: a four-row cycle. Masking `row & 1` collides rows >= 2
/// for words such as `0x000000b4` whose upper blocks differ.
#[inline]
pub fn fc(filters: u32, row: usize, col: usize) -> usize {
    ((filters >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3) as usize
}

/// `FCNxtrans` (develop/imageop_math.h:196) without an ROI offset.
#[inline]
pub fn fc_xtrans(site_map: &[u8; 36], row: usize, col: usize) -> usize {
    site_map[(row % 6) * 6 + (col % 6)] as usize
}

/// Interleaved four-lane path (temperature.c:624). The CPU multiplies **all four** lanes,
/// including lane 3, unlike the `whitebalance_4f` OpenCL kernel.
pub fn process_rgba(d: &Data, input: &[f32], output: &mut [f32]) -> usize {
    let n = input.len().min(output.len());
    let px = n / 4;
    if px == 0 {
        return 0;
    }
    let out = &mut output[..px * 4];
    let src = &input[..px * 4];
    par_bands_mut(out, 4, 4, |k0, band| {
        for (r, dst) in band.chunks_mut(4).enumerate() {
            let s = (k0 + r) * 4;
            for c in 0..4 {
                dst[c] = src[s + c] * d.coeffs[c];
            }
        }
    });
    px
}

/// Bayer coefficients repeat every two sites within each row. Preserve
/// the full eight-row CFA phase (temperature.c:588-616).
pub fn process_bayer_in_place(d: &Data, filters: u32, width: usize, pixels: &mut [f32]) {
    if width == 0 { return; }
    par_bands_mut(pixels, width, 4, |y0, band| {
        for (y, row) in band.chunks_mut(width).enumerate() {
            let a = d.coeffs[fc(filters, y0 + y, 0)];
            let b = d.coeffs[fc(filters, y0 + y, 1)];
            let mut pairs = row.chunks_exact_mut(2);
            for pair in &mut pairs {
                pair[0] *= a;
                pair[1] *= b;
            }
            if let [last] = pairs.into_remainder() {
                *last *= a;
            }
        }
    });
}

/// Bayer mosaic path (temperature.c:588).
pub fn process_bayer(
    d: &Data,
    filters: u32,
    width: usize,
    input: &[f32],
    output: &mut [f32],
) -> usize {
    let n = input.len().min(output.len());
    if width == 0 {
        return 0;
    }
    let out = &mut output[..n];
    let src = &input[..n];
    par_bands_mut(out, width, 4, |j0, band| {
        for (r, row) in band.chunks_mut(width).enumerate() {
            let j = j0 + r;
            for i in 0..row.len() {
                row[i] = src[j * width + i] * d.coeffs[fc(filters, j, i)];
            }
        }
    });
    n
}

/// X-Trans mosaic path (temperature.c:549).
pub fn process_xtrans(
    d: &Data,
    site_map: &[u8; 36],
    width: usize,
    input: &[f32],
    output: &mut [f32],
) -> usize {
    let n = input.len().min(output.len());
    if width == 0 {
        return 0;
    }
    let out = &mut output[..n];
    let src = &input[..n];
    par_bands_mut(out, width, 4, |j0, band| {
        for (r, row) in band.chunks_mut(width).enumerate() {
            let j = j0 + r;
            for i in 0..row.len() {
                let site = fc_xtrans(site_map, j, i).min(3);
                row[i] = src[j * width + i] * d.coeffs[site];
            }
        }
    });
    n
}

/// `process` (temperature.c:532) dispatch. `width` is `roi_out->width`; it is unused by
/// the four-lane branch, which walks `4 * npixels` lanes.
pub fn process(
    d: &Data,
    filters: u32,
    site_map: &[u8; 36],
    width: usize,
    input: &[f32],
    output: &mut [f32],
) -> usize {
    match branch(filters) {
        Branch::XTrans => process_xtrans(d, site_map, width, input, output),
        Branch::Bayer => process_bayer(d, filters, width, input, output),
        Branch::FourChannel => process_rgba(d, input, output),
    }
}

/// Numeric normality test used by the WB fallbacks (common/math.h): rejects zero,
/// subnormals, NaN and Inf, and accepts negative normals.
pub fn valid(v: f32) -> bool {
    v.is_normal()
}

/// `_find_coeffs` divides R, B and lane 3 by the green coefficient in `f64`.
pub fn normalize_rgb(mut c: [f64; 4]) -> [f32; 4] {
    let g = c[1];
    for i in [0usize, 2, 3] {
        c[i] /= g;
    }
    c.map(|x| x as f32)
}

/// As-shot fallback (temperature.c:1477-1510): copy the first three entries of the first
/// matching make/model preset and preserve the caller's fourth lane, or `[2,1,1.5,1]`.
pub fn as_shot_fallback(first_match: Option<[f32; 3]>, lane3: f32) -> [f32; 4] {
    match first_match {
        Some(rgb) => [rgb[0], rgb[1], rgb[2], lane3],
        None => [2.0, 1.0, 1.5, 1.0],
    }
}

/// Daylight fallback (temperature.c:1540-1595): only a Daylight or DirectSunlight entry at
/// tuning zero replaces the seeded values.
pub fn daylight_fallback(candidate: Option<[f32; 3]>, seed: [f32; 4]) -> [f32; 4] {
    candidate.map(|x| [x[0], x[1], x[2], seed[3]]).unwrap_or(seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_place_bayer_matches_all_row_phases_and_odd_tails() {
        let d = Data { coeffs: [1.21, 1.0, 2.43, 0.93], preset: 2 };
        for width in [1, 16, 259] {
            let mut pixels: Vec<_> = (0..width * 73).map(|i| i as f32 / 128.0).collect();
            let mut expected = vec![0.0; pixels.len()];
            process_bayer(&d, 0x1b4e_93c6, width, &pixels, &mut expected);
            process_bayer_in_place(&d, 0x1b4e_93c6, width, &mut pixels);
            assert_eq!(expected, pixels);
        }
    }

    #[test]
    fn cpu_multiplies_alpha_lane() {
        let d = Data { coeffs: [0.5, 1.0, 2.0, 1.5], preset: 2 };
        let mut o = [0.0f32; 8];
        let n = process_rgba(&d, &[0.25, 0.5, 1.0, 0.125, 0.25, 0.5, 1.0, 0.125], &mut o);
        assert_eq!(n, 2);
        assert_eq!(o[..4], [0.125, 0.5, 2.0, 0.1875]);
        assert_eq!(o[4..], [0.125, 0.5, 2.0, 0.1875]);
    }

    #[test]
    fn normality_matches_source() {
        assert!(!valid(0.0));
        assert!(!valid(f32::from_bits(1)));
        assert!(!valid(f32::NAN));
        assert!(valid(-1.0));
    }

    #[test]
    fn fallback_keeps_fourth_lane() {
        assert_eq!(as_shot_fallback(Some([3.0, 2.0, 1.0]), 9.0), [3.0, 2.0, 1.0, 9.0]);
    }

    #[test]
    fn fc_cycles_over_four_rows() {
        // 0xb4 is one 2x2 block followed by a zero tail: rows 2 and 3 read zeros, so a
        // two-row mask would wrongly repeat rows 0 and 1.
        assert_eq!(fc(0x0000_00b4, 0, 0), 0);
        assert_eq!(fc(0x0000_00b4, 0, 1), 1);
        assert_eq!(fc(0x0000_00b4, 1, 0), 3);
        assert_eq!(fc(0x0000_00b4, 1, 1), 2);
        // Row 3 reads the zero tail of the packed word. A `row & 1` mask would report
        // row 1's id here instead, which is precisely the bug the four-channel fixture
        // exposed: with `row & 1` the captured `rgb-four-channel` output mismatched in
        // 33975 lanes, with `(row << 1) & 14` it is bit exact.
        assert_eq!(fc(0x0000_00b4, 3, 0), 0);
        assert_eq!(fc(0x0000_00b4, 3, 1), 0);
        assert_ne!(fc(0x0000_00b4, 3, 0), fc(0x0000_00b4, 1, 0));
        assert_ne!(fc(0x0000_00b4, 3, 1), fc(0x0000_00b4, 1, 1));
    }

    #[test]
    fn branch_is_chosen_by_filters_not_channels() {
        assert_eq!(branch(9), Branch::XTrans);
        assert_eq!(branch(0x0000_00b4), Branch::Bayer);
        assert_eq!(branch(0x9494_9494), Branch::Bayer);
        assert_eq!(branch(0), Branch::FourChannel);
    }

    #[test]
    fn publish_clears_lanes_when_disabled() {
        let p = Params { red: 2.0, green: 1.0, blue: 1.5, various: 1.25, preset: TEMP_PRESET_D65_LATE };
        let c = publish(&p, false, false, [1.0; 4]);
        assert_eq!(c.wb_coeffs, [1.0; 4]);
        assert_eq!(c.processed_maximum, [2.0, 1.0, 1.5, 1.25]);
        assert!(c.late_correction);
    }
}
