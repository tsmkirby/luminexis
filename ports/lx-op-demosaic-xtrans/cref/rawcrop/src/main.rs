//! Decode a crop or a full CFA frame for the isolated demosaic kernels.
use std::{
    fs::File,
    io::{BufWriter, Write},
};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert!(
        args.len() == 3 || (args.len() == 4 && args[3] == "--full"),
        "usage: xtrans-rawcrop RAW out.f32 [--full]"
    );
    let raw = rawler::decode_file(&args[1]).expect("decode RAF");
    let rawler::RawImageData::Integer(data) = &raw.data else {
        panic!("integer mosaic required")
    };
    assert_eq!(raw.cpp, 1);
    let cfa = &raw.camera.cfa;
    assert_eq!((cfa.width, cfa.height), (6, 6));
    let (x0, y0, w, h) = if args.len() == 4 {
        (0, 0, raw.width, raw.height)
    } else {
        (raw.width / 2 - 64, raw.height / 2 - 64, 128, 128)
    };
    let black = &raw.blacklevel;
    assert_eq!(black.cpp, 1);
    let white = raw.whitelevel.0[0] as f32;
    let mut out = BufWriter::new(File::create(&args[2]).expect("crop output"));
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            let b = black.levels[(y % black.height) * black.width + x % black.width].as_f32();
            let v = (data[y * raw.width + x] as f32 - b) / (white - b);
            out.write_all(&v.to_le_bytes()).unwrap();
        }
    }
    out.flush().unwrap();
    let phase: String = (0..6)
        .flat_map(|y| (0..6).map(move |x| char::from(b'0' + cfa.color_at(y + y0, x + x0) as u8)))
        .collect();
    println!("{w} {h} {phase}");
    eprintln!(
        "crop ({x0},{y0}), full {}x{}, black {:?}, white {white}",
        raw.width, raw.height, black
    );
}
