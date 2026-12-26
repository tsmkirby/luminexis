pub(super) const TILE: usize = 512;

// Ring of horizontal means. A row is overwritten only after it has entered
// the ring. This preserves both scan orders without transposing either plane.
#[derive(Default)]
struct Rows {
    ring: Vec<f32>,
    sums: Vec<f32>,
}

fn mean<const N: usize>(
    data: &mut [[f32; N]],
    width: usize,
    height: usize,
    radius: usize,
    work: &mut Rows,
) {
    let stride = width * N;
    let period = 2 * radius + 2;
    if work.ring.len() < period * stride {
        work.ring.resize(period * stride, 0.);
    }
    work.sums.resize(stride, 0.);
    let sums = &mut work.sums;
    sums.fill(0.);
    let scalar = stride & !3;
    let mut next = 0;
    for y in 0..height {
        let end = (y + radius + 1).min(height);
        while next < end {
            let at = next % period * stride;
            let row = &data[next * width..][..width];
            let out = &mut work.ring[at..][..stride];
            let prefix = radius.min(width);
            let pairs = if N == 4 {
                prefix.saturating_sub(1) / 2 * 2
            } else {
                0
            };
            let mut sum = [0.; N];
            for pair in row[..pairs].chunks_exact(2) {
                for c in 0..N {
                    sum[c] += pair[0][c] + pair[1][c];
                }
            }
            for p in &row[pairs..prefix] {
                for c in 0..N {
                    sum[c] += p[c];
                }
            }
            for (x, dst) in out.chunks_exact_mut(N).enumerate() {
                let inv = 1. / ((x + radius + 1).min(width) - x.saturating_sub(radius)) as f32;
                let entering = row.get(x + radius);
                let leaving = x.checked_sub(radius + 1).map(|i| &row[i]);
                for c in 0..N {
                    match (leaving, entering) {
                        (Some(l), Some(r)) if N == 4 => sum[c] += r[c] - l[c],
                        (Some(l), Some(r)) => {
                            sum[c] -= l[c];
                            sum[c] += r[c];
                        }
                        (Some(l), None) => sum[c] -= l[c],
                        (None, Some(r)) => sum[c] += r[c],
                        _ => {}
                    }
                    dst[c] = sum[c] * inv;
                }
            }
            if next < radius {
                for (s, v) in sums.iter_mut().zip(out) {
                    *s += *v;
                }
            }
            next += 1;
        }
        let count = (end - y.saturating_sub(radius)) as f32;
        let inv = 1. / count;
        let dst = data[y * width..][..width].as_flattened_mut();
        let row = |i: usize| &work.ring[i % period * stride..][..stride];
        let left = y.checked_sub(radius + 1).map(row);
        let right = (y + radius < height).then(|| row(y + radius));
        if let (Some(l), Some(r)) = (left, right) {
            let mut i = 0;
            #[cfg(target_arch = "x86_64")]
            if std::arch::is_x86_feature_detected!("avx2") {
                // SAFETY: all four rows have stride floats. The tail stays scalar.
                i = unsafe { slide(sums, l, r, dst, inv) };
            }
            for j in i..scalar {
                sums[j] -= l[j];
                sums[j] += r[j];
                dst[j] = sums[j] * inv;
            }
            for j in scalar..stride {
                sums[j] += r[j] - l[j];
                dst[j] = sums[j] * inv;
            }
        } else {
            if let Some(l) = left {
                for (s, v) in sums.iter_mut().zip(l) {
                    *s -= v;
                }
            }
            if let Some(r) = right {
                for (s, v) in sums.iter_mut().zip(r) {
                    *s += v;
                }
            }
            for j in 0..scalar {
                dst[j] = sums[j] * inv;
            }
            for j in scalar..stride {
                dst[j] = sums[j] / count;
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn slide(sums: &mut [f32], l: &[f32], r: &[f32], dst: &mut [f32], inv: f32) -> usize {
    use lx_vmath::lanes::{f, F};
    use std::arch::x86_64::{_mm256_loadu_ps, _mm256_storeu_ps};
    let n = sums.len() & !7;
    for j in (0..n).step_by(8) {
        let s = F(_mm256_loadu_ps(sums.as_ptr().add(j)));
        let next =
            (s - F(_mm256_loadu_ps(l.as_ptr().add(j)))) + F(_mm256_loadu_ps(r.as_ptr().add(j)));
        _mm256_storeu_ps(sums.as_mut_ptr().add(j), next.0);
        _mm256_storeu_ps(dst.as_mut_ptr().add(j), (next * f(inv)).0);
    }
    n
}

#[cfg(all(test, target_arch = "x86_64"))]
#[test]
fn vertical_lanes_match_scalar() {
    if !std::arch::is_x86_feature_detected!("avx2") {
        return;
    }
    let mut sum = [0., -0., f32::NAN, 1., -1., 1e20, -1e20, 0.001];
    let left = [0., 0., 1., -1., 0.3, 1e20, 3., 0.0005];
    let right = [-0., -0., 1., -0.01, 0., 3., -9., -0.0004];
    let before = sum;
    let inv = 1. / 19.;
    let mut out = [0.; 8];
    // SAFETY: each slice contains one full vector.
    assert_eq!(unsafe { slide(&mut sum, &left, &right, &mut out, inv) }, 8);
    for i in 0..8 {
        let expected = (before[i] - left[i]) + right[i];
        assert_eq!(sum[i].to_bits(), expected.to_bits());
        assert_eq!(out[i].to_bits(), (expected * inv).to_bits());
    }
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

#[derive(Default)]
struct Scratch {
    means: Vec<[f32; 4]>,
    products: Vec<[f32; 9]>,
    rows: Rows,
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
    // Give each tile its own row slices, including the short right and
    // bottom edges. No serial gather and no worker writes an overlap.
    let columns = width.div_ceil(TILE);
    let mut tiles: Vec<Vec<&mut [f32]>> = (0..columns * height.div_ceil(TILE))
        .map(|_| Vec::with_capacity(TILE))
        .collect();
    for (y, row) in output.chunks_exact_mut(width).enumerate() {
        for (x, part) in row.chunks_mut(TILE).enumerate() {
            tiles[y / TILE * columns + x].push(part);
        }
    }
    let pool = std::sync::Mutex::new(Vec::<Scratch>::new());
    lx_par::par_bands_mut(&mut tiles, 1, 1, |start, batch| {
        let mut scratch = pool.lock().unwrap().pop().unwrap_or_default();
        let Scratch {
            means,
            products,
            rows,
        } = &mut scratch;
        for (offset, tile) in batch.iter_mut().enumerate() {
            let x = (start + offset) % columns * TILE;
            let y = (start + offset) / columns * TILE;
            let top = y.saturating_sub(overlap);
            let bottom = (y + TILE + overlap).min(height);
            let left = x.saturating_sub(overlap);
            let right = (x + TILE + overlap).min(width);
            let w = right - left;
            let h = bottom - top;
            means.clear();
            products.clear();
            means.reserve(w * h);
            products.reserve(w * h);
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
            mean(means, w, h, radius, rows);
            mean(products, w, h, radius, rows);
            for (value, &product) in means.iter_mut().zip(products.iter()) {
                *value = coefficients(*value, product);
            }
            mean(means, w, h, radius, rows);
            let target_right = (x + TILE).min(width);
            let vector_end = target_right - (target_right - x) % 2;
            for (dy, row) in tile.iter_mut().enumerate() {
                let ty = y + dy;
                for (dx, dst) in row.iter_mut().enumerate() {
                    let tx = x + dx;
                    let i = ty * width + tx;
                    let [ar, ag, ab, intercept] = means[(ty - top) * w + tx - left];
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
                    *dst = (rgb + intercept).clamp(-f32::MAX, f32::MAX);
                }
            }
        }
        pool.lock().unwrap().push(scratch);
    });
    output
}
