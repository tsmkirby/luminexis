//! CPU port of darktable 5.6.2 `colorequal` (module params v4).
//!
//! Scalar f32 in shipped GCC association order, with the s4 Release libm: UCRT
//! `expf`/`exp2f`/`powf`/`sinf`/`cosf`/`tanf`/`atan2f`/`hypotf`/`ceilf`/`roundf`/
//! `fminf`/`fmaxf`, double `floor`/`ceil`/`exp`, and `sqrtss` for `sqrtf`. No FMA.
//! The Scharr magnitude is `hypotf` (the colorequal object relocates it; the
//! `__FAST_MATH__` `sqrtf` shortcut is not what shipped).
//!
//! The scale-1 guided filter aliases its full-resolution buffers (`colorequal.c:608-688`,
//! `717-804`, `851-901`): UV, both correction lanes and the brightness lane are
//! blurred in place, the regression reads those blurred values, and the hue lane
//! stays blurred into STEP 5. A resized pass keeps that blur in the downsampled
//! temporary.

mod crt;
mod filter;
mod gauss;
mod lut;
mod parbuf;
mod ucs;

pub use ucs::build_gamut_lut;

use crt::{LUT_ELEM, NODES};

/// Linear Rec.2020 work profile, bit patterns from `ports/fixtures/work_profile_rec2020.json`.
/// `static` so the address is stable if a later caller keys the gamut cache on pointer identity.
pub static WORK_REC2020: Profile = Profile {
    matrix_in: [
        [fb(0x3f2c68d8), fb(0x3e29a6d4), fb(0x3e000d09), 0.0],
        [fb(0x3e8ede67), fb(0x3f2ce390), fb(0x3d3ad3c1), 0.0],
        [fb(0xbafd52fa), fb(0x3cf59ba4), fb(0x3f4bfe72), 0.0],
        [0.0; 4],
    ],
    matrix_out: [
        [fb(0x3fd2d919), fb(0xbec98954), fb(0xbe71a27b), 0.0],
        [fb(0xbf2ebff7), fb(0x3fd2e4df), fb(0x3c51edd2), 0.0],
        [fb(0x3cf320b1), fb(0xbd80e9c0), fb(0x3fa07f4d), 0.0],
        [0.0; 4],
    ],
};

const fn fb(bits: u32) -> f32 { f32::from_bits(bits) }

/// CAT16, `common/chromatic_adaptation.h:375-378` and `:390-393`.
const CAT_D50_TO_D65: [[f32; 4]; 4] = [
    [9.89466254e-01, -4.00304626e-02, 4.40530317e-02, 0.0],
    [-5.40518733e-03, 1.00666069e+00, -1.75551955e-03, 0.0],
    [-4.03920992e-04, 1.50768030e-02, 1.30210211e+00, 0.0],
    [0.0; 4],
];
const CAT_D65_TO_D50: [[f32; 4]; 4] = [
    [1.01085433e+00, 4.07086103e-02, -3.41445825e-02, 0.0],
    [5.42814201e-03, 9.93581926e-01, 1.15592039e-03, 0.0],
    [2.50722468e-04, -1.14918759e-02, 7.67964947e-01, 0.0],
    [0.0; 4],
];

/// `dt_iop_colorequal_params_t` version 4. Node order is red, orange, yellow,
/// green, cyan, blue, lavender, magenta. `use_filter` is the gboolean (0/1).
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub threshold: f32,
    pub smoothing_hue: f32,
    pub contrast: f32,
    pub white_level: f32,
    pub chroma_size: f32,
    pub param_size: f32,
    pub use_filter: i32,
    pub saturation: [f32; NODES],
    pub hue: [f32; NODES],
    pub brightness: [f32; NODES],
    pub hue_shift: f32,
}

/// Work-profile matrices. Only the 3×3 RGB/XYZ block is read; the fourth column is 0.
#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub matrix_in: [[f32; 4]; 4],
    pub matrix_out: [[f32; 4]; 4],
}

/// `dt_iop_colorequal_data_t` without the heap pointers: the four LUTs are owned.
/// `lut_inited` stays false when `commit_params` is given no profile, which is the
/// scratch-pipe dump. A real pipe passes the work profile and builds `gamut_lut`.
#[derive(Clone, Debug)]
pub struct Data {
    pub lut_saturation: [f32; LUT_ELEM],
    pub lut_hue: [f32; LUT_ELEM],
    pub lut_brightness: [f32; LUT_ELEM],
    pub gamut_lut: [f32; LUT_ELEM],
    pub lut_inited: bool,
    pub white_level: f32,
    pub chroma_size: f32,
    pub chroma_feathering: f32,
    pub param_size: f32,
    pub param_feathering: f32,
    pub use_filter: bool,
    pub hue_shift: f32,
    pub threshold: f32,
    pub max_brightness: f32,
    pub contrast: f32,
}

/// `commit_params` (`colorequal.c:1781-1847`). `profile == None` returns before the
/// gamut build, leaving `lut_inited` false and `gamut_lut` zero. The adjustment
/// LUTs do not depend on the profile.
pub fn commit_params(p: &Params, profile: Option<&Profile>) -> Data {
    commit(p, profile, ucs::build_gamut_lut)
}

/// Commit using the single-thread darktable gamut accumulation order.
pub fn commit_single_thread_reference(p: &Params, profile: Option<&Profile>) -> Data {
    commit(p, profile, ucs::build_gamut_lut_single_thread)
}

fn commit(
    p: &Params,
    profile: Option<&Profile>,
    build_gamut: fn(&[[f32; 4]; 4], &mut [f32; LUT_ELEM]),
) -> Data {
    let sat = p.saturation;
    let bright = p.brightness;
    let mut max_brightness = 1.0f32;
    for c in 0..NODES {
        max_brightness = crt::fmax(max_brightness, bright[c]);
    }

    let mut data = Data {
        lut_saturation: [0.0; LUT_ELEM],
        lut_hue: [0.0; LUT_ELEM],
        lut_brightness: [0.0; LUT_ELEM],
        gamut_lut: [0.0; LUT_ELEM],
        lut_inited: false,
        white_level: crt::exp2(p.white_level),
        chroma_size: p.chroma_size,
        chroma_feathering: crt::pow(10.0, -5.0),
        param_size: p.param_size,
        param_feathering: crt::pow(10.0, -6.0),
        use_filter: p.use_filter != 0,
        hue_shift: p.hue_shift,
        threshold: -0.015 + 0.3 * crt::sqrf(5.0 * p.threshold),
        max_brightness,
        contrast: p.contrast,
    };
    data.lut_saturation = lut::interpolate_nodes(sat, None, p.hue_shift);
    data.lut_hue = lut::interpolate_nodes(p.hue.map(|x| x * 0.01745329424738884), Some(p.smoothing_hue), p.hue_shift);
    data.lut_brightness = lut::interpolate_nodes(bright, None, p.hue_shift);

    if let Some(profile) = profile {
        let input = ucs::mat_mul(&CAT_D50_TO_D65, &profile.matrix_in);
        build_gamut(&input, &mut data.gamut_lut);
        data.lut_inited = true;
    }
    data
}

/// CPU `process` (`colorequal.c:953-1126`), mask display excluded.
///
/// Returns false without writing `output` when `profile` is `None` (the source
/// returns after allocating scratch and leaves the output untouched) or when the
/// buffers are the wrong length.
///
/// `run_fast` skips the two guided stages. Scharr still runs when `use_filter`
/// is set. Images narrower or shorter than 3 pixels make the Scharr stencil
/// read outside the saturation buffer in C; that case is not evaluated here.
pub fn process(
    data: &Data,
    profile: Option<&Profile>,
    input: &[f32],
    output: &mut [f32],
    width: i32,
    height: i32,
    roi_scale: f32,
    run_fast: bool,
) -> bool {
    let Some(profile) = profile else { return false };
    if width <= 0 || height <= 0 {
        return false;
    }
    let npixels = (width as usize) * (height as usize);
    if input.len() < npixels * 4 || output.len() < npixels * 4 {
        return false;
    }

    let input_m = ucs::mat_mul(&CAT_D50_TO_D65, &profile.matrix_in);
    let output_m = ucs::mat_mul(&profile.matrix_out, &CAT_D65_TO_D50);

    let white = ucs::y_to_l(data.white_level);
    let sat_shift = data.threshold;
    let max_brightness_shift = 0.01 * data.max_brightness;
    let corr_shift = max_brightness_shift * crt::gmin(5.0, data.param_size.sqrt());
    let bright_shift = sat_shift + corr_shift;
    let gradient_amp = (4.0 * data.max_brightness.sqrt()) * crt::sqrf(roi_scale);
    let hue_sigma = data.chroma_size * (0.5 * roi_scale);
    let par_sigma = data.param_size * (0.5 * roi_scale);
    let sat_sigma = crt::gmax(0.5, roi_scale);
    let scharr_sigma = crt::gmax(0.5, roi_scale);
    let weights = lut::satweights(data.contrast);

    let mut uv = vec![0.0f32; npixels * 2];
    let mut corrections = vec![0.0f32; npixels * 2];
    let mut b_corrections = vec![0.0f32; npixels];
    let mut lscharr = vec![0.0f32; npixels];
    let mut saturation = vec![0.0f32; npixels];

    {
        let sat_sync = parbuf::SyncBuf::from_mut(&mut saturation);
        let uv_sync = parbuf::SyncBuf::from_mut(&mut uv);
        let l_sync = parbuf::SyncBuf::from_mut(&mut lscharr);
        lx_par::par_index(npixels, 1_024, |k| {
            let pix = [input[k * 4], input[k * 4 + 1], input[k * 4 + 2]];
            let xyz = ucs::dot_matrix(pix, &input_m);
            let xyy = ucs::xyz_to_xyy(xyz);
            let uv_k = ucs::xyy_to_uv(xyy);
            // SAFETY: each pixel index is written by one worker.
            unsafe {
                sat_sync.write()[k] = ucs::saturation_of(&pix);
                uv_sync.write()[2 * k] = uv_k[0];
                uv_sync.write()[2 * k + 1] = uv_k[1];
                l_sync.write()[k] = ucs::y_to_l(xyy[2]);
            }
        });
    }
    gauss::mean_blur(&mut saturation, width, height, 1, sat_sigma);

    if data.use_filter && !run_fast {
        filter::prefilter(&mut uv, &saturation, width, height, hue_sigma, data.chroma_feathering, sat_shift, &weights);
    }

    let scharr_ok = width >= 3 && height >= 3;
    let wu = width as usize;
    {
        let out_sync = parbuf::SyncBuf::from_mut(output);
        let l_sync = parbuf::SyncBuf::from_mut(&mut lscharr);
        let corr_sync = parbuf::SyncBuf::from_mut(&mut corrections);
        let b_sync = parbuf::SyncBuf::from_mut(&mut b_corrections);
        lx_par::par_index(npixels, 1_024, |k| {
            let row = (k / wu) as i32;
            let col = (k % wu) as i32;
            // SAFETY: this worker reads its own L sample before overwriting it
            // with the Scharr gradient. Other workers own other indices.
            let l = unsafe { l_sync.read()[k] };
            let (hsb, chroma) = ucs::luv_to_hsb(l, white, [uv[2 * k], uv[2 * k + 1]], data.use_filter);
            unsafe {
                let out = out_sync.write();
                out[k * 4] = hsb[0];
                out[k * 4 + 1] = hsb[1];
                out[k * 4 + 2] = hsb[2];
                out[k * 4 + 3] = input[k * 4 + 3];
                if data.use_filter && scharr_ok {
                    let vrow = crt::gmin_i(height - 2, crt::gmax_i(1, row));
                    let vcol = crt::gmin_i(width - 2, crt::gmax_i(1, col));
                    let kk = (vrow as usize) * wu + vcol as usize;
                    let g = ucs::scharr(&saturation, kk, width);
                    l_sync.write()[k] = gradient_amp * crt::sqrf(crt::gmax(0.0, g - 0.02));
                }
                if chroma > crt::NORM_MIN {
                    let hue = hsb[0];
                    corr_sync.write()[2 * k] = ucs::lookup(&data.lut_hue, hue);
                    corr_sync.write()[2 * k + 1] = ucs::lookup(&data.lut_saturation, hue);
                    b_sync.write()[k] = hsb[1] * (ucs::lookup(&data.lut_brightness, hue) - 1.0);
                } else {
                    corr_sync.write()[2 * k] = 0.0;
                    corr_sync.write()[2 * k + 1] = 1.0;
                    b_sync.write()[k] = 0.0;
                }
            }
        });
    }

    if data.use_filter && !run_fast {
        gauss::mean_blur(&mut lscharr, width, height, 1, scharr_sigma);
        filter::guide(
            &mut uv,
            &mut corrections,
            &saturation,
            &mut b_corrections,
            &lscharr,
            width,
            height,
            par_sigma,
            data.param_feathering,
            bright_shift,
            sat_shift,
            &weights,
        );
    }

    // The finish stage is pixel independent. Keep its band coordinates global
    // so each output lane indexes the matching full-frame scratch pixel. The
    // guided filter and Gaussian passes above remain full-frame operations:
    // their neighborhoods must be evaluated with the complete image (or with
    // the corresponding halo if the filter is tiled in the future).
    lx_par::par_bands_mut(output, 4, 1_024, |start, band| {
      for (local, pixel) in band.chunks_exact_mut(4).enumerate() {
        let k = start + local;
        let mut hsb = [pixel[0], pixel[1], pixel[2]];
        hsb[0] += corrections[2 * k];
        let sat = hsb[1] * (1.0 + 2.0 * (corrections[2 * k + 1] - 1.0));
        let bri = hsb[2] * (1.0 + 8.0 * b_corrections[k]);
        hsb[1] = if 0.0 > sat { 0.0 } else { sat };
        hsb[2] = if 0.0 > bri { 0.0 } else { bri };
        ucs::gamut_map(&mut hsb, &data.gamut_lut, white);
        let xyz = ucs::hsb_to_xyz(hsb, white);
        let rgb = ucs::dot_matrix(xyz, &output_m);
        pixel[0] = rgb[0];
        pixel[1] = rgb[1];
        pixel[2] = rgb[2];
      }
    });
    true
}

