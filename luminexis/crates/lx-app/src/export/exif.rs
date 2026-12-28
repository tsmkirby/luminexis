//! Read camera EXIF, including maker notes, for export.
use super::{Metadata, OutputProfile, Settings};
use lx_exiv2::tiff::image::decode_exif;
use lx_exiv2::value::ByteOrder;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::Path,
};

pub(super) const PHOTO: u16 = 0x8769;
pub(super) const GPS: u16 = 0x8825;
pub(super) const INTEROP: u16 = 0xa005;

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

#[derive(Clone)]
pub(super) struct Value {
    pub kind: u16,
    // Values use native order. Rational components are stored as two independent u32s.
    pub bytes: Vec<u8>,
}

pub(super) type Ifd = BTreeMap<u16, Value>;

#[derive(Clone)]
pub(super) struct Exif {
    pub image: Ifd,
    pub photo: Ifd,
    pub gps: Ifd,
    pub interop: Ifd,
}

fn skip_image_tag(tag: u16) -> bool {
    matches!(
        tag,
        0x00fe
            | 0x00ff
            | 0x0100
            | 0x0101
            | 0x0102
            | 0x0103
            | 0x0106
            | 0x0107
            | 0x010a
            | 0x0111
            | 0x0115
            | 0x0116
            | 0x0117
            | 0x011c
            | 0x0122
            | 0x0140
            | 0x0141
            | 0x0142
            | 0x0144
            | 0x0145
            | 0x014a
            // Where the RAW file keeps its embedded JPEG preview.
            | 0x0200..=0x0209
            | 0x8769
            | 0x013b
            | 0x02bc
            | 0x8825
            | 0x83bb
            | 0x828d
            | 0x828e
            | 0x8649
            | 0x8824
            | 0x9211
            | 0x9212
            | 0x9215
            | 0x9216
            | 0xc612
            | 0xc613
            | 0xc614
            | 0xc61d
            | 0xc61e
            | 0xc61f
            | 0xc620
            | 0xc621
            | 0xc622
            | 0xc623
            | 0xc624
            | 0xc625
            | 0xc626
            | 0xc627
            | 0xc628
            | 0xc629
            | 0xc62a
            | 0xc62b
            | 0xc62c
            | 0xc62d
            | 0xc62e
            | 0xc62f
            | 0xc630
            | 0xc631
            | 0xc632
            | 0xc633
            | 0xc634
            | 0xc635
            | 0xc65a
            | 0xc65b
            | 0xc65c
            | 0xc65d
            | 0xc68b
            | 0xc68c
            | 0xc68d
            | 0xc68e
            | 0xc68f
            | 0xc690
            | 0xc691
            | 0xc692
            | 0xc693
            | 0xc6f3
            | 0xc6f4
            | 0xc6f5
            | 0xc6f6
            | 0xc6f7
            | 0xc6f8
            | 0xc6f9
            | 0xc6fa
            | 0xc6fb
            | 0xc6fc
            | 0xc740
            | 0xc741
            | 0xc74e
            | 0xc761
    )
}

/// Tags that describe the pixels of the RAW file or its preview. In a TIFF they
/// would describe ours, wrongly: strict readers refuse the file.
pub(super) fn describes_tiff_pixels(tag: u16) -> bool {
    skip_image_tag(tag) || matches!(tag, 0x0152..=0x0156 | 0x015b | 0x0211..=0x0214)
}

#[test]
fn preview_layout_never_reaches_an_export() {
    for tag in [0x0201, 0x0202] {
        assert!(skip_image_tag(tag), "{tag:#x} points into the RAW file");
    }
    for tag in [0x0201, 0x0202, 0x0211, 0x0212, 0x0213] {
        assert!(describes_tiff_pixels(tag), "{tag:#x}");
    }
    for tag in [0x010f, 0x0110, 0x0132] {
        assert!(!describes_tiff_pixels(tag), "{tag:#x} is about the photo");
    }
}

fn skip_photo_tag(tag: u16) -> bool {
    matches!(
        tag,
        0x8828
            | 0x9102
            | 0x9211
            | 0x9212
            | 0x9214
            | 0x9215
            | 0x9286
            | 0xa20c
            | 0xa217
            | 0xa302
            | 0xa40b
    )
}

fn from_datum(datum: &lx_exiv2::metadata::ExifDatum) -> Option<Value> {
    let value = datum.value()?;
    let kind = u16::try_from(value.type_id().0).ok()?;
    if tiff_width(kind).is_none() {
        return None;
    }
    let mut bytes = value.copy(ByteOrder::Little).into_owned();
    if NATIVE != Order::Little {
        if let Some((_, word)) = tiff_width(kind) {
            swap_words(&mut bytes, word, Order::Little);
        }
    }
    Some(Value { kind, bytes })
}

/// Maker notes are copied verbatim, so an oversized note cannot fit a JPEG
/// APP1 segment. darktable writes a rewritten, smaller note; the export must
/// never fail on a source whose note is simply too large.
const MAKER_NOTE: u16 = 0x927c;

/// The largest EXIF payload a JPEG APP1 segment can carry, less "Exif\0\0".
pub(super) const JPEG_EXIF_BUDGET: usize = 65_533 - 6;

fn decode_export_ifds(bytes: &[u8]) -> Option<(Ifd, Ifd, Ifd, Ifd)> {
    let decoded = decode_exif(bytes).ok()?;
    let mut image = Ifd::new();
    let mut photo = Ifd::new();
    let mut gps = Ifd::new();
    let mut interop = Ifd::new();
    decoded.visit_exif(|datum| {
        let Some(value) = from_datum(datum) else {
            return;
        };
        let group = datum.key().group().name;
        let tag = datum.key().tag();
        match group {
            "Image" | "Image2" | "Image3" if !skip_image_tag(tag) && !image.contains_key(&tag) => {
                image.insert(tag, value);
            }
            "Photo" if !skip_photo_tag(tag) && !photo.contains_key(&tag) => {
                photo.insert(tag, value);
            }
            "GPSInfo" | "Gps" if !gps.contains_key(&tag) => {
                gps.insert(tag, value);
            }
            "Iop" if !interop.contains_key(&tag) => {
                interop.insert(tag, value);
            }
            "SubImage1" if matches!(tag, 0x7032 | 0x7035 | 0x7037) && !image.contains_key(&tag) => {
                image.insert(tag, value);
            }
            _ => {}
        }
    });
    if let Some(note) = photo.get(&0x927c).cloned() {
        let make = image.get(&0x010f).map(|value| value.bytes.as_slice());
        photo.insert(
            0x927c,
            Value {
                kind: note.kind,
                bytes: compact_maker_note(make, note.bytes),
            },
        );
    }
    if image.is_empty() && photo.is_empty() && gps.is_empty() {
        None
    } else {
        Some((image, photo, gps, interop))
    }
}

/// Drop embedded preview JPEGs from maker notes so the export blob matches
/// darktable's rewritten MakerNote and still fits in a JPEG APP1 segment.
fn compact_maker_note(make: Option<&[u8]>, note: Vec<u8>) -> Vec<u8> {
    if make.is_some_and(|make| make.starts_with(b"NIKON")) {
        if let Some(stripped) = strip_nikon_preview(&note) {
            return stripped;
        }
    }
    note
}

fn strip_nikon_preview(note: &[u8]) -> Option<Vec<u8>> {
    if note.len() < 18 || !note.starts_with(b"Nikon\0") {
        return None;
    }
    let tiff = 10usize;
    let order = match note.get(tiff..tiff + 4)? {
        b"II*\0" => Order::Little,
        b"MM\0*" => Order::Big,
        _ => return None,
    };
    let ifd =
        tiff.checked_add(order.u32(note.get(tiff + 4..tiff + 8)?.try_into().ok()?) as usize)?;
    let preview = nikon_preview_ifd(note, order, tiff, ifd)?;
    let (jpeg_rel, jpeg_len) = preview_jpeg(note, order, preview)?;
    let jpeg_abs = tiff.checked_add(jpeg_rel)?;
    let jpeg_end = jpeg_abs.checked_add(jpeg_len)?;
    if jpeg_len == 0 || jpeg_end > note.len() {
        return None;
    }
    let mut stripped = Vec::with_capacity(note.len() - jpeg_len);
    stripped.extend_from_slice(&note[..jpeg_abs]);
    stripped.extend_from_slice(&note[jpeg_end..]);
    relocate_nikon_offsets(&mut stripped, order, tiff, ifd, jpeg_rel, jpeg_len)?;
    drop_preview_jpeg_offset(&mut stripped, order, tiff, ifd)?;
    Some(stripped)
}

fn drop_preview_jpeg_offset(note: &mut [u8], order: Order, tiff: usize, ifd: usize) -> Option<()> {
    let preview = nikon_preview_ifd(note, order, tiff, ifd)?;
    let count = usize::from(order.u16(note.get(preview..preview + 2)?.try_into().ok()?));
    let mut kept = Vec::new();
    for index in 0..count {
        let entry = preview + 2 + index * 12;
        let tag = order.u16(note.get(entry..entry + 2)?.try_into().ok()?);
        if tag != 0x0201 {
            kept.extend_from_slice(note.get(entry..entry + 12)?);
        }
    }
    let next = note
        .get(preview + 2 + count * 12..preview + 6 + count * 12)
        .unwrap_or(&[0, 0, 0, 0]);
    let mut rewritten = Vec::with_capacity(2 + kept.len() + 4);
    rewritten.extend_from_slice(&order.encode_u16((kept.len() / 12) as u16));
    rewritten.extend_from_slice(&kept);
    rewritten.extend_from_slice(next);
    note[preview..preview + rewritten.len()].copy_from_slice(&rewritten);
    Some(())
}

fn nikon_preview_ifd(note: &[u8], order: Order, tiff: usize, ifd: usize) -> Option<usize> {
    let count = usize::from(order.u16(note.get(ifd..ifd + 2)?.try_into().ok()?));
    for index in 0..count {
        let entry = ifd + 2 + index * 12;
        let tag = order.u16(note.get(entry..entry + 2)?.try_into().ok()?);
        if tag == 0x0011 {
            let offset = order.u32(note.get(entry + 8..entry + 12)?.try_into().ok()?) as usize;
            return tiff.checked_add(offset);
        }
    }
    None
}

fn preview_jpeg(note: &[u8], order: Order, preview: usize) -> Option<(usize, usize)> {
    let count = usize::from(order.u16(note.get(preview..preview + 2)?.try_into().ok()?));
    let mut offset = None;
    let mut length = None;
    for index in 0..count {
        let entry = preview + 2 + index * 12;
        let tag = order.u16(note.get(entry..entry + 2)?.try_into().ok()?);
        let value = order.u32(note.get(entry + 8..entry + 12)?.try_into().ok()?) as usize;
        match tag {
            0x0201 => offset = Some(value),
            0x0202 => length = Some(value),
            _ => {}
        }
    }
    Some((offset?, length?))
}

fn relocate_nikon_offsets(
    note: &mut [u8],
    order: Order,
    tiff: usize,
    ifd: usize,
    jpeg_rel: usize,
    jpeg_len: usize,
) -> Option<()> {
    relocate_ifd_offsets(note, order, tiff, ifd, jpeg_rel, jpeg_len)?;
    if let Some(preview) = nikon_preview_ifd(note, order, tiff, ifd) {
        relocate_ifd_offsets(note, order, tiff, preview, jpeg_rel, jpeg_len)?;
    }
    Some(())
}

fn relocate_ifd_offsets(
    note: &mut [u8],
    order: Order,
    tiff: usize,
    ifd: usize,
    jpeg_rel: usize,
    jpeg_len: usize,
) -> Option<()> {
    let count = usize::from(order.u16(note.get(ifd..ifd + 2)?.try_into().ok()?));
    for index in 0..count {
        let entry = ifd + 2 + index * 12;
        let kind = order.u16(note.get(entry + 2..entry + 4)?.try_into().ok()?);
        let count = order.u32(note.get(entry + 4..entry + 8)?.try_into().ok()?) as usize;
        let (width, _) = tiff_width(kind)?;
        let size = count.checked_mul(width)?;
        if size > 4 {
            let field = entry + 8;
            let offset = order.u32(note.get(field..field + 4)?.try_into().ok()?) as usize;
            if offset > jpeg_rel {
                let relocated = offset.checked_sub(jpeg_len)?;
                note[field..field + 4].copy_from_slice(&encode_u32(relocated as u32, order));
            }
        }
        let tag = order.u16(note.get(entry..entry + 2)?.try_into().ok()?);
        if tag == 0x0011 {
            let field = entry + 8;
            let offset = order.u32(note.get(field..field + 4)?.try_into().ok()?) as usize;
            if offset > jpeg_rel {
                let relocated = offset.checked_sub(jpeg_len)?;
                note[field..field + 4].copy_from_slice(&encode_u32(relocated as u32, order));
            }
        }
    }
    let next_at = ifd + 2 + count * 12;
    if next_at + 4 <= note.len() {
        let next = order.u32(note.get(next_at..next_at + 4)?.try_into().ok()?) as usize;
        if next > jpeg_rel {
            let relocated = next.checked_sub(jpeg_len)?;
            note[next_at..next_at + 4].copy_from_slice(&encode_u32(relocated as u32, order));
        }
    }
    let _ = tiff;
    Some(())
}

impl Exif {
    pub fn from_source(
        path: &Path,
        settings: &Settings,
        metadata: &Metadata,
        w: u32,
        h: u32,
    ) -> Option<Self> {
        let source = fs::read(path)
            .ok()
            .and_then(|bytes| decode_export_ifds(&bytes));
        let (mut image, mut photo, mut gps, interop) = source.unwrap_or_default();
        if settings.strip_gps
            || metadata.gps_override
            || !gps.contains_key(&2)
            || !gps.contains_key(&4)
        {
            gps.clear();
        }
        if metadata.gps_override && !settings.strip_gps {
            if let Some((lat, lon)) = metadata.gps.and_then(|(lat, lon)| {
                lx_library::Coordinate::new(lat, lon)
                    .map(|point| (point.latitude(), point.longitude()))
            }) {
                gps.insert(
                    0,
                    Value {
                        kind: 1,
                        bytes: vec![2, 3, 0, 0],
                    },
                );
                gps.insert(1, ascii(if lat < 0. { "S" } else { "N" }));
                gps.insert(2, gps_angle(lat));
                gps.insert(3, ascii(if lon < 0. { "W" } else { "E" }));
                gps.insert(4, gps_angle(lon));
            }
        }
        image.remove(&GPS);
        image.remove(&PHOTO);
        photo.remove(&INTEROP);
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
        image.insert(0x00fe, long(1));
        image.insert(0x0112, short(1));
        image.insert(0x0128, short(2));
        for tag in [0x011a, 0x011b] {
            image.insert(
                tag,
                Value {
                    kind: 10,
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
        if let Some(value) = photo.get(&0x9291).cloned() {
            if value.kind == 2 {
                let digits: String = value
                    .bytes
                    .iter()
                    .copied()
                    .take_while(|byte| *byte != 0)
                    .map(char::from)
                    .collect();
                if (1..=2).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()) {
                    let millis = digits.parse::<u32>().unwrap_or(0) * 10;
                    photo.insert(0x9291, ascii(&format!("{millis:03}")));
                }
            }
        }
        if let Some(rating) = metadata.rating {
            image.insert(
                0x4746,
                Value {
                    kind: 9,
                    bytes: i32::from(rating).saturating_add(1).to_ne_bytes().to_vec(),
                },
            );
        } else {
            image.insert(
                0x4746,
                Value {
                    kind: 9,
                    bytes: 1i32.to_ne_bytes().to_vec(),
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
        Some(Self {
            image,
            photo,
            gps,
            interop,
        })
    }

    pub fn packet(self, big_endian: bool) -> Vec<u8> {
        self.packet_within(big_endian, usize::MAX)
    }

    /// Serialize the packet, dropping the maker note if it alone would not fit
    /// `budget`. darktable rewrites the note with Exiv2 and stays small; a
    /// verbatim copy of a large vendor note cannot fit a JPEG APP1 segment, and
    /// a missing note is far better than a failed export.
    pub fn packet_within(self, big_endian: bool, budget: usize) -> Vec<u8> {
        let bytes = self.clone().write(big_endian);
        if bytes.len() <= budget {
            return bytes;
        }
        let mut without_note = self;
        if without_note.photo.remove(&MAKER_NOTE).is_none() {
            return bytes;
        }
        without_note.write(big_endian)
    }

    fn write(mut self, big_endian: bool) -> Vec<u8> {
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
        if !self.interop.is_empty() {
            self.photo.insert(INTEROP, long(0));
        }
        let photo_field = ifd_field(&self.image, PHOTO);
        write_ifd(&self.image, &mut bytes, order);
        let offset = bytes.len() as u32;
        bytes[photo_field..photo_field + 4].copy_from_slice(&encode_u32(offset, order));
        let interop_field = if self.interop.is_empty() {
            None
        } else {
            Some(ifd_field(&self.photo, INTEROP))
        };
        write_ifd(&self.photo, &mut bytes, order);
        if let Some(field) = interop_field {
            let offset = bytes.len() as u32;
            bytes[field..field + 4].copy_from_slice(&encode_u32(offset, order));
            write_ifd(&self.interop, &mut bytes, order);
        }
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
            .into_iter()
            .flat_map(u32::to_ne_bytes)
            .collect(),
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
