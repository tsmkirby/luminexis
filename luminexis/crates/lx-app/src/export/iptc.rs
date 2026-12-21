//! IPTC IIM carried by TIFF or by a Photoshop image resource in JPEG.
use super::{Result, exif};
use std::{
    fmt::Write as _,
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom, Write},
    path::Path,
};

const PHOTOSHOP: &[u8] = b"Photoshop 3.0\0";

pub(super) struct Iptc(Vec<u8>);

impl Iptc {
    pub fn from_source(path: &Path) -> Option<Self> {
        if let Some(iptc) = read_jpeg(path) {
            return Some(iptc);
        }
        let mut tags = exif::iptc_tags(path)?;
        if let Some(mut value) = tags.remove(&33723) {
            if let Some(len) = iim_length(&value.bytes) {
                value.bytes.truncate(len);
                return Some(Self(value.bytes));
            }
            if value.kind == 4 {
                for word in value.bytes.chunks_exact_mut(4) {
                    word.reverse();
                }
                if let Some(len) = iim_length(&value.bytes) {
                    value.bytes.truncate(len);
                    return Some(Self(value.bytes));
                }
            }
        }
        Self::from_resources(&tags.get(&34377)?.bytes)
    }

    fn from_resources(mut blocks: &[u8]) -> Option<Self> {
        while blocks.starts_with(b"8BIM") {
            let id = blocks.get(4..6)?;
            let name = usize::from(*blocks.get(6)?) + 1;
            let length_pos = 6 + name.next_multiple_of(2);
            let size = u32::from_be_bytes(blocks.get(length_pos..length_pos + 4)?.try_into().ok()?)
                as usize;
            let start = length_pos + 4;
            let end = start.checked_add(size)?;
            if id == [4, 4] {
                let data = blocks.get(start..end)?;
                return Some(Self(data[..iim_length(data)?].to_vec()));
            }
            blocks = blocks.get(end.checked_add(size % 2)?..)?;
        }
        None
    }

    fn resource(&self) -> Vec<u8> {
        let mut packet = b"8BIM\x04\x04\0\0".to_vec();
        packet.extend_from_slice(&(self.0.len() as u32).to_be_bytes());
        packet.extend_from_slice(&self.0);
        packet.resize(packet.len().next_multiple_of(2), 0);
        packet
    }

    pub fn write_jpeg(&self, writer: &mut impl Write, jpeg: &[u8]) -> Result<()> {
        let resource = self.resource();
        let size = u16::try_from(2 + PHOTOSHOP.len() + resource.len())
            .map_err(|_| "IPTC packet is too large for JPEG")?;
        // Exiv2 inserts the Photoshop APP13 after the ICC APP2 markers.
        let mut pos = 2;
        while matches!(jpeg.get(pos..pos + 2), Some([0xff, 0xe0..=0xef])) {
            let length = u16::from_be_bytes([jpeg[pos + 2], jpeg[pos + 3]]);
            pos += 2 + usize::from(length);
        }
        writer.write_all(&jpeg[..pos])?;
        writer.write_all(&[0xff, 0xed])?;
        writer.write_all(&size.to_be_bytes())?;
        writer.write_all(PHOTOSHOP)?;
        writer.write_all(&resource)?;
        writer.write_all(&jpeg[pos..])?;
        Ok(())
    }

    pub fn png_text(&self) -> String {
        let resource = self.resource();
        let mut text = format!("\niptc\n{:8}", resource.len());
        for row in resource.chunks(36) {
            text.push('\n');
            for byte in row {
                let _ = write!(text, "{byte:02x}");
            }
        }
        text.push('\n');
        text
    }

    pub fn tiff_data(&self) -> Vec<u8> {
        let mut aligned = self.0.clone();
        aligned.resize(aligned.len().next_multiple_of(4), 0);
        aligned
    }
}

fn read_jpeg(path: &Path) -> Option<Iptc> {
    let mut file = BufReader::new(File::open(path).ok()?);
    let mut marker = [0; 2];
    file.read_exact(&mut marker).ok()?;
    if marker != [0xff, 0xd8] {
        return None;
    }
    loop {
        file.read_exact(&mut marker).ok()?;
        if marker[0] != 0xff {
            return None;
        }
        while marker[1] == 0xff {
            file.read_exact(&mut marker[1..]).ok()?;
        }
        if matches!(marker[1], 0xda | 0xd9) {
            return None;
        }
        let mut length = [0; 2];
        file.read_exact(&mut length).ok()?;
        let length = usize::from(u16::from_be_bytes(length).checked_sub(2)?);
        if marker[1] == 0xed {
            let mut bytes = vec![0; length];
            file.read_exact(&mut bytes).ok()?;
            if let Some(iptc) = bytes.strip_prefix(PHOTOSHOP).and_then(Iptc::from_resources) {
                return Some(iptc);
            }
        } else {
            file.seek(SeekFrom::Current(length as i64)).ok()?;
        }
    }
}

fn iim_length(data: &[u8]) -> Option<usize> {
    let mut pos = 0usize;
    while data.get(pos) == Some(&0x1c) {
        let size = u16::from_be_bytes(data.get(pos + 3..pos + 5)?.try_into().ok()?);
        pos += 5;
        let length = if size & 0x8000 == 0 {
            usize::from(size)
        } else {
            let words = usize::from(size & 0x7fff);
            if !(1..=4).contains(&words) {
                return None;
            }
            let mut extended = [0; 4];
            extended[4 - words..].copy_from_slice(data.get(pos..pos + words)?);
            pos += words;
            u32::from_be_bytes(extended) as usize
        };
        pos = pos.checked_add(length)?;
    }
    let trailing = data.get(pos..)?;
    (pos != 0 && trailing.len() < 4 && trailing.iter().all(|&byte| byte == 0)).then_some(pos)
}
