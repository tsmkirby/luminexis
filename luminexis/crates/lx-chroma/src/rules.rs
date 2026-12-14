//! Numerical helpers from the oracle's colour verification.

use crate::colour::{CIE_K, oklab_to_xyz, srgb_encode, xyz_to_linear_srgb_f64};

pub fn lstar_to_y(lightness: f64) -> f64 {
    let l = lightness.clamp(0.0, 100.0);
    if l > 8.0 { ((l + 16.0) / 116.0).powi(3) } else { l / CIE_K }
}

pub fn ev_between(from: f64, to: f64) -> f64 {
    (lstar_to_y(to).max(1e-4) / lstar_to_y(from).max(1e-4)).log2()
}

/// Convert the specified OKLCh colour to the hue of its sRGB HSV representation.
pub fn oklab_hue_to_hsv(hue: f64, lightness: f64, chroma: f64) -> f64 {
    let angle = hue.to_radians();
    let xyz = oklab_to_xyz([lightness, chroma * angle.cos(), chroma * angle.sin()]);
    let [r, g, b] = xyz_to_linear_srgb_f64(xyz).map(|v| f64::from(srgb_encode(v.max(0.0) as f32)));
    let max = r.max(g).max(b);
    let span = max - r.min(g).min(b);
    if span == 0.0 {
        return 0.0;
    }
    let (rc, gc, bc) = ((max - r) / span, (max - g) / span, (max - b) / span);
    let h = if r == max { bc - gc } else if g == max { 2.0 + rc - bc } else { 4.0 + gc - rc };
    (h / 6.0).rem_euclid(1.0) * 360.0
}
