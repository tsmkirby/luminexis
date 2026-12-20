// SPDX-License-Identifier: LGPL-2.1-or-later

use std::error::Error;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::time::{Duration, Instant};

use lx_rawspeed::adt::{Array2D, Point, Rectangle};
use lx_rawspeed::bitstreams::BitOrder;
use lx_rawspeed::common::{RawImage, RawImageType};
use lx_rawspeed::interpolators::{interpolate_cr2_sraw, Cr2Conversion};
use lx_rawspeed::io::{Buffer, ByteStream, Endianness};
use lx_rawspeed::{ljpeg, oracle, uncompressed::Uncompressed};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [name, iterations, threads, expected, actual] = args.as_slice() else {
        return Err("usage: shared_probe case iterations threads archive.lxrs rust.lxrs".into());
    };
    let iterations = iterations.parse::<u32>()?;
    if iterations == 0 {
        return Err("iterations must be positive".into());
    }
    let threads = threads.parse()?;
    let (width, height) = (3200usize, 2000usize);
    let dim = Point::new(width as i32, height as i32);
    let tile = Rectangle::new(Point::default(), dim);
    let mut image = RawImage::new(RawImageType::U16);
    image.dimensions = dim;
    let mut bytes = Vec::new();
    let mut packed = Vec::new();
    match name.as_str() {
        "uncompressed" => bytes = [0xab, 0xc1, 0x23].repeat(width * height / 2),
        "ljpeg" => {
            bytes.extend([0xff, 0xd8, 0xff, 0xc4, 0, 20, 0, 1]);
            bytes.extend([0; 16]);
            bytes.extend([0xff, 0xc3, 0, 11, 12]);
            bytes.extend((height as u16).to_be_bytes());
            bytes.extend((width as u16).to_be_bytes());
            bytes.extend([1, 1, 0x11, 0, 0xff, 0xda, 0, 8, 1, 1, 0, 1, 0, 0]);
            bytes.resize(bytes.len() + width * height / 8, 0);
            bytes.extend([0xff, 0xd9, 0, 0, 0, 0, 0, 0]);
        }
        "sraw420" => {
            image.set_cpp(3)?;
            image.is_cfa = false;
            image.metadata.subsampling = Point::new(2, 2);
            for i in (0..3 * width * height / 2).step_by(6) {
                packed.extend([
                    (i % 1024) as u16,
                    ((i + 1) % 1024) as u16,
                    ((i + 2) % 1024) as u16,
                    ((i + 3) % 1024) as u16,
                    (16384 + i % 257) as u16,
                    (16384 - i % 127) as u16,
                ]);
            }
        }
        "scale" => {
            image.black_level_separate = Some([16, 30, 27, 40]);
            image.white_point = Some(4095);
        }
        _ => return Err("unknown shared probe".into()),
    }
    image.create_data()?;
    let mut elapsed = Duration::ZERO;
    for _ in 0..iterations {
        if name == "scale" {
            for y in 0..height {
                for (x, sample) in image.u16_row_mut(y, false)?.iter_mut().enumerate() {
                    *sample = ((x * 13 + y * 3) & 4095) as u16;
                }
            }
        }
        let start = Instant::now();
        match name.as_str() {
            "uncompressed" => {
                let stream = ByteStream::new(Buffer::new(&bytes)?, Endianness::Little);
                Uncompressed::new(
                    stream,
                    &mut image,
                    tile,
                    (width * 3 / 2) as i32,
                    12,
                    BitOrder::Msb,
                )?
                .read()?;
            }
            "ljpeg" => {
                let stream = ByteStream::new(Buffer::new(&bytes)?, Endianness::Big);
                ljpeg::decode(stream, &mut image, tile, dim, false)?;
            }
            "sraw420" => {
                let input =
                    Array2D::new(packed.as_slice(), 3 * width, height / 2, 3 * width).unwrap();
                interpolate_cr2_sraw(
                    &mut image,
                    input,
                    [256, 315, 288],
                    17,
                    Cr2Conversion::Matrix,
                    threads,
                )?;
            }
            _ => image.scale_black_white()?,
        }
        elapsed += start.elapsed();
    }
    eprintln!(
        "{name} ns/op {}",
        elapsed.as_nanos() / u128::from(iterations)
    );
    let mut out = BufWriter::new(File::create(actual)?);
    oracle::write_image(&mut out, &image, false)?;
    out.flush()?;
    oracle::compare(
        BufReader::new(File::open(expected)?),
        BufReader::new(File::open(actual)?),
    )?;
    Ok(())
}
