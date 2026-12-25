use lx_op_demosaic_rcd::rcd::rcd_demosaic;
use lx_op_demosaic_xtrans::{DemosaicMode, demosaic};
use sha2::{Digest, Sha256};
use std::{env, fs, io, time::Instant};

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn compare(
    left: &std::ffi::OsStr,
    right: &std::ffi::OsStr,
    pixels: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    use io::Read;
    let mut left = fs::File::open(left)?;
    let mut right = fs::File::open(right)?;
    let expected = (pixels as u64).checked_mul(16).ok_or("oversized frame")?;
    if left.metadata()?.len() != expected || right.metadata()?.len() != expected || pixels == 0 {
        return Err("frame length disagrees with the ROI".into());
    }
    let mut a = [0; 65536];
    let mut b = [0; 65536];
    let mut max_abs = 0.0_f64;
    let mut unequal = 0_u64;
    let mut bad = 0_u64;
    for offset in (0..pixels).step_by(a.len() / 16) {
        let bytes = ((pixels - offset) * 16).min(a.len());
        left.read_exact(&mut a[..bytes])?;
        right.read_exact(&mut b[..bytes])?;
        for base in (0..bytes).step_by(16) {
            for lane in [0, 4, 8] {
                let va = f64::from(f32::from_bits(word(&a, base + lane)));
                let vb = f64::from(f32::from_bits(word(&b, base + lane)));
                if !va.is_finite() || !vb.is_finite() {
                    return Err("nonfinite RGB sample".into());
                }
                let difference = (va - vb).abs();
                unequal += u64::from(va != vb);
                bad += u64::from(difference > 1e-5);
                max_abs = max_abs.max(difference);
            }
        }
    }
    println!("P844_RGB pixels={pixels} unequal={unequal} over_1e-5={bad} max_abs={max_abs:e}");
    if bad > 0 {
        return Err("linear RGB parity failed".into());
    }
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if let [flag, left, right, pixels] = args.as_slice()
        && flag == "--compare"
    {
        return compare(
            left,
            right,
            pixels.to_str().ok_or("invalid pixel count")?.parse()?,
        );
    }
    let [fixture, output, mode] = args.as_slice() else {
        return Err("usage: p844-native FIXTURE OUTPUT proof|sample".into());
    };
    if mode != "proof" && mode != "sample" {
        return Err("expected proof or sample".into());
    }
    let bytes = fs::read(fixture)?;
    if bytes.len() < 52 {
        return Err("short fixture header".into());
    }
    let width = word(&bytes, 0) as usize;
    let height = word(&bytes, 4) as usize;
    let filters = word(&bytes, 8);
    let maximum = f32::from_bits(word(&bytes, 12));
    let pattern: [[u8; 6]; 6] =
        std::array::from_fn(|y| std::array::from_fn(|x| bytes[16 + 6 * y + x]));
    let count = width.checked_mul(height).ok_or("oversized mosaic")?;
    let payload = count.checked_mul(4).ok_or("oversized mosaic")?;
    if width < 24
        || height < 24
        || bytes.len() - 52 != payload
        || filters == 0
        || !maximum.is_finite()
        || maximum < 1.0
        || (filters == 9 && pattern.iter().flatten().any(|&value| value > 2))
    {
        return Err("unsupported mosaic".into());
    }
    let hash = Sha256::digest(&bytes);
    let input: Vec<_> = bytes[52..]
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
        .collect();
    drop(bytes);
    let threads = lx_par::threads();
    if threads != 32 {
        return Err(format!("expected 32 Rayon workers, got {threads}").into());
    }
    let process = |out: &mut [f32]| {
        if filters == 9 {
            demosaic(
                out,
                &input,
                width,
                height,
                &pattern,
                DemosaicMode::Markesteijn1Pass,
            );
        } else {
            rcd_demosaic(out, &input, width, height, filters, maximum);
        }
    };
    let mut out = vec![0.0; payload];
    process(&mut out);
    out.fill(0.0);
    let start = (mode == "sample").then(Instant::now);
    process(&mut out);
    let elapsed = start.map(|timer| timer.elapsed());
    if cfg!(target_endian = "little") {
        fs::write(output, bytemuck::cast_slice(&out))?;
    } else {
        use io::Write;
        let mut file = io::BufWriter::new(fs::File::create(output)?);
        for value in out {
            file.write_all(&value.to_le_bytes())?;
        }
        file.flush()?;
    }
    let method = if filters == 9 { "markesteijn-1" } else { "rcd" };
    println!(
        "P844\tdemosaic\t{method}\tcpu\t{threads}\t0,0,{width},{height},1\tf32-mosaic-to-camera-rgb\twarm-once\tgreen=off,smooth=off,capture=off\t{hash:x}"
    );
    if let Some(elapsed) = elapsed {
        println!("P844_NS\t{}", elapsed.as_nanos());
    }
    Ok(())
}
