//! L-only wavelet decomposition for the uniform Lab L blend.
use super::{Frame, Params};
pub type LightnessScratch = super::Scratch;

/// Retain the input chroma. The caller still applies the normal Lab blend.
pub fn process_lightness(
    input: &[f32],
    output: &mut [f32],
    params: &Params,
    frame: Frame,
    scratch: &mut LightnessScratch,
) {
    super::fused::filter::<1>(input, output, params, frame, scratch, None);
}

/// Apply a uniform, forward Lab L blend during the final write. Only for
/// callers with no subsequent raster consumer of the blend mask.
pub fn process_uniform_l(
    input: &[f32],
    output: &mut [f32],
    params: &Params,
    frame: Frame,
    scratch: &mut LightnessScratch,
    weight: f32,
) {
    super::fused::filter::<1>(input, output, params, frame, scratch, Some(weight));
}

#[test]
fn matches_four_channels() {
    let mut scratch = LightnessScratch::default();
    for (w, h) in [(67, 53), (1025, 1024), (11, 9)] {
        let frame = Frame {
            width: w,
            height: h,
            full_width: 6032,
            full_height: 4032,
            scale: 1.,
            input_scale: 1.,
        };
        let mut input: Vec<_> = (0..w * h * 4).map(|i| (i % 197) as f32 * 0.4).collect();
        input[4] = -0.;
        input[8] = f32::NAN;
        let mut reference = vec![0.; input.len()];
        let mut actual = reference.clone();
        let mut params = Params::default();
        params.y[0][2] = 0.7;
        super::process(&input, &mut reference, &params, frame);
        process_lightness(&input, &mut actual, &params, frame, &mut scratch);
        for i in (0..input.len()).step_by(4) {
            assert_eq!(
                reference[i].to_bits(),
                actual[i].to_bits(),
                "pixel {}",
                i / 4
            );
        }
    }
}
