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
#[cfg(target_arch = "x86_64")]
mod stream;
mod tiles;
mod ucs;
#[cfg(target_arch = "x86_64")]
mod wide;

pub use ucs::build_gamut_lut;
pub use tiles::process_preview;

use crt::{LUT_ELEM, NODES};
use std::sync::Mutex;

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

/// The matrix and builder of a gamut table, and the table.
type GamutTable = (([[u32; 4]; 4], usize), [f32; LUT_ELEM]);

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
        // The table depends on the profile only, and callers use one profile.
        static LAST: Mutex<Option<GamutTable>> = Mutex::new(None);
        let key = (input.map(|row| row.map(f32::to_bits)), build_gamut as usize);
        let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match &*last {
            Some((cached, table)) if *cached == key => data.gamut_lut = *table,
            _ => {
                build_gamut(&input, &mut data.gamut_lut);
                *last = Some((key, data.gamut_lut));
            }
        }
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
    process_in(data, profile, input, output, width, height, roi_scale, run_fast, &mut Work::default())
}

/// Working memory that several calls can share. It never carries results.
#[derive(Default)]
pub struct Work(parbuf::Scratch, bool, Vec<tiles::Tile>);

impl Work {
    /// A Clarity detail view needs the whole Mixer input even at unity.
    /// Allow its temporary planes to survive until the drag cache is released.
    pub fn set_whole_preview(&mut self, enabled: bool) {
        self.1 = enabled;
    }
}

/// [`process`] with working memory that the caller keeps for the next call.
#[allow(clippy::too_many_arguments)]
pub fn process_in(
    data: &Data,
    profile: Option<&Profile>,
    input: &[f32],
    output: &mut [f32],
    width: i32,
    height: i32,
    roi_scale: f32,
    run_fast: bool,
    Work(scratch, whole_preview, tiles): &mut Work,
) -> bool {
    let Some(profile) = profile else { return false };
    if width <= 0 || height <= 0 {
        return false;
    }
    let npixels = (width as usize) * (height as usize);
    if input.len() < npixels * 4 || output.len() < npixels * 4 {
        return false;
    }

    tiles.clear();
    scratch.resize(npixels);
    walk(data, profile, input, &mut output[..4 * npixels], width, height, roi_scale, run_fast, scratch, &lut::satweights(data.contrast), None);
    let limit = if *whole_preview { 46_000_000 } else { 25_000_000 };
    if npixels > limit {
        *scratch = Default::default();
    }
    true
}

fn walk(data: &Data, profile: &Profile, input: &[f32], output: &mut [f32], width: i32,
    height: i32, roi_scale: f32, run_fast: bool, scratch: &mut parbuf::Scratch, weights: &[f32],
    core: Option<[usize; 4]>) {
    let npixels = width as usize * height as usize;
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
    let mut uv = scratch.take(npixels * 2);
    let mut corrections = scratch.take(npixels * 2);
    let mut b_corrections = scratch.take(npixels);
    let mut lscharr = scratch.take(npixels);
    let mut saturation = scratch.take(npixels);
    let filtering = data.use_filter && !run_fast;

    enter(input, &input_m, &mut saturation, &mut uv, &mut lscharr);
    gauss::mean_blur(&mut saturation, scratch, width, height, 1, sat_sigma);

    if filtering {
        filter::prefilter(&mut uv, &saturation, width, height, hue_sigma, data.chroma_feathering, sat_shift, weights, scratch);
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
            let l = unsafe { *l_sync.at(k) };
            let (hsb, chroma) = ucs::luv_to_hsb(l, white, [uv[2 * k], uv[2 * k + 1]], data.use_filter);
            unsafe {
                *out_sync.at(k * 4) = hsb[0];
                *out_sync.at(k * 4 + 1) = hsb[1];
                *out_sync.at(k * 4 + 2) = hsb[2];
                *out_sync.at(k * 4 + 3) = input[k * 4 + 3];
                if data.use_filter && scharr_ok {
                    let vrow = crt::gmin_i(height - 2, crt::gmax_i(1, row));
                    let vcol = crt::gmin_i(width - 2, crt::gmax_i(1, col));
                    let kk = (vrow as usize) * wu + vcol as usize;
                    let g = ucs::scharr(&saturation, kk, width);
                    *l_sync.at(k) = gradient_amp * crt::sqrf(crt::gmax(0.0, g - 0.02));
                }
                if chroma > crt::NORM_MIN {
                    let hue = hsb[0];
                    *corr_sync.at(2 * k) = ucs::lookup(&data.lut_hue, hue);
                    *corr_sync.at(2 * k + 1) = ucs::lookup(&data.lut_saturation, hue);
                    *b_sync.at(k) = hsb[1] * (ucs::lookup(&data.lut_brightness, hue) - 1.0);
                } else {
                    *corr_sync.at(2 * k) = 0.0;
                    *corr_sync.at(2 * k + 1) = 1.0;
                    *b_sync.at(k) = 0.0;
                }
            }
        });
    }

    if filtering {
        gauss::mean_blur(&mut lscharr, scratch, width, height, 1, scharr_sigma);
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
            weights,
            scratch,
        );
    }

    for done in [uv, lscharr, saturation] { scratch.give(done); }

    // Coordinates are local to this walk, including any halo.
    let finish = |start: usize, band: &mut [f32]| {
        let pixels = band.len() / 4;
        let corrections = &corrections[2 * start..][..2 * pixels];
        leave(band, corrections, &b_corrections[start..][..pixels], &data.gamut_lut, white, &output_m, lx_vmath::available());
    };
    if let Some([x, y, w, h]) = core {
        // Gamut mapping and conversion back to RGB need no neighbours.
        for row in y..y + h {
            let start = row * wu + x;
            finish(start, &mut output[4 * start..][..4 * w]);
        }
    } else {
        lx_par::par_bands_mut(output, 4, 1_024, finish);
    }
    for done in [corrections, b_corrections] { scratch.give(done); }
}

/// What [`process`] computes the same way whatever the band sliders say: the
/// picture in HSB, its saturation, and the smoothed colours that guide the
/// corrections. Up to 14 values per pixel, so a caller keeps one at most and
/// only while the user edits.
pub struct Kept {
    key: KeptKey,
    /// Hue, saturation, brightness, and 1 where the pixel has a colour.
    hsb: Vec<f32>,
    saturation: Vec<f32>,
    /// Smoothed saturation edges. Their strength follows the largest brightness slider.
    gradient: Option<(u32, Vec<f32>)>,
    guide: Option<filter::GuideFront>,
}

/// Every setting that [`Kept`] was made with, besides the input picture.
#[derive(PartialEq)]
struct KeptKey {
    extent: [i32; 2],
    switches: [bool; 2],
    settings: [u32; 7],
    matrix: [[u32; 4]; 4],
}

impl KeptKey {
    fn new(data: &Data, profile: &Profile, width: i32, height: i32, roi_scale: f32, run_fast: bool) -> Self {
        Self {
            extent: [width, height],
            switches: [data.use_filter, run_fast],
            settings: [roi_scale, data.white_level, data.chroma_size, data.chroma_feathering, data.param_size,
                data.threshold, data.contrast].map(f32::to_bits),
            matrix: profile.matrix_in.map(|row| row.map(f32::to_bits)),
        }
    }
}

/// Limit on input-dependent results, independent of reusable scratch.
const KEPT_PIXELS: usize = 8_000_000;

/// [`process`] for several settings of one picture. `kept` carries the work
/// that did not change from call to call, and the result has the same bits.
/// Above about a megapixel [`process_preview`] is faster without keeping anything.
///
/// The caller must empty `kept` when `input` changes. Changed settings and sizes
/// are noticed here.
pub fn process_kept(
    data: &Data,
    profile: Option<&Profile>,
    input: &[f32],
    output: &mut [f32],
    width: i32,
    height: i32,
    roi_scale: f32,
    run_fast: bool,
    kept: &mut Option<Kept>,
    work: &mut Work,
) -> bool {
    let npixels = width.max(0) as usize * height.max(0) as usize;
    let fits = width >= 3 && height >= 3 && npixels <= KEPT_PIXELS
        && input.len() >= npixels * 4 && output.len() >= npixels * 4;
    let strips = fits && tiles::beats_kept(data, [width as usize, height as usize], roi_scale, run_fast);
    let Some(used) = profile.filter(|_| fits && !strips) else {
        *kept = None;
        return process_preview(data, profile, input, output, width, height, roi_scale, run_fast, work);
    };
    work.2.clear();
    let scratch = &mut work.0;
    scratch.resize(npixels);
    let key = KeptKey::new(data, used, width, height, roi_scale, run_fast);
    if kept.as_ref().is_none_or(|kept| kept.key != key) {
        // Release the old planes before making the new ones.
        *kept = None;
        *kept = Some(keep(data, used, input, width, height, roi_scale, run_fast, key, scratch));
    }
    let kept = kept.as_mut().expect("kept above");
    finish_kept(data, used, input, output, width, height, roi_scale, kept, scratch);
    true
}

fn keep(
    data: &Data, profile: &Profile, input: &[f32], width: i32, height: i32, roi_scale: f32, run_fast: bool, key: KeptKey,
    scratch: &mut parbuf::Scratch,
) -> Kept {
    let npixels = (width as usize) * (height as usize);
    let input_m = ucs::mat_mul(&CAT_D50_TO_D65, &profile.matrix_in);
    let white = ucs::y_to_l(data.white_level);
    let filtering = data.use_filter && !run_fast;
    let mut uv = vec![0.0f32; npixels * 2];
    let mut l = scratch.take(npixels);
    let mut saturation = vec![0.0f32; npixels];
    enter(&input[..4 * npixels], &input_m, &mut saturation, &mut uv, &mut l);
    gauss::mean_blur(&mut saturation, scratch, width, height, 1, crt::gmax(0.5, roi_scale));
    if filtering {
        let sigma = data.chroma_size * (0.5 * roi_scale);
        filter::prefilter(&mut uv, &saturation, width, height, sigma, data.chroma_feathering, data.threshold,
            &lut::satweights(data.contrast), scratch);
    }
    let mut hsb = vec![0.0f32; npixels * 4];
    lx_par::par_bands_mut(&mut hsb, 4, 1_024, |start, band| {
        for (k, pixel) in band.chunks_exact_mut(4).enumerate() {
            let k = start + k;
            let (value, chroma) = ucs::luv_to_hsb(l[k], white, [uv[2 * k], uv[2 * k + 1]], data.use_filter);
            pixel[..3].copy_from_slice(&value[..3]);
            pixel[3] = if chroma > crt::NORM_MIN { 1.0 } else { 0.0 };
        }
    });
    scratch.give(l);
    let guide = if filtering {
        filter::guide_front(uv, width, height, data.param_size * (0.5 * roi_scale), scratch)
    } else {
        None
    };
    Kept { key, hsb, saturation, gradient: None, guide }
}

fn finish_kept(
    data: &Data, profile: &Profile, input: &[f32], output: &mut [f32], width: i32, height: i32, roi_scale: f32,
    kept: &mut Kept, scratch: &mut parbuf::Scratch,
) {
    let npixels = (width as usize) * (height as usize);
    let wu = width as usize;
    let Kept { hsb, saturation, gradient, guide, .. } = kept;
    let mut corrections = scratch.take(npixels * 2);
    let mut b_corrections = scratch.take(npixels);
    {
        let corr_sync = parbuf::SyncBuf::from_mut(&mut corrections);
        let b_sync = parbuf::SyncBuf::from_mut(&mut b_corrections);
        lx_par::par_index(npixels, 1_024, |k| {
            let pixel = &hsb[4 * k..][..4];
            let (hue, saturation, brightness) = if pixel[3] != 0.0 {
                (ucs::lookup(&data.lut_hue, pixel[0]), ucs::lookup(&data.lut_saturation, pixel[0]),
                 pixel[1] * (ucs::lookup(&data.lut_brightness, pixel[0]) - 1.0))
            } else {
                (0.0, 1.0, 0.0)
            };
            // SAFETY: each pixel writes its own corrections.
            unsafe {
                *corr_sync.at(2 * k) = hue;
                *corr_sync.at(2 * k + 1) = saturation;
                *b_sync.at(k) = brightness;
            }
        });
    }
    if let Some(guide) = guide {
        let amplitude = (4.0 * data.max_brightness.sqrt()) * crt::sqrf(roi_scale);
        if gradient.as_ref().is_none_or(|(kept, _)| *kept != amplitude.to_bits()) {
            let mut plane = gradient.take().map_or_else(|| vec![0.0; npixels], |(_, plane)| plane);
            let plane_sync = parbuf::SyncBuf::from_mut(&mut plane);
            lx_par::par_index(npixels, 1_024, |k| {
                let row = crt::gmin_i(height - 2, crt::gmax_i(1, (k / wu) as i32));
                let col = crt::gmin_i(width - 2, crt::gmax_i(1, (k % wu) as i32));
                let g = ucs::scharr(saturation, (row as usize) * wu + col as usize, width);
                // SAFETY: each pixel writes its own gradient.
                unsafe { *plane_sync.at(k) = amplitude * crt::sqrf(crt::gmax(0.0, g - 0.02)) };
            });
            gauss::mean_blur(&mut plane, scratch, width, height, 1, crt::gmax(0.5, roi_scale));
            *gradient = Some((amplitude.to_bits(), plane));
        }
        let (_, gradient) = gradient.as_ref().expect("made above");
        let corr_shift = 0.01 * data.max_brightness * crt::gmin(5.0, data.param_size.sqrt());
        filter::guide_finish(guide, &mut corrections, saturation, &mut b_corrections, gradient, width, height,
            data.param_feathering, data.threshold + corr_shift, data.threshold, &lut::satweights(data.contrast), scratch);
    }
    let white = ucs::y_to_l(data.white_level);
    let output_m = ucs::mat_mul(&profile.matrix_out, &CAT_D65_TO_D50);
    lx_par::par_bands_mut(&mut output[..4 * npixels], 4, 1_024, |start, band| {
        let pixels = band.len() / 4;
        band.copy_from_slice(&hsb[4 * start..][..4 * pixels]);
        for (pixel, source) in band.chunks_exact_mut(4).zip(input[4 * start..].chunks_exact(4)) {
            pixel[3] = source[3];
        }
        leave(band, &corrections[2 * start..][..2 * pixels], &b_corrections[start..][..pixels], &data.gamut_lut, white,
            &output_m, lx_vmath::available());
    });
    scratch.give(corrections);
    scratch.give(b_corrections);
}

/// Saturation, UV and L* of each pixel.
fn enter(input: &[f32], matrix: &[[f32; 4]; 4], saturation: &mut [f32], uv: &mut [f32], l: &mut [f32]) {
    let npixels = saturation.len();
    let sat_sync = parbuf::SyncBuf::from_mut(saturation);
    let uv_sync = parbuf::SyncBuf::from_mut(uv);
    let l_sync = parbuf::SyncBuf::from_mut(l);
    // Blocks and not single pixels, so that a block can run eight at a time.
    const BLOCK: usize = 512;
    lx_par::par_index(npixels.div_ceil(BLOCK), 2, |block| {
        let start = block * BLOCK;
        let len = BLOCK.min(npixels - start);
        // SAFETY: each block of pixels is written by one worker.
        let (saturation, uv, l) = unsafe {
            (
                std::slice::from_raw_parts_mut(sat_sync.ptr().add(start), len),
                std::slice::from_raw_parts_mut(uv_sync.ptr().add(2 * start), 2 * len),
                std::slice::from_raw_parts_mut(l_sync.ptr().add(start), len),
            )
        };
        enter_block(&input[4 * start..][..4 * len], matrix, saturation, uv, l, lx_vmath::available());
    });
}

fn enter_block(input: &[f32], matrix: &[[f32; 4]; 4], saturation: &mut [f32], uv: &mut [f32], l: &mut [f32], vectors: bool) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: `vectors` is only set where they are available.
    let done = if vectors { unsafe { wide::enter(input, matrix, saturation, uv, l) } } else { 0 };
    #[cfg(not(target_arch = "x86_64"))]
    let done = { let _ = vectors; 0 };
    for k in done..saturation.len() {
        let pix = [input[k * 4], input[k * 4 + 1], input[k * 4 + 2]];
        let xyz = ucs::dot_matrix(pix, matrix);
        let xyy = ucs::xyz_to_xyy(xyz);
        let uv_k = ucs::xyy_to_uv(xyy);
        saturation[k] = ucs::saturation_of(&pix);
        uv[2 * k] = uv_k[0];
        uv[2 * k + 1] = uv_k[1];
        l[k] = ucs::y_to_l(xyy[2]);
    }
}

/// Apply the corrections to HSB pixels, map them into the gamut and return RGB.
fn leave(
    band: &mut [f32], corrections: &[f32], b_corrections: &[f32], gamut: &[f32; LUT_ELEM], white: f32,
    matrix: &[[f32; 4]; 4], vectors: bool,
) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: `vectors` is only set where they are available.
    let done = if vectors { unsafe { wide::leave(band, corrections, b_corrections, gamut, white, matrix) } } else { 0 };
    #[cfg(not(target_arch = "x86_64"))]
    let done = { let _ = vectors; 0 };
    for (k, pixel) in band.chunks_exact_mut(4).enumerate().skip(done) {
        let mut hsb = [pixel[0], pixel[1], pixel[2]];
        hsb[0] += corrections[2 * k];
        let sat = hsb[1] * (1.0 + 2.0 * (corrections[2 * k + 1] - 1.0));
        let bri = hsb[2] * (1.0 + 8.0 * b_corrections[k]);
        hsb[1] = if 0.0 > sat { 0.0 } else { sat };
        hsb[2] = if 0.0 > bri { 0.0 } else { bri };
        ucs::gamut_map(&mut hsb, gamut, white);
        let xyz = ucs::hsb_to_xyz(hsb, white);
        let rgb = ucs::dot_matrix(xyz, matrix);
        pixel[0] = rgb[0];
        pixel[1] = rgb[1];
        pixel[2] = rgb[2];
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;
    use lx_vmath::testing::{assert_same, Random};

    #[test]
    fn eight_pixels_match_single_pixels() {
        if !lx_vmath::available() { return; }
        const N: usize = 400_003;
        let mut random = Random::new(45);
        let profile = Some(&WORK_REC2020);
        let input_m = ucs::mat_mul(&CAT_D50_TO_D65, &WORK_REC2020.matrix_in);
        let output_m = ucs::mat_mul(&WORK_REC2020.matrix_out, &CAT_D65_TO_D50);
        let params = Params {
            threshold: 0.1, smoothing_hue: 1.0, contrast: 0.0, white_level: 1.0, chroma_size: 1.5, param_size: 1.0,
            use_filter: 1, saturation: [1.0; NODES], hue: [0.0; NODES], brightness: [1.0; NODES], hue_shift: 0.0,
        };
        let data = commit_single_thread_reference(&params, profile);
        let white = ucs::y_to_l(data.white_level);

        let input = random.pixels(N);
        let run = |vectors| {
            let (mut saturation, mut uv, mut l) = (vec![0.0; N], vec![0.0; 2 * N], vec![0.0; N]);
            enter_block(&input, &input_m, &mut saturation, &mut uv, &mut l, vectors);
            (0..N).flat_map(|k| [saturation[k], uv[2 * k], uv[2 * k + 1], l[k]]).collect::<Vec<_>>()
        };
        let (one, eight) = (run(false), run(true));
        assert_same(&input, &eight, &one, "enter");

        // HSB pixels of the photo kind, and the arbitrary ones as they are.
        let mut hsb = random.pixels(N);
        for (k, pixel) in hsb.chunks_exact_mut(4).enumerate() {
            if k % 3 > 0 {
                let l = one[4 * k + 3];
                let ([h, s, b], _) = ucs::luv_to_hsb(l, white, [one[4 * k + 1], one[4 * k + 2]], true);
                pixel[..3].copy_from_slice(&[h, s, b]);
            }
        }
        let other = random.pixels(N);
        let corrections: Vec<f32> = other.chunks_exact(4).enumerate().flat_map(|(k, p)| {
            if k % 5 == 0 { [p[0], p[1]] } else { [(p[0] - 0.5) * 0.4, 0.5 + p[1]] }
        }).collect();
        let brightness: Vec<f32> = other.chunks_exact(4).enumerate()
            .map(|(k, p)| if k % 5 == 0 { p[2] } else { (p[2] - 0.5) * 0.2 }).collect();
        let (mut one, mut eight) = (hsb.clone(), hsb.clone());
        leave(&mut one, &corrections, &brightness, &data.gamut_lut, white, &output_m, false);
        leave(&mut eight, &corrections, &brightness, &data.gamut_lut, white, &output_m, true);
        assert_same(&hsb, &eight, &one, "leave");
    }
    #[test]
    fn saturated_band_endpoints_match_scalar_kernels() {
        if !lx_vmath::available() { return; }
        let input_m = ucs::mat_mul(&CAT_D50_TO_D65, &WORK_REC2020.matrix_in);
        let output_m = ucs::mat_mul(&WORK_REC2020.matrix_out, &CAT_D65_TO_D50);
        let input = [
            [0., 0., 0., 1.], [4., 4., 4., 1.], [1., 0., 0., 1.],
            [0., 1., 0., 1.], [0., 0., 1., 1.], [1., 1., 0., 1.],
            [0., 1., 1., 1.], [1., 0., 1., 1.], [1., 0.25, 0., 1.],
        ];
        let enter_pixels = |vectors| {
            let (mut sat, mut uv, mut l) = ([0.; 9], [0.; 18], [0.; 9]);
            enter_block(input.as_flattened(), &input_m, &mut sat, &mut uv, &mut l, vectors);
            (sat.map(f32::to_bits), uv.map(f32::to_bits), l.map(f32::to_bits))
        };
        let scalar = enter_pixels(false);
        assert_eq!(scalar, enter_pixels(true));
        let (_, uv, l) = scalar;
        let uv = uv.map(f32::from_bits);
        for band in 0..NODES {
            for channel in 0..3 {
                for sign in [-1., 1.] {
                    let mut p = Params {
                        threshold: 0.1, smoothing_hue: 1., contrast: 0., white_level: 1.,
                        chroma_size: 1.5, param_size: 1., use_filter: 1, saturation: [1.; NODES],
                        hue: [0.; NODES], brightness: [1.; NODES], hue_shift: 0.,
                    };
                    match channel {
                        0 => p.hue[band] = sign * 45.,
                        1 => p.saturation[band] += sign,
                        _ => p.brightness[band] += sign,
                    }
                    let data = commit_single_thread_reference(&p, Some(&WORK_REC2020));
                    let white = ucs::y_to_l(data.white_level);
                    let mut hsb = input;
                    let (mut corr, mut bright) = ([0.; 18], [0.; 9]);
                    for (i, pixel) in hsb.iter_mut().enumerate() {
                        let (value, _) = ucs::luv_to_hsb(f32::from_bits(l[i]), white, [uv[2*i], uv[2*i+1]], true);
                        pixel[..3].copy_from_slice(&value);
                        corr[2*i] = ucs::lookup(&data.lut_hue, value[0]);
                        corr[2*i+1] = ucs::lookup(&data.lut_saturation, value[0]);
                        bright[i] = value[1] * (ucs::lookup(&data.lut_brightness, value[0]) - 1.);
                    }
                    let finish = |vectors| {
                        let mut out = hsb;
                        leave(out.as_flattened_mut(), &corr, &bright, &data.gamut_lut, white, &output_m, vectors);
                        out.map(|pixel| pixel.map(f32::to_bits))
                    };
                    assert_eq!(finish(false), finish(true), "band {band}, channel {channel}, sign {sign}");
                }
            }
        }
    }
}


