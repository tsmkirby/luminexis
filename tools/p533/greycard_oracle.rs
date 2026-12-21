use greycard_core::{
    decode::decode_path,
    develop::{defringe::*, develop},
    image::WorkingImage,
};
use std::{path::Path, time::Instant};

fn values(bytes: &[u8]) -> impl Iterator<Item = u32> {
    bytes
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
}
fn write(path: &Path, width: usize, height: usize, data: &[f32]) {
    let mut bytes = Vec::with_capacity(8 + data.len() * 4);
    bytes.extend((width as u32).to_le_bytes());
    bytes.extend((height as u32).to_le_bytes());
    for &v in data {
        bytes.extend(v.to_le_bytes());
    }
    std::fs::write(path, bytes).unwrap();
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("preview") => {
            let frame = decode_path(&args[2]).unwrap();
            let img = develop(&frame, &Default::default()).unwrap().image;
            let stride = img.width.max(img.height).div_ceil(480);
            let (w, h) = (img.width.div_ceil(stride), img.height.div_ceil(stride));
            let source = &img;
            let pixels: Vec<_> = (0..h)
                .flat_map(|y| (0..w).flat_map(move |x| source.pixel(x * stride, y * stride)))
                .collect();
            println!("{}x{} stride {stride}", img.width, img.height);
            write(Path::new(&args[3]), w, h, &pixels);
        }
        Some("crop") => {
            let n = |i: usize| args[i].parse::<usize>().unwrap();
            let frame = decode_path(&args[2]).unwrap();
            let img = develop(&frame, &Default::default()).unwrap().image;
            let (x, y, w, h) = (n(4), n(5), n(6), n(7));
            assert!(x + w <= img.width && y + h <= img.height);
            let pixels: Vec<_> = (y..y + h)
                .flat_map(|row| {
                    let i = (row * img.width + x) * 3;
                    img.data[i..i + w * 3].iter().copied()
                })
                .collect();
            write(Path::new(&args[3]), w, h, &pixels);
        }
        Some("run") => {
            let bytes = std::fs::read(&args[2]).unwrap();
            let mut words = values(&bytes);
            let w = words.next().unwrap() as usize;
            let h = words.next().unwrap() as usize;
            let mut image =
                WorkingImage::from_data(w, h, words.map(f32::from_bits).collect()).unwrap();
            let [radius, scale, threshold, pc, pw, pa, gc, gw, ga] =
                std::array::from_fn(|i| args[5 + i].parse::<f32>().unwrap());
            let options = DefringeOptions {
                radius,
                pixels_per_site: scale,
                threshold,
                purple: HueWindow {
                    center: pc,
                    width: pw,
                    amount: pa,
                },
                green: HueWindow {
                    center: gc,
                    width: gw,
                    amount: ga,
                },
            };
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(args[4].parse().unwrap())
                .build()
                .unwrap();
            let start = Instant::now();
            let stats = pool.install(|| defringe(&mut image, &options));
            println!(
                "GreyCard {:?}, moved={:.4}%",
                start.elapsed(),
                stats.fraction * 100.0
            );
            write(Path::new(&args[3]), w, h, &image.data);
        }
        _ => {
            let ok = greycard_core::color::Oklab::for_working_space();
            println!("{:?}", ok.to_lms.map(|row| row.map(f32::to_bits)));
            println!("{:?}", ok.from_lms.map(|row| row.map(f32::to_bits)));
        }
    }
}
