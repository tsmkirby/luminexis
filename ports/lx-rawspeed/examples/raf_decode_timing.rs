// SPDX-License-Identifier: LGPL-2.1-or-later
//! Measure decode_raw only; parser, metadata setup and process start are excluded.

use std::error::Error;
use std::path::Path;
use std::time::Instant;

use lx_rawspeed::decoders;
use lx_rawspeed::io::{self, Buffer};
use lx_rawspeed::metadata::CameraMetadata;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [raw, iterations] = args.as_slice() else {
        return Err("usage: raf_decode_timing input.raw iterations".into());
    };
    let iterations: usize = iterations.to_string_lossy().parse()?;
    let db = CameraMetadata::bundled()?;
    let bytes = io::read_file(Path::new(raw))?;
    let mut times = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let mut decoder = decoders::open(Buffer::new(&bytes)?, Some(&db))?;
        decoder.state().options.fail_on_unknown = true;
        decoder.check_support(&db)?;
        let start = Instant::now();
        decoder.decode_raw()?;
        times.push(start.elapsed().as_nanos());
    }
    times.sort_unstable();
    println!("decode_raw median_ns={}", times[times.len() / 2]);
    Ok(())
}
