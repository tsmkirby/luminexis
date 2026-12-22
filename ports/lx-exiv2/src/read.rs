// SPDX-License-Identifier: GPL-2.0-or-later
//! In-process metadata, XMP and preview reading for formats the classic TIFF
//! and JPEG scanners can parse. Unsupported containers return `Ok(None)` so
//! the caller can fall back to another reader.

use crate::basicio::{BasicIo, FileIo};
use crate::jpeg;
use crate::tiff::{self, ByteOrder, Entry};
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

fn supported_native(_path: &Path, bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xff, 0xd8]) || tiff::byte_order(bytes).is_some()
}

fn slice_offset(parent: &[u8], child: &[u8]) -> Option<usize> {
    let parent_start = parent.as_ptr() as usize;
    let child_start = child.as_ptr() as usize;
    child_start
        .checked_sub(parent_start)
        .filter(|off| off + child.len() <= parent.len())
}

fn printed(entries: &[Entry<'_>], order: ByteOrder, tag: u16) -> String {
    tiff::find(entries, tag)
        .and_then(|entry| entry.print(order))
        .unwrap_or_default()
}

fn collect_tags(tiff_bytes: &[u8]) -> Option<ScanTags> {
    let (order, first) = tiff::byte_order(tiff_bytes)?;
    let ifds = tiff::walk_ifds(tiff_bytes, order, first);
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
    let (order, first) = tiff::byte_order(tiff_bytes)?;
    let (entries, _) = tiff::parse_ifd(tiff_bytes, order, first)?;
    let entry = tiff::find(&entries, 700)?;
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

fn strip_preview(
    file: &[u8],
    order: ByteOrder,
    entries: &[Entry<'_>],
    tiff_base: usize,
) -> Option<Preview> {
    let compression = tiff::find(entries, 0x0103).and_then(|e| e.u32(order, 0))?;
    if !matches!(compression, 6 | 7) {
        return None;
    }
    let offsets = tiff::find(entries, 0x0111).or_else(|| tiff::find(entries, 0x0201))?;
    let counts = tiff::find(entries, 0x0117).or_else(|| tiff::find(entries, 0x0202))?;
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
    let Some((order, first)) = tiff::byte_order(tiff_bytes) else {
        return Vec::new();
    };
    let mut previews = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push = |preview: Preview| {
        let key = (preview.bytes.len(), preview.width, preview.height);
        if seen.insert(key) {
            previews.push(preview);
        }
    };
    for (_, entries) in tiff::walk_ifds(tiff_bytes, order, first) {
        if let (Some(off), Some(len)) = (
            tiff::find(&entries, 0x0201).and_then(|e| e.u32(order, 0)),
            tiff::find(&entries, 0x0202).and_then(|e| e.u32(order, 0)),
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
        if let Some(maker) = tiff::find(&entries, 0x927C) {
            if let Some((n_order, preview_ifd, tiff_off)) = tiff::nikon_preview_ifd(maker.data) {
                if let Some((preview_entries, _)) =
                    tiff::parse_ifd(maker.data.get(tiff_off..).unwrap_or(&[]), n_order, preview_ifd)
                {
                    if let (Some(off), Some(len)) = (
                        tiff::find(&preview_entries, 0x0201).and_then(|e| e.u32(n_order, 0)),
                        tiff::find(&preview_entries, 0x0202).and_then(|e| e.u32(n_order, 0)),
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
        // Uncompressed RGB thumbnail stored as TIFF strips (Preview mime image/tiff).
        if tiff::find(&entries, 0x0103).and_then(|e| e.u32(order, 0)) == Some(1) {
            let width = tiff::find(&entries, 0x0100)
                .and_then(|e| e.u32(order, 0))
                .unwrap_or(0);
            let height = tiff::find(&entries, 0x0101)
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

fn tiff_payload<'a>(_path: &Path, bytes: &'a [u8]) -> Option<(&'a [u8], usize)> {
    if let Some(jpeg) = jpeg::scan(bytes) {
        return jpeg.exif.map(|exif| (exif, jpeg.exif_offset));
    }
    if tiff::byte_order(bytes).is_some() {
        return Some((bytes, 0));
    }
    None
}

/// Read scan tags. `Ok(None)` means this container is not handled yet.
pub fn scan_tags(path: &Path) -> io::Result<Option<ScanTags>> {
    let bytes = read_all(path)?;
    if !supported_native(path, &bytes) {
        return Ok(None);
    }
    if let Some(jpeg) = jpeg::scan(&bytes) {
        if let Some(exif) = jpeg.exif {
            return Ok(collect_tags(exif));
        }
        return Ok(Some(ScanTags {
            pixel_x: jpeg.width.to_string(),
            pixel_y: jpeg.height.to_string(),
            image_width: jpeg.width.to_string(),
            image_length: jpeg.height.to_string(),
            orientation: "1".into(),
            ..ScanTags::default()
        }));
    }
    Ok(collect_tags(&bytes))
}

pub fn xmp_packet(path: &Path) -> io::Result<Option<Option<String>>> {
    let bytes = read_all(path)?;
    if !supported_native(path, &bytes) {
        return Ok(None);
    }
    if let Some(jpeg) = jpeg::scan(&bytes) {
        if let Some(packet) = jpeg.xmp {
            let text = String::from_utf8_lossy(packet).into_owned();
            return Ok(Some(Some(text)));
        }
        if let Some(exif) = jpeg.exif {
            return Ok(Some(xmp_from_tiff(exif)));
        }
        return Ok(Some(None));
    }
    Ok(Some(xmp_from_tiff(&bytes)))
}

pub fn previews(path: &Path) -> io::Result<Option<Vec<Preview>>> {
    let bytes = read_all(path)?;
    if !supported_native(path, &bytes) {
        return Ok(None);
    }
    if let Some((tiff_bytes, base)) = tiff_payload(path, &bytes) {
        let mut list = collect_previews(&bytes, tiff_bytes, base);
        if jpeg::scan(&bytes).is_some() {
            // The primary JPEG is not an embedded preview.
        }
        list.retain(|preview| preview.mime == "image/jpeg" && !preview.bytes.is_empty());
        return Ok(Some(list));
    }
    if jpeg::scan(&bytes).is_some() {
        return Ok(Some(Vec::new()));
    }
    Ok(None)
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
