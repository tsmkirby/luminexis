use crate::Params;
use lx_bilateral_grid::{Grid, Oracle};

pub(crate) fn process(
    input: &[f32],
    output: &mut [f32],
    w: usize,
    h: usize,
    p: &Params,
    scale: f32,
    oracle: Oracle,
) {
    if w == 0 || h == 0 {
        return;
    }
    let grid = Grid::new(
        input,
        w,
        h,
        p.sigma_s / scale,
        p.sigma_r,
        oracle,
    );
    grid.slice(input, output, p.detail, |mut pixel, l| {
        pixel[0] = l;
        pixel
    });
}
