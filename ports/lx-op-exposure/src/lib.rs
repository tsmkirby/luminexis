//! Faithful CPU port of darktable 5.6.2 exposure (module params v7).
//!
//! The map `(x - black) * scale` is per element. `lx_par` splits the buffer;
//! each element is still that one subtraction and one multiply. There is no
//! cross-element reduction. `LX_THREADS=1` runs the same loop on the caller.

pub use lx_par::threads as kernel_threads;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub mode: i32,
    pub black: f32,
    pub exposure: f32,
    pub deflicker_percentile: f32,
    pub deflicker_target_level: f32,
    pub compensate_exposure_bias: bool,
    pub compensate_hilite_pres: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self { mode: 0, black: 0.0, exposure: 0.0, deflicker_percentile: 50.0,
            deflicker_target_level: -4.0, compensate_exposure_bias: false,
            compensate_hilite_pres: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageBias { pub exposure_bias: Option<f32>, pub highlight_preservation: f32 }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Data {
    pub mode: i32,
    pub black: f32,
    pub exposure: f32,
    pub deflicker_percentile: f32,
    pub deflicker_target_level: f32,
    pub deflicker: bool,
}

impl Data {
    /// The values darktable keeps in the committed `dt_iop_exposure_data_t`
    /// (`exposure.c:104-109`): the four fields `commit_params` copies (`:611-614`),
    /// its `deflicker` flag (`:629-641`) and the effective `exposure` it derives
    /// (`:620-627`). `black` and `exposure` are already bias-compensated, so
    /// neither [`Params`] nor [`ImageBias`] is needed here.
    ///
    /// `mode` is not part of the committed values: C never writes the internal
    /// struct's `mode`, it stays 0 (MANUAL), and [`process`] ignores it.
    pub fn from_committed(black: f32, exposure: f32, deflicker_percentile: f32,
                          deflicker_target_level: f32, deflicker: bool) -> Self {
        Data { mode: 0, black, exposure, deflicker_percentile, deflicker_target_level, deflicker }
    }
}

/// Mirrors v7 commit_params. Deflicker is enabled only for eligible raw u16 mono input.
pub fn commit_params(p: &Params, image: ImageBias, is_raw: bool, channels: u32,
                     uint16: bool) -> Data {
    let mut exposure = p.exposure;
    if p.compensate_exposure_bias {
        let bias = image.exposure_bias.unwrap_or(0.0);
        if bias != -f32::MAX { exposure -= bias.clamp(-5.0, 5.0); }
    }
    if p.compensate_hilite_pres && image.highlight_preservation > 0.0 {
        let bias = image.highlight_preservation;
        if bias != -f32::MAX { exposure += bias.clamp(-1.0, 4.0); }
    }
    Data { mode:p.mode, black:p.black, exposure,
        deflicker:p.mode == 1 && is_raw && channels == 1 && uint16,
        deflicker_percentile:p.deflicker_percentile,
        deflicker_target_level:p.deflicker_target_level }
}

/// Darktable's process-time setup for the manual CPU path.
pub fn black_scale(d: &Data) -> (f32, f32) {
    let black = d.black;
    let white = (-d.exposure).exp2(); // exp2f
    // C uses double literal 1.0, so promote the f32 subtraction result before division.
    let scale = (1.0f64 / (white - black) as f64) as f32;
    (black, scale)
}

/// Apply darktable's CPU loop over all `channels`, including alpha when present.
pub fn process(d: &Data, input: &[f32], pixels: usize, channels: usize, out: &mut [f32]) {
    let len = pixels.saturating_mul(channels);
    if input.len() < len || out.len() < len { return; }
    let (black, scale) = black_scale(d);
    // Chunks below a couple of rows stay one loop, so the tiny unit tests take
    // the same path as `LX_THREADS=1`. A full frame is split across the pool.
    lx_par::zip_chunks_mut(&input[..len], &mut out[..len], 8_192, |src, dst| {
        for (o, i) in dst.iter_mut().zip(src.iter()) {
            *o = (*i - black) * scale;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn params(exposure:f32, black:f32, cb:bool, ch:bool)->Params {
        Params { exposure, black, compensate_exposure_bias:cb, compensate_hilite_pres:ch, ..Params::default() }
    }
    #[test] fn compensate_camera_exposure_bias_precedes_highlight_bias() {
        let d=commit_params(&params(0.7,0.0,true,true),ImageBias{exposure_bias:Some(0.5),highlight_preservation:0.33},false,4,false);
        assert_eq!(d.exposure,0.19999999f32 + 0.33f32);
    }
    #[test] fn black_level_is_copied_and_used() {
        let d=commit_params(&params(0.0,-0.000244140625,false,false),ImageBias{exposure_bias:None,highlight_preservation:0.0},false,4,false);
        assert_eq!(d.black,-0.000244140625);
        assert_eq!(black_scale(&d).0,d.black);
    }
    #[test] fn very_large_and_negative_ev_keep_ieee_results() {
        let positive=commit_params(&params(18.0,0.0,false,false),ImageBias{exposure_bias:None,highlight_preservation:0.0},false,4,false);
        assert_eq!(black_scale(&positive).1, 1.0f64 as f32 / 2.0f32.powi(-18));
        let negative=commit_params(&params(-18.0,0.0,false,false),ImageBias{exposure_bias:None,highlight_preservation:0.0},false,4,false);
        assert_eq!(black_scale(&negative).1, (1.0f64 / 262144.0) as f32);
    }
    /// The committed-struct constructor must equal `commit_params` followed by
    /// reading the struct back, for the same params and image.
    #[test] fn from_committed_matches_commit() {
        let image = ImageBias { exposure_bias: Some(0.5), highlight_preservation: 0.33 };
        for &(ev, black, cb, ch, is_raw, channels, uint16) in &[
            (0.7f32, -0.000244140625f32, true, true, true, 1u32, true),
            (-1.0, 0.1, false, false, true, 1, true),
            (2.0, -0.5, true, false, false, 4, false),
            (0.0, 0.0, false, true, true, 3, true),
        ] {
            let p = params(ev, black, cb, ch);
            let c = commit_params(&p, image, is_raw, channels, uint16);
            let d = Data::from_committed(c.black, c.exposure, c.deflicker_percentile,
                                         c.deflicker_target_level, c.deflicker);
            assert_eq!(d.black, c.black);
            assert_eq!(d.exposure, c.exposure);
            assert_eq!(d.deflicker_percentile, c.deflicker_percentile);
            assert_eq!(d.deflicker_target_level, c.deflicker_target_level);
            assert_eq!(d.deflicker, c.deflicker);
            assert_eq!(black_scale(&d), black_scale(&c));
            let src: Vec<f32> = (0..64).map(|i| (i as f32 - 20.0) * 0.03125).collect();
            let (mut a, mut b) = (vec![0.0f32; 64], vec![0.0f32; 64]);
            process(&c, &src, 16, 4, &mut a);
            process(&d, &src, 16, 4, &mut b);
            let (ba, bb): (Vec<u32>, Vec<u32>) =
                (a.iter().map(|v| v.to_bits()).collect(), b.iter().map(|v| v.to_bits()).collect());
            assert_eq!(ba, bb);
        }
    }
}
