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

fn hex(out: &mut (impl Write + ?Sized), bytes: &[u8]) -> io::Result<()> {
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
        "values" => value_trace(),
        "replay-values" => replay_values(),
        "tiff" => dump_exif(&args[2], false),
        "image-exif" => dump_exif(&args[2], true),
        "replace-tiff" | "rebuild-tiff" => {
            replace_tiff(&args[2], &args[3], &args[4], args[1] == "rebuild-tiff")
        }
        "metadata-tables" => metadata_tables(),
        "metadata-groups" => metadata_groups(),
        "time" => time_memory(),
        "time-iptc" => time_iptc(),
        "time-value" => time_value(),
        _ => panic!("unknown probe operation"),
    }
}

fn replace_tiff(path: &str, key: &str, text: &str, rebuild: bool) -> io::Result<()> {
    use lx_exiv2::metadata::{ExifKey, MetadataKey};
    use lx_exiv2::tiff::TiffParser;
    use lx_exiv2::value::Value;

    let key: ExifKey = key.parse().map_err(io::Error::other)?;
    let mut bytes = std::fs::read(path)?;
    let mut value = Value::new(key.default_type());
    value.read_text(text.as_bytes()).map_err(io::Error::other)?;
    if rebuild {
        bytes = TiffParser::rebuild_value(&bytes, key, &value).map_err(io::Error::other)?;
    } else {
        TiffParser::replace_value(&mut bytes, key, &value).map_err(io::Error::other)?;
    }
    std::fs::write(path, bytes)
}

fn dump_exif(path: &str, image: bool) -> io::Result<()> {
    use lx_exiv2::metadata::{ExifDatum, PrintError};
    use lx_exiv2::tiff::{image::decode_exif, TiffParser};
    use lx_exiv2::value::ByteOrder;

    let bytes = std::fs::read(path)?;
    let mut output = BufWriter::new(io::stdout().lock());
    let mut records = Vec::new();
    let parsed_image;
    let tree;
    let order = if image {
        let Ok(parsed) = decode_exif(&bytes) else {
            return writeln!(output, "INVALID");
        };
        parsed_image = parsed;
        parsed_image.visit_exif(|datum: &ExifDatum| records.push(datum));
        parsed_image.order
    } else {
        let Ok(parsed) = TiffParser::decode(&bytes) else {
            return writeln!(output, "INVALID");
        };
        tree = parsed;
        tree.visit_exif(|datum: &ExifDatum| records.push(datum));
        tree.order
    };
    let order_code = match order {
        ByteOrder::Little => 1,
        ByteOrder::Big => 2,
        ByteOrder::Invalid => 0,
    };
    writeln!(output, "TIFF\t{order_code}")?;
    for datum in records {
        let printed = match datum.print() {
            Ok(text) => Some(text),
            Err(PrintError::UnsupportedPrinter(_)) if image => None,
            Err(error) => return Err(io::Error::other(format!("{error:?}"))),
        };
        write!(output, "E\t")?;
        hex(&mut output, datum.key().to_string().as_bytes())?;
        write!(output, "\t{}\t{}\t", datum.type_id().0, datum.count())?;
        hex(&mut output, &datum.copy(order))?;
        write!(output, "\t")?;
        hex(&mut output, &datum.to_string().map_err(io::Error::other)?)?;
        write!(output, "\t")?;
        match printed {
            Some(text) => hex(&mut output, &text)?,
            None => write!(output, "-")?,
        }
        writeln!(output)?;
    }
    output.flush()
}

fn time_value() -> io::Result<()> {
    use lx_exiv2::value::{ByteOrder, TypeId, Value};
    let calls = 100_000;
    let source = [0x20, 0, 0, 0, 3, 0, 0, 0, 0x24, 0, 0, 0, 2, 0, 0, 0];
    let mut value = Value::new(TypeId::RATIONAL);
    let mut checksum = 0;
    let start = Instant::now();
    for index in 0..calls {
        value
            .read_bytes(black_box(&source), ByteOrder::Little)
            .map_err(io::Error::other)?;
        let output = value.copy(ByteOrder::Big);
        let converted = value.to_uint32(index % 2).map_err(io::Error::other)?;
        checksum += converted.value as usize
            + value.to_string().map_err(io::Error::other)?.len()
            + usize::from(output[index % output.len()]);
    }
    println!("{}\t{calls}\t{checksum}", start.elapsed().as_nanos());
    Ok(())
}

fn metadata_groups() -> io::Result<()> {
    use lx_exiv2::metadata::{exif_groups, namespaces};

    let mut output = BufWriter::new(io::stdout().lock());
    for group in exif_groups() {
        writeln!(output, "E {}", group.name)?;
    }
    for namespace in namespaces() {
        writeln!(output, "X {}", namespace.prefix)?;
    }
    output.flush()
}

fn metadata_tables() -> io::Result<()> {
    use lx_exiv2::metadata::{exif_groups, namespaces, ExifKey, MetadataKey, XmpKey};

    let mut output = BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let line = line?;
        let (family, group) = line.split_once(' ').unwrap();
        if family == "E" {
            let group = exif_groups()
                .iter()
                .find(|entry| entry.name == group)
                .unwrap();
            for tag in group.tags() {
                let key: ExifKey = format!("Exif.{}.0x{:04X}", group.name, tag.tag)
                    .parse()
                    .map_err(io::Error::other)?;
                write!(
                    output,
                    "E\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    group.name,
                    group.ifd_name,
                    tag.tag,
                    tag.preferred_ifd,
                    tag.section,
                    tag.kind.0,
                    tag.count
                )?;
                for field in [tag.name, tag.title, tag.description] {
                    write!(output, "\t")?;
                    hex(&mut output, field.as_bytes())?;
                }
                writeln!(output, "\t{key}")?;
            }
            let unknown = ExifKey::new(0xffff, group.name).map_err(io::Error::other)?;
            writeln!(
                output,
                "E\t{}\tUNKNOWN\t{unknown}\t{}\t{}",
                group.name,
                unknown.default_type().0,
                unknown.descriptor().count as u16
            )?;
        } else {
            let ns = namespaces()
                .iter()
                .find(|entry| entry.prefix == group)
                .unwrap();
            write!(output, "X\t{group}\t")?;
            hex(&mut output, ns.uri.as_bytes())?;
            write!(output, "\t")?;
            hex(&mut output, ns.description.as_bytes())?;
            writeln!(output)?;
            for prop in ns.properties {
                let key: XmpKey = format!("Xmp.{group}.{}", prop.name)
                    .parse()
                    .map_err(io::Error::other)?;
                write!(output, "X\t{group}")?;
                for field in [prop.name, prop.title, prop.value_type] {
                    write!(output, "\t")?;
                    hex(&mut output, field.as_bytes())?;
                }
                write!(output, "\t{}\t{}\t", prop.kind.0, u8::from(prop.external))?;
                hex(&mut output, prop.description.as_bytes())?;
                writeln!(output, "\t{key}")?;
            }
        }
    }
    output.flush()
}

fn replay_values() -> io::Result<()> {
    use lx_exiv2::iptc::IptcKey;
    use lx_exiv2::metadata::{ExifDatum, ExifKey, PrintError, XmpDatum, XmpKey};
    use lx_exiv2::value::{ByteOrder, TypeId, Value};

    let mut output = BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let line = line?;
        let mut fields = line.split('\t');
        let family = fields.next().unwrap();
        let original_key =
            String::from_utf8(unhex(fields.next().unwrap())).map_err(io::Error::other)?;
        let kind = TypeId(fields.next().unwrap().parse().unwrap());
        let order = if fields.next() == Some("1") {
            ByteOrder::Little
        } else {
            ByteOrder::Big
        };
        let uri = String::from_utf8(unhex(fields.next().unwrap())).map_err(io::Error::other)?;
        let mut encoded = fields.map(unhex);
        let value = if matches!(
            kind,
            TypeId::LANG_ALT | TypeId::XMP_ALT | TypeId::XMP_BAG | TypeId::XMP_SEQ
        ) {
            let mut value = Value::new(kind);
            for item in encoded {
                value.read_text(&item).map_err(io::Error::other)?;
            }
            value
        } else {
            Value::from_bytes(kind, &encoded.next().unwrap_or_default(), order)
                .map_err(io::Error::other)?
        };
        let raw = value.to_string().map_err(io::Error::other)?.into_owned();
        write!(
            output,
            "{family}\t{}\t{}\t",
            value.type_id().0,
            value.count()
        )?;
        hex(&mut output, &value.copy(order))?;
        write!(output, "\t")?;
        hex(&mut output, &raw)?;
        let (key, print) = match family {
            "E" => {
                if let Ok(key) = original_key.parse::<ExifKey>() {
                    let datum = ExifDatum::new(key, Some(value));
                    let print = match datum.print() {
                        Ok(bytes) => Some(bytes.into_owned()),
                        Err(PrintError::UnsupportedPrinter(_)) => None,
                        Err(PrintError::Value(error)) => return Err(io::Error::other(error)),
                    };
                    (Some(key.to_string()), print)
                } else {
                    (None, None)
                }
            }
            "I" => (
                original_key
                    .parse::<IptcKey>()
                    .ok()
                    .map(|key| key.to_string()),
                Some(raw),
            ),
            "X" => {
                let key = XmpKey::with_namespace(&original_key, &uri).map_err(io::Error::other)?;
                let key_name = key.to_string();
                let datum = XmpDatum::new(key, Some(value));
                let print = match datum.print() {
                    Ok(bytes) => Some(bytes.into_owned()),
                    Err(PrintError::UnsupportedPrinter(_)) => None,
                    Err(PrintError::Value(error)) => return Err(io::Error::other(error)),
                };
                (Some(key_name), print)
            }
            _ => unreachable!("unknown metadata family"),
        };
        for field in [key.as_deref().map(str::as_bytes), print.as_deref()] {
            write!(output, "\t")?;
            match field {
                Some(bytes) => hex(&mut output, bytes)?,
                None => write!(output, "-")?,
            }
        }
        writeln!(output)?;
    }
    output.flush()
}

fn unhex(bytes: &str) -> Vec<u8> {
    bytes
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn checked_conversion<T>(
    output: &mut impl Write,
    value: Result<lx_exiv2::value::Conversion<T>, lx_exiv2::value::ValueError>,
    print: impl FnOnce(&mut dyn Write, T) -> io::Result<()>,
) -> io::Result<()> {
    write!(output, "\t")?;
    match value {
        Ok(value) => {
            print(output, value.value)?;
            write!(output, ":{}", u8::from(value.ok))
        }
        Err(lx_exiv2::value::ValueError::OutOfBounds) => write!(output, "-"),
        Err(error) => Err(io::Error::other(error)),
    }
}

fn value_trace() -> io::Result<()> {
    use lx_exiv2::value::{ByteOrder, TypeId, Value};
    let mut output = BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let line = line?;
        let mut words = line.split_ascii_whitespace();
        let id = TypeId(words.next().unwrap().parse().unwrap());
        let name = id.name().unwrap_or_default();
        let mut value = Value::new(id);
        write!(
            output,
            "{}\t{name}\t{}\t{}",
            id.0,
            id.size(),
            TypeId::from_name(name).0
        )?;
        for operation in words {
            let bytes = unhex(&operation[1..]);
            let (result, failure) = match operation.as_bytes()[0] {
                b't' => (value.read_text(&bytes), 1),
                b'a' => (value.set_data_area(&bytes), -1),
                b'l' => (value.read_bytes(&bytes, ByteOrder::Little), 1),
                _ => (value.read_bytes(&bytes, ByteOrder::Big), 1),
            };
            let status = if result.is_ok() { 0 } else { failure };
            write!(output, "\t{status}")?;
        }
        write!(
            output,
            "\t{}\t{}\t{}\t",
            value.type_id().0,
            value.count(),
            value.size()
        )?;
        hex(&mut output, value.data_area())?;
        for order in [ByteOrder::Big, ByteOrder::Little] {
            write!(output, "\t")?;
            hex(&mut output, &value.copy(order))?;
        }
        write!(output, "\t")?;
        hex(&mut output, &value.to_string().map_err(io::Error::other)?)?;
        for index in [0, value.count().saturating_sub(1), value.count()] {
            checked_conversion(&mut output, value.to_string_at(index), |out, value| {
                hex(out, &value)
            })?;
            checked_conversion(&mut output, value.to_int64(index), |out, value| {
                write!(out, "{value}")
            })?;
            checked_conversion(&mut output, value.to_uint32(index), |out, value| {
                write!(out, "{value}")
            })?;
            checked_conversion(&mut output, value.to_float(index), |out, value| {
                write!(out, "{}", value.to_bits())
            })?;
            checked_conversion(&mut output, value.to_rational(index), |out, (a, b)| {
                write!(out, "{a}/{b}")
            })?;
        }
        writeln!(output)?;
    }
    output.flush()
}
