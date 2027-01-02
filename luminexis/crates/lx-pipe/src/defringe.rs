//! GreyCard defringe on the packed linear Rec.2020 checkpoint.

use lx_blend::{BlendMode, MaskPlane, scene};
use lx_core::ImageF32;
pub use lx_gc_defringe::{
    detect, mean_deviation, Detection, DEFAULT_RADIUS, DefringeOptions, DefringeStats, HueWindow, nearer_window, sample_hue,
};

pub fn process(image: &mut ImageF32, options: &DefringeOptions) -> DefringeStats {
    assert_eq!(image.channels, 4);
    lx_gc_defringe::defringe_packed::<4>(
        &mut image.data,
        image.w as usize,
        image.h as usize,
        options,
    )
}

/// Render one layer against its registered combined mask. Protection restores
/// chroma from the checkpoint preceding global and local fringe removal.
pub fn masked_instance(
    image: &mut ImageF32,
    uncorrected: &ImageF32,
    options: &DefringeOptions,
    amount: f32,
    coverage: MaskPlane<'_>,
) -> Result<(), lx_blend::BlendError> {
    if amount == 0.0 || coverage.weights().iter().all(|&weight| weight == 0.0) {
        return Ok(());
    }
    let mut output = if amount < 0.0 {
        let mut corrected = image.clone();
        let amount = (-amount * 0.01).min(1.0);
        let options = DefringeOptions {
            purple: HueWindow {
                amount,
                ..options.purple
            },
            green: HueWindow {
                amount,
                ..options.green
            },
            ..*options
        };
        process(&mut corrected, &options);
        corrected
    } else {
        let mut protected = image.clone();
        let amount = (amount * 0.01).min(1.0);
        for (out, original) in protected
            .data
            .chunks_exact_mut(4)
            .zip(uncorrected.data.chunks_exact(4))
        {
            for channel in 0..3 {
                out[channel] += amount * (original[channel] - out[channel]);
            }
        }
        protected
    };
    scene::blend(
        &image.data,
        coverage.roi(),
        &mut output.data,
        coverage.roi(),
        coverage,
        scene::Settings {
            mode: BlendMode::NORMAL,
            exposure: 0.0,
            inherit_mask_display: true,
        },
    )?;
    *image = output;
    Ok(())
}
