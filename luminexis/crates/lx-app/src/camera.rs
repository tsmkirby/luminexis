//! Read camera identity from the primary EXIF TIFF directory.
use std::{fs::File, io::{Read, Seek, SeekFrom}, path::Path};

pub(crate) fn title(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut signature = [0; 16];
    file.read_exact(&mut signature).ok()?;
    let start = if &signature[4..12] == b"ftypcrx " {
        canon_tiff(&mut file)?
    } else if &signature == b"FUJIFILMCCD-RAW " {
        let mut offset = [0; 4];
        file.seek(SeekFrom::Start(84)).ok()?;
        file.read_exact(&mut offset).ok()?;
        jpeg_tiff(&mut file, u64::from(u32::from_be_bytes(offset)))?
    } else if signature.starts_with(&[0xff, 0xd8]) {
        jpeg_tiff(&mut file, 0)?
    } else {
        0
    };
    tiff_title(&mut file, start)
}

fn jpeg_tiff(file: &mut File, start: u64) -> Option<u64> {
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut marker = [0; 2];
    file.read_exact(&mut marker).ok()?;
    if marker != [0xff, 0xd8] { return None; }
    loop {
        file.read_exact(&mut marker).ok()?;
        if marker[0] != 0xff || matches!(marker[1], 0xda | 0xd9) { return None; }
        let mut length = [0; 2];
        file.read_exact(&mut length).ok()?;
        let size = u64::from(u16::from_be_bytes(length)).checked_sub(2)?;
        let payload = file.stream_position().ok()?;
        if marker[1] == 0xe1 && size >= 6 {
            let mut exif = [0; 6];
            file.read_exact(&mut exif).ok()?;
            if &exif == b"Exif\0\0" { return Some(payload + 6); }
        }
        file.seek(SeekFrom::Start(payload + size)).ok()?;
    }
}

fn canon_tiff(file: &mut File) -> Option<u64> {
    const CANON_METADATA: [u8; 16] = [
        0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0,
        0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48,
    ];
    let end = file.metadata().ok()?.len();
    let (moov, end) = find_atom(file, 0, end, b"moov", None)?;
    let (uuid, end) = find_atom(file, moov, end, b"uuid", Some(CANON_METADATA))?;
    find_atom(file, uuid, end, b"CMT1", None).map(|(payload, _)| payload)
}

fn find_atom(
    file: &mut File, mut start: u64, end: u64, tag: &[u8; 4], uuid: Option<[u8; 16]>,
) -> Option<(u64, u64)> {
    while end.saturating_sub(start) >= 8 {
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut header = [0; 8];
        file.read_exact(&mut header).ok()?;
        let length = u32::from_be_bytes(header[..4].try_into().ok()?);
        let (length, header_size) = match length {
            0 => (end - start, 8),
            1 => {
                let mut extended = [0; 8];
                file.read_exact(&mut extended).ok()?;
                (u64::from_be_bytes(extended), 16)
            }
            n => (u64::from(n), 8),
        };
        let next = start.checked_add(length)?;
        let mut payload = start + header_size;
        if payload > next || next > end { return None; }
        if &header[4..] == tag {
            if let Some(expected) = uuid {
                let mut actual = [0; 16];
                file.read_exact(&mut actual).ok()?;
                payload += 16;
                if payload <= next && actual == expected { return Some((payload, next)); }
            } else {
                return Some((payload, next));
            }
        }
        start = next;
    }
    None
}

fn tiff_title(file: &mut File, start: u64) -> Option<String> {
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut header = [0; 8];
    file.read_exact(&mut header).ok()?;
    let little_endian = match &header[..4] {
        b"II\x2a\0" | b"II\x55\0" | b"IIRO" => true,
        b"MM\0\x2a" | b"MMOR" => false,
        _ => return None,
    };
    let u16 = |v: [u8; 2]| if little_endian { u16::from_le_bytes(v) } else { u16::from_be_bytes(v) };
    let u32 = |v: [u8; 4]| if little_endian { u32::from_le_bytes(v) } else { u32::from_be_bytes(v) };
    let ifd = start + u64::from(u32(header[4..8].try_into().ok()?));
    file.seek(SeekFrom::Start(ifd)).ok()?;
    let mut count = [0; 2];
    file.read_exact(&mut count).ok()?;
    let mut make = String::new();
    let mut model = String::new();
    let mut entry = [0; 12];
    for i in 0..u64::from(u16(count)) {
        file.seek(SeekFrom::Start(ifd + 2 + i * 12)).ok()?;
        file.read_exact(&mut entry).ok()?;
        let target = match u16(entry[..2].try_into().ok()?) {
            0x010f => &mut make,
            0x0110 => &mut model,
            _ => continue,
        };
        let len = u32(entry[4..8].try_into().ok()?) as usize;
        if u16(entry[2..4].try_into().ok()?) != 2 || !(1..=256).contains(&len) {
            continue;
        }
        let mut text = vec![0; len];
        if len <= 4 {
            text.copy_from_slice(&entry[8..8 + len]);
        } else {
            file.seek(SeekFrom::Start(start + u64::from(u32(entry[8..12].try_into().ok()?)))).ok()?;
            file.read_exact(&mut text).ok()?;
        }
        *target = String::from_utf8_lossy(text.split(|&byte| byte == 0).next()?).trim().into();
        if !make.is_empty() && !model.is_empty() { break; }
    }
    if model.is_empty() {
        return (!make.is_empty()).then_some(make);
    }
    if make.is_empty() {
        return Some(model);
    }
    // Some makers put a corporate name in Make and their brand in Model.
    let brand = make.split_whitespace().next().unwrap_or(&make);
    if model.to_ascii_lowercase().starts_with(&(brand.to_ascii_lowercase() + " ")) {
        let suffix = &model[brand.len()..];
        let brand = if brand == "NIKON" { "Nikon" } else { brand };
        return Some(format!("{brand}{suffix}"));
    }
    Some(format!("{make} {model}"))
}
