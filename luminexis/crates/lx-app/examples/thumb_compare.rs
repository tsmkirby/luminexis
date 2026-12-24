//! P8-34: compare a thumbnail against darktable's render of the same photo.
//!
//! Reports size, orientation, mean sRGB, mean OKLab and a luma-gradient
//! sharpness so colour, orientation and sharpness are checked together.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (edge, paths) = match args.first().and_then(|a| a.strip_prefix("--edge=")) {
        Some(edge) => (Some(edge.parse::<u32>()?), &args[1..]),
        None => (None, &args[..]),
    };
    for path in paths {
        let mut image = image::open(path)?.to_rgb8();
        if let Some(edge) = edge {
            // Resample both sides to one size so the sharpness metric is comparable.
            let scale = f64::from(edge) / f64::from(image.width().max(image.height()));
            let (w, h) = (
                (f64::from(image.width()) * scale).round().max(1.) as u32,
                (f64::from(image.height()) * scale).round().max(1.) as u32,
            );
            image = image::imageops::resize(
                &image,
                w,
                h,
                image::imageops::FilterType::Lanczos3,
            );
        }
        let (w, h) = (image.width(), image.height());
        let pixels = u64::from(w) * u64::from(h);
        let mut mean = [0f64; 3];
        let mut lab = [0f64; 3];
        for pixel in image.pixels() {
            let linear = pixel.0.map(|v| srgb_decode(f64::from(v) / 255.));
            for i in 0..3 {
                mean[i] += f64::from(pixel.0[i]);
            }
            let [l, a, b] = linear_srgb_to_oklab(linear);
            lab[0] += l;
            lab[1] += a;
            lab[2] += b;
        }
        let mut gradient = 0f64;
        let mut count = 0u64;
        for y in 0..h {
            for x in 1..w {
                let a: f64 = (0..3).map(|c| f64::from(image.get_pixel(x, y).0[c])).sum();
                let b: f64 = (0..3).map(|c| f64::from(image.get_pixel(x - 1, y).0[c])).sum();
                gradient += (a - b).abs();
                count += 1;
            }
        }
        println!(
            "{}: {w}x{h} mean_srgb=[{:.2},{:.2},{:.2}] mean_oklab=[{:.5},{:.5},{:.5}] sharpness={:.4}",
            std::path::Path::new(path).file_name().unwrap_or_default().to_string_lossy(),
            mean[0] / pixels as f64,
            mean[1] / pixels as f64,
            mean[2] / pixels as f64,
            lab[0] / pixels as f64,
            lab[1] / pixels as f64,
            lab[2] / pixels as f64,
            gradient / count.max(1) as f64 / 3.
        );
    }
    Ok(())
}

fn srgb_decode(v: f64) -> f64 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn linear_srgb_to_oklab(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb;
    let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
    let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
    let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
    let [l, m, s] = [l.cbrt(), m.cbrt(), s.cbrt()];
    [
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    ]
}
