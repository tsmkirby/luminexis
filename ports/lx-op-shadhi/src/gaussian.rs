use super::{clamp, FloatMode};

/// Coefficients for the forward and reverse second-order Gaussian recurrences.
pub struct Coefficients {
    pub a0: f32,
    pub a1: f32,
    pub a2: f32,
    pub a3: f32,
    pub b1: f32,
    pub b2: f32,
    pub coefp: f32,
    pub coefn: f32,
}

pub fn coefficients(sigma: f32, order: i32) -> Coefficients {
    let alpha = 1.695f32 / sigma;
    let e = (-alpha).exp();
    let e2 = (-2.0 * alpha).exp();
    let b1 = -2.0 * e;
    let b2 = e2;
    let (a0, a1, a2, a3) = match order {
        1 => {
            let a = (1.0 - e) * (1.0 - e);
            (a, 0.0, -a, 0.0)
        }
        2 => {
            let k = (1.0 - e2) * 0.5 / (alpha * e);
            let e3 = e * (e * e);
            let three_e = e * 3.0;
            let mut kn = ((e3 + three_e * (1.0 - e)) - 1.0) * -2.0;
            kn /= (e3 + (e + 1.0) * three_e) + 1.0;
            (
                kn,
                -kn * ((1.0 + k * alpha) * e),
                (1.0 - k * alpha) * (e * kn),
                -kn * e2,
            )
        }
        _ => {
            let k = (1.0 - e) * (1.0 - e) / ((2.0 * alpha * e - e2) + 1.0);
            (k, k * ((alpha - 1.0) * e), k * ((alpha + 1.0) * e), -k * e2)
        }
    };
    let coefp = (a0 + a1) / (b1 + (b2 + 1.0));
    let coefn = (a2 + a3) / (b1 + (b2 + 1.0));
    Coefficients {
        a0,
        a1,
        a2,
        a3,
        b1,
        b2,
        coefp,
        coefn,
    }
}

pub(crate) fn blur(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    sigma: f32,
    order: i32,
    unbound: bool,
) {
    let c = coefficients(sigma, order);
    let min = if unbound {
        [-f32::MAX; 4]
    } else {
        [0.0, -128.0, -128.0, 0.0]
    };
    let max = if unbound {
        [f32::MAX; 4]
    } else {
        [100.0, 128.0, 128.0, 1.0]
    };
    // Store vertical results column-major so each worker owns whole lines.
    let mut temp = vec![0.0; input.len()];
    lx_par::par_bands_mut(&mut temp, height * 4, 2, |x0, band| {
        let _float_mode = FloatMode::enter();
        for (x, column) in band.chunks_exact_mut(height * 4).enumerate() {
            line(input, column, (x0 + x) * 4, width * 4, height, &c, min, max);
        }
    });
    lx_par::par_bands_mut(output, width * 4, 2, |y0, band| {
        let _float_mode = FloatMode::enter();
        for (y, row) in band.chunks_exact_mut(width * 4).enumerate() {
            line(&temp, row, (y0 + y) * 4, height * 4, width, &c, min, max);
        }
    });
}

fn line(
    input: &[f32],
    output: &mut [f32],
    start: usize,
    stride: usize,
    count: usize,
    c: &Coefficients,
    min: [f32; 4],
    max: [f32; 4],
) {
    for lane in 0..4 {
        let sample = |i| clamp(input[start + i * stride + lane], min[lane], max[lane]);
        let mut xp = sample(0);
        let mut yp = xp * c.coefp;
        let mut yb = yp;
        for i in 0..count {
            let xc = sample(i);
            let yc = (c.a0 * xc - c.b1 * yp) + (c.a1 * xp - c.b2 * yb);
            output[i * 4 + lane] = yc;
            xp = xc;
            yb = yp;
            yp = yc;
        }
        let mut xn = sample(count - 1);
        let mut xa = xn;
        let mut yn = xn * c.coefn;
        let mut ya = yn;
        for i in (0..count).rev() {
            let xc = sample(i);
            let yc = (c.a3 * xa - c.b2 * ya) + (c.a2 * xn - c.b1 * yn);
            output[i * 4 + lane] += yc;
            xa = xn;
            xn = xc;
            ya = yn;
            yn = yc;
        }
    }
}
