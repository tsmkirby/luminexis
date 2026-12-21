//! Compare a p471 CFA dump against a shipped AMaZE RGBX capture.

use lx_op_demosaic_rcd::{method, process, Ctx, Data, ImgFacts, Roi};
use std::{
    env,
    fs::File,
    io::{BufReader, Read},
    time::Instant,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [cfa_path, oracle_path, mode @ ..] = args.as_slice() else {
        return Err("usage: amaze_corpus CFA_DUMP ORACLE_RGBX [amaze-dual|amaze-mask]".into());
    };
    let (selected, dual_thrs, mask) = match mode {
        [] => (method::AMAZE, 0.0, false),
        [mode] if mode == "amaze-dual" => (method::AMAZE_DUAL, 0.2, false),
        [mode] if mode == "amaze-mask" => (method::AMAZE_DUAL, 0.0, true),
        _ => return Err("expected amaze-dual or amaze-mask".into()),
    };
    let bytes = std::fs::read(cfa_path)?;
    let word = |i: usize| u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    let (width, height, filters) = (word(0), word(1), word(2));
    let filters = filters & !(filters & (filters << 1) & 0xaaaaaaaa);
    let input: Vec<_> = bytes[12..]
        .chunks_exact(4)
        .map(|word| f32::from_le_bytes(word.try_into().unwrap()))
        .collect();
    assert_eq!(input.len(), width as usize * height as usize);
    drop(bytes);
    let roi = Roi::new(0, 0, i64::from(width), i64::from(height));
    let ctx = Ctx {
        show_dual_mask: mask,
        white_balance: (selected == method::AMAZE_DUAL).then_some([2.2, 1.0, 1.6]),
        ..Ctx::full(filters)
    };
    let data = Data {
        demosaicing_method: selected,
        dual_thrs,
        ..Data::default()
    };
    let mut pixels = vec![0.0; input.len() * 4];
    let start = Instant::now();
    process(
        &data,
        &ctx,
        &ImgFacts::default(),
        &roi,
        &input,
        &roi,
        &mut pixels,
    )
    .expect("AMaZE must cover the complete frame");
    let elapsed = start.elapsed();
    let mut oracle = BufReader::new(File::open(oracle_path)?);
    let mut expected = vec![0; width as usize * 16];
    let mut count = 0;
    let mut first = None;
    for (row, actual) in pixels.chunks_exact(width as usize * 4).enumerate() {
        oracle.read_exact(&mut expected)?;
        for (i, (a, b)) in actual.iter().zip(expected.chunks_exact(4)).enumerate() {
            let b = u32::from_le_bytes(b.try_into().unwrap());
            if a.to_bits() != b {
                first.get_or_insert((i / 4, row, i % 4, a.to_bits(), b));
                count += 1;
            }
        }
    }
    assert_eq!(oracle.read(&mut [0; 1])?, 0);
    println!(
        "{width}x{height} {filters:08x}: {} RGBX lanes in {:.3} ms",
        pixels.len(),
        elapsed.as_secs_f64() * 1000.0
    );
    assert_eq!(
        count, 0,
        "differing lanes, first (x, y, channel, Rust bits, darktable bits) {first:x?}"
    );
    Ok(())
}
