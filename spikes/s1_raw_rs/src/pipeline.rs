//! S1 CPU RAW pipeline: rawprepare -> WB -> highlights(clip) -> RCD demosaic -> exposure -> colorin -> sigmoid -> colorout.
//! Algorithms ported from darktable 5.6.2 (GPL-3.0-or-later): rcd.c, exposure.c, sigmoid.c, colorin.c (matrix path).
use rayon::prelude::*;

pub const MIDDLE_GREY: f32 = 0.1845;

#[derive(Clone, Copy, Debug)]
pub struct Sig { pub white: f32, pub black: f32, pub paper_exp: f32, pub fog: f32, pub film_pow: f32, pub paper_pow: f32, pub hue_pres: f32 }

fn ll(v: f32, mag: f32, pe: f32, fog: f32, fp: f32, pp: f32) -> f32 {
    let c = v.max(0.0);
    let film = (fog + c).powf(fp);
    let paper = mag * (film / (pe + film)).powf(pp);
    if paper.is_nan() { mag } else { paper }
}

/// darktable sigmoid commit_params (defaults: contrast 1.5, skew 0, white 100, black 0.0152, hue 100%)
pub fn sigmoid_params(contrast: f32, skew: f32, white_pct: f32, black_pct: f32, hue_pct: f32) -> Sig {
    let (rfp, rpp, rmag, rfog) = (contrast, 1.0f32, 1.0f32, 0.0f32);
    let rpe = (rfog + MIDDLE_GREY).powf(rfp) * ((rmag / MIDDLE_GREY) - 1.0);
    let d = 1e-6f32;
    let rslope = (ll(MIDDLE_GREY + d, rmag, rpe, rfog, rfp, rpp) - ll(MIDDLE_GREY - d, rmag, rpe, rfog, rfp, rpp)) / 2.0 / d;
    let paper_pow = 5.0f32.powf(-skew);
    let tfp = 1.0f32;
    let twt = 0.01 * white_pct;
    let twg = (twt / MIDDLE_GREY).powf(1.0 / paper_pow) - 1.0;
    let tpe = MIDDLE_GREY.powf(tfp) * twg;
    let tslope = (ll(MIDDLE_GREY + d, twt, tpe, rfog, tfp, paper_pow) - ll(MIDDLE_GREY - d, twt, tpe, rfog, tfp, paper_pow)) / 2.0 / d;
    let film_pow = rslope / tslope;
    let white = 0.01 * white_pct;
    let black = 0.01 * black_pct;
    let wgr = (white / MIDDLE_GREY).powf(1.0 / paper_pow) - 1.0;
    let wbr = (black / white).powf(-1.0 / paper_pow) - 1.0;
    let fog = MIDDLE_GREY * wgr.powf(1.0 / film_pow) / (wbr.powf(1.0 / film_pow) - wgr.powf(1.0 / film_pow));
    let paper_exp = (fog + MIDDLE_GREY).powf(film_pow) * wgr;
    Sig { white, black, paper_exp, fog, film_pow, paper_pow, hue_pres: (0.01 * hue_pct).clamp(0.0, 1.0) }
}

fn order(p: [f32; 3]) -> (usize, usize, usize) { // (min, mid, max) as in _pixel_channel_order
    if p[0] >= p[1] {
        if p[1] > p[2] { (2, 1, 0) } else if p[2] > p[0] { (1, 0, 2) } else if p[2] > p[1] { (1, 2, 0) } else { (2, 1, 0) }
    } else if p[0] >= p[2] { (2, 0, 1) } else if p[2] > p[1] { (0, 1, 2) } else { (0, 2, 1) }
}

/// darktable sigmoid, per-channel mode, default primaries (identity inset/rotation): one pixel.
pub fn sigmoid_px(i: [f32; 3], s: &Sig) -> [f32; 3] {
    let avg = ((i[0] + i[1] + i[2]) / 3.0).max(0.0);
    let mn = i[0].min(i[1]).min(i[2]);
    let sat = if mn < 0.0 { -avg / (mn - avg) } else { 1.0 };
    let r = [avg + sat * (i[0] - avg), avg + sat * (i[1] - avg), avg + sat * (i[2] - avg)];
    let pc = [0, 1, 2].map(|c| ll(r[c], s.white, s.paper_exp, s.fog, s.film_pow, s.paper_pow));
    let (mi, md, ma) = order(r);
    let h = s.hue_pres;
    let chroma = r[ma] - r[mi];
    let midscale = if chroma != 0.0 { (r[md] - r[mi]) / chroma } else { 0.0 };
    let full = pc[mi] + (pc[ma] - pc[mi]) * midscale;
    let naive_mid = (1.0 - h) * pc[md] + h * full;
    let pc_energy = pc[0] + pc[1] + pc[2];
    let naive_energy = pc[mi] + naive_mid + pc[ma];
    let mm = r[mi] + r[md];
    let bf = if mm != 0.0 { 2.0 * r[mi] / mm } else { 0.0 };
    let et = bf * pc_energy + (1.0 - bf) * naive_energy;
    let mut o = [0.0f32; 3];
    if naive_mid <= pc[md] {
        let cm = ((1.0 - h) * pc[md] + h * (midscale * pc[ma] + (1.0 - midscale) * (et - pc[ma]))) / (1.0 + h * (1.0 - midscale));
        o[mi] = et - pc[ma] - cm; o[md] = cm; o[ma] = pc[ma];
    } else {
        let cm = ((1.0 - h) * pc[md] + h * (pc[mi] * (1.0 - midscale) + midscale * (et - pc[mi]))) / (1.0 + h * midscale);
        o[mi] = pc[mi]; o[md] = cm; o[ma] = et - pc[mi] - cm;
    }
    o
}

/// Exposure+sigmoid stage on a linear Rec.2020 RGB image (the GPU benchmark stage). `scale` = 2^ev.
pub fn expo_sigmoid_cpu(src: &[f32], dst: &mut [f32], scale: f32, s: &Sig) {
    dst.par_chunks_mut(3).zip(src.par_chunks(3)).for_each(|(o, i)| {
        let r = sigmoid_px([i[0] * scale, i[1] * scale, i[2] * scale], s);
        o.copy_from_slice(&r);
    });
}

pub const REC2020_TO_SRGB: [[f32; 3]; 3] = [[1.660491, -0.587641, -0.072850], [-0.124550, 1.132900, -0.008349], [-0.018151, -0.100579, 1.118730]];
pub fn srgb_oetf(v: f32) -> f32 { let v = v.clamp(0.0, 1.0); if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 } }

pub type M3 = [[f64; 3]; 3];
pub fn mat_inv(m: M3) -> M3 {
    let d = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 { for j in 0..3 {
        let (a, b, c, e) = ((j + 1) % 3, (j + 2) % 3, (i + 1) % 3, (i + 2) % 3);
        r[i][j] = (m[a][c] * m[b][e] - m[a][e] * m[b][c]) / d;
    } }
    r
}
pub fn mm(a: M3, b: M3) -> M3 {
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 { for j in 0..3 { for k in 0..3 { r[i][j] += a[i][k] * b[k][j]; } } }
    r
}
pub fn prim_matrix(p: [[f64; 2]; 3], w: [f64; 3]) -> M3 { // RGB->XYZ with white w (XYZ, Y=1)
    let cols: Vec<[f64; 3]> = p.iter().map(|&[x, y]| [x / y, 1.0, (1.0 - x - y) / y]).collect();
    let m = [[cols[0][0], cols[1][0], cols[2][0]], [cols[0][1], cols[1][1], cols[2][1]], [cols[0][2], cols[1][2], cols[2][2]]];
    let mi = mat_inv(m);
    let s = [0, 1, 2].map(|i| mi[i][0] * w[0] + mi[i][1] * w[1] + mi[i][2] * w[2]);
    [[m[0][0] * s[0], m[0][1] * s[1], m[0][2] * s[2]], [m[1][0] * s[0], m[1][1] * s[1], m[1][2] * s[2]], [m[2][0] * s[0], m[2][1] * s[1], m[2][2] * s[2]]]
}
pub fn rec2020_to_xyz() -> M3 {
    prim_matrix([[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]], [0.3127 / 0.3290, 1.0, (1.0 - 0.3127 - 0.3290) / 0.3290])
}
/// darktable colorin matrix path: camera primaries = normalised columns of inv(XYZ->CAM), white = D65 (camera (1,1,1) -> white),
/// then to linear Rec.2020 (D65). The Bradford D65<->D50 hops inside lcms cancel.
pub fn cam_to_rec2020(xyz_to_cam: &[f32]) -> [[f32; 3]; 3] {
    let m: M3 = [0, 1, 2].map(|i| [0, 1, 2].map(|j| xyz_to_cam[i * 3 + j] as f64));
    let c2x = mat_inv(m);
    let mut p = [[0.0; 2]; 3];
    for k in 0..3 { let n = c2x[0][k] + c2x[1][k] + c2x[2][k]; p[k] = [c2x[0][k] / n, c2x[1][k] / n]; }
    let cam = prim_matrix(p, [0.95045471, 1.0, 1.08905029]);
    let r = mm(mat_inv(rec2020_to_xyz()), cam);
    [0, 1, 2].map(|i| [0, 1, 2].map(|j| r[i][j] as f32))
}

pub struct Crop { pub x: usize, pub y: usize, pub w: usize, pub h: usize }

/// rawprepare (black/white) -> temperature (WB) -> highlights "clip" (clip=1.0). Returns the cropped CFA mosaic.
pub fn rawprepare_wb_clip(raw: &[u16], stride: usize, cr: &Crop, black: [f32; 4], white: f32, wb: [f32; 3], color: &(dyn Fn(usize, usize) -> usize + Sync)) -> Vec<f32> {
    let mut out = vec![0f32; cr.w * cr.h];
    out.par_chunks_mut(cr.w).enumerate().for_each(|(y, row)| {
        let ry = y + cr.y;
        for x in 0..cr.w {
            let rx = x + cr.x;
            let b = black[(ry & 1) * 2 + (rx & 1)];
            let v = (raw[ry * stride + rx] as f32 - b) / (white - b);
            row[x] = (v * wb[color(ry, rx)]).min(1.0);
        }
    });
    out
}

/// RCD demosaic: port of darktable rcd.c (whole image instead of 112-px tiles; same stencils and the same
/// half-resolution `idx/2` index compression for lpf / P,Q / PQ_Dir). Requires even width.
/// 10-px border: bilinear (darktable uses PPG there). Output interleaved RGB, negatives clamped to 0.
pub fn rcd(cfa_in: &[f32], w: usize, h: usize, fc: &(dyn Fn(usize, usize) -> usize + Sync)) -> Vec<f32> {
    assert!(w % 2 == 0);
    const EPS: f32 = 1e-5; const EPSSQ: f32 = 1e-10;
    let sq = |a: f32| a * a;
    let c: Vec<f32> = cfa_in.par_iter().map(|v| v.max(0.0)).collect();
    let c = &c[..];
    let n = w * h;
    let (w1, w2, w3, w4) = (w, 2 * w, 3 * w, 4 * w);
    let hw = w / 2;
    let mut hv = vec![0f32; n]; let mut vv = vec![0f32; n];
    hv.par_chunks_mut(w).zip(vv.par_chunks_mut(w)).enumerate().for_each(|(r, (hr, vr))| {
        if r < 3 || r + 3 >= h { return; }
        for col in 3..w - 3 { let i = r * w + col;
            hr[col] = sq((c[i - 3] - c[i - 1] - c[i + 1] + c[i + 3]) - 3.0 * (c[i - 2] + c[i + 2]) + 6.0 * c[i]);
            vr[col] = sq((c[i - w3] - c[i - w1] - c[i + w1] + c[i + w3]) - 3.0 * (c[i - w2] + c[i + w2]) + 6.0 * c[i]); }
    });
    let mut vh = vec![0f32; n];
    vh.par_chunks_mut(w).enumerate().for_each(|(r, row)| {
        if r < 4 || r + 4 >= h { return; }
        for col in 4..w - 4 { let i = r * w + col;
            let vs = EPSSQ.max(vv[i - w1] + vv[i] + vv[i + w1]);
            let hs = EPSSQ.max(hv[i - 1] + hv[i] + hv[i + 1]);
            row[col] = vs / (vs + hs); }
    });
    // step 2: low-pass at R/B sites, stored at idx/2
    let mut lpf = vec![0f32; n / 2 + w];
    lpf.par_chunks_mut(hw).enumerate().for_each(|(r, row)| {
        if r < 2 || r + 2 >= h { return; }
        for col in 2..w - 2 { if fc(r, col) == 1 { continue; } let i = r * w + col;
            row[col / 2] = c[i] + 0.5 * (c[i - w1] + c[i + w1] + c[i - 1] + c[i + 1]) + 0.25 * (c[i - w1 - 1] + c[i - w1 + 1] + c[i + w1 - 1] + c[i + w1 + 1]); }
    });
    // step 3: green at R/B
    let mut g = c.to_vec();
    g.par_chunks_mut(w).enumerate().for_each(|(r, row)| {
        if r < 4 || r + 4 >= h { return; }
        for col in 4..w - 4 { if fc(r, col) == 1 { continue; } let i = r * w + col; let cf = c[i];
            let ng = EPS + (c[i - w1] - c[i + w1]).abs() + (cf - c[i - w2]).abs() + (c[i - w1] - c[i - w3]).abs() + (c[i - w2] - c[i - w4]).abs();
            let sg = EPS + (c[i + w1] - c[i - w1]).abs() + (cf - c[i + w2]).abs() + (c[i + w1] - c[i + w3]).abs() + (c[i + w2] - c[i + w4]).abs();
            let wg = EPS + (c[i - 1] - c[i + 1]).abs() + (cf - c[i - 2]).abs() + (c[i - 1] - c[i - 3]).abs() + (c[i - 2] - c[i - 4]).abs();
            let eg = EPS + (c[i + 1] - c[i - 1]).abs() + (cf - c[i + 2]).abs() + (c[i + 1] - c[i + 3]).abs() + (c[i + 2] - c[i + 4]).abs();
            let li = i / 2; let l = lpf[li];
            let ne = c[i - w1] * (l + l) / (EPS + l + lpf[li - w1]);
            let se = c[i + w1] * (l + l) / (EPS + l + lpf[li + w1]);
            let we = c[i - 1] * (l + l) / (EPS + l + lpf[li - 1]);
            let ee = c[i + 1] * (l + l) / (EPS + l + lpf[li + 1]);
            let vest = (sg * ne + ng * se) / (ng + sg);
            let hest = (wg * ee + eg * we) / (eg + wg);
            let cv = vh[i]; let nv = 0.25 * (vh[i - w1 - 1] + vh[i - w1 + 1] + vh[i + w1 - 1] + vh[i + w1 + 1]);
            let d = (if (0.5 - cv).abs() < (0.5 - nv).abs() { nv } else { cv }).clamp(0.0, 1.0);
            row[col] = d * hest + (1.0 - d) * vest; }   // interpolatef(d, H, V)
    });
    // step 4.0: P/Q diagonal HPFs, written at odd columns of every row into the compressed array (as darktable does)
    let mut pp = vec![0f32; n / 2 + w]; let mut qq = vec![0f32; n / 2 + w];
    pp.par_chunks_mut(hw).zip(qq.par_chunks_mut(hw)).enumerate().for_each(|(r, (pr, qr))| {
        if r < 3 || r + 3 >= h { return; }
        let mut col = 3; while col < w - 3 { let i = r * w + col;
            pr[col / 2] = sq((c[i - w3 - 3] - c[i - w1 - 1] - c[i + w1 + 1] + c[i + w3 + 3]) - 3.0 * (c[i - w2 - 2] + c[i + w2 + 2]) + 6.0 * c[i]);
            qr[col / 2] = sq((c[i - w3 + 3] - c[i - w1 + 1] - c[i + w1 - 1] + c[i + w3 - 3]) - 3.0 * (c[i - w2 + 2] + c[i + w2 - 2]) + 6.0 * c[i]);
            col += 2; }
    });
    // step 4.1: PQ direction at R/B sites
    let mut pq = vec![0f32; n / 2 + w];
    pq.par_chunks_mut(hw).enumerate().for_each(|(r, row)| {
        if r < 4 || r + 4 >= h { return; }
        for col in 4..w - 4 { if fc(r, col) == 1 { continue; } let i = r * w + col;
            let (i2, i3, i4) = (i / 2, (i - w1 - 1) / 2, (i + w1 - 1) / 2);
            let ps = EPSSQ.max(pp[i3] + pp[i2] + pp[i4 + 1]);
            let qs = EPSSQ.max(qq[i3 + 1] + qq[i2] + qq[i4]);
            row[col / 2] = ps / (ps + qs); }
    });
    // planes with known CFA samples
    let mut rgb: [Vec<f32>; 3] = [vec![0f32; n], g, vec![0f32; n]];
    for i in 0..n { let k = fc(i / w, i % w); if k != 1 { rgb[k][i] = c[i]; } }
    // step 4.2: R at B sites, B at R sites
    for cc in [0usize, 2] {
        let mut dst = rgb[cc].clone();
        { let src = &rgb[cc]; let gg = &rgb[1]; let pq = &pq;
        dst.par_chunks_mut(w).enumerate().for_each(|(r, row)| {
            if r < 4 || r + 4 >= h { return; }
            for col in 4..w - 4 { if fc(r, col) != 2 - cc { continue; } let i = r * w + col;
                let (pi, p2, p3) = (i / 2, (i - w1 - 1) / 2, (i + w1 - 1) / 2);
                let pc = pq[pi]; let pn = 0.25 * (pq[p2] + pq[p2 + 1] + pq[p3] + pq[p3 + 1]);
                let disc = (if (0.5 - pc).abs() < (0.5 - pn).abs() { pn } else { pc }).clamp(0.0, 1.0);
                let s = src;
                let nw = EPS + (s[i - w1 - 1] - s[i + w1 + 1]).abs() + (s[i - w1 - 1] - s[i - w3 - 3]).abs() + (gg[i] - gg[i - w2 - 2]).abs();
                let ne = EPS + (s[i - w1 + 1] - s[i + w1 - 1]).abs() + (s[i - w1 + 1] - s[i - w3 + 3]).abs() + (gg[i] - gg[i - w2 + 2]).abs();
                let sw = EPS + (s[i - w1 + 1] - s[i + w1 - 1]).abs() + (s[i + w1 - 1] - s[i + w3 - 3]).abs() + (gg[i] - gg[i + w2 - 2]).abs();
                let se = EPS + (s[i - w1 - 1] - s[i + w1 + 1]).abs() + (s[i + w1 + 1] - s[i + w3 + 3]).abs() + (gg[i] - gg[i + w2 + 2]).abs();
                let nwe = s[i - w1 - 1] - gg[i - w1 - 1]; let nee = s[i - w1 + 1] - gg[i - w1 + 1];
                let swe = s[i + w1 - 1] - gg[i + w1 - 1]; let see = s[i + w1 + 1] - gg[i + w1 + 1];
                let pe = (nw * see + se * nwe) / (nw + se);
                let qe = (ne * swe + sw * nee) / (ne + sw);
                row[col] = gg[i] + (disc * qe + (1.0 - disc) * pe); } }); }  // interpolatef(d, Q, P)
        rgb[cc] = dst;
    }
    // step 4.3: R,B at G sites
    for cc in [0usize, 2] {
        let mut dst = rgb[cc].clone();
        { let s = &rgb[cc]; let gg = &rgb[1]; let vh = &vh;
        dst.par_chunks_mut(w).enumerate().for_each(|(r, row)| {
            if r < 4 || r + 4 >= h { return; }
            for col in 4..w - 4 { if fc(r, col) != 1 { continue; } let i = r * w + col;
                let cv = vh[i]; let nv = 0.25 * (vh[i - w1 - 1] + vh[i - w1 + 1] + vh[i + w1 - 1] + vh[i + w1 + 1]);
                let disc = (if (0.5 - cv).abs() < (0.5 - nv).abs() { nv } else { cv }).clamp(0.0, 1.0);
                let g1 = gg[i];
                let n1 = EPS + (g1 - gg[i - w2]).abs(); let s1 = EPS + (g1 - gg[i + w2]).abs();
                let wk = EPS + (g1 - gg[i - 2]).abs(); let e1 = EPS + (g1 - gg[i + 2]).abs();
                let snabs = (s[i - w1] - s[i + w1]).abs(); let ewabs = (s[i - 1] - s[i + 1]).abs();
                let ng = n1 + snabs + (s[i - w1] - s[i - w3]).abs();
                let sg = s1 + snabs + (s[i + w1] - s[i + w3]).abs();
                let wg = wk + ewabs + (s[i - 1] - s[i - 3]).abs();
                let eg = e1 + ewabs + (s[i + 1] - s[i + 3]).abs();
                let ne = s[i - w1] - gg[i - w1]; let se = s[i + w1] - gg[i + w1];
                let we = s[i - 1] - gg[i - 1]; let ee = s[i + 1] - gg[i + 1];
                let vest = (ng * se + sg * ne) / (ng + sg);
                let hest = (eg * we + wg * ee) / (eg + wg);
                row[col] = g1 + (disc * hest + (1.0 - disc) * vest); } }); }
        rgb[cc] = dst;
    }
    let m = 10usize;
    let mut out = vec![0f32; n * 3];
    out.par_chunks_mut(3 * w).enumerate().for_each(|(r, row)| {
        for col in 0..w {
            let inside = r >= m && r + m < h && col >= m && col + m < w;
            if inside { for k in 0..3 { row[col * 3 + k] = rgb[k][r * w + col].max(0.0); } continue; }
            let mut s = [0f32; 3]; let mut cn = [0f32; 3];
            for y in r.saturating_sub(1)..=(r + 1).min(h - 1) { for x in col.saturating_sub(1)..=(col + 1).min(w - 1) {
                let k = fc(y, x); s[k] += c[y * w + x]; cn[k] += 1.0; } }
            for k in 0..3 { row[col * 3 + k] = s[k] / cn[k].max(1.0); }
        }
    });
    out
}
