mod gpu;
mod pipeline;
use pipeline::*;
use rayon::prelude::*;
use rawler::imgop::xyz::Illuminant;
use std::io::Write;
use std::time::Instant;

pub fn write_npy_f32(path: &str, shape: &[usize], data: &[f32]) {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let sh = shape.iter().map(|s| format!("{s},")).collect::<String>();
    let mut hdr = format!("{{'descr': '<f4', 'fortran_order': False, 'shape': ({sh}), }}");
    while (10 + hdr.len() + 1) % 64 != 0 { hdr.push(' '); }
    hdr.push('\n');
    f.write_all(b"\x93NUMPY\x01\x00").unwrap();
    f.write_all(&(hdr.len() as u16).to_le_bytes()).unwrap();
    f.write_all(hdr.as_bytes()).unwrap();
    f.write_all(bytemuck::cast_slice(data)).unwrap();
}

fn rec2020_to_srgb_m() -> [[f32; 3]; 3] {
    let srgb = prim_matrix([[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]], [0.3127 / 0.3290, 1.0, (1.0 - 0.3127 - 0.3290) / 0.3290]);
    let m = mm(mat_inv(srgb), rec2020_to_xyz());
    [0, 1, 2].map(|i| [0, 1, 2].map(|j| m[i][j] as f32))
}

fn render(path: &str, crop: Option<[usize; 4]>, ev: f32, out: &str) {
    let t0 = Instant::now();
    let r = rawler::decode_file(path).expect("decode");
    let t_dec = t0.elapsed().as_secs_f64();
    let cr = match crop {
        Some([x, y, w, h]) => Crop { x, y, w, h },
        None => { let a = r.crop_area.as_ref().expect("crop"); Crop { x: a.x(), y: a.y(), w: a.width(), h: a.height() } }
    };
    let cfa = r.camera.cfa.clone();
    let color = move |ry: usize, rx: usize| cfa.color_at(ry, rx);
    let black = r.blacklevel.as_bayer_array();
    let white = r.whitelevel.0[0] as f32;
    let wb = [r.wb_coeffs[0] / r.wb_coeffs[1], 1.0, r.wb_coeffs[2] / r.wb_coeffs[1]];
    let t1 = Instant::now();
    let mosaic = rawprepare_wb_clip(r.pixels_u16(), r.width, &cr, black, white, wb, &color);
    let (ox, oy) = (cr.x, cr.y);
    let fc = move |y: usize, x: usize| color(y + oy, x + ox);
    let rgb = rcd(&mosaic, cr.w, cr.h, &fc);
    let t_demo = t1.elapsed().as_secs_f64();
    // exposure (camera space, darktable defaults: +0.7 EV, black -0.000244140625)
    let eblack = -0.000244140625f32;
    let escale = 1.0 / ((-ev).exp2() - eblack);
    let m = cam_to_rec2020(r.color_matrix.get(&Illuminant::D65).expect("D65 matrix"));
    let s = sigmoid_params(1.5, 0.0, 100.0, 0.0152, 100.0);
    let s2 = rec2020_to_srgb_m();
    let t2 = Instant::now();
    let n = cr.w * cr.h;
    let mut lin = vec![0f32; n * 3];
    let mut pre = vec![0f32; n * 3];
    lin.par_chunks_mut(3).zip(pre.par_chunks_mut(3)).zip(rgb.par_chunks(3)).for_each(|((o, p), i)| {
        let e = [(i[0] - eblack) * escale, (i[1] - eblack) * escale, (i[2] - eblack) * escale];
        let q = [0, 1, 2].map(|k| m[k][0] * e[0] + m[k][1] * e[1] + m[k][2] * e[2]);
        p.copy_from_slice(&q);
        o.copy_from_slice(&sigmoid_px(q, &s));
    });
    let t_tm = t2.elapsed().as_secs_f64();
    let mut srgb = vec![0f32; n * 3];
    srgb.par_chunks_mut(3).zip(lin.par_chunks(3)).for_each(|(o, i)| {
        for k in 0..3 { o[k] = srgb_oetf(s2[k][0] * i[0] + s2[k][1] * i[1] + s2[k][2] * i[2]); }
    });
    println!("{path}: {} {} raw {}x{} crop {}x{}+{}+{} black {:?} white {} wb {:?}", r.clean_make, r.clean_model, r.width, r.height, cr.w, cr.h, cr.x, cr.y, black, white, wb);
    println!("  cam->rec2020 {:?}", m);
    println!("  sigmoid {:?}", s);
    println!("  time decode {:.2}s, prep+demosaic {:.2}s, expo+colorin+sigmoid {:.2}s", t_dec, t_demo, t_tm);
    write_npy_f32(&format!("{out}_rec2020.npy"), &[cr.h, cr.w, 3], &lin);
    write_npy_f32(&format!("{out}_srgb.npy"), &[cr.h, cr.w, 3], &srgb);
    write_npy_f32(&format!("{out}_pre_sigmoid_rec2020.npy"), &[cr.h, cr.w, 3], &pre);
    write_npy_f32(&format!("{out}_demosaic_cam.npy"), &[cr.h, cr.w, 3], &rgb);
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("render") => {
            let crop = if a.len() >= 8 { Some([a[4].parse().unwrap(), a[5].parse().unwrap(), a[6].parse().unwrap(), a[7].parse().unwrap()]) } else { None };
            render(&a[2], crop, 0.7, &a[3]);
        }
        Some("bench") => gpu::bench(&a[2]),
        Some("exif") => exif_dump(&a[2]),
        Some("stats") => raw_stats(&a[2]),
        _ => eprintln!("usage: s1_raw_rs render <raw> <outprefix> [x y w h] | bench <linear_rec2020.npy-as-f32-raw>"),
    }
}

#[allow(dead_code)]
pub fn exif_dump(path: &str) {
    let src = rawler::rawsource::RawSource::new(std::path::Path::new(path)).unwrap();
    let d = rawler::get_decoder(&src).unwrap();
    let m = d.raw_metadata(&src, &rawler::decoders::RawDecodeParams::default()).unwrap();
    println!("exposure_bias {:?} iso {:?} wb? {:?}", m.exif.exposure_bias, m.exif.iso_speed, m.exif.exposure_time);
}

#[allow(dead_code)]
pub fn raw_stats(path: &str) {
    let r = rawler::decode_file(path).unwrap();
    let d = r.pixels_u16();
    let mut v: Vec<u16> = d.to_vec(); v.sort_unstable();
    let n = v.len();
    println!("min {} p0.01 {} p50 {} p99.9 {} p99.99 {} max {}", v[0], v[n / 10000], v[n / 2], v[n - n / 1000], v[n - n / 10000], v[n - 1]);
    let n_sat = d.iter().filter(|&&x| x >= v[n - 1]).count();
    println!("count at max {}", n_sat);
    // black area stats (first 30 rows)
    let w = r.width; let top: Vec<u16> = d[..w * 30].to_vec();
    let mean = top.iter().map(|&x| x as f64).sum::<f64>() / top.len() as f64;
    println!("mean of first 30 rows {mean:.2}");
}
