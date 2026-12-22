// SPDX-License-Identifier: GPL-2.0-or-later
// JPEG marker scan for EXIF, XMP and frame dimensions.

pub struct JpegMeta<'a> {
    pub exif: Option<&'a [u8]>,
    pub exif_offset: usize,
    pub xmp: Option<&'a [u8]>,
    pub width: u32,
    pub height: u32,
}

pub fn scan(data: &[u8]) -> Option<JpegMeta<'_>> {
    if data.len() < 4 || data[0] != 0xff || data[1] != 0xd8 {
        return None;
    }
    let mut i = 2usize;
    let mut exif = None;
    let mut exif_offset = 0usize;
    let mut xmp = None;
    let mut width = 0;
    let mut height = 0;
    while i + 3 < data.len() {
        if data[i] != 0xff {
            break;
        }
        while i < data.len() && data[i] == 0xff {
            i += 1;
        }
        if i >= data.len() {
            break;
        }
        let marker = data[i];
        i += 1;
        if marker == 0xda || marker == 0xd9 {
            break;
        }
        if matches!(marker, 0x00 | 0x01 | 0xd0..=0xd8) {
            continue;
        }
        if i + 1 >= data.len() {
            break;
        }
        let len = u16::from_be_bytes([data[i], data[i + 1]]) as usize;
        if len < 2 || i + len > data.len() {
            break;
        }
        let payload = &data[i + 2..i + len];
        if marker == 0xe1 {
            if let Some(tiff) = payload.strip_prefix(b"Exif\0\0") {
                if exif.is_none() {
                    exif = Some(tiff);
                    exif_offset = i + 2 + 6;
                }
            } else if let Some(packet) = payload.strip_prefix(b"http://ns.adobe.com/xap/1.0/\0") {
                if xmp.is_none() {
                    xmp = Some(packet);
                }
            }
        } else if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf)
            && payload.len() >= 5
        {
            height = u32::from(u16::from_be_bytes([payload[1], payload[2]]));
            width = u32::from(u16::from_be_bytes([payload[3], payload[4]]));
        }
        i += len;
    }
    Some(JpegMeta {
        exif,
        exif_offset,
        xmp,
        width,
        height,
    })
}

pub fn dimensions(data: &[u8]) -> Option<(u32, u32)> {
    let meta = scan(data)?;
    (meta.width > 0 && meta.height > 0).then_some((meta.width, meta.height))
}
