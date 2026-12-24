//! Faithful CPU port of darktable 5.6.2 sharpen.
//!
//! Each output row reads only the input and writes only that row. `lx_par`
//! hands each worker a band of rows and a private `temp` line. The vertical
//! sum and `red4` stay in their original order inside the row; that reduction
//! is per pixel, not across rows. `LX_THREADS=1` is one band, one `temp`.

pub use lx_par::threads as kernel_threads;
pub mod capture;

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
    let wd = 2 * rad + 1;
    let end_bulk = width & !3;
    let row_floats = width * 4;

    lx_par::par_bands_mut(&mut out[..len], row_floats, 2, |y0, band| {
        // One scratch line per band, reused down the band. Rows do not share it.
        let mut temp = vec![0.0f32; width];
        for (r, row) in band.chunks_exact_mut(row_floats).enumerate() {
            // Expose fixed loop bounds for the common Fit and 1:1 radii.
            let mut run = |radius, taps| sharpen_row(d, input, row, &mut temp, y0 + r,
                width, height, radius, &kernel, taps, end_bulk);
            match rad {
                1 => run(1, 3),
                2 => run(2, 5),
                3 => run(3, 7),
                _ => run(rad, wd),
            }
        }
    });
}

/// One output row. Vertical products are summed in ascending `k` (the bulk
/// path) or through `red4` (the leftover columns). The horizontal mix is `red4`.
#[inline(always)]
fn sharpen_row(d: &Data, input: &[f32], row_out: &mut [f32], temp: &mut [f32], y: usize,
               width: usize, height: usize, rad: usize, kernel: &[f32], wd: usize, end_bulk: usize) {
    if y < rad || y >= height - rad {
        let start = y * width * 4;
        row_out.copy_from_slice(&input[start..start + width * 4]);
        return;
    }
    let start_row = y - rad;
    for x in 0..end_bulk {
        let mut sum = 0.0f32;
        for k in 0..wd { sum += kernel[k] * input[((start_row + k) * width + x) * 4]; }
        temp[x] = sum;
    }
    for x in end_bulk..width {
        // Same products `red4` used to see from a freshly collected `Vec`.
        let mut prods = [0.0f32; 2 * MAXR + 1];
        for k in 0..wd { prods[k] = kernel[k] * input[((start_row + k) * width + x) * 4]; }
        temp[x] = red4(&prods[..wd]);
    }
    let row = y * width * 4;
    for x in 0..rad {
        let i = x * 4;
        let s = row + i;
        row_out[i..i + 4].copy_from_slice(&input[s..s + 4]);
    }
    for x in rad..width - rad {
        // Horizontal reduction, asm 22f881b00..22f881b88 (see `red4`).
        let mut prods = [0.0f32; 2 * MAXR + 1];
        for k in 0..wd { prods[k] = kernel[k] * temp[x + k - rad]; }
        let sum = red4(&prods[..wd]);
        let i = x * 4;
        let src = row + i;
        let diff = input[src] - sum;
        let absdiff = diff.abs();
        let detail = if absdiff > d.threshold {
            diff.signum() * (absdiff - d.threshold).max(0.0f32)
        } else { 0.0 };
        row_out[i] = input[src] + detail * d.amount;
        row_out[i + 1] = input[src + 1];
        row_out[i + 2] = input[src + 2];
    }
    for x in width - rad..width {
        let i = x * 4;
        let s = row + i;
        row_out[i..i + 4].copy_from_slice(&input[s..s + 4]);
    }
}

/// gcc -O3 -ffast-math (SSE2, no FMA) reduction order of `sum += a[k]*b[k]` over `n` terms:
/// if n <= 3 sequential; else 4 lane accumulators (lane l gets terms 4q+l, ascending q),
/// combined as (l0+l2)+(l1+l3) (movhlps/addps, shufps 0x55/addps), then the n%4 tail terms
/// added one by one (addss). Input is the already-multiplied products.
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
    #[test] fn radius_99_clamps_support() {
        let mut src=image(31,31); src[(15*31+15)*4]=100.0;
        let p=Params{radius:99.0,..Params::default()};
        let out=run(p,&src,31,31); assert_ne!(out[(15*31+15)*4],src[(15*31+15)*4]);
        assert_eq!(MAXR,12);
    }
}
