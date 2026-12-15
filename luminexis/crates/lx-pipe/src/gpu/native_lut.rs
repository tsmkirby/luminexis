//! Serial native-Rust adjustment LUTs for colorequal.
//!
//! The port's `commit_params` calls the compiled-C `lx_colorequal_luts` (OpenMP
//! inlined into one translation unit). ADR-002 keeps that binary test-only.
//! This is the same radial-basis solve transcribed as a serial loop: Cholesky
//! of A'A, then the cosine kernel. The OpenMP outlining is what moves the
//! tables by about a ulp; the pixel twin uploads these tables.

const NODES: usize = 8;
const LUT_ELEM: usize = 512;
const M_PI_F: f32 = 3.14159265358979323846;
const ANGLE_SHIFT: f32 = 20.0;

#[link(name = "ucrt")]
unsafe extern "C" {
    fn expf(x: f32) -> f32;
    fn cosf(x: f32) -> f32;
    fn sqrtf(x: f32) -> f32;
    fn ceilf(x: f32) -> f32;
    fn fmaxf(x: f32, y: f32) -> f32;
}

fn expf_r(x: f32) -> f32 { unsafe { expf(x) } }

#[link(name = "ucrt")]
unsafe extern "C" {
    fn powf(x: f32, y: f32) -> f32;
    fn exp2f(x: f32) -> f32;
}

pub fn powf_ucrt(x: f32, y: f32) -> f32 { unsafe { powf(x, y) } }
pub fn exp2f_ucrt(x: f32) -> f32 { unsafe { exp2f(x) } }
fn cosf_r(x: f32) -> f32 { unsafe { cosf(x) } }
fn sqrtf_r(x: f32) -> f32 { unsafe { sqrtf(x) } }
fn ceilf_r(x: f32) -> f32 { unsafe { ceilf(x) } }
fn fmaxf_r(x: f32, y: f32) -> f32 { unsafe { fmaxf(x, y) } }

fn deg2rad(deg: f32) -> f32 { deg * M_PI_F / 180.0 }

fn hue_node(k: usize, hue_shift: f32) -> f32 {
    deg2rad((k as f32) * 360.0 / (NODES as f32) + hue_shift + ANGLE_SHIFT)
}

fn cosine_coeffs(l: f32, c: f32) -> f32 { expf_r(-l * l / c) }

/// Saturation, hue, brightness. Each is 512 samples. Hue is not clipped.
pub fn native_adjustment_luts(
    saturation: [f32; NODES],
    hue_deg: [f32; NODES],
    brightness: [f32; NODES],
    hue_shift: f32,
    smoothing_hue: f32,
) -> [[f32; LUT_ELEM]; 3] {
    let mut hue = hue_deg;
    for v in &mut hue {
        *v = deg2rad(*v);
    }
    let sat = rbf(saturation, M_PI_F, hue_shift, true);
    let hue_lut = rbf(hue, (1.0 / smoothing_hue) * M_PI_F, hue_shift, false);
    let bright = rbf(brightness, M_PI_F, hue_shift, true);
    [sat, hue_lut, bright]
}

fn rbf(mut nodes: [f32; NODES], smoothing: f32, hue_shift: f32, clip: bool) -> [f32; LUT_ELEM] {
    let m = ceilf_r(3.0 * sqrtf_r(smoothing)) as i32;
    let mut a = [0.0f32; NODES * NODES];
    for i in 0..NODES {
        for j in 0..NODES {
            let mut sum = 0.0f32;
            for l in 0..m {
                let lf = l as f32;
                sum += cosine_coeffs(lf, smoothing)
                    * cosf_r(lf * (hue_node(i, hue_shift) - hue_node(j, hue_shift)).abs());
            }
            a[i * NODES + j] = expf_r(sum);
        }
    }
    pseudo_solve(&mut a, &mut nodes);
    let mut lut = [0.0f32; LUT_ELEM];
    for i in 0..LUT_ELEM {
        let hue = deg2rad((i as f32) * 360.0 / (LUT_ELEM as f32)) - M_PI_F;
        let mut acc = 0.0f32;
        for k in 0..NODES {
            let mut result = 0.0f32;
            for l in 0..m {
                let lf = l as f32;
                result += cosine_coeffs(lf, smoothing)
                    * cosf_r(lf * (hue - hue_node(k, hue_shift)).abs());
            }
            acc += nodes[k] * expf_r(result);
        }
        lut[i] = if clip { fmaxf_r(0.0, acc) } else { acc };
    }
    lut
}

/// Least squares `A x = y` via Cholesky of A'A. On failure `y` is left as it was.
fn pseudo_solve(a: &mut [f32], y: &mut [f32; NODES]) {
    let n = NODES;
    let mut a_square = [0.0f32; NODES * NODES];
    let mut y_square = [0.0f32; NODES];
    for i in 0..n {
        for j in 0..=i {
            let mut sum = 0.0f32;
            for k in 0..n {
                sum += a[k * n + i] * a[k * n + j];
            }
            a_square[i * n + j] = sum;
        }
    }
    for i in 0..n {
        let mut sum = 0.0f32;
        for k in 0..n {
            sum += a[k * n + i] * y[k];
        }
        y_square[i] = sum;
    }
    if solve_hermitian(&a_square, &mut y_square) {
        *y = y_square;
    }
}

fn solve_hermitian(a: &[f32], y: &mut [f32; NODES]) -> bool {
    let n = NODES;
    let mut l = [0.0f32; NODES * NODES];
    let mut x = [0.0f32; NODES];
    if !choleski(a, &mut l) {
        return false;
    }
    for i in 0..n {
        let mut sum = y[i];
        for j in 0..i {
            sum -= l[i * n + j] * x[j];
        }
        let diag = l[i * n + i];
        if diag == 0.0 {
            return false;
        }
        x[i] = sum / diag;
    }
    for i in (0..n).rev() {
        let mut sum = x[i];
        let mut j = n;
        while j > i + 1 {
            j -= 1;
            sum -= l[j * n + i] * y[j];
        }
        let diag = l[i * n + i];
        if diag == 0.0 {
            return false;
        }
        y[i] = sum / diag;
    }
    true
}

fn choleski(a: &[f32], l: &mut [f32]) -> bool {
    let n = NODES;
    if a[0] <= 0.0 {
        return false;
    }
    let mut valid = true;
    for i in 0..n {
        for j in 0..=i {
            let mut sum = 0.0f32;
            for k in 0..j {
                sum += l[i * n + k] * l[j * n + k];
            }
            if i == j {
                let temp = a[i * n + i] - sum;
                if temp < 0.0 {
                    valid = false;
                    l[i * n + j] = f32::NAN;
                } else {
                    l[i * n + j] = sqrtf_r(a[i * n + i] - sum);
                }
            } else {
                let temp = l[j * n + j];
                if temp == 0.0 {
                    valid = false;
                    l[i * n + j] = f32::NAN;
                } else {
                    l[i * n + j] = (a[i * n + j] - sum) / temp;
                }
            }
        }
    }
    valid
}

/// Young–van Vliet order-0 coefficients. `expf` is UCRT, matching the port.
pub fn gauss_coeffs(sigma: f32) -> [f32; 8] {
    let alpha = 1.695 / sigma;
    let ema = expf_r(-alpha);
    let ema2 = expf_r(-2.0 * alpha);
    let b1 = -2.0 * ema;
    let b2 = ema2;
    let k = (1.0 - ema) * (1.0 - ema) / (1.0 + (2.0 * alpha * ema) - ema2);
    let a0 = k;
    let a1 = k * (alpha - 1.0) * ema;
    let a2 = k * (alpha + 1.0) * ema;
    let a3 = -k * ema2;
    let coefp = (a0 + a1) / (1.0 + b1 + b2);
    let coefn = (a2 + a3) / (1.0 + b1 + b2);
    [a0, a1, a2, a3, b1, b2, coefp, coefn]
}

/// Logistic saturation weights. The double `exp` is UCRT, then narrowed.
pub fn satweights(contrast: f32) -> Vec<f32> {
    #[link(name = "ucrt")]
    unsafe extern "C" {
        fn exp(x: f64) -> f64;
    }
    const SAT: i32 = 4096;
    let n = (2 * SAT + 1) as usize;
    let mut w = vec![0.0f32; n];
    let factor = -60.0 - 40.0 * (contrast as f64);
    for i in -SAT..=SAT {
        let val = 0.5 / (SAT as f64) * (i as f64);
        w[(i + SAT) as usize] = (1.0 / (1.0 + unsafe { exp(factor * val) })) as f32;
    }
    w
}

#[cfg(test)]
mod pow_probe {
    use super::powf_ucrt;

    fn split(a: f32) -> (f32, f32) {
        let c = 4097.0 * a;
        let hi = c - (c - a);
        (hi, a - hi)
    }

    fn two_prod_dekker(a: f32, b: f32) -> (f32, f32) {
        let p = a * b;
        let (ah, al) = split(a);
        let (bh, bl) = split(b);
        let mut t = -p + ah * bh;
        t += ah * bl;
        t += al * bh;
        (p, t + al * bl)
    }

    fn two_prod_fma(a: f32, b: f32) -> (f32, f32) {
        let p = a * b;
        (p, a.mul_add(b, -p))
    }

    fn two_sum(a: f32, b: f32) -> (f32, f32) {
        let s = a + b;
        let bb = s - a;
        (s, (a - (s - bb)) + (b - bb))
    }

    fn df_add(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
        let (s, e) = two_sum(a.0, b.0);
        two_sum(s, (e + a.1) + b.1)
    }

    fn df_mul_f(a: (f32, f32), b: f32, prod: fn(f32, f32) -> (f32, f32)) -> (f32, f32) {
        let (p, e) = prod(a.0, b);
        two_sum(p, e + a.1 * b)
    }

    fn df_mul(a: (f32, f32), b: (f32, f32), prod: fn(f32, f32) -> (f32, f32)) -> (f32, f32) {
        let (p, e) = prod(a.0, b.0);
        two_sum(p, (e + a.0 * b.1) + a.1 * b.0)
    }

    fn ln_df(x: f32, prod: fn(f32, f32) -> (f32, f32)) -> (f32, f32) {
        let bits = x.to_bits();
        let mut e = ((bits >> 23) as i32) - 127;
        let mut f = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
        if f > std::f32::consts::SQRT_2 {
            f *= 0.5;
            e += 1;
        }
        let s = f - 1.0;
        let sd = (s, 0.0);
        let mut term = sd;
        let mut sum = sd;
        let mut sign = -1.0f32;
        for n in 2..16 {
            term = df_mul(term, sd, prod);
            sum = df_add(sum, df_mul_f(term, sign / (n as f32), prod));
            sign = -sign;
        }
        let ln2 = (f32::from_bits(0x3f31_7218), f32::from_bits(0xb102_e308));
        df_add(df_mul_f(ln2, e as f32, prod), sum)
    }

    fn log2_df(x: f32, prod: fn(f32, f32) -> (f32, f32)) -> (f32, f32) {
        let inv = (f32::from_bits(0x3fb8_aa3b), f32::from_bits(0x32a5_7060));
        df_mul(ln_df(x, prod), inv, prod)
    }

    fn exp_df(a: (f32, f32), prod: fn(f32, f32) -> (f32, f32)) -> f32 {
        let ln2 = f32::from_bits(0x3f31_7218);
        let ln2_lo = f32::from_bits(0xb102_e308);
        let n = (a.0 * (1.0 / ln2)).round();
        let (nh, nl) = prod(n, ln2);
        let r = df_add(df_add(a, (-nh, -nl)), (-n * ln2_lo, 0.0));
        let mut term = r;
        let mut sum = df_add((1.0, 0.0), r);
        for k in 2..12 {
            term = df_mul(term, r, prod);
            term = df_mul_f(term, 1.0 / (k as f32), prod);
            sum = df_add(sum, term);
        }
        let ni = n as i32;
        if ni >= 128 { return f32::INFINITY; }
        if ni <= -127 { return 0.0; }
        let scale = f32::from_bits(((ni + 127) as u32) << 23);
        sum.0.mul_add(scale, sum.1 * scale)
    }

    fn pow_df(x: f32, y: f32, prod: fn(f32, f32) -> (f32, f32)) -> f32 {
        if !(x > 0.0) { return f32::NAN; }
        let prod_lg = df_mul_f(log2_df(x, prod), y, prod);
        let ln2 = (f32::from_bits(0x3f31_7218), f32::from_bits(0xb102_e308));
        exp_df(df_mul(prod_lg, ln2, prod), prod)
    }

    #[test]
    fn dekker_and_fma_pow_match_ucrt_at_gamma_min() {
        let mut worst_fma = 0.0f32;
        let mut worst_dk = 0.0f32;
        let mut x = 1.0e-4f32;
        while x < 4.0 {
            let truth = powf_ucrt(x, 0.01);
            worst_fma = worst_fma.max((pow_df(x, 0.01, two_prod_fma) - truth).abs());
            worst_dk = worst_dk.max((pow_df(x, 0.01, two_prod_dekker) - truth).abs());
            x *= 1.002;
        }
        eprintln!("pow 0.01 fma {worst_fma:.3e} dekker {worst_dk:.3e}");
        assert!(worst_fma < 1.0e-6, "fma {worst_fma}");
        assert!(worst_dk < 1.0e-6, "dekker {worst_dk}");
    }

    #[test]
    fn exact_sigmoid_cancellation_pow() {
        let tx = f32::from_bits(0x3f1b_26ca);
        let scale = f32::from_bits(0xbf00_83ae);
        let u = 3.0f32 * (0.0 - tx) / scale;
        let z = powf_ucrt(u, 1.5);
        let base = 1.0 + z;
        let exp = -(1.0f32 / 1.5);
        let ucrt = powf_ucrt(base, exp);
        let fma = pow_df(base, exp, two_prod_fma);
        let dk = pow_df(base, exp, two_prod_dekker);
        eprintln!("base {base:.9e} ({:08x}) exp {exp:.9e} ({:08x})", base.to_bits(), exp.to_bits());
        eprintln!("ucrt {:08x} fma {:08x} dekker {:08x}", ucrt.to_bits(), fma.to_bits(), dk.to_bits());
        assert_eq!(fma.to_bits(), ucrt.to_bits());
        assert_eq!(dk.to_bits(), ucrt.to_bits());
    }

    fn split_bits(a: f32) -> (f32, f32) {
        let bits = a.to_bits();
        let exp = (bits >> 23) & 0xff;
        let sign = bits & 0x8000_0000;
        if exp == 0 || exp == 255 {
            return (a, 0.0);
        }
        let sig = (bits & 0x007f_ffff) | 0x0080_0000;
        let hi_sig = sig & 0x00ff_f000;
        let lo_sig = sig & 0x0000_0fff;
        let hi = f32::from_bits(sign | (exp << 23) | (hi_sig & 0x007f_ffff));
        if lo_sig == 0 {
            return (hi, 0.0);
        }
        let highest = 31 - lo_sig.leading_zeros();
        let new_exp = exp as i32 - (23 - highest as i32);
        if new_exp <= 0 {
            let mshift = exp as i32 - 1;
            let m = if mshift >= 0 { lo_sig << mshift } else { lo_sig >> (-mshift) };
            return (hi, f32::from_bits(sign | (m & 0x007f_ffff)));
        }
        let mant = (lo_sig << (23 - highest)) & 0x007f_ffff;
        (hi, f32::from_bits(sign | ((new_exp as u32) << 23) | mant))
    }

    fn two_prod_bits(a: f32, b: f32) -> (f32, f32) {
        let p = a * b;
        let (ah, al) = split_bits(a);
        let (bh, bl) = split_bits(b);
        let mut t = -p + ah * bh;
        t += ah * bl;
        t += al * bh;
        (p, t + al * bl)
    }

    #[test]
    fn bit_split_matches_fma_error() {
        let mut worst = 0.0f32;
        let mut n = 0u32;
        let mut x = -20.0f32;
        while x < 20.0 {
            let mut y = -8.0f32;
            while y < 8.0 {
                let (p, e) = two_prod_bits(x, y);
                let ef = x.mul_add(y, -p);
                worst = worst.max((e - ef).abs());
                if e.to_bits() != ef.to_bits() { n += 1; }
                y += 0.17;
            }
            x += 0.13;
        }
        eprintln!("bit-split error mismatches {n} worst {worst:.3e}");
        assert_eq!(n, 0);
    }

    #[test]
    fn dump_dekker_log_of_1em4() {
        #[link(name = "ucrt")]
        unsafe extern "C" { fn log2f(x: f32) -> f32; }
        let x = 1.0e-4f32;
        eprintln!("ucrt log2f {:08x}", unsafe { log2f(x) }.to_bits());
        let mut miss = 0u32;
        let mut y = 1.0e-20f32;
        while y < 16.0 {
            if log2_df(y, two_prod_dekker).0.to_bits() != unsafe { log2f(y) }.to_bits() {
                miss += 1;
            }
            y *= 1.01;
        }
        eprintln!("log2 high mismatches vs log2f: {miss}");
        #[link(name = "ucrt")]
        unsafe extern "C" { fn remainderf(x: f32, y: f32) -> f32; }
        let mut rmiss = 0u32;
        let mut z = -3.0f32;
        while z < 3.0 {
            let hand = {
                let f = z.floor();
                let frac = z - f;
                let r = if frac > 0.5 { f + 1.0 } else if frac < 0.5 { f } else if (f as i32) & 1 == 0 { f } else { f + 1.0 };
                z - r
            };
            let uc = unsafe { remainderf(z, 1.0) };
            if hand.to_bits() != uc.to_bits() { rmiss += 1; }
            z += 0.001;
        }
        eprintln!("remainder mismatches {rmiss}");
        let ln = ln_df(x, two_prod_dekker);
        let lg = log2_df(x, two_prod_dekker);
        let p = pow_df(x, 0.01, two_prod_dekker);
        eprintln!(
            "cpu ln {:08x} {:08x} log2 {:08x} {:08x} pow {:08x} ucrt {:08x}",
            ln.0.to_bits(), ln.1.to_bits(), lg.0.to_bits(), lg.1.to_bits(), p.to_bits(), powf_ucrt(x, 0.01).to_bits()
        );
    }
}
