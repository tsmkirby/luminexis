use lx_jpeg::{decode, DecodeOptions};
use std::{env, error::Error, fs, hint::black_box, time::Instant};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [input, repeats] = args.as_slice() else {
        return Err("usage: timing INPUT REPEATS".into());
    };
    let repeats: u32 = repeats.parse()?;
    if repeats == 0 {
        return Err("expected a nonzero repeat count".into());
    }
    let data = fs::read(input)?;
    let now = Instant::now();
    let mut sum = 0u64;
    for _ in 0..repeats {
        let image = decode(black_box(&data), DecodeOptions::default())?;
        for row in image
            .samples
            .chunks_exact(image.width as usize * image.components)
        {
            sum += u64::from(row[0]) + u64::from(row[row.len() - 1]);
        }
    }
    let total = now.elapsed();
    let elapsed = total.as_secs_f64() * 1000.0 / f64::from(repeats);
    println!("{elapsed:.3} ms/decode sum={sum}");
    #[cfg(feature = "stage-profile")]
    lx_jpeg::profile::report(repeats, total);
    Ok(())
}
