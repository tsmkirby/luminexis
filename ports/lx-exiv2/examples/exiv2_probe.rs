// SPDX-License-Identifier: GPL-2.0-or-later

use lx_exiv2::basicio::{BasicIo, FileIo, FileMode, MemIo, Position};
use lx_exiv2::iptc::{Charset, DecodeStatus, IptcData};
use std::hint::black_box;
use std::io::{self, BufRead, BufWriter, SeekFrom, Write};
use std::time::Instant;

fn trace(path: &str) -> io::Result<()> {
    let mut stream: Box<dyn BasicIo> = if path == "mem" {
        Box::new(MemIo::new())
    } else {
        let mut file = FileIo::new(path);
        file.open_mode(FileMode::WriteRead)?;
        Box::new(file)
    };
    let mut output = BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let line = line?;
        let mut fields = line.split_whitespace();
        match fields.next().unwrap() {
            "open" => write!(output, "{}", u8::from(stream.open().is_ok()))?,
            operation @ ("read" | "buffer") => {
                let count: usize = fields.next().unwrap().parse().unwrap();
                let result = if operation == "read" {
                    let mut bytes = vec![0; count];
                    stream.read(&mut bytes).map(|count| {
                        bytes.truncate(count);
                        bytes
                    })
                } else {
                    stream.read_buffer(count)
                };
                match result {
                    Ok(bytes) => {
                        for byte in bytes {
                            write!(output, "{byte:02x}")?;
                        }
                    }
                    Err(_) => write!(output, "err")?,
                }
            }
            "seek" => {
                let base = fields.next().unwrap();
                let offset: i64 = fields.next().unwrap().parse().unwrap();
                let position = match base {
                    "s" => Position::Beginning,
                    "c" => Position::Current,
                    "e" => Position::End,
                    _ => panic!("unknown seek origin"),
                };
                let result = stream.seek_offset(offset, position);
                write!(output, "{}", u8::from(result.is_ok()))?;
            }
            "write" => {
                let count = fields.next().unwrap().parse().unwrap();
                let byte = fields.next().unwrap().parse().unwrap();
                let written = stream.write(&vec![byte; count])?;
                write!(output, "{written}")?;
            }
            "get" => {
                let result = stream.get_byte()?.map_or(-1, i32::from);
                write!(output, "{result}")?;
            }
            "put" => {
                let byte: u8 = fields.next().unwrap().parse().unwrap();
                let result = stream.put_byte(byte).map_or(-1, |()| i32::from(byte));
                write!(output, "{result}")?;
            }
            _ => panic!("unknown stream operation"),
        }
        writeln!(
            output,
            "\t{}\t{}\t{}\t{}",
            stream.tell()?,
            stream.size()?,
            u8::from(stream.eof()),
            u8::from(stream.error())
        )?;
    }
    output.flush()
}

fn hex(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    for byte in bytes {
        write!(out, "{byte:02x}")?;
    }
    Ok(())
}

fn transfer(mode: &str, destination: &str, source: &str) -> io::Result<()> {
    fn file(path: &str, bytes: &[u8]) -> io::Result<FileIo> {
        let mut file = FileIo::new(path);
        file.open_mode(FileMode::WriteRead)?;
        if file.write(bytes)? != bytes.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        file.open()?;
        Ok(file)
    }

    fn report(dst: &mut dyn BasicIo, src: &mut dyn BasicIo, memory: bool) -> io::Result<()> {
        let mut output = BufWriter::new(io::stdout().lock());
        write!(
            output,
            "{}\t{}\t{}\t{}\t",
            dst.tell()?,
            dst.size()?,
            u8::from(dst.eof()),
            u8::from(src.is_open())
        )?;
        if memory {
            write!(output, "{}\t{}", src.tell()?, src.size()?)?;
        }
        let mut result = vec![0; dst.size()? as usize];
        let read = dst.read(&mut result)?;
        write!(output, "\t")?;
        hex(&mut output, &result[..read])?;
        writeln!(output)?;
        output.flush()
    }

    let input = vec![33; 4301];
    let initial = vec![47; 4500];
    let mut src_mem = MemIo::from_slice(&input);
    let mut dst_mem = MemIo::from_slice(&initial);
    src_mem.seek(SeekFrom::Start(8))?;
    dst_mem.seek(SeekFrom::Start(10))?;
    match mode {
        "mm" => {
            dst_mem.transfer_mem(&mut src_mem);
            report(&mut dst_mem, &mut src_mem, true)
        }
        "mf" => {
            let mut src = file(source, &input)?;
            src.seek(SeekFrom::Start(8))?;
            dst_mem.transfer_from(&mut src)?;
            report(&mut dst_mem, &mut src, false)
        }
        "fm" => {
            let mut dst = file(destination, &initial)?;
            dst.seek(SeekFrom::Start(10))?;
            dst.transfer_from(&mut src_mem)?;
            report(&mut dst, &mut src_mem, true)
        }
        "ff" => {
            let mut dst = file(destination, &initial)?;
            let mut src = file(source, &input)?;
            dst.seek(SeekFrom::Start(10))?;
            src.seek(SeekFrom::Start(8))?;
            dst.transfer_file(&mut src)?;
            report(&mut dst, &mut src, false)
        }
        _ => panic!("unknown transfer mode"),
    }
}

fn time_memory() -> io::Result<()> {
    let source = [173; 4096];
    let mut output = [0; 4096];
    let mut stream = MemIo::from_slice(black_box(&source));
    let mut checksum = 0;
    let calls = 500000;
    let start = Instant::now();
    for index in 0..calls {
        stream.seek(black_box(SeekFrom::Start(0)))?;
        stream.read(black_box(&mut output))?;
        checksum += usize::from(output[index % output.len()]);
    }
    println!("{}\t{calls}\t{checksum}", start.elapsed().as_nanos());
    Ok(())
}

fn time_iptc() -> io::Result<()> {
    let mut source = Vec::new();
    for index in 0..48 {
        source.extend_from_slice(&[0x1c, 2, 25, 0, 32]);
        source.extend_from_slice(&[65 + index; 32]);
    }
    let mut data = IptcData::default();
    let mut checksum = 0;
    let calls = 10000;
    let start = Instant::now();
    for index in 0..calls {
        assert_eq!(data.decode(black_box(&source)), DecodeStatus::Complete);
        let encoded = data.encode().map_err(io::Error::other)?;
        checksum += encoded.len() + usize::from(encoded[index % encoded.len()]);
    }
    println!("{}\t{calls}\t{checksum}", start.elapsed().as_nanos());
    Ok(())
}

#[cfg(windows)]
fn mapping(path: &str) -> io::Result<()> {
    let mut file = FileIo::new(path);
    file.open_mode(FileMode::WriteRead)?;
    assert_eq!(file.write(&vec![82; 8193])?, 8193);
    file.open()?;
    file.seek(SeekFrom::Start(27))?;
    let mut output = BufWriter::new(io::stdout().lock());
    for writable in [false, true] {
        {
            // The fixture is unique to this probe instance and has no other open handles.
            let mut view = unsafe { file.map(writable)? };
            hex(&mut output, &view.as_slice()[4094..4098])?;
            if let Some(bytes) = view.as_mut_slice() {
                bytes[4096] = 42;
            }
        }
        writeln!(output, "\t{}", file.tell()?)?;
    }
    file.seek(SeekFrom::Start(4096))?;
    writeln!(output, "{}", file.get_byte()?.unwrap())?;
    output.flush()
}

fn iim(path: &str) -> io::Result<()> {
    let bytes = std::fs::read(path)?;
    let mut data = IptcData::default();
    let status = data.decode(&bytes);
    let mut output = BufWriter::new(io::stdout().lock());
    writeln!(output, "STATUS\t{}", status as u8)?;
    let charset = match data.detect_charset() {
        Some(Charset::Ascii) => "ASCII",
        Some(Charset::Utf8) => "UTF-8",
        None => "",
    };
    writeln!(output, "CHARSET\t{charset}")?;
    for entry in data.entries() {
        write!(output, "I\t")?;
        hex(&mut output, entry.key().to_string().as_bytes())?;
        write!(output, "\t{}\t{}\t", entry.kind() as u32, entry.count())?;
        hex(&mut output, entry.as_bytes())?;
        let printed = entry.printed();
        for _ in 0..2 {
            write!(output, "\t")?;
            hex(&mut output, &printed)?;
        }
        writeln!(output)?;
    }
    write!(output, "ENCODED\t")?;
    hex(&mut output, &data.encode().map_err(io::Error::other)?)?;
    writeln!(output)?;
    output.flush()
}

fn datasets() -> io::Result<()> {
    let mut output = BufWriter::new(io::stdout().lock());
    for dataset in lx_exiv2::iptc::datasets() {
        write!(
            output,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            dataset.record,
            dataset.tag,
            dataset.kind as u32,
            u8::from(dataset.mandatory),
            u8::from(dataset.repeatable),
            dataset.minimum,
            dataset.maximum
        )?;
        for field in [
            dataset.name,
            dataset.title,
            dataset.description,
            dataset.photoshop_name,
        ] {
            write!(output, "\t")?;
            hex(&mut output, field.as_bytes())?;
        }
        writeln!(output)?;
    }
    output.flush()
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    match args[1].as_str() {
        "trace" => trace(&args[2]),
        "transfer" => transfer(&args[2], &args[3], &args[4]),
        #[cfg(windows)]
        "map" => mapping(&args[2]),
        "iim" => iim(&args[2]),
        "datasets" => datasets(),
        "time" => time_memory(),
        "time-iptc" => time_iptc(),
        _ => panic!("unknown probe operation"),
    }
}
