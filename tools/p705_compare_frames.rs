use std::{
    env,
    fs::File,
    io::{self, BufReader, Read},
};

fn main() -> io::Result<()> {
    let paths: Vec<_> = env::args_os().skip(1).collect();
    if paths.len() != 2 {
        return Err(io::Error::other(
            "expected reference and actual f32 frame paths",
        ));
    }
    let reference = File::open(&paths[0])?;
    let actual = File::open(&paths[1])?;
    let bytes = reference.metadata()?.len();
    if bytes == 0 || actual.metadata()?.len() != bytes || bytes % 16 != 0 {
        return Err(io::Error::other("packed frame size differs"));
    }
    let mut reference = BufReader::new(reference);
    let mut actual = BufReader::new(actual);
    let mut expected = vec![0u8; 1 << 20];
    let mut observed = vec![0u8; expected.len()];
    let mut max = [0.0f32; 4];
    let mut counts = [0u64; 4];
    let mut sums = [0.0f64; 4];
    let mut remaining = bytes;
    while remaining > 0 {
        let n = remaining.min(expected.len() as u64) as usize;
        reference.read_exact(&mut expected[..n])?;
        actual.read_exact(&mut observed[..n])?;
        for (i, (a, b)) in expected[..n]
            .chunks_exact(4)
            .zip(observed[..n].chunks_exact(4))
            .enumerate()
        {
            let a = f32::from_le_bytes(a.try_into().unwrap());
            let b = f32::from_le_bytes(b.try_into().unwrap());
            let lane = i % 4;
            let error = if a.to_bits() == b.to_bits() {
                0.0
            } else if a.is_finite() && b.is_finite() {
                (a - b).abs()
            } else {
                f32::INFINITY
            };
            max[lane] = max[lane].max(error);
            sums[lane] += f64::from(error);
            counts[lane] += u64::from(error > 1e-5);
        }
        remaining -= n as u64;
    }
    println!(
        "pixels={} max={max:?} outside={counts:?} mae={:?}",
        bytes / 16,
        sums.map(|sum| sum / (bytes / 16) as f64)
    );
    if counts.iter().any(|&count| count != 0) {
        std::process::exit(1);
    }
    Ok(())
}
