// SPDX-License-Identifier: GPL-2.0-or-later
//! In-process metadata, XMP and preview reading for the Library scan.
//! JPEG and classic TIFF scan tags use the port's IFD walker. Other containers
//! the EXIF decoder understands fall back to that decoder. Unsupported
//! containers return `Ok(None)` so the caller can fall back to another reader.

use crate::basicio::{BasicIo, FileIo};
use crate::jpeg;
use crate::tiff::image::decode_exif;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct ScanTags {
    pub make: String,
    pub model: String,
    pub lens: String,
    pub datetime_original: String,
    pub subsec_original: String,
    pub offset_original: String,
    pub exposure: String,
    pub aperture: String,
    pub iso: String,
    pub focal_length: String,
    pub pixel_x: String,
    pub pixel_y: String,
    pub image_width: String,
    pub image_length: String,
    pub orientation: String,
    pub gps_latitude: String,
    pub gps_latitude_ref: String,
    pub gps_longitude: String,
    pub gps_longitude_ref: String,
}

impl ScanTags {
    /// Recreate the `-PEkv` lines `parse_metadata` already consumes.
    pub fn as_exiv2_lines(&self) -> String {
        let mut out = String::new();
        let mut push = |key: &str, value: &str| {
            if !value.is_empty() {
                out.push_str(key);
                out.push(' ');
                out.push_str(value);
                out.push('\n');
            }
        };
        push("Exif.Image.Make", &self.make);
        push("Exif.Image.Model", &self.model);
        push("Exif.Photo.LensModel", &self.lens);
        push("Exif.Photo.DateTimeOriginal", &self.datetime_original);
        push("Exif.Photo.SubSecTimeOriginal", &self.subsec_original);
        push("Exif.Photo.OffsetTimeOriginal", &self.offset_original);
        push("Exif.Photo.ExposureTime", &self.exposure);
        push("Exif.Photo.FNumber", &self.aperture);
        push("Exif.Photo.ISOSpeedRatings", &self.iso);
        push("Exif.Photo.FocalLength", &self.focal_length);
        push("Exif.Photo.PixelXDimension", &self.pixel_x);
        push("Exif.Photo.PixelYDimension", &self.pixel_y);
        push("Exif.Image.ImageWidth", &self.image_width);
        push("Exif.Image.ImageLength", &self.image_length);
        push("Exif.Image.Orientation", &self.orientation);
        push("Exif.GPSInfo.GPSLatitude", &self.gps_latitude);
        push("Exif.GPSInfo.GPSLatitudeRef", &self.gps_latitude_ref);
        push("Exif.GPSInfo.GPSLongitude", &self.gps_longitude);
        push("Exif.GPSInfo.GPSLongitudeRef", &self.gps_longitude_ref);
        out
    }
}

#[derive(Clone, Debug)]
pub struct Preview {
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

fn read_all(path: &Path) -> io::Result<Vec<u8>> {
    let mut io = FileIo::new(path);
    io.open()?;
    let size = usize::try_from(io.size()?).map_err(|_| io::ErrorKind::InvalidInput)?;
    io.read_buffer(size)
}

fn supported_classic(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xff, 0xd8]) || classic::byte_order(bytes).is_some()
}

fn supported_native(bytes: &[u8]) -> bool {
    supported_classic(bytes)
        || bytes.starts_with(b"FUJIFILM")
        || bytes.get(4..12) == Some(b"ftypcrx ")
        || bytes.starts_with(b"\0MRM")
}

fn scan_key(key: &str) -> bool {
    matches!(
        key,
        "Exif.Image.Make"
            | "Exif.Image.Model"
            | "Exif.Photo.LensModel"
            | "Exif.Photo.DateTimeOriginal"
            | "Exif.Photo.SubSecTimeOriginal"
            | "Exif.Photo.OffsetTimeOriginal"
            | "Exif.Photo.ExposureTime"
            | "Exif.Photo.FNumber"
            | "Exif.Photo.ISOSpeedRatings"
            | "Exif.Photo.FocalLength"
            | "Exif.Photo.PixelXDimension"
            | "Exif.Photo.PixelYDimension"
            | "Exif.Image.ImageWidth"
            | "Exif.Image.ImageLength"
            | "Exif.Image.Orientation"
            | "Exif.GPSInfo.GPSLatitude"
            | "Exif.GPSInfo.GPSLatitudeRef"
            | "Exif.GPSInfo.GPSLongitude"
            | "Exif.GPSInfo.GPSLongitudeRef"
    )
}

fn printed_map(bytes: &[u8]) -> Option<HashMap<String, String>> {
    let decoded = decode_exif(bytes).ok()?;
    let mut tags = HashMap::new();
    decoded.visit_exif(|datum| {
        let key = datum.key().to_string();
        if !scan_key(&key) || tags.contains_key(&key) {
            return;
        }
        if let Ok(text) = datum.to_string() {
            let value = String::from_utf8_lossy(&text)
                .trim_end_matches('\0')
                .trim()
                .to_owned();
            if !value.is_empty() {
                tags.insert(key, value);
            }
        }
    });
    Some(tags)
}

fn take(tags: &HashMap<String, String>, key: &str) -> String {
    tags.get(key).cloned().unwrap_or_default()
}

fn collect_tags(bytes: &[u8]) -> Option<ScanTags> {
    if let Some(tags) = collect_tags_classic(bytes) {
        return Some(tags);
    }
    let tags = printed_map(bytes)?;
    Some(ScanTags {
        make: take(&tags, "Exif.Image.Make"),
        model: take(&tags, "Exif.Image.Model"),
        lens: take(&tags, "Exif.Photo.LensModel"),
        datetime_original: take(&tags, "Exif.Photo.DateTimeOriginal"),
        subsec_original: take(&tags, "Exif.Photo.SubSecTimeOriginal"),
        offset_original: take(&tags, "Exif.Photo.OffsetTimeOriginal"),
        exposure: take(&tags, "Exif.Photo.ExposureTime"),
        aperture: take(&tags, "Exif.Photo.FNumber"),
        iso: take(&tags, "Exif.Photo.ISOSpeedRatings"),
        focal_length: take(&tags, "Exif.Photo.FocalLength"),
        pixel_x: take(&tags, "Exif.Photo.PixelXDimension"),
        pixel_y: take(&tags, "Exif.Photo.PixelYDimension"),
        image_width: take(&tags, "Exif.Image.ImageWidth"),
        image_length: take(&tags, "Exif.Image.ImageLength"),
        orientation: take(&tags, "Exif.Image.Orientation"),
        gps_latitude: take(&tags, "Exif.GPSInfo.GPSLatitude"),
        gps_latitude_ref: take(&tags, "Exif.GPSInfo.GPSLatitudeRef"),
        gps_longitude: take(&tags, "Exif.GPSInfo.GPSLongitude"),
        gps_longitude_ref: take(&tags, "Exif.GPSInfo.GPSLongitudeRef"),
    })
}

fn printed(entries: &[classic::Entry<'_>], order: classic::ByteOrder, tag: u16) -> String {
    classic::find(entries, tag)
        .and_then(|entry| entry.print(order))
        .unwrap_or_default()
}

fn collect_tags_classic(tiff_bytes: &[u8]) -> Option<ScanTags> {
    let (order, first) = classic::byte_order(tiff_bytes)?;
    let ifds = classic::walk_ifds(tiff_bytes, order, first);
    let mut tags = ScanTags::default();
    let mut ifd0 = true;
    for (_, entries) in &ifds {
        if ifd0 {
            tags.make = printed(entries, order, 0x010F);
            tags.model = printed(entries, order, 0x0110);
            tags.orientation = printed(entries, order, 0x0112);
            tags.image_width = printed(entries, order, 0x0100);
            tags.image_length = printed(entries, order, 0x0101);
            ifd0 = false;
        }
        if tags.datetime_original.is_empty() {
            tags.datetime_original = printed(entries, order, 0x9003);
        }
        if tags.subsec_original.is_empty() {
            tags.subsec_original = printed(entries, order, 0x9291);
        }
        if tags.offset_original.is_empty() {
            tags.offset_original = printed(entries, order, 0x9011);
        }
        if tags.exposure.is_empty() {
            tags.exposure = printed(entries, order, 0x829A);
        }
        if tags.aperture.is_empty() {
            tags.aperture = printed(entries, order, 0x829D);
        }
        if tags.iso.is_empty() {
            tags.iso = printed(entries, order, 0x8827);
        }
        if tags.focal_length.is_empty() {
            tags.focal_length = printed(entries, order, 0x920A);
        }
        if tags.pixel_x.is_empty() {
            tags.pixel_x = printed(entries, order, 0xA002);
        }
        if tags.pixel_y.is_empty() {
            tags.pixel_y = printed(entries, order, 0xA003);
        }
        if tags.lens.is_empty() {
            tags.lens = printed(entries, order, 0xA434);
        }
        if tags.gps_latitude.is_empty() {
            tags.gps_latitude = printed(entries, order, 0x0002);
            tags.gps_latitude_ref = printed(entries, order, 0x0001);
            tags.gps_longitude = printed(entries, order, 0x0004);
            tags.gps_longitude_ref = printed(entries, order, 0x0003);
        }
    }
    Some(tags)
}

fn xmp_from_tiff(tiff_bytes: &[u8]) -> Option<String> {
    let (order, first) = classic::byte_order(tiff_bytes)?;
    let (entries, _) = classic::parse_ifd(tiff_bytes, order, first)?;
    let entry = classic::find(&entries, 700)?;
    let text = String::from_utf8_lossy(entry.data);
    let trimmed = text.trim_end_matches('\0').trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn jpeg_preview(bytes: &[u8], offset: usize, len: usize) -> Option<Preview> {
    let slice = bytes.get(offset..offset.checked_add(len)?)?;
    jpeg_preview_bytes(slice)
}

fn jpeg_preview_bytes(slice: &[u8]) -> Option<Preview> {
    if slice.len() < 4 || slice[0] != 0xff || slice[1] != 0xd8 {
        return None;
    }
    let (width, height) = jpeg::dimensions(slice).unwrap_or((0, 0));
    Some(Preview {
        mime: "image/jpeg",
        width,
        height,
        bytes: slice.to_vec(),
    })
}

fn slice_offset(parent: &[u8], child: &[u8]) -> Option<usize> {
    let parent_start = parent.as_ptr() as usize;
    let child_start = child.as_ptr() as usize;
    child_start
        .checked_sub(parent_start)
        .filter(|off| off + child.len() <= parent.len())
}

fn strip_preview(
    file: &[u8],
    order: classic::ByteOrder,
    entries: &[classic::Entry<'_>],
    tiff_base: usize,
) -> Option<Preview> {
    let compression = classic::find(entries, 0x0103).and_then(|e| e.u32(order, 0))?;
    if !matches!(compression, 6 | 7) {
        return None;
    }
    let offsets = classic::find(entries, 0x0111).or_else(|| classic::find(entries, 0x0201))?;
    let counts = classic::find(entries, 0x0117).or_else(|| classic::find(entries, 0x0202))?;
    if offsets.count == 0 || counts.count == 0 {
        return None;
    }
    let offset = offsets.u32(order, 0)? as usize;
    let mut total = 0usize;
    for i in 0..counts.count {
        total = total.checked_add(counts.u32(order, i)? as usize)?;
    }
    jpeg_preview(file, tiff_base + offset, total).or_else(|| jpeg_preview(file, offset, total))
}

fn collect_previews(file: &[u8], tiff_bytes: &[u8], tiff_base: usize) -> Vec<Preview> {
    let Some((order, first)) = classic::byte_order(tiff_bytes) else {
        return Vec::new();
    };
    let mut previews = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |preview: Preview| {
        let key = (preview.bytes.len(), preview.width, preview.height);
        if seen.insert(key) {
            previews.push(preview);
        }
    };
    for (_, entries) in classic::walk_ifds(tiff_bytes, order, first) {
        if let (Some(off), Some(len)) = (
            classic::find(&entries, 0x0201).and_then(|e| e.u32(order, 0)),
            classic::find(&entries, 0x0202).and_then(|e| e.u32(order, 0)),
        ) {
            if let Some(preview) = jpeg_preview(file, tiff_base + off as usize, len as usize)
                .or_else(|| jpeg_preview(file, off as usize, len as usize))
            {
                push(preview);
            }
        }
        if let Some(preview) = strip_preview(file, order, &entries, tiff_base) {
            push(preview);
        }
        if let Some(maker) = classic::find(&entries, 0x927C) {
            if let Some((n_order, preview_ifd, tiff_off)) = classic::nikon_preview_ifd(maker.data) {
                if let Some((preview_entries, _)) = classic::parse_ifd(
                    maker.data.get(tiff_off..).unwrap_or(&[]),
                    n_order,
                    preview_ifd,
                ) {
                    if let (Some(off), Some(len)) = (
                        classic::find(&preview_entries, 0x0201).and_then(|e| e.u32(n_order, 0)),
                        classic::find(&preview_entries, 0x0202).and_then(|e| e.u32(n_order, 0)),
                    ) {
                        if let Some(maker_off) = slice_offset(tiff_bytes, maker.data) {
                            let abs = tiff_base + maker_off + tiff_off + off as usize;
                            if let Some(preview) = jpeg_preview(file, abs, len as usize) {
                                push(preview);
                            }
                        }
                    }
                }
            }
        }
        if classic::find(&entries, 0x0103).and_then(|e| e.u32(order, 0)) == Some(1) {
            let width = classic::find(&entries, 0x0100)
                .and_then(|e| e.u32(order, 0))
                .unwrap_or(0);
            let height = classic::find(&entries, 0x0101)
                .and_then(|e| e.u32(order, 0))
                .unwrap_or(0);
            if width > 0 && height > 0 {
                push(Preview {
                    mime: "image/tiff",
                    width,
                    height,
                    bytes: Vec::new(),
                });
            }
        }
    }
    previews
}

fn tiff_payload(bytes: &[u8]) -> Option<(&[u8], usize)> {
    if let Some(jpeg) = jpeg::scan(bytes) {
        return jpeg.exif.map(|exif| (exif, jpeg.exif_offset));
    }
    if classic::byte_order(bytes).is_some() {
        return Some((bytes, 0));
    }
    None
}

/// Read scan tags. `Ok(None)` means this container is not handled yet.
pub fn scan_tags(path: &Path) -> io::Result<Option<ScanTags>> {
    Ok(scan_tags_in(&read_all(path)?))
}

/// [`scan_tags`] for a file whose content is already in memory.
pub fn scan_tags_in(bytes: &[u8]) -> Option<ScanTags> {
    if !supported_native(bytes) {
        return None;
    }
    if let Some(jpeg) = jpeg::scan(bytes) {
        if let Some(exif) = jpeg.exif {
            return collect_tags(exif).or_else(|| collect_tags(bytes));
        }
        return Some(ScanTags {
            pixel_x: jpeg.width.to_string(),
            pixel_y: jpeg.height.to_string(),
            image_width: jpeg.width.to_string(),
            image_length: jpeg.height.to_string(),
            orientation: "1".into(),
            ..ScanTags::default()
        });
    }
    collect_tags(bytes)
}

pub fn xmp_packet(path: &Path) -> io::Result<Option<Option<String>>> {
    Ok(xmp_packet_in(&read_all(path)?))
}

/// [`xmp_packet`] for a file whose content is already in memory.
pub fn xmp_packet_in(bytes: &[u8]) -> Option<Option<String>> {
    if !supported_classic(bytes) {
        return None;
    }
    if let Some(jpeg) = jpeg::scan(bytes) {
        if let Some(packet) = jpeg.xmp {
            return Some(Some(String::from_utf8_lossy(packet).into_owned()));
        }
        return Some(jpeg.exif.and_then(xmp_from_tiff));
    }
    Some(xmp_from_tiff(bytes))
}

pub fn previews(path: &Path) -> io::Result<Option<Vec<Preview>>> {
    Ok(previews_in(&read_all(path)?))
}

/// [`previews`] for a file whose content is already in memory.
pub fn previews_in(bytes: &[u8]) -> Option<Vec<Preview>> {
    if !supported_classic(bytes) {
        return None;
    }
    if let Some((tiff_bytes, base)) = tiff_payload(bytes) {
        let mut list = collect_previews(bytes, tiff_bytes, base);
        list.retain(|preview| preview.mime == "image/jpeg" && !preview.bytes.is_empty());
        return Some(list);
    }
    jpeg::scan(bytes).map(|_| Vec::new())
}

/// Largest JPEG preview by pixel count, matching darktable `dt_exif_get_thumbnail`.
pub fn largest_jpeg_preview(path: &Path) -> io::Result<Option<Preview>> {
    let Some(mut list) = previews(path)? else {
        return Ok(None);
    };
    list.retain(|preview| preview.mime == "image/jpeg" && preview.width > 0 && preview.height > 0);
    list.sort_by_key(|preview| u64::from(preview.width) * u64::from(preview.height));
    Ok(list.pop())
}

/// Classic IFD walker used for scan tags, embedded previews and TIFF XMP packets.
mod classic {
    use std::collections::HashSet;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ByteOrder {
        Little,
        Big,
    }

    impl ByteOrder {
        fn u16(self, bytes: &[u8]) -> Option<u16> {
            let b = bytes.get(..2)?;
            Some(match self {
                Self::Little => u16::from_le_bytes([b[0], b[1]]),
                Self::Big => u16::from_be_bytes([b[0], b[1]]),
            })
        }

        fn u32(self, bytes: &[u8]) -> Option<u32> {
            let b = bytes.get(..4)?;
            Some(match self {
                Self::Little => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                Self::Big => u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
            })
        }

        fn i32(self, bytes: &[u8]) -> Option<i32> {
            self.u32(bytes).map(|v| v as i32)
        }
    }

    #[derive(Clone, Debug)]
    pub struct Entry<'a> {
        pub tag: u16,
        pub kind: u16,
        pub count: u32,
        pub data: &'a [u8],
    }

    impl Entry<'_> {
        pub fn ascii(&self) -> Option<String> {
            if self.kind != 2 {
                return None;
            }
            let text = String::from_utf8_lossy(self.data);
            Some(text.trim_end_matches('\0').to_owned())
        }

        pub fn u32(&self, order: ByteOrder, index: u32) -> Option<u32> {
            match self.kind {
                1 | 7 => self.data.get(index as usize).copied().map(u32::from),
                3 => order
                    .u16(self.data.get(index as usize * 2..)?)
                    .map(u32::from),
                4 | 9 => order.u32(self.data.get(index as usize * 4..)?),
                8 => order
                    .u16(self.data.get(index as usize * 2..)?)
                    .map(u32::from),
                _ => None,
            }
        }

        pub fn rational(&self, order: ByteOrder, index: u32) -> Option<(i64, i64)> {
            let offset = index as usize * 8;
            let bytes = self.data.get(offset..offset + 8)?;
            match self.kind {
                5 => Some((
                    i64::from(order.u32(bytes)?),
                    i64::from(order.u32(&bytes[4..])?),
                )),
                10 => Some((
                    i64::from(order.i32(bytes)?),
                    i64::from(order.i32(&bytes[4..])?),
                )),
                _ => None,
            }
        }

        pub fn print(&self, order: ByteOrder) -> Option<String> {
            match self.kind {
                2 => self.ascii(),
                5 | 10 if self.count == 1 => {
                    let (n, d) = self.rational(order, 0)?;
                    Some(format!("{n}/{d}"))
                }
                5 | 10 => {
                    let mut parts = Vec::new();
                    for i in 0..self.count {
                        let (n, d) = self.rational(order, i)?;
                        parts.push(format!("{n}/{d}"));
                    }
                    Some(parts.join(" "))
                }
                1 | 3 | 4 | 6 | 8 | 9 if self.count == 1 => {
                    self.u32(order, 0).map(|v| v.to_string())
                }
                1 | 3 | 4 | 6 | 7 | 8 | 9 => {
                    let mut parts = Vec::new();
                    for i in 0..self.count.min(32) {
                        parts.push(self.u32(order, i)?.to_string());
                    }
                    Some(parts.join(" "))
                }
                _ => None,
            }
        }
    }

    fn type_width(kind: u16) -> Option<u32> {
        Some(match kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        })
    }

    pub fn byte_order(header: &[u8]) -> Option<(ByteOrder, u32)> {
        if header.len() < 8 {
            return None;
        }
        let order = match &header[..2] {
            b"II" => ByteOrder::Little,
            b"MM" => ByteOrder::Big,
            _ => return None,
        };
        let magic = order.u16(&header[2..])?;
        if !matches!(magic, 42 | 0x55 | 0x4F52 | 0x5352) {
            return None;
        }
        Some((order, order.u32(&header[4..])?))
    }

    pub fn parse_ifd<'a>(
        data: &'a [u8],
        order: ByteOrder,
        offset: u32,
    ) -> Option<(Vec<Entry<'a>>, u32)> {
        let offset = offset as usize;
        let count = order.u16(data.get(offset..)?)? as usize;
        if count > 4096 {
            return None;
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let start = offset + 2 + i * 12;
            let raw = data.get(start..start + 12)?;
            let tag = order.u16(raw)?;
            let kind = order.u16(&raw[2..])?;
            let n = order.u32(&raw[4..])?;
            let width = type_width(kind).unwrap_or(1);
            let bytes = n.checked_mul(width)?;
            let data_bytes = if bytes <= 4 {
                raw.get(8..8 + bytes as usize)?
            } else {
                let value_off = order.u32(&raw[8..])? as usize;
                data.get(value_off..value_off.checked_add(bytes as usize)?)?
            };
            entries.push(Entry {
                tag,
                kind,
                count: n,
                data: data_bytes,
            });
        }
        let next_at = offset + 2 + count * 12;
        let next = order.u32(data.get(next_at..)?)?;
        Some((entries, next))
    }

    pub fn find<'a>(entries: &'a [Entry<'a>], tag: u16) -> Option<&'a Entry<'a>> {
        entries.iter().find(|entry| entry.tag == tag)
    }

    pub fn walk_ifds<'a>(
        data: &'a [u8],
        order: ByteOrder,
        first: u32,
    ) -> Vec<(u32, Vec<Entry<'a>>)> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![first];
        while let Some(offset) = stack.pop() {
            if offset == 0 || !seen.insert(offset) {
                continue;
            }
            let Some((entries, next)) = parse_ifd(data, order, offset) else {
                continue;
            };
            if let Some(exif) = find(&entries, 0x8769).and_then(|e| e.u32(order, 0)) {
                stack.push(exif);
            }
            if let Some(gps) = find(&entries, 0x8825).and_then(|e| e.u32(order, 0)) {
                stack.push(gps);
            }
            if let Some(sub) = find(&entries, 0x014A) {
                for i in 0..sub.count {
                    if let Some(off) = sub.u32(order, i) {
                        stack.push(off);
                    }
                }
            }
            if next != 0 {
                stack.push(next);
            }
            out.push((offset, entries));
        }
        out
    }

    pub fn nikon_preview_ifd(maker: &[u8]) -> Option<(ByteOrder, u32, usize)> {
        if maker.len() < 18 || &maker[..6] != b"Nikon\0" {
            return None;
        }
        let tiff = 10usize;
        let (order, first) = byte_order(maker.get(tiff..)?)?;
        let (entries, _) = parse_ifd(maker.get(tiff..)?, order, first)?;
        let preview = find(&entries, 0x0011)?.u32(order, 0)?;
        Some((order, preview, tiff))
    }
}
