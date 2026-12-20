use lx_pipe::gpu::XTrans;
use std::path::Path;

pub const XT5: &str =
    r"C:\Dev\LUMINEXIS_data\corpus\fujifilm\Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF";

pub fn decode(path: &Path) -> (Vec<f32>, u32, u32, XTrans) {
    let raw = rawler::decode_file(path).expect("decode X-Trans RAW");
    let rawler::RawImageData::Integer(data) = &raw.data else {
        panic!("integer mosaic required")
    };
    let cfa = &raw.camera.cfa;
    assert_eq!((cfa.width, cfa.height, raw.cpp), (6, 6, 1));
    let cfa = std::array::from_fn(|y| std::array::from_fn(|x| cfa.color_at(y, x) as u8));
    let black = &raw.blacklevel;
    assert_eq!(black.cpp, 1);
    let white = raw.whitelevel.0[0] as f32;
    let input = data
        .iter()
        .enumerate()
        .map(|(p, &sample)| {
            let y = p / raw.width;
            let x = p % raw.width;
            let b = black.levels[(y % black.height) * black.width + x % black.width].as_f32();
            (sample as f32 - b) / (white - b)
        })
        .collect();
    (input, raw.width as u32, raw.height as u32, cfa)
}
