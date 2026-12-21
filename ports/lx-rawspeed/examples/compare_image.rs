// SPDX-License-Identifier: LGPL-2.1-or-later

use std::error::Error;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;
use std::time::Instant;

use lx_rawspeed::decoders::{self, RawDecoder};
use lx_rawspeed::io::{self, Buffer};
use lx_rawspeed::metadata::CameraMetadata;
use lx_rawspeed::oracle::{self, Stage};

fn decode<'a>(
    bytes: &'a [u8],
    db: &'a CameraMetadata,
    mut mark: impl FnMut(Stage),
) -> Result<Box<dyn RawDecoder + 'a>, lx_rawspeed::Error> {
    mark(Stage::Dispatch);
    let mut decoder = decoders::open(Buffer::new(bytes)?, Some(db))?;
    decoder.state().options.fail_on_unknown = true;
    mark(Stage::CheckSupport);
    decoder.check_support(db)?;
    mark(Stage::DecodeRaw);
    decoder.decode_raw()?;
    mark(Stage::DecodeMetadata);
    decoder.decode_metadata(db)?;
    Ok(decoder)
}

fn dump(mut out: impl Write, input: &Path) -> std::io::Result<()> {
    let db = match CameraMetadata::bundled() {
        Ok(db) => db,
        Err(error) => return oracle::write_error(out, Stage::CameraDatabase, &error),
    };
    let bytes = match io::read_file(input) {
        Ok(bytes) => bytes,
        Err(error) => return oracle::write_error(out, Stage::Read, &error),
    };
    let mut stage = Stage::Dispatch;
    let mut decoder = match decode(&bytes, &db, |current| stage = current) {
        Ok(decoder) => decoder,
        Err(error) => return oracle::write_error(out, stage, &error),
    };
    let state = decoder.state();
    oracle::write_image(&mut out, &state.image, state.no_samples)
}

fn time_stages(input: &Path, output: &Path, iterations: u32) -> Result<(), Box<dyn Error>> {
    if iterations == 0 {
        return Err("iterations must be positive".into());
    }
    let start = Instant::now();
    let db = CameraMetadata::bundled()?;
    let xml_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    let bytes = io::read_file(input)?;
    let read_ns = start.elapsed().as_nanos();
    println!("{xml_ns},{read_ns}");

    for _ in 0..iterations {
        let mut stage = Stage::Dispatch;
        let mut parse_ns = 0;
        let mut raw_ns = 0;
        let start = Instant::now();
        let mut previous = start;
        let mut decoded = decode(&bytes, &db, |next| {
            let now = Instant::now();
            let elapsed = (now - previous).as_nanos();
            if stage == Stage::DecodeRaw {
                raw_ns += elapsed;
            } else {
                parse_ns += elapsed;
            }
            previous = now;
            stage = next;
        });
        let finish = Instant::now();
        if stage == Stage::DecodeRaw {
            raw_ns += (finish - previous).as_nanos();
        } else {
            parse_ns += (finish - previous).as_nanos();
        }
        let decode_ns = (finish - start).as_nanos();
        let mut out = BufWriter::new(File::create(output)?);
        let status = match &mut decoded {
            Ok(decoder) => {
                let state = decoder.state();
                oracle::write_image(&mut out, &state.image, state.no_samples)?;
                "ok"
            }
            Err(error) => {
                oracle::write_error(&mut out, stage, error)?;
                "error"
            }
        };
        out.flush()?;
        drop(out);
        let dump_ns = finish.elapsed().as_nanos();
        println!("{status},{parse_ns},{raw_ns},{decode_ns},{dump_ns}");
    }
    Ok(())
}

fn write_dump(raw: &Path, actual: &Path) -> std::io::Result<()> {
    let mut out = BufWriter::new(File::create(actual)?);
    dump(&mut out, raw)?;
    out.flush()
}

fn compare(expected: &Path, actual: &Path) -> std::io::Result<()> {
    oracle::compare(
        BufReader::new(File::open(expected)?),
        BufReader::new(File::open(actual)?),
    )
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [mode, raw, actual, iterations] if mode == "--stages" => time_stages(
            Path::new(raw),
            Path::new(actual),
            iterations.to_str().ok_or("invalid iterations")?.parse()?,
        )?,
        [mode, raw, actual] if mode == "--dump" => write_dump(Path::new(raw), Path::new(actual))?,
        [mode, expected, actual] if mode == "--compare" => {
            compare(Path::new(expected), Path::new(actual))?
        }
        [raw, expected, actual] => {
            write_dump(Path::new(raw), Path::new(actual))?;
            compare(Path::new(expected), Path::new(actual))?;
        }
        _ => return Err("usage: compare_image input.raw archive.lxrs rust.lxrs | --stages input.raw output.lxrs iterations".into()),
    }
    Ok(())
}
