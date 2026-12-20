// SPDX-License-Identifier: LGPL-2.1-or-later

use super::*;
use crate::io::DataBuffer;
use crate::tiff::{TiffEntry, TiffType};
use crate::ErrorKind;

fn curve_metadata(version: [u8; 2], split: u16) -> [u8; 564] {
    let mut metadata = [0; 564];
    metadata[..2].copy_from_slice(&version);
    for (out, value) in metadata[2..24]
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip([300u16, 400, 500, 600, 5, 1, 1200, 4800, 4600, 65535, 0])
    {
        *out = value.to_le_bytes();
    }
    metadata[562..].copy_from_slice(&split.to_le_bytes());
    metadata
}

fn stream(bytes: &[u8]) -> ByteStream<'_> {
    ByteStream::new(Buffer::new(bytes).unwrap(), Endianness::Little)
}

// Capture all rows from the archive so the split transition checks both vertical
// predictors, the continuous bit position, and the continuing dither sequence.
#[test]
fn compressed_las_switches_tables_at_the_split() {
    let metadata = curve_metadata(*b"D ", 3);
    let raw = [
        0xf7, 0x3b, 0x76, 0x3d, 0xea, 0x7b, 0x9d, 0xbb, 0x1e, 0xf5, 0x3d, 0xce, 0xdd, 0x8f, 0x7a,
        0x80, 0x0b, 0xef, 0xd1, 0xf4, 0x1f, 0xdf, 0xef, 0xff, 0xfc, 0x00, 0xbe, 0xfd, 0x1f, 0x41,
        0xfd, 0xfe, 0xff, 0xff, 0xc0,
    ];
    let expected = [
        [351, 584, 353, 587, 344, 587, 344, 585],
        [469, 702, 469, 705, 461, 704, 461, 701],
        [351, 583, 352, 586, 344, 586, 344, 583],
        [1, 3249, 159, 3016, 85, 3018, 4785, 3016],
        [1, 2892, 42, 2661, 1, 2662, 4701, 2660],
    ];
    check_compressed_rows(12, &metadata, &raw, &expected);
    let metadata = curve_metadata(*b"D@", 1);
    let raw = [
        0xfb, 0xcf, 0x7b, 0xc1, 0xf7, 0xdc, 0x20, 0x0f, 0xfc, 0x3d, 0x7f, 0xff, 0xdf, 0xc7, 0xfe,
        0xff, 0xff, 0xfc, 0x80, 0x3f, 0xf0, 0xf5, 0xff, 0xff, 0x7f, 0x1f, 0xfb, 0xff, 0xff, 0xf2,
        0x00, 0xff, 0xc3, 0xd7, 0xff, 0xfd, 0xfc, 0x7f, 0xef, 0xff, 0xff, 0xc8, 0x03, 0xff, 0x0f,
        0x5f, 0xff, 0xf7, 0xf1, 0xff, 0xbf, 0xff, 0xff, 0x00,
    ];
    let expected = [
        [352, 584, 352, 587, 345, 587, 344, 584],
        [1, 4684, 1, 9232, 1, 9065, 43786, 9073],
        [1, 4704, 1, 4604, 1, 4605, 37839, 4605],
        [1, 65475, 1, 65475, 1, 65475, 1, 65475],
        [1, 65475, 1, 65475, 1, 65475, 1, 65475],
    ];
    check_compressed_rows(14, &metadata, &raw, &expected);
    let metadata = curve_metadata(*b"D ", 5);
    let raw = [
        0xf7, 0x3b, 0x76, 0x3d, 0xea, 0x7b, 0x9d, 0xbb, 0x1e, 0xf5, 0x3d, 0xce, 0xdd, 0x8f, 0x7a,
        0x9e, 0xe7, 0x6e, 0xc7, 0xbd, 0x4f, 0x73, 0xb7, 0x63, 0xde, 0xa0,
    ];
    let expected = [
        [351, 584, 353, 587, 344, 587, 344, 585],
        [469, 702, 469, 705, 461, 704, 461, 701],
        [351, 583, 352, 586, 344, 586, 344, 583],
        [468, 700, 469, 703, 461, 704, 461, 700],
        [352, 581, 352, 585, 344, 585, 344, 581],
    ];
    check_compressed_rows(12, &metadata, &raw, &expected);
}

fn check_compressed_rows(bps: u32, metadata: &[u8], raw: &[u8], expected: &[[u16; 8]]) {
    let mut image = RawImage::new(RawImageType::U16);
    image.dimensions = Point::new(8, expected.len() as i32);
    decode_nikon_compressed(&mut image, raw, stream(metadata), bps, false).unwrap();
    for (row, pixels) in expected.iter().enumerate() {
        assert_eq!(image.u16_row(row, false).unwrap(), pixels);
    }
}

#[test]
fn compressed_uncorrected_leaves_curve_for_later() {
    let metadata = curve_metadata(*b"D ", 0);
    let mut image = RawImage::new(RawImageType::U16);
    image.dimensions = Point::new(8, 1);
    let raw = [0xf7, 0x3b, 0x76, 0x3d, 0xea];
    decode_nikon_compressed(&mut image, &raw, stream(&metadata), 12, true).unwrap();
    assert_eq!(
        image.u16_row(0, false).unwrap(),
        [300, 499, 301, 502, 294, 502, 294, 499]
    );
    assert_eq!(image.lookup.unwrap().lookup(1024, &mut 0), 1200);
}

#[test]
fn compressed_rejects_bad_curve_before_allocating() {
    let mut metadata = curve_metadata(*b"D ", 1);
    let mut image = RawImage::new(RawImageType::U16);
    image.dimensions = Point::new(8, 4);
    let raw = [0; 8];
    let error =
        decode_nikon_compressed(&mut image, &raw, stream(&metadata[..563]), 12, false).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Io);
    assert!(!image.is_allocated());

    metadata[10] = 4;
    let error =
        decode_nikon_compressed(&mut image, &raw, stream(&metadata), 12, false).unwrap_err();
    assert_eq!(error.kind, ErrorKind::RawDecoder);
    assert!(!image.is_allocated());
}

#[test]
fn snef_interpolates_chroma_and_resets_dither_each_row() {
    let raw = [
        0x00, 0xf0, 0xff, 0x00, 0xf0, 0xff, 0xde, 0x80, 0xca, 0xcf, 0x6d, 0x4c, 0xe3, 0x4f, 0x3e,
        0xfc, 0x18, 0x90, 0x00, 0xf0, 0xff, 0x00, 0xf0, 0xff, 0xde, 0x80, 0xca, 0xcf, 0x6d, 0x4c,
        0xe3, 0x4f, 0x3e, 0xfc, 0x18, 0x90, 0x85, 0xb3, 0x3e, 0xd6, 0xb6, 0xbe, 0xda, 0xec, 0xba,
        0xec, 0x1b, 0x7d, 0x26, 0x9c, 0x2f, 0x02, 0x08, 0x7d, 0x85, 0xb3, 0x3e, 0xd6, 0xb6, 0xbe,
        0xda, 0xec, 0xba, 0xec, 0x1b, 0x7d, 0x26, 0x9c, 0x2f, 0x02, 0x08, 0x7d,
    ];
    let expected = [
        [
            32767, 0, 0, 32767, 65535, 32767, 1, 1640, 32767, 32767, 65535, 32767, 32767, 65535,
            32767, 32767, 3558, 0, 32767, 2, 21, 32767, 65535, 32767, 1, 1634, 32767, 32767, 65535,
            32767, 32767, 65535, 32767, 11597, 7021, 32767,
        ],
        [
            32767, 1669, 25417, 17863, 4241, 32767, 32767, 65535, 32767, 32767, 65535, 32767,
            32767, 65535, 32767, 12831, 3350, 32767, 32767, 1675, 25374, 17859, 4242, 32767, 32767,
            65535, 32767, 32767, 65535, 32767, 32767, 65535, 32767, 3203, 8158, 32767,
        ],
    ];
    let mut ratios = Vec::new();
    for numerator in [64u32, 3, 0, 2] {
        ratios.extend(numerator.to_le_bytes());
        ratios.extend(32u32.to_le_bytes());
    }
    let wb = TiffEntry::from_stream(
        TiffTag(12),
        TiffType::Rational,
        4,
        stream(&ratios),
        DataBuffer::default(),
    )
    .unwrap();
    let mut image = RawImage::new(RawImageType::U16);
    let dim = Point::new(12, 2);
    decode_snef(&mut image, dim, Buffer::new(&raw).unwrap(), 0, Some(&wb)).unwrap();
    assert_eq!(image.cpp(), 3);
    assert!(!image.is_cfa);
    for (row, pixels) in expected.iter().enumerate() {
        assert_eq!(image.u16_row(row, false).unwrap(), pixels);
    }
    let mut truncated = RawImage::new(RawImageType::U16);
    let error = decode_snef(
        &mut truncated,
        dim,
        Buffer::new(&raw[..raw.len() - 1]).unwrap(),
        0,
        Some(&wb),
    )
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Io);
}
