//! CPU transcription of darktable 5.6.2 X-Trans demosaicing.
//! Matches the shipped object on the gated synthetic and X-T5 crop fixtures.
mod dual;
mod fdc;
mod fdc_tables;
mod markesteijn;
mod passthrough;
mod vng;
pub use dual::{blend_bayer_dual, dual_gaussian_coefficients, markesteijn_3pass_dual, DualOptions};
pub use dual::smooth_detail_mask;
pub use fdc::{fdc_hybrid, fdc_pure, prepare_fdc_tiles, PreparedFdcTile};
pub use fdc_tables::{KERNELS as FDC_KERNELS, MODULATION as FDC_MODULATION};
pub use markesteijn::{markesteijn_1pass, markesteijn_3pass};
pub use passthrough::{mask_preview_box3, monochrome, photosite_color};
pub use vng::{vng, vng_bayer, vng_four_color_bayer};

pub type XTrans = [[u8; 6]; 6];
pub const TILESIZE: i32 = 122;
pub const BORDER: i32 = 12;

/// Full-resolution X-Trans demosaic methods. FDC's ISO crossover is chosen by
/// the caller, since hybrid and pure use the same darktable method ID (1028).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DemosaicMode {
    Vng,
    Markesteijn1Pass,
    Markesteijn3Pass,
    Monochrome,
    FdcHybrid,
    FdcPure,
    PhotositeColor,
    MaskPreviewBox3,
    Markesteijn3PassDual(DualOptions),
}

impl DemosaicMode {
    /// All modes, with the default threshold for dual demosaic.
    pub const ALL: [Self; 9] = [
        Self::Vng,
        Self::Markesteijn1Pass,
        Self::Markesteijn3Pass,
        Self::Monochrome,
        Self::FdcHybrid,
        Self::FdcPure,
        Self::PhotositeColor,
        Self::MaskPreviewBox3,
        Self::Markesteijn3PassDual(DualOptions::DEFAULT),
    ];
}

/// Demosaic a contiguous single-channel mosaic into an interleaved camera RGB
/// buffer with four lanes per pixel. Phase the CFA to the mosaic's origin.
/// The interpolation modes require width and height of at least 24 pixels.
/// Start with lane 3 set to zero. Dual mask display replaces it with the mask.
pub fn demosaic(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    pattern: &XTrans,
    mode: DemosaicMode,
) {
    match mode {
        DemosaicMode::Vng => vng(out, input, width, height, pattern),
        DemosaicMode::Markesteijn1Pass => markesteijn_1pass(out, input, width, height, pattern),
        DemosaicMode::Markesteijn3Pass => markesteijn_3pass(out, input, width, height, pattern),
        DemosaicMode::Monochrome => monochrome(out, input, width, height, pattern),
        DemosaicMode::FdcHybrid => fdc_hybrid(out, input, width, height, pattern),
        DemosaicMode::FdcPure => fdc_pure(out, input, width, height, pattern),
        DemosaicMode::PhotositeColor => photosite_color(out, input, width, height, pattern),
        DemosaicMode::MaskPreviewBox3 => mask_preview_box3(out, input, width, height, pattern),
        DemosaicMode::Markesteijn3PassDual(options) => {
            markesteijn_3pass_dual(out, input, width, height, pattern, options)
        }
    }
}

fn fc(pattern: &XTrans, row: i32, col: i32) -> usize {
    pattern[row.rem_euclid(6) as usize][col.rem_euclid(6) as usize] as usize
}
