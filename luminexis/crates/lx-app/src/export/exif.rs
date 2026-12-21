//! Read standard camera EXIF with bounded random access to the original.
use super::{Metadata, OutputProfile, Settings};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

pub(super) const PHOTO: u16 = 0x8769;
pub(super) const GPS: u16 = 0x8825;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    Little,
    Big,
}

const NATIVE: Order = if cfg!(target_endian = "little") {
    Order::Little
} else {
    Order::Big
};

impl Order {
    fn u16(self, bytes: [u8; 2]) -> u16 {
        match self {
            Self::Little => u16::from_le_bytes(bytes),
            Self::Big => u16::from_be_bytes(bytes),
        }
    }

    fn u32(self, bytes: [u8; 4]) -> u32 {
        match self {
            Self::Little => u32::from_le_bytes(bytes),
            Self::Big => u32::from_be_bytes(bytes),
        }
    }

    fn encode_u16(self, value: u16) -> [u8; 2] {
        match self {
            Self::Little => value.to_le_bytes(),
            Self::Big => value.to_be_bytes(),
        }
    }
}

pub(super) struct Value {
    pub kind: u16,
    // Values use native order. Rational components are stored as two independent u32s.
    pub bytes: Vec<u8>,
}

pub(super) type Ifd = BTreeMap<u16, Value>;

pub(super) struct Exif {
    pub image: Ifd,
    pub photo: Ifd,
    pub gps: Ifd,
}

impl Exif {
    pub fn from_source(
        path: &Path,
        settings: &Settings,
        metadata: &Metadata,
        w: u32,
        h: u32,
    ) -> Option<Self> {
        let source = Tiff::open(path).and_then(|(mut reader, root)| {
            let mut image = reader.ifd(root, image_tag)?;
            let photo = reader.sub_ifd(&mut image, PHOTO, photo_tag);
            let gps = if !settings.strip_gps && !metadata.gps_override {
                reader.sub_ifd(&mut image, GPS, |tag| tag <= 0x001f)
            } else {
                Ifd::new()
            };
            Some((image, photo, gps))
        });
        let (mut image, mut photo, mut gps) = source.unwrap_or_default();
        if metadata.gps_override && !settings.strip_gps {
            if let Some((lat, lon)) = metadata.gps.and_then(|(lat, lon)| {
                lx_library::Coordinate::new(lat, lon).map(|point| (point.latitude(), point.longitude()))
            }) {
                gps.insert(0, Value { kind: 1, bytes: vec![2, 3, 0, 0] });
                gps.insert(1, ascii(if lat < 0. { "S" } else { "N" }));
                gps.insert(2, gps_angle(lat));
                gps.insert(3, ascii(if lon < 0. { "W" } else { "E" }));
                gps.insert(4, gps_angle(lon));
            }
        }
        image.remove(&GPS);
        if image.is_empty() && photo.is_empty() && gps.is_empty() {
            return None;
        }
        image.insert(0x010e, ascii(""));
        image.insert(
            0x8298,
            ascii(if metadata.copyright.is_ascii() {
                &metadata.copyright
            } else {
                ""
            }),
        );
        if !metadata.creator.is_empty() && metadata.creator.is_ascii() {
            image.insert(0x013b, ascii(&metadata.creator));
        }
        image.insert(0x0112, short(1));
        image.insert(0x0128, short(2));
        for tag in [0x011a, 0x011b] {
            image.insert(
                tag,
                Value {
                    kind: 5,
                    bytes: [settings.ppi, 1]
                        .into_iter()
                        .flat_map(u32::to_ne_bytes)
                        .collect(),
                },
            );
        }
        image.insert(0x0131, ascii("darktable 5.6.2"));
        image.insert(0x0132, ascii(&local_timestamp()));
        if let Some(date) = metadata.capture_time() {
            let timestamp = date.format("%Y:%m:%d %H:%M:%S").to_string();
            image.insert(0x9003, ascii(&timestamp));
            photo.insert(0x9003, ascii(&timestamp));
            photo.remove(&0x9291);
            if date.timestamp_subsec_millis() != 0 {
                photo.insert(
                    0x9291,
                    ascii(&format!("{:03}", date.timestamp_subsec_millis())),
                );
            }
        } else if let Some(value) = photo.get(&0x9003).filter(|value| value.kind == 2) {
            image.insert(
                0x9003,
                Value {
                    kind: value.kind,
                    bytes: value.bytes.clone(),
                },
            );
        }
        let color_space = if settings.profile == OutputProfile::Srgb {
            1
        } else {
            u16::MAX
        };
        photo.insert(0xa001, short(color_space));
        photo.insert(0xa002, long(w));
        photo.insert(0xa003, long(h));
        Some(Self { image, photo, gps })
    }

    pub fn packet(mut self, big_endian: bool) -> Vec<u8> {
        let order = if big_endian {
            Order::Big
        } else {
            Order::Little
        };
        let mut bytes = match order {
            Order::Little => b"II*\0\x08\0\0\0".to_vec(),
            Order::Big => b"MM\0*\0\0\0\x08".to_vec(),
        };
        self.image.insert(PHOTO, long(0));
        if !self.gps.is_empty() {
            self.image.insert(GPS, long(0));
        }
        let photo_field = ifd_field(&self.image, PHOTO);
        write_ifd(&self.image, &mut bytes, order);
        let offset = bytes.len() as u32;
        bytes[photo_field..photo_field + 4].copy_from_slice(&encode_u32(offset, order));
        write_ifd(&self.photo, &mut bytes, order);
        if !self.gps.is_empty() {
            let field = ifd_field(&self.image, GPS);
            let offset = bytes.len() as u32;
            bytes[field..field + 4].copy_from_slice(&encode_u32(offset, order));
            write_ifd(&self.gps, &mut bytes, order);
        }
        bytes
    }
}

#[cfg(windows)]
fn local_timestamp() -> String {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
    let mut local = SYSTEMTIME::default();
    // GetLocalTime initializes the calendar fields of the supplied structure.
    unsafe { GetLocalTime(&mut local) };
    format!(
        "{:04}:{:02}:{:02} {:02}:{:02}:{:02}",
        local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute, local.wSecond
    )
}

#[cfg(not(windows))]
fn local_timestamp() -> String {
    let utc: chrono::DateTime<chrono::Utc> = std::time::SystemTime::now().into();
    utc.format("%Y:%m:%d %H:%M:%S").to_string()
}

fn locate(file: &mut File, end: u64) -> Option<(u64, u64)> {
    let mut signature = [0; 16];
    read_at(file, 0, &mut signature)?;
    if signature.starts_with(b"II") || signature.starts_with(b"MM") {
        return Some((0, end));
    }
    let (start, end) = if &signature == b"FUJIFILMCCD-RAW " {
        let mut extent = [0; 8];
        read_at(file, 84, &mut extent)?;
        let start = u64::from(u32::from_be_bytes(extent[..4].try_into().ok()?));
        let length = u64::from(u32::from_be_bytes(extent[4..].try_into().ok()?));
        (start, end.min(start + length))
    } else {
        (0, end)
    };
    let mut soi = [0; 2];
    read_at(file, start, &mut soi)?;
    if soi != [0xff, 0xd8] {
        return None;
    }
    let mut start = start + 2;
    while start + 4 <= end {
        let mut marker = [0; 4];
        read_at(file, start, &mut marker)?;
        match marker[..2] {
            [0xff, 0xff] => {
                start += 1;
                continue;
            }
            [0xff, 0xda | 0xd9] => return None,
            [0xff, _] => (),
            _ => return None,
        }
        let length = u64::from(u16::from_be_bytes([marker[2], marker[3]]));
        let next = start + 2 + length;
        if length < 2 || next > end {
            return None;
        }
        if marker[1] == 0xe1 && length >= 8 {
            let mut id = [0; 6];
            read_at(file, start + 4, &mut id)?;
            if &id == b"Exif\0\0" {
                return Some((start + 10, next));
            }
        }
        start = next;
    }
    None
}

fn read_at(file: &mut File, position: u64, bytes: &mut [u8]) -> Option<()> {
    file.seek(SeekFrom::Start(position)).ok()?;
    file.read_exact(bytes).ok()
}

struct Tiff {
    file: File,
    base: u64,
    end: u64,
    order: Order,
}

pub(super) fn iptc_tags(path: &Path) -> Option<Ifd> {
    let (mut reader, root) = Tiff::open(path)?;
    reader.ifd(root, |tag| matches!(tag, 33723 | 34377))
}

impl Tiff {
    fn open(path: &Path) -> Option<(Self, u32)> {
        let mut file = File::open(path).ok()?;
        let end = file.metadata().ok()?.len();
        let (base, end) = locate(&mut file, end)?;
        if end - base < 8 {
            return None;
        }
        let mut header = [0; 8];
        read_at(&mut file, base, &mut header)?;
        let order = match &header[..4] {
            b"II\x2a\0" | b"IIRO" | b"IIRS" | b"IIU\0" => Order::Little,
            b"MM\0\x2a" | b"MMOR" => Order::Big,
            _ => return None,
        };
        let root = order.u32(header[4..].try_into().ok()?);
        Some((
            Self {
                file,
                base,
                end,
                order,
            },
            root,
        ))
    }

    fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Option<()> {
        let start = self.base + u64::from(offset);
        if start.checked_add(bytes.len() as u64)? > self.end {
            return None;
        }
        read_at(&mut self.file, start, bytes)
    }

    fn ifd(&mut self, offset: u32, include: impl Fn(u16) -> bool) -> Option<Ifd> {
        let mut count = [0; 2];
        self.read(offset, &mut count)?;
        let mut directory = vec![0; usize::from(self.order.u16(count)) * 12];
        self.read(offset.checked_add(2)?, &mut directory)?;
        let mut tags = Ifd::new();
        for entry in directory.chunks_exact(12) {
            let tag = self.order.u16(entry[..2].try_into().ok()?);
            if !include(tag) || tags.contains_key(&tag) {
                continue;
            }
            let kind = self.order.u16(entry[2..4].try_into().ok()?);
            let Some((width, word)) = tiff_width(kind) else {
                continue;
            };
            let count = self.order.u32(entry[4..8].try_into().ok()?) as usize;
            let Some(length) = count.checked_mul(width).filter(|n| *n <= 16_384) else {
                continue;
            };
            let field: [u8; 4] = entry[8..12].try_into().ok()?;
            let mut bytes = if length <= 4 {
                field[..length].to_vec()
            } else {
                let mut bytes = vec![0; length];
                if self.read(self.order.u32(field), &mut bytes).is_none() {
                    continue;
                }
                bytes
            };
            swap_words(&mut bytes, word, self.order);
            tags.insert(tag, Value { kind, bytes });
        }
        Some(tags)
    }

    fn sub_ifd(&mut self, parent: &mut Ifd, tag: u16, include: impl Fn(u16) -> bool) -> Ifd {
        parent
            .remove(&tag)
            .and_then(|value| {
                if !matches!(value.kind, 4 | 13) {
                    return None;
                }
                self.ifd(u32::from_ne_bytes(value.bytes.try_into().ok()?), include)
            })
            .unwrap_or_default()
    }
}

fn image_tag(tag: u16) -> bool {
    matches!(tag, 0x010f | 0x0110 | 0x0132 | PHOTO | GPS)
}

fn photo_tag(tag: u16) -> bool {
    // Standard EXIF values that are independent of the RAW image layout and maker offsets.
    matches!(tag, 0x829a | 0x829d | 0x8822 | 0x8827 | 0x8830..=0x8835 | 0x9000 |
        0x9003 | 0x9004 | 0x9010..=0x9012 | 0x9101 | 0x9102 | 0x9201..=0x920a |
        0x9290..=0x9292 | 0xa000 | 0xa20b | 0xa20e..=0xa210 | 0xa214 | 0xa217 |
        0xa300 | 0xa301 | 0xa401..=0xa40c | 0xa420 | 0xa430..=0xa435 | 0xa460..=0xa462)
}

fn tiff_width(kind: u16) -> Option<(usize, usize)> {
    Some(match kind {
        1 | 2 | 6 | 7 => (1, 1),
        3 | 8 => (2, 2),
        4 | 9 | 11 | 13 => (4, 4),
        5 | 10 => (8, 4),
        12 => (8, 8),
        _ => return None,
    })
}

fn swap_words(bytes: &mut [u8], word: usize, order: Order) {
    if word > 1 && order != NATIVE {
        bytes
            .chunks_exact_mut(word)
            .for_each(|chunk| chunk.reverse());
    }
}

fn gps_angle(angle: f64) -> Value {
    let total = (angle.abs() * 3_600_000_000.).round() as u64;
    let degrees = (total / 3_600_000_000) as u32;
    let minutes = (total % 3_600_000_000 / 60_000_000) as u32;
    let seconds = (total % 60_000_000) as u32;
    Value {
        kind: 5,
        bytes: [degrees, 1, minutes, 1, seconds, 1_000_000]
            .into_iter().flat_map(u32::to_ne_bytes).collect(),
    }
}

fn ascii(text: &str) -> Value {
    Value {
        kind: 2,
        bytes: text
            .as_bytes()
            .iter()
            .copied()
            .filter(|byte| *byte != 0)
            .chain([0])
            .collect(),
    }
}

fn short(number: u16) -> Value {
    Value {
        kind: 3,
        bytes: number.to_ne_bytes().to_vec(),
    }
}

fn long(number: u32) -> Value {
    Value {
        kind: 4,
        bytes: number.to_ne_bytes().to_vec(),
    }
}

fn encode_u32(number: u32, order: Order) -> [u8; 4] {
    match order {
        Order::Little => number.to_le_bytes(),
        Order::Big => number.to_be_bytes(),
    }
}

fn ifd_field(ifd: &Ifd, tag: u16) -> usize {
    let index = ifd.range(..tag).count();
    8 + 2 + index * 12 + 8
}

fn write_ifd(ifd: &Ifd, bytes: &mut Vec<u8>, order: Order) {
    let count = ifd.len() as u16;
    bytes.extend_from_slice(&order.encode_u16(count));
    let table = bytes.len();
    bytes.resize(table + ifd.len() * 12 + 4, 0);
    for (index, (&tag, value)) in ifd.iter().enumerate() {
        let (width, word) = tiff_width(value.kind).expect("supported TIFF type");
        let start = table + index * 12;
        let mut data = value.bytes.clone();
        swap_words(&mut data, word, order);
        let offset = bytes.len() as u32;
        let entry = &mut bytes[start..start + 12];
        entry[..2].copy_from_slice(&order.encode_u16(tag));
        entry[2..4].copy_from_slice(&order.encode_u16(value.kind));
        entry[4..8].copy_from_slice(&encode_u32((data.len() / width) as u32, order));
        if data.len() <= 4 {
            entry[8..8 + data.len()].copy_from_slice(&data);
        } else {
            entry[8..12].copy_from_slice(&encode_u32(offset, order));
            bytes.extend_from_slice(&data);
            bytes.resize(bytes.len().next_multiple_of(2), 0);
        }
    }
}
