//! PNG image data: the row filters and the deflate stream, both on all threads.
//!
//! darktable leaves libpng at compression level 5 with Sub filtering, which is
//! one sequential deflate stream and therefore one thread. We compress the same
//! bytes (Sub filtering, level 6 by default) and split the work the way `pigz`
//! does:
//!
//! 1. filter every row in parallel;
//! 2. cut the filtered bytes into fixed blocks;
//! 3. compress each block on its own thread with *raw* deflate, priming it with
//!    the previous 32 KiB as a dictionary, and end it with a sync flush;
//! 4. join the blocks into one valid zlib stream with the combined Adler-32.
//!
//! Priming a block with bytes that are already in the stream's history costs
//! nothing on the decoder side: every back-reference still points at output the
//! decoder has produced, so any zlib decoder reads the result as one ordinary
//! stream. Block boundaries are fixed, so the bytes are identical at any thread
//! count.
//!
//! `export/tests.rs` decodes the result with the `png` crate and checks the
//! pixels; `bench/p834_png_speed.py` compares size and time against darktable's
//! libpng.

use super::{Result, check_cancelled};
use flate2::{Compress, Compression, FlushCompress, Status};
use std::sync::atomic::AtomicBool;

/// Bytes of the filtered stream in one deflate block. Fixed, so the output does
/// not depend on the thread count. 256 KiB is large enough that the per-block
/// restart costs little and small enough that a 24 MP export still has hundreds
/// of blocks to spread over the pool.
const BLOCK: usize = 256 * 1024;

/// The largest back-reference distance, and therefore the dictionary a block
/// may borrow from the bytes before it.
const WINDOW: usize = 32 * 1024;

/// One IDAT chunk. Any size is valid; this keeps each chunk well under the
/// 2 GiB the format allows while writing few of them.
const IDAT: usize = 256 * 1024;

/// The zlib stream for PNG image data, compressed on every thread.
pub(super) fn zlib_stream(
    filtered: &[u8],
    level: u32,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>> {
    let blocks = filtered.len().div_ceil(BLOCK).max(1);
    let parts = lx_par::par_map_index(blocks, 1, |index| compress_block(filtered, index, level));
    let mut out = Vec::with_capacity(parts.iter().map(|part| part.bytes.len()).sum::<usize>() + 16);
    out.extend_from_slice(&zlib_header(level));
    let mut checksum = 1u32;
    for part in parts {
        check_cancelled(cancelled)?;
        out.extend_from_slice(&part.bytes);
        // zlib's combine takes the length of the *second* run only.
        checksum = adler32_combine(checksum, part.checksum, part.length);
    }
    out.extend_from_slice(&checksum.to_be_bytes());
    Ok(out)
}

/// The zlib header for a raw deflate stream at this level: CMF 0x78 (deflate,
/// 32 KiB window) and an FLG whose FLEVEL describes the level and whose check
/// bits make the pair a multiple of 31.
fn zlib_header(level: u32) -> [u8; 2] {
    let flevel = match level {
        0..=1 => 0,
        2..=5 => 1,
        6 => 2,
        _ => 3,
    };
    let cmf = 0x78u16;
    let flg = (flevel << 6) as u16;
    let flg = flg + (31 - (cmf * 256 + flg) % 31) % 31;
    [cmf as u8, flg as u8]
}

struct Block {
    bytes: Vec<u8>,
    checksum: u32,
    length: u64,
}

/// One block of raw deflate, primed with the previous 32 KiB when there is one.
fn compress_block(filtered: &[u8], index: usize, level: u32) -> Block {
    let start = index * BLOCK;
    let end = (start + BLOCK).min(filtered.len());
    let input = &filtered[start..end];
    let last = end == filtered.len();
    // Raw deflate: the zlib wrapper and the Adler-32 are written once for the
    // whole stream, so the blocks concatenate into one stream. The window is
    // the format's maximum (32 KiB), which is also the dictionary size.
    let mut compressor = Compress::new(Compression::new(level), false);
    if start > 0 {
        let from = start.saturating_sub(WINDOW);
        compressor
            .set_dictionary(&filtered[from..start])
            .expect("prime a deflate block with the bytes before it");
    }
    let flush = if last {
        FlushCompress::Finish
    } else {
        FlushCompress::Sync
    };
    // Deflate can expand incompressible input by about 0.03%, so allow headroom
    // for both the data and the flush marker. A short buffer would truncate the
    // sync flush and corrupt the stream.
    let mut bytes = Vec::with_capacity(input.len() + input.len() / 64 + 4096);
    let mut consumed = 0usize;
    loop {
        if bytes.len() == bytes.capacity() {
            bytes.reserve(bytes.capacity().max(4096));
        }
        let before = bytes.len();
        let status = compressor
            .compress_vec(&input[consumed..], &mut bytes, flush)
            .expect("deflate a PNG block");
        consumed = compressor.total_in() as usize;
        match status {
            Status::StreamEnd => break,
            // Every byte is in and the last call wrote nothing: the flush is
            // complete and a further call would only repeat the empty answer.
            Status::Ok | Status::BufError
                if consumed >= input.len() && bytes.len() == before =>
            {
                break;
            }
            Status::Ok | Status::BufError => {}
        }
    }
    Block {
        bytes,
        checksum: adler32(input),
        length: input.len() as u64,
    }
}

/// Filter every row with Sub, in parallel. The result is `height` rows of
/// `1 + width * bytes_per_pixel` bytes, each starting with the filter type.
pub(super) fn filter_rows(pixels: &[u8], width: usize, height: usize, bpp: usize) -> Vec<u8> {
    let row = width * bpp;
    let stride = row + 1;
    let mut out = vec![0u8; stride * height];
    lx_par::par_bands_mut(&mut out, stride, 2, |start, band| {
        for (index, dest) in band.chunks_exact_mut(stride).enumerate() {
            let source = &pixels[(start + index) * row..][..row];
            dest[0] = 1; // PNG filter type Sub
            let target = &mut dest[1..];
            // Sub: each byte minus the byte `bpp` to its left in the same row.
            for i in 0..bpp.min(row) {
                target[i] = source[i];
            }
            for i in bpp..row {
                target[i] = source[i].wrapping_sub(source[i - bpp]);
            }
        }
    });
    out
}

/// Adler-32 of `data`, the checksum a zlib stream carries.
pub(super) fn adler32(data: &[u8]) -> u32 {
    const BASE: u32 = 65_521;
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5_552) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= BASE;
        b %= BASE;
    }
    (b << 16) | a
}

/// zlib's `adler32_combine`: the checksum of `first ++ second` from the two
/// checksums, given the length of the second.
fn adler32_combine(first: u32, second: u32, second_length: u64) -> u32 {
    const BASE: u64 = 65_521;
    let rem = second_length % BASE;
    let first = u64::from(first);
    let second = u64::from(second);
    let mut sum1 = first & 0xffff;
    let mut sum2 = rem * sum1 % BASE;
    sum1 += (second & 0xffff) + BASE - 1;
    sum2 += ((first >> 16) & 0xffff) + ((second >> 16) & 0xffff) + BASE - rem;
    if sum1 >= BASE {
        sum1 -= BASE;
    }
    if sum1 >= BASE {
        sum1 -= BASE;
    }
    if sum2 >= BASE << 1 {
        sum2 -= BASE << 1;
    }
    if sum2 >= BASE {
        sum2 -= BASE;
    }
    ((sum2 as u32) << 16) | sum1 as u32
}

/// The filtered bytes in IDAT-sized chunks.
pub(super) fn idat_chunks(stream: &[u8]) -> impl Iterator<Item = &[u8]> {
    stream.chunks(IDAT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn decode(stream: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        flate2::read::ZlibDecoder::new(stream)
            .read_to_end(&mut out)
            .expect("the stream is a valid zlib stream");
        out
    }

    fn noise(len: usize, mut state: u64) -> Vec<u8> {
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 24) as u8
            })
            .collect()
    }

    #[test]
    fn block_streams_round_trip_at_every_size() {
        let _quiet = crate::heavy_test();
        for len in [0usize, 1, 2, 17, BLOCK - 1, BLOCK, BLOCK + 1, 3 * BLOCK + 91] {
            let data = noise(len, 0x2545_f491_4f6c_dd1d);
            for level in [1, 6, 9] {
                let stream = zlib_stream(&data, level, &AtomicBool::new(false)).unwrap();
                assert_eq!(decode(&stream), data, "length {len}, level {level}");
                assert_eq!(&stream[..2], &zlib_header(level));
                assert_eq!(
                    u32::from_be_bytes(stream[stream.len() - 4..].try_into().unwrap()),
                    adler32(&data),
                    "combined checksum, length {len}"
                );
            }
        }
    }

    #[test]
    fn a_repetitive_picture_stays_small_across_blocks() {
        // A gradient like real image data: block boundaries must not cost much.
        let row: Vec<u8> = (0..6032 * 3).map(|i| (i % 251) as u8).collect();
        let data: Vec<u8> = row.iter().copied().cycle().take(4 * BLOCK).collect();
        let stream = zlib_stream(&data, 6, &AtomicBool::new(false)).unwrap();
        assert_eq!(decode(&stream), data);
        assert!(
            stream.len() * 4 < data.len(),
            "{} bytes for {} of gradient",
            stream.len(),
            data.len()
        );
    }

    #[test]
    fn filter_rows_is_sub_and_keeps_the_row_type() {
        // Two rows of three RGB pixels.
        let pixels: [u8; 18] = [
            10, 20, 30, 12, 25, 33, 15, 28, 36, //
            1, 2, 3, 4, 6, 8, 7, 10, 13,
        ];
        let filtered = filter_rows(&pixels, 3, 2, 3);
        assert_eq!(
            filtered,
            [
                1, 10, 20, 30, 2, 5, 3, 3, 3, 3, // row 0
                1, 1, 2, 3, 3, 4, 5, 3, 4, 5, // row 1
            ]
        );
    }

    #[test]
    fn a_single_pixel_and_an_odd_width_filter() {
        let one = filter_rows(&[7, 8, 9], 1, 1, 3);
        assert_eq!(one, [1, 7, 8, 9]);
        let odd = filter_rows(&[1, 2, 3, 4, 5, 6, 7, 8, 9], 3, 1, 3);
        assert_eq!(odd, [1, 1, 2, 3, 3, 3, 3, 3, 3, 3]);
        // 16-bit RGB: two pixels of six bytes, so the second pixel subtracts
        // the first one channel by channel.
        let sixteen = filter_rows(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], 2, 1, 6);
        assert_eq!(sixteen, [1, 0, 1, 2, 3, 4, 5, 6, 6, 6, 6, 6, 6]);
        // One 16-bit pixel: nothing to its left in the row.
        let single16 = filter_rows(&[200, 201, 202, 203, 204, 205], 1, 1, 6);
        assert_eq!(single16, [1, 200, 201, 202, 203, 204, 205]);
    }
}
