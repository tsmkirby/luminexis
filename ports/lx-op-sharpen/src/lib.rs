//! Faithful CPU port of darktable 5.6.2 sharpen.
//!
//! Each output row reads only the input and writes only that row. `lx_par`
//! hands each worker a band of rows and private scratch lines. The vertical
//! sum and `red4` stay in their original order inside the row; that reduction
//! is per pixel, not across rows. `LX_THREADS=1` is one band, one scratch.

pub use lx_par::threads as kernel_threads;
pub mod capture;
#[cfg(all(windows, target_arch = "x86_64"))]
mod avx2;

pub const MAXR: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params { pub radius: f32, pub amount: f32, pub threshold: f32 }
impl Default for Params {
    fn default() -> Self { Self { radius: 2.0, amount: 0.5, threshold: 0.5 } }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Data { radius: f32, amount: f32, threshold: f32 }

impl Data {
    /// Committed piece data, matching `dt_iop_sharpen_data_t` (`sharpen.c:55-58`).
    /// `radius` is already `2.5 * params.radius`, which is what `commit_params`
    /// stores. [`commit`] applies that factor; this constructor does not.
    pub fn from_committed(radius: f32, amount: f32, threshold: f32) -> Self {
        Self { radius, amount, threshold }
    }
}

/// Mirrors darktable `commit_params`: radius is enlarged to 2.5 sigma.
pub fn commit(p: &Params) -> Data {
    Data { radius: 2.5f32 * p.radius, amount: p.amount, threshold: p.threshold }
}

/// Process an RGBA-layout Lab image. Interior output alpha is deliberately untouched.
pub fn process(d: &Data, input: &[f32], width: usize, height: usize,
               roi_scale: f32, iscale: f32, out: &mut [f32]) {
    let len = width.saturating_mul(height).saturating_mul(4);
    if input.len() < len || out.len() < len { return; }
    let scaled = (d.radius * roi_scale) / iscale;
    let rad = if scaled.is_nan() || scaled <= 0.0 { 0 } else { (scaled.ceil() as usize).min(MAXR) };
    if rad == 0 || width < 2 * rad + 1 || height < 2 * rad + 1 || width == 0 {
        out[..len].copy_from_slice(&input[..len]);
        return;
    }
    let sigma_radius = (d.radius * roi_scale) / iscale;
    // asm libsharpen.dll process+0x5c0 (22f88294f): cvtss2sd; mulsd x,x; mulsd [1/6.25]; cvtsd2ss
    // => (r*r) in double first, then times the double constant (not (c*r)*r).
    let r64 = sigma_radius as f64;
    let sigma2 = ((r64 * r64) * (1.0f64 / 6.25)) as f32;
    let kernel = gaussian_kernel(rad, sigma2);
    let row_floats = width * 4;

    #[cfg(all(windows, target_arch = "x86_64"))]
    if lx_vmath::available() {
        lx_par::par_bands_mut(&mut out[..len], row_floats, 2, |y0, band|
            avx2::band(d, input, band, y0, width, height, &kernel));
        return;
    }
    lx_par::par_bands_mut(&mut out[..len], row_floats, 2, |y0, band|
        scalar_band(d, input, band, y0, width, height, rad, &kernel));
}

#[allow(clippy::too_many_arguments)]
fn scalar_band(d: &Data, input: &[f32], band: &mut [f32], y0: usize, width: usize, height: usize, rad: usize, kernel: &[f32]) {
    let (wd, end_bulk, row_floats) = (2 * rad + 1, width & !3, width * 4);
    // Two scratch lines per band, reused down the band. Rows do not share them.
    let mut scratch = vec![0.0f32; 2 * width];
    let (temp, line) = scratch.split_at_mut(width);
    for (r, row) in band.chunks_exact_mut(row_floats).enumerate() {
        // Expose fixed loop bounds for the common Fit and 1:1 radii.
        let mut run = |radius, taps| sharpen_row(d, input, row, temp, line, y0 + r,
            width, height, radius, &kernel[..taps], end_bulk);
        match rad {
            1 => run(1, 3),
            2 => run(2, 5),
            3 => run(3, 7),
            _ => run(rad, wd),
        }
    }
}

/// One output row. Vertical products are summed in ascending `k` (the bulk
/// path) or through `red4` (the leftover columns). The horizontal mix is `red4`.
/// Each pass runs along the row on packed values, so it vectorizes across pixels
/// while every pixel keeps its own order of operations.
#[inline(always)]
fn sharpen_row(d: &Data, input: &[f32], row_out: &mut [f32], temp: &mut [f32], line: &mut [f32], y: usize,
               width: usize, height: usize, rad: usize, kernel: &[f32], end_bulk: usize) {
    let source = |y: usize| &input[y * width * 4..][..width * 4];
    let center = source(y);
    if y < rad || y >= height - rad {
        row_out.copy_from_slice(center);
        return;
    }
    let start_row = y - rad;
    let (bulk, rest) = temp.split_at_mut(end_bulk);
    bulk.fill(0.0);
    for (k, &tap) in kernel.iter().enumerate() {
        for (sum, px) in bulk.iter_mut().zip(source(start_row + k).chunks_exact(4)) {
            *sum += tap * px[0];
        }
    }
    for (x, sum) in (end_bulk..width).zip(rest) {
        // Same products `red4` used to see from a freshly collected `Vec`.
        *sum = red4_products(kernel, |k| input[((start_row + k) * width + x) * 4]);
    }

    let edge = rad * 4;
    let inner = edge..(width - rad) * 4;
    let line = &mut line[..width - 2 * rad];
    // Horizontal reduction, asm 22f881b00..22f881b88 (see `red4`).
    for (sum, window) in line.iter_mut().zip(temp.windows(kernel.len())) {
        *sum = red4_products(kernel, |k| window[k]);
    }
    for (value, px) in line.iter_mut().zip(center[inner.clone()].chunks_exact(4)) {
        *value = sharpened(d, px[0], *value);
    }
    row_out[..edge].copy_from_slice(&center[..edge]);
    row_out[inner.end..].copy_from_slice(&center[inner.end..]);
    for ((dst, px), value) in row_out[inner.clone()].chunks_exact_mut(4).zip(center[inner].chunks_exact(4)).zip(line) {
        dst[0] = *value;
        dst[1] = px[1];
        dst[2] = px[2];
    }
}

/// The new lightness of a pixel from its blurred one.
#[inline(always)]
fn sharpened(d: &Data, l: f32, blurred: f32) -> f32 {
    let diff = l - blurred;
    let absdiff = diff.abs();
    let detail = if absdiff > d.threshold {
        1.0f32.copysign(diff) * (absdiff - d.threshold).max(0.0f32)
    } else { 0.0 };
    l + detail * d.amount
}

#[inline(always)]
fn red4_products(kernel: &[f32], value: impl Fn(usize) -> f32) -> f32 {
    let mut prods = [0.0f32; 2 * MAXR + 1];
    for (k, &tap) in kernel.iter().enumerate() { prods[k] = tap * value(k); }
    red4(&prods[..kernel.len()])
}

/// gcc -O3 -ffast-math (SSE2, no FMA) reduction order of `sum += a[k]*b[k]` over `n` terms:
/// if n <= 3 sequential; else 4 lane accumulators (lane l gets terms 4q+l, ascending q),
/// combined as (l0+l2)+(l1+l3) (movhlps/addps, shufps 0x55/addps), then the n%4 tail terms
/// added one by one (addss). Input is the already-multiplied products.
#[inline(always)]
fn red4(p: &[f32]) -> f32 {
    let n = p.len();
    if n <= 3 {
        let mut s = 0.0f32;
        for v in p { s += *v; }
        return s;
    }
    let mut l = [0.0f32; 4];
    for q in 0..n / 4 { for j in 0..4 { l[j] += p[4 * q + j]; } }
    let mut s = (l[0] + l[2]) + (l[1] + l[3]);
    for v in &p[(n / 4) * 4..] { s += *v; }
    s
}

/// asm init_gaussian_kernel (22f881300): v = float(-l*l) * (1/(2*sigma2)) (reciprocal hoisted,
/// fast-math), weight summed in order, then every tap multiplied by (1/weight).
fn gaussian_kernel(rad: usize, sigma2: f32) -> Vec<f32> {
    let inv = 1.0f32 / (2.0f32 * sigma2);
    let mut kernel = vec![0.0f32; 2 * rad + 1];
    let mut weight = 0.0f32;
    for l in -(rad as i32)..=(rad as i32) {
        let k = (((-l * l) as f32) * inv).exp();
        kernel[(l + rad as i32) as usize] = k;
        weight += k;
    }
    let invw = 1.0f32 / weight;
    for k in &mut kernel { *k *= invw; }
    kernel
}

#[cfg(test)]
mod tests {
    use super::*;
    fn image(w: usize, h: usize) -> Vec<f32> {
        (0..w*h).flat_map(|i| [((i*17 % 91) as f32), i as f32, -(i as f32), 0.25]).collect()
    }
    fn run(p: Params, src: &[f32], w: usize, h: usize) -> Vec<f32> {
        let mut out = vec![-7.0; src.len()];
        process(&commit(&p), src, w, h, 1.0, 1.0, &mut out); out
    }
    #[test] fn identity_cases() {
        let src=image(8,8); assert_eq!(run(Params{radius:0.0,..Params::default()},&src,8,8),src);
        let src=image(4,20); assert_eq!(run(Params::default(),&src,4,20),src);
    }
    #[test] fn amount_zero_leaves_l_unchanged() {
        let src=image(17,16); let out=run(Params{amount:0.0,..Params::default()},&src,17,16);
        for i in (0..src.len()).step_by(4) { assert_eq!(out[i],src[i]); }
    }
    #[test] fn high_threshold_suppresses_detail() {
        let mut src=image(15,15); for (i,p) in src.chunks_exact_mut(4).enumerate(){p[0]=(i%2) as f32*100.0;}
        let out=run(Params{threshold:100.0,..Params::default()},&src,15,15);
        for y in 3..12 { for x in 3..12 { let i=(y*15+x)*4; assert_eq!(out[i],src[i]); } }
    }
    #[test] fn strict_gate_boundary_does_not_change() {
        let mut src=image(15,15); for (i,p) in src.chunks_exact_mut(4).enumerate(){p[0]=(i%2) as f32*80.0;}
        let base=Params{threshold:0.0,..Params::default()}; let sharpened=run(base,&src,15,15);
        let i=(7*15+7)*4; let threshold=(sharpened[i]-src[i]).abs()*2.0;
        let out=run(Params{threshold,..Params::default()},&src,15,15);
        assert_eq!(out[i],src[i]);
    }
    #[test] fn non_multiple_of_four_width_and_interior_alpha() {
        let src=image(13,14); let mut out=vec![-9.0;src.len()];
        process(&commit(&Params::default()),&src,13,14,1.0,1.0,&mut out);
        assert_eq!(out[(6*13+6)*4+3],-9.0);
        assert_eq!(out[(6*13+6)*4+1],src[(6*13+6)*4+1]);
    }
    #[test] fn from_committed_matches_commit() {
        let p = Params::default();
        let src = image(16, 16);
        let mut a = vec![0.0; src.len()];
        let mut b = vec![0.0; src.len()];
        process(&commit(&p), &src, 16, 16, 0.5, 1.0, &mut a);
        process(&Data::from_committed(2.5 * p.radius, p.amount, p.threshold), &src, 16, 16, 0.5, 1.0, &mut b);
        assert_eq!(a, b);
    }
    #[test] #[cfg(all(windows, target_arch = "x86_64"))]
    fn vector_and_scalar_bands_have_the_same_bits() {
        assert!(lx_vmath::available());
        for rad in 1..=MAXR {
            for (w, h) in [(2 * rad + 1, 2 * rad + 1), (2 * rad + 8, 30), (61, 40), (64, 33), (131, 29)] {
                let mut src: Vec<f32> = (0..w * h * 4).map(|i| ((i * 7919 % 1009) as f32 - 100.0) * 0.137).collect();
                src[w * 4 * (h / 2) + 4 * (w / 2)] = f32::NAN;
                src[w * 4 * (h / 2) + 8] = -0.0;
                src[w * 4 * (h / 2) + 16] = f32::INFINITY;
                let d = Data { radius: rad as f32, amount: 0.75, threshold: 0.5 };
                let kernel = gaussian_kernel(rad, (rad * rad) as f32 / 6.25);
                // One band, and bands that start in the middle.
                for rows in [h, 7] {
                    let mut plain = vec![-9.0f32; src.len()];
                    let mut fast = plain.clone();
                    for (i, (a, b)) in plain.chunks_mut(rows * w * 4).zip(fast.chunks_mut(rows * w * 4)).enumerate() {
                        scalar_band(&d, &src, a, i * rows, w, h, rad, &kernel);
                        avx2::band(&d, &src, b, i * rows, w, h, &kernel);
                    }
                    for (i, (a, b)) in plain.iter().zip(&fast).enumerate() {
                        assert!(a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan(), "radius {rad} {w}x{h} at {i}: {a} {b}");
                    }
                }
            }
        }
    }
    #[test] fn radius_99_clamps_support() {
        let mut src=image(31,31); src[(15*31+15)*4]=100.0;
        let p=Params{radius:99.0,..Params::default()};
        let out=run(p,&src,31,31); assert_ne!(out[(15*31+15)*4],src[(15*31+15)*4]);
        assert_eq!(MAXR,12);
    }
}
