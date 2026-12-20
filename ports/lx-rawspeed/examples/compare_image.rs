// SPDX-License-Identifier: LGPL-2.1-or-later

use std::error::Error;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

use lx_rawspeed::decoders;
use lx_rawspeed::io::{self, Buffer};
use lx_rawspeed::metadata::CameraMetadata;
use lx_rawspeed::oracle::{self, Stage};

fn dump(mut out: impl Write, input: &Path) -> std::io::Result<()> {
    let db = match CameraMetadata::bundled() {
        Ok(db) => db,
        Err(error) => return oracle::write_error(out, Stage::CameraDatabase, &error),
    };
    let bytes = match io::read_file(input) {
        Ok(bytes) => bytes,
        Err(error) => return oracle::write_error(out, Stage::Read, &error),
    };
    let mut decoder = match Buffer::new(&bytes).and_then(|file| decoders::open(file, Some(&db))) {
        Ok(decoder) => decoder,
        Err(error) => return oracle::write_error(out, Stage::Dispatch, &error),
    };
    decoder.state().options.fail_on_unknown = true;
    if let Err(error) = decoder.check_support(&db) {
        return oracle::write_error(out, Stage::CheckSupport, &error);
    }
    if let Err(error) = decoder.decode_raw() {
        return oracle::write_error(out, Stage::DecodeRaw, &error);
    }
    if let Err(error) = decoder.decode_metadata(&db) {
        return oracle::write_error(out, Stage::DecodeMetadata, &error);
    }
    let state = decoder.state();
    oracle::write_image(&mut out, &state.image, state.no_samples)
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
        [mode, raw, actual] if mode == "--dump" => write_dump(Path::new(raw), Path::new(actual))?,
        [mode, expected, actual] if mode == "--compare" => {
            compare(Path::new(expected), Path::new(actual))?
        }
        [raw, expected, actual] => {
            write_dump(Path::new(raw), Path::new(actual))?;
            compare(Path::new(expected), Path::new(actual))?;
        }
        _ => return Err("usage: compare_image input.raw archive.lxrs rust.lxrs".into()),
    }
    Ok(())
}
