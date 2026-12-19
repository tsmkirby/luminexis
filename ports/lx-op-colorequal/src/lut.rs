//! Logistic saturation weights (`colorequal.c:448-458` and the lookup).
//! Adjustment LUTs follow the shipped `commit_params` GIMPLE (24224-25650).

use crate::crt;

/// Logistic saturation weights. `exp` is the double libm, then narrowed
/// (`colorequal.c:448-458`). A pure function of `contrast`; the upstream static
/// cache is not reproduced.
pub fn satweights(contrast: f32) -> Vec<f32> {
    let n = (2 * crate::crt::SATSIZE + 1) as usize;
    let mut w = vec![0.0f32; n];
    let factor = (-60.0 - 40.0 * contrast as f64) * (0.5 / crate::crt::SATSIZE as f64);
    let sat = crate::crt::SATSIZE;
    for i in -sat..=sat {
        let val = factor * i as f64;
        w[(i + sat) as usize] = (1.0 / (1.0 + crt::exp_f64(val))) as f32;
    }
    w
}

pub fn satweight(table: &[f32], sat: f32) -> f32 {
    let satsize = crate::crt::SATSIZE as f32;
    let hi = 1.0 - (1.0 / satsize);
    let isat = satsize * (1.0 + crt::gclamp(sat, -1.0, hi));
    let base = crt::floor(isat);
    let i = base as i32;
    let i = i as usize;
    table[i] + (isat - base) * (table[i + 1] - table[i])
}

/// Eight-term dot product from the four-wide normal-equation lowering.
fn dot8(t: [f32; 8]) -> f32 {
    (((t[0] + t[1]) + t[4]) + t[6]) + (((t[2] + t[3]) + t[5]) + t[7])
}

fn reduce4(t: [f32; 4]) -> f32 {
    (t[0] + t[2]) + (t[1] + t[3])
}

/// GIMPLE pseudo_solve: independently vectorized normal equations, followed
/// by the lower-triangular factorization and substitutions.
fn solve(a: &[[f32; 8]; 8], nodes: &mut [f32; 8]) {
    let mut normal = [[0.0; 8]; 8];
    let mut rhs = [0.0; 8];
    for i in 0..8 {
        rhs[i] = dot8(std::array::from_fn(|k| a[k][i] * nodes[k]));
        let wide = (i + 1) / 4 * 4;
        let paired = wide + ((i + 1 - wide) / 2) * 2;
        for j in 0..=i {
            let t: [f32; 8] = std::array::from_fn(|k| a[k][i] * a[k][j]);
            normal[i][j] = if j < wide {
                dot8(t)
            } else if j < paired {
                (t[0] + ((t[3] + t[4]) + t[5])) + (((t[1] + t[2]) + t[6]) + t[7])
            } else {
                reduce4([t[3]+t[7], t[2]+t[6], t[0]+t[5], t[1]+t[4]])
            };
        }
    }
    if normal[0][0] <= 0.0 { return; }
    let mut l = [[0.0f32; 8]; 8];
    for i in 0..8 {
        for j in 0..=i {
            let mut sum = 0.0;
            let mut start = 0;
            if j >= 4 {
                sum = reduce4(std::array::from_fn(|k| l[i][k] * l[j][k]));
                start = 4;
            }
            for k in start..j { sum += l[i][k] * l[j][k]; }
            if i == j {
                let value = normal[i][i] - sum;
                if value < 0.0 { return; }
                l[i][j] = value.sqrt();
            } else {
                if l[j][j] == 0.0 { return; }
                l[i][j] = (normal[i][j] - sum) / l[j][j];
            }
        }
    }
    let mut x = [0.0; 8];
    for i in 0..8 {
        let mut sum = rhs[i];
        let mut start = 0;
        if i >= 4 {
            sum += reduce4(std::array::from_fn(|k| -(l[i][k] * x[k])));
            start = 4;
        }
        for k in start..i { sum -= l[i][k] * x[k]; }
        if l[i][i] == 0.0 { return; }
        x[i] = sum / l[i][i];
    }
    let mut solution = [0.0; 8];
    for i in (0..8).rev() {
        let mut sum = x[i];
        for j in (i+1..8).rev() { sum -= l[j][i] * solution[j]; }
        solution[i] = sum / l[i][i];
    }
    *nodes = solution;
}

/// The fixed-pi interpolation specializes six harmonics in commit_params.
fn fixed_terms(angle: f32) -> [f32; 6] {
    let coeff = [1.0, 0.7273773550987244, 0.27992334961891174,
        0.05699516832828522, 0.006139831617474556, 0.0003499406448099762];
    std::array::from_fn(|k| crt::cos(angle * k as f32) * coeff[k])
}

pub fn interpolate_nodes(mut nodes: [f32; 8], smoothing: Option<f32>, shift: f32) -> [f32; 512] {
    let mut matrix = [[0.0; 8]; 8];
    let (count, recip) = if let Some(smooth) = smoothing {
        ((3.0 * (crt::M_PI_F / smooth).sqrt()).ceil() as usize, smooth * 0.31830987334251404)
    } else { (6, 0.0) };
    let variable_kernel = |angle: f32| {
        let mut sum = 0.0;
        for k in 0..count {
            let k = k as f32;
            sum += crt::exp(-(recip * (k*k))) * crt::cos(k * angle);
        }
        crt::exp(sum)
    };
    for i in 0..8 {
        for j in 0..8 {
            let angle = (i as f32 - j as f32) * 0.7853982448577881;
            matrix[i][j] = if smoothing.is_some() {
                variable_kernel(angle)
            } else {
                let t = fixed_terms(angle);
                if i == 0 && j == 0 { 7.9310526847839355 }
                else if j == 0 { crt::exp((t[5] + t[0]) + ((t[1]+t[2])+(t[3]+t[4]))) }
                else { crt::exp((t[1]+t[0])+((t[2]+t[3])+(t[4]+t[5]))) }
            };
        }
    }
    solve(&matrix, &mut nodes);
    std::array::from_fn(|i| {
        let hue = i as f32 * 0.012271847575902939 - crt::M_PI_F;
        let mut sum = 0.0;
        for k in 0..8 {
            let angle = hue - ((shift + 20.0) + k as f32 * 45.0) * 0.01745329424738884;
            let kernel = if smoothing.is_some() { variable_kernel(angle) } else {
                let t = fixed_terms(angle);
                crt::exp(((t[3]+t[4])+t[5])+((t[1]+t[2])+t[0]))
            };
            sum += nodes[k] * kernel;
        }
        if smoothing.is_some() { sum } else { crt::fmax(sum, 0.0) }
    })
}
