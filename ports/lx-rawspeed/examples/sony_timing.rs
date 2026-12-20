// SPDX-License-Identifier: LGPL-2.1-or-later

use std::error::Error;
use std::hint::black_box;
use std::io::{self, Write};
use std::time::Instant;

use lx_rawspeed::decoders;
use lx_rawspeed::io::Buffer;
use lx_rawspeed::metadata::CameraMetadata;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [input, iterations] = args.as_slice() else {
        return Err("usage: sony_timing input.raw iterations".into());
    };
    let iterations: u32 = iterations.parse()?;
    let metadata = CameraMetadata::bundled()?;
    let bytes = std::fs::read(input)?;
    let file = Buffer::new(&bytes)?;
    let decode = || {
        let mut decoder = decoders::open(file, Some(&metadata))?;
        decoder.state().options.fail_on_unknown = true;
        decoder.check_support(&metadata)?;
        decoder.decode_raw()?;
        decoder.decode_metadata(&metadata)?;
        black_box(&mut decoder);
        Ok::<_, lx_rawspeed::Error>(())
    };
    let rejected = decode().is_err();

    println!("ready {}", u8::from(rejected));
    io::stdout().flush()?;
    io::stdin().read_line(&mut String::new())?;
    let start = Instant::now();
    for _ in 0..iterations {
        assert_eq!(decode().is_err(), rejected);
    }
    println!("{}", start.elapsed().as_nanos());
    Ok(())
}
