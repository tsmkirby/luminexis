//! Logistic saturation weights (`colorequal.c:448-458` and the lookup).
//! The adjustment LUTs themselves are built by `src/gcc/commit_like.c`.

use crate::crt;

/// Logistic saturation weights. `exp` is the double libm, then narrowed
/// (`colorequal.c:448-458`). A pure function of `contrast`; the upstream static
/// cache is not reproduced.
pub fn satweights(contrast: f32) -> Vec<f32> {
    let n = (2 * crate::crt::SATSIZE + 1) as usize;
    let mut w = vec![0.0f32; n];
    let factor = -60.0 - 40.0 * (contrast as f64);
    let sat = crate::crt::SATSIZE;
    for i in -sat..=sat {
        let val = 0.5 / (sat as f64) * (i as f64);
        w[(i + sat) as usize] = (1.0 / (1.0 + crt::exp_f64(factor * val))) as f32;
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
