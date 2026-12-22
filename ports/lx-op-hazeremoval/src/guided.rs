const TILE: usize = 512;

/// Separable box mean with the s4 build's lowered f32 arithmetic.
/// GCC eliminates Kahan compensation here. The four-channel horizontal path
/// pairs the initial samples and groups the entering and leaving samples.
/// The vertical scalar tail also groups the sliding delta and divides at
/// the edges. Packed vertical lanes and nine-channel horizontal lanes use
/// separate subtraction and addition, and multiply by the reciprocal.
fn mean<const N: usize>(
    data: Vec<[f32; N]>,
    width: usize,
    height: usize,
    radius: usize,
) -> Vec<[f32; N]> {
    fn pass<const N: usize>(
        input: &[[f32; N]],
        width: usize,
        height: usize,
        radius: usize,
        vertical: bool,
    ) -> Vec<[f32; N]> {
        let mut output = vec![[0.0; N]; input.len()];
        let prefix = radius.min(width);
        let paired_prefix = if !vertical && N == 4 {
            prefix.saturating_sub(1) / 2 * 2
        } else {
            0
        };
        let scalar_start = height * N & !3;
        lx_par::par_bands_mut(&mut output, width, 16, |start, rows| {
            for (y, dst) in rows.chunks_exact_mut(width).enumerate() {
                let column = start + y;
                let row = &input[column * width..][..width];
                let mut sum = [0.0; N];
                for pair in row[..paired_prefix].chunks_exact(2) {
                    for c in 0..N {
                        sum[c] += pair[0][c] + pair[1][c];
                    }
                }
                for pixel in &row[paired_prefix..prefix] {
                    for c in 0..N {
                        sum[c] += pixel[c];
                    }
                }
                for (x, target) in dst.iter_mut().enumerate() {
                    let left = x.checked_sub(radius + 1);
                    let right = (x + radius < width).then_some(x + radius);
                    let count = ((x + radius + 1).min(width) - x.saturating_sub(radius)) as f32;
                    let inverse = 1.0 / count;
                    for c in 0..N {
                        let scalar = vertical && column * N + c >= scalar_start;
                        let paired = (!vertical && N == 4) || scalar;
                        match (left, right) {
                            (Some(l), Some(r)) if paired => sum[c] += row[r][c] - row[l][c],
                            (Some(l), Some(r)) => {
                                sum[c] -= row[l][c];
                                sum[c] += row[r][c];
                            }
                            (Some(l), None) => sum[c] -= row[l][c],
                            (None, Some(r)) => sum[c] += row[r][c],
                            (None, None) => {}
                        }
                        target[c] = if scalar && (left.is_none() || right.is_none()) {
                            sum[c] / count
                        } else {
                            sum[c] * inverse
                        };
                    }
                }
            }
        });
        let mut transposed = vec![[0.0; N]; input.len()];
        lx_par::par_bands_mut(&mut transposed, height, 16, |start, rows| {
            for (x, row) in rows.chunks_exact_mut(height).enumerate() {
                for (y, pixel) in row.iter_mut().enumerate() {
                    *pixel = output[y * width + start + x];
                }
            }
        });
        transposed
    }

    let horizontal = pass(&data, width, height, radius, false);
    drop(data);
    pass(&horizontal, height, width, radius, true)
}

fn coefficients([p, r, g, b]: [f32; 4], products: [f32; 9]) -> [f32; 4] {
    let sqrt_eps = 0.025_f32.sqrt();
    let eps = sqrt_eps * sqrt_eps;
    // s4 guided_filter.c's optimized object adds the regularizer first,
    // shares a reciprocal across the solves and groups the green/blue terms.
    let rr = (products[3] + eps) - r * r;
    let rg = products[4] - r * g;
    let rb = products[5] - r * b;
    let gg = (products[6] + eps) - g * g;
    let gb = products[7] - g * b;
    let bb = (products[8] + eps) - b * b;
    let minor_r = gg * bb - gb * gb;
    let minor_g = rb * gb - rg * bb;
    let minor_b = rg * gb - rb * gg;
    let det = rr * minor_r + rg * minor_g + rb * minor_b;
    if det.abs() <= 4.0 * f32::EPSILON || det.is_nan() {
        return [0.0, 0.0, 0.0, p];
    }
    let cr = products[0] - r * p;
    let cg = products[1] - g * p;
    let cb = products[2] - b * p;
    let dr = cr * minor_r + (rg * (cb * gb - cg * bb) + rb * (cg * gb - cb * gg));
    let dg = rb * (rg * cb - rb * cg) + (rr * (cg * bb - cb * gb) + cr * minor_g);
    let db = (rr * (gg * cb - gb * cg) + rg * (rb * cg - rg * cb)) + cr * minor_b;
    let inverse = 1.0 / det;
    let ar = dr * inverse;
    let ag = dg * inverse;
    let ab = db * inverse;
    [ar, ag, ab, (p - ar * r) - (ag * g + ab * b)]
}

pub(super) fn filter(
    guide: &[f32],
    input: &[f32],
    width: usize,
    height: usize,
    radius: usize,
) -> Vec<f32> {
    let overlap = (3 * radius).div_ceil(16) * 16;
    let mut output = vec![0.0; input.len()];
    for y in (0..height).step_by(TILE) {
        let top = y.saturating_sub(overlap);
        let bottom = (y + TILE + overlap).min(height);
        for x in (0..width).step_by(TILE) {
            let left = x.saturating_sub(overlap);
            let right = (x + TILE + overlap).min(width);
            let w = right - left;
            let h = bottom - top;
            let mut means = Vec::with_capacity(w * h);
            let mut products = Vec::with_capacity(w * h);
            for ty in top..bottom {
                for tx in left..right {
                    let i = ty * width + tx;
                    let p = input[i];
                    let r = guide[4 * i];
                    let g = guide[4 * i + 1];
                    let b = guide[4 * i + 2];
                    means.push([p, r, g, b]);
                    products.push([
                        r * p,
                        g * p,
                        b * p,
                        r * r,
                        r * g,
                        r * b,
                        g * g,
                        g * b,
                        b * b,
                    ]);
                }
            }
            let mut means = mean(means, w, h, radius);
            let products = mean(products, w, h, radius);
            lx_par::par_bands_mut(&mut means, 1, 1024, |start, values| {
                for (j, value) in values.iter_mut().enumerate() {
                    *value = coefficients(*value, products[start + j]);
                }
            });
            let fit = mean(means, w, h, radius);
            let target_right = (x + TILE).min(width);
            let vector_end = target_right - (target_right - x) % 2;
            for ty in y..(y + TILE).min(height) {
                for tx in x..target_right {
                    let i = ty * width + tx;
                    let [ar, ag, ab, intercept] = fit[(ty - top) * w + tx - left];
                    let r = ar * guide[4 * i];
                    let g = ag * guide[4 * i + 1];
                    let b = ab * guide[4 * i + 2];
                    // The shipped packed loop adds green and blue first.
                    // An odd last column uses the scalar red-green sum.
                    let rgb = if tx < vector_end {
                        r + (g + b)
                    } else {
                        (r + g) + b
                    };
                    output[i] = (rgb + intercept).clamp(-f32::MAX, f32::MAX);
                }
            }
        }
    }
    output
}
