//! Odd widths and a portrait frame.
//!
//! Widths that are not a multiple of 16 store each row at `row_stride` (a
//! multiple of 16). The rotated D750 Fit is 1069×1600, so the stride is 1072
//! and the frame is taller than it is wide. The suffix is exposure, sigmoid
//! and display; the stages between them stay copies until a setter turns the
//! twin on.

use super::layout::row_stride;
use super::{compare_display, compare_linear, encode_rgba8, EncodeLut, GpuPipe};

fn pattern(w: u32, h: u32) -> Vec<f32> {
    let mut rgba = vec![0.0; w as usize * h as usize * 4];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let edge = if x + 1 < w && (x % 29) < 2 {
                0.04
            } else {
                0.15 + (x as f32) / (w as f32) * 0.7
            };
            rgba[i] = edge;
            rgba[i + 1] = edge * 0.35 + if y % 17 == 0 { 0.2 } else { 0.0 };
            rgba[i + 2] = if x > w / 2 { 0.05 } else { edge * 0.8 };
            rgba[i + 3] = 1.0;
        }
    }
    rgba
}

fn suffix(pipe: &mut GpuPipe, w: u32, h: u32) {
    let rgba = pattern(w, h);
    let n = (w * h) as usize;
    pipe.upload_rgba(&rgba, w, h).unwrap();
    let exposure = lx_op_exposure::Data::from_committed(0.0, 0.35, 50.0, -4.0, false);
    let sigmoid = lx_op_sigmoid::commit_params(&lx_op_sigmoid::Params::default());
    pipe.set_exposure(&exposure).unwrap();
    pipe.set_sigmoid(&sigmoid);
    pipe.run().unwrap();

    let mut exposed = vec![0.0; rgba.len()];
    let mut mapped = vec![0.0; rgba.len()];
    lx_op_exposure::process(&exposure, &rgba, n, 4, &mut exposed);
    let gpu_exposed = pipe.read_exposure().unwrap();
    assert!(
        exposed.iter().zip(&gpu_exposed).all(|(a, b)| a.to_bits() == b.to_bits()),
        "{w}x{h} exposure disagreed (stride {})",
        row_stride(w)
    );
    lx_op_sigmoid::process(&sigmoid, &exposed, n, &mut mapped);
    let gpu_mapped = pipe.read_sigmoid().unwrap();
    let stats = compare_linear(&mapped, &gpu_mapped);
    stats.log(&format!("suffix sigmoid {w}x{h}"));
    assert!(stats.max_abs <= 1e-5 && stats.p999 <= 5e-6, "{w}x{h} {stats:?}");
    assert!(stats.de_max_x100 <= 1.0 && stats.de_p999_x100 <= 0.1, "{w}x{h} {stats:?}");

    let lut = EncodeLut::new();
    let mut cpu = vec![0u8; n * 4];
    encode_rgba8(&gpu_mapped, &lut, &mut cpu);
    let display = pipe.read_display().unwrap();
    let disp = compare_display(&cpu, &display);
    disp.log(&format!("suffix display {w}x{h}"));
    assert!(
        disp.max_abs <= 1.0 && disp.p999 == 0.0 && disp.de_max_x100 <= 0.5 && disp.de_p999_x100 <= 0.1,
        "{w}x{h} {disp:?}"
    );
}

#[test]
fn odd_widths_and_rotated_frames_match_the_suffix() {
    let mut pipe = GpuPipe::new().expect("headless wgpu");
    assert_eq!(row_stride(1599), 1600);
    assert_eq!(row_stride(17), 32);
    assert_eq!(row_stride(1069), 1072);
    // Odd landscape, one pixel of padding. Same family as the R6 Fit width.
    suffix(&mut pipe, 1599, 36);
    // Portrait, most of the row is padding.
    suffix(&mut pipe, 17, 64);
    // Rotated D750 Fit: 1069 wide, taller than wide. Height is trimmed from
    // 1600 to 1072 so the test stays a stride-and-orientation check.
    assert!(1072 > 1069);
    suffix(&mut pipe, 1069, 1072);

    // The sharpen twin, engaged, on a portrait frame whose width is not a
    // multiple of 16. Default radius needs at least 11 pixels on each side.
    let (w, h) = (35u32, 80u32);
    assert!(h > w && row_stride(w) != w);
    let rgba = pattern(w, h);
    let params = lx_op_sharpen::Params::default();
    let data = lx_op_sharpen::commit(&params);
    let mut cpu = vec![0.0; rgba.len()];
    lx_op_sharpen::process(&data, &rgba, w as usize, h as usize, 1.0, 1.0, &mut cpu);
    let gpu = pipe.eval_sharpen(&rgba, w, h, &params, 1.0, 1.0).unwrap();
    let stats = compare_linear(&cpu, &gpu);
    stats.log("sharpen odd portrait");
    assert!(stats.max_abs <= 2e-4, "{stats:?}");
}
