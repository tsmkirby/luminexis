// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decompressors/FujiDecompressor.cpp.

use crate::bitstreams::{BitOrder, BitPump};
use crate::common::RawImage;
use crate::io::ByteStream;
use crate::metadata::CfaColor;
use crate::{Error, ErrorKind, Result};

#[derive(Clone, Copy, Debug)]
struct Header {
    kind: u8,
    bits: u8,
    block_size: usize,
    total_lines: usize,
}

fn bad(s: impl Into<String>) -> Error {
    Error::new(ErrorKind::RawDecoder, s)
}

pub(super) fn decode(mut input: ByteStream<'_>, image: &mut RawImage) -> Result<()> {
    input.set_byte_order(crate::io::Endianness::Big);
    let signature = input.get::<u16>()?;
    let version = input.get::<u8>()?;
    let kind = input.get::<u8>()?;
    let bits = input.get::<u8>()?;
    let height = usize::from(input.get::<u16>()?);
    let rounded_width = usize::from(input.get::<u16>()?);
    let width = usize::from(input.get::<u16>()?);
    let block_size = usize::from(input.get::<u16>()?);
    let blocks = usize::from(input.get::<u8>()?);
    let total_lines = usize::from(input.get::<u16>()?);
    let h = Header {
        kind,
        bits,
        block_size,
        total_lines,
    };
    if signature != 0x4953
        || version != 1
        || height > 0x3000
        || height < 6
        || height % 6 != 0
        || width > 0x3000
        || width < 0x300
        || width % 24 != 0
        || rounded_width > 0x3000
        || block_size != 0x300
        || rounded_width < block_size
        || rounded_width % block_size != 0
        // In RawSpeed this difference is signed; a negative value passes.
        || rounded_width
            .checked_sub(width)
            .is_some_and(|padding| padding >= block_size)
        || blocks == 0
        || blocks > 0x10
        || blocks != rounded_width / block_size
        || blocks != width.div_ceil(block_size)
        || total_lines == 0
        || total_lines > 0x800
        || total_lines != height / 6
        || !matches!(bits, 12 | 14 | 16)
        || !matches!(kind, 0 | 16)
    {
        return Err(bad("compressed RAF header check"));
    }
    if (image.dimensions.x as usize, image.dimensions.y as usize) != (width, height) {
        return Err(bad("RAF header specifies different dimensions!"));
    }
    if bits == 12 {
        return Err(bad("Aha, finally, a 12-bit compressed RAF! Please consider providing samples on <https://raw.pixls.us/>, thanks!"));
    }
    if image.cpp() != 1 || image.data_type() != crate::common::RawImageType::U16 || image.bpp() != 2
    {
        return Err(bad("Unexpected component count / data type"));
    }
    let cfa_size = image.cfa.size();
    if kind == 16 {
        if cfa_size != crate::adt::Point::new(6, 6) {
            return Err(bad("Invalid X-Trans CFA or phase"));
        }
    } else if cfa_size != crate::adt::Point::new(2, 2)
        || image.cfa.color_at(0, 0)? != CfaColor::Red
        || image.cfa.color_at(1, 0)? != CfaColor::Green
        || image.cfa.color_at(0, 1)? != CfaColor::Green
        || image.cfa.color_at(1, 1)? != CfaColor::Blue
    {
        return Err(bad("Invalid Bayer CFA or phase"));
    }
    let mut sizes = Vec::with_capacity(blocks);
    for _ in 0..blocks {
        sizes.push(input.get::<u32>()? as usize);
    }
    let raw_offset = 4 * blocks;
    if raw_offset & 0xC != 0 {
        input.skip((0x10 - (raw_offset & 0xC)) as u32)?;
    }
    let mut strips = Vec::with_capacity(blocks);
    for size in sizes {
        strips.push(input.get_bytes(size as u32)?);
    }
    let params = Params::new(h)?;
    // The strip width is a multiple of both CFA periods, so every strip uses
    // the same sample map. Defer the output commit until all strips succeed.
    let map = (0..6)
        .map(|y| {
            (0..h.block_size)
                .map(|x| {
                    let column = if h.kind == 16 {
                        (((x * 2 / 3) & !1) | ((x % 3) & 1)) + ((x % 3) / 2)
                    } else {
                        x / 2
                    };
                    let row = match image.cfa.color_at(x as i32, y as i32)? {
                        CfaColor::Red => 2 + y / 2,
                        CfaColor::Green => 7 + y,
                        CfaColor::Blue => 15 + y / 2,
                        _ => return Err(bad("Invalid CFA color")),
                    };
                    Ok(row * (params.line_width + 2) + column + 1)
                })
                .collect::<Result<Vec<_>>>()
        })
        .collect::<Result<Vec<_>>>()?;
    let strip_width = |block| h.block_size.min(width - block * h.block_size);
    let decode_batch = |first, batch: &[&[u8]]| {
        batch
            .iter()
            .enumerate()
            .map(|(i, data)| {
                let bw = strip_width(first + i);
                let mut output = vec![0; bw * height];
                decode_strip(h, &params, data, &mut output, bw, &map)?;
                Ok(output)
            })
            .collect::<Result<Vec<_>>>()
    };
    let workers = crate::decoders::worker_count(strips.len());
    let decoded = if workers == 1 {
        decode_batch(0, &strips)?
    } else {
        std::thread::scope(|scope| {
            let base = strips.len() / workers;
            let extra = strips.len() % workers;
            let handles: Vec<_> = (0..workers)
                .map(|worker| {
                    // OpenMP's static schedule gives the first workers one
                    // extra strip and keeps the contiguous ranges ordered.
                    let start = worker * base + worker.min(extra);
                    let end = start + base + usize::from(worker < extra);
                    let batch = &strips[start..end];
                    scope.spawn(move || decode_batch(start, batch))
                })
                .collect();
            let mut decoded = Vec::with_capacity(strips.len());
            for handle in handles {
                decoded.extend(handle.join().unwrap()?);
            }
            Ok::<_, Error>(decoded)
        })?
    };
    for y in 0..height {
        let row = image.u16_row_mut(y, false)?;
        for (block, (dst, strip)) in row.chunks_mut(h.block_size).zip(&decoded).enumerate() {
            let bw = strip_width(block);
            dst.copy_from_slice(&strip[y * bw..(y + 1) * bw]);
        }
    }
    Ok(())
}

struct Params {
    q: Vec<i8>,
    raw_bits: usize,
    total: i32,
    max_bits: i32,
    max_diff: i32,
    line_width: usize,
}
impl Params {
    fn new(h: Header) -> Result<Self> {
        if (h.kind == 16 && h.block_size % 3 != 0) || (h.kind == 0 && h.block_size % 2 != 0) {
            return Err(bad("fuji_block_checks"));
        }
        let total = 1i32 << h.bits;
        let line_width = if h.kind == 16 {
            h.block_size * 2 / 3
        } else {
            h.block_size / 2
        };
        let mut q = vec![0; (total * 2) as usize];
        for (i, out) in q.iter_mut().enumerate() {
            let v = i as i32 - (total - 1);
            let a = v.abs();
            *out = (if a >= 0x114 {
                4
            } else if a >= 0x43 {
                3
            } else if a >= 0x12 {
                2
            } else if a > 0 {
                1
            } else {
                0
            }) * if v < 0 { -1 } else { 1 };
        }
        Ok(Self {
            q,
            raw_bits: usize::from(h.bits),
            total,
            max_bits: i32::from(h.bits) * 4,
            max_diff: 1 << (h.bits - 6),
            line_width,
        })
    }
    fn grad(&self, a: i32, b: i32) -> i32 {
        9 * i32::from(self.q[(self.total - 1 + a) as usize])
            + i32::from(self.q[(self.total - 1 + b) as usize])
    }
}

#[derive(Clone, Copy, Default)]
struct Pair {
    a: i32,
    b: i32,
}
struct Block<'a> {
    p: &'a Params,
    pump: BitPump<'a>,
    lines: Vec<u16>,
    ge: [[Pair; 41]; 3],
    go: [[Pair; 41]; 3],
}
impl<'a> Block<'a> {
    fn new(p: &'a Params, data: &'a [u8]) -> Result<Self> {
        Ok(Self {
            p,
            pump: BitPump::new(data, BitOrder::Msb)?,
            lines: vec![0; 19 * (p.line_width + 2)],
            ge: [[Pair { a: 0, b: 1 }; 41]; 3],
            go: [[Pair { a: 0, b: 1 }; 41]; 3],
        })
    }
    fn at(&self, r: usize, c: usize) -> i32 {
        self.lines[r * (self.p.line_width + 2) + c] as i32
    }
    fn set(&mut self, r: usize, c: usize, v: i32) {
        self.lines[r * (self.p.line_width + 2) + c] = v as u16;
    }
    fn zero(&mut self) {
        let w = self.p.line_width + 2;
        for r in [0, 5, 13] {
            self.lines[r * w..(r + 2) * w].fill(0);
        }
        for (r, prev) in [(2, 1), (7, 6), (15, 14)] {
            self.lines[r * w + w - 1] = self.lines[prev * w + w - 2];
        }
        for g in 0..3 {
            for i in 0..41 {
                self.ge[g][i] = Pair {
                    a: self.p.max_diff,
                    b: 1,
                };
                self.go[g][i] = Pair {
                    a: self.p.max_diff,
                    b: 1,
                };
            }
        }
    }
    fn sample(
        p: &Params,
        pump: &mut BitPump<'_>,
        grad: i32,
        mut interp: i32,
        g: &mut [Pair; 41],
    ) -> Result<i32> {
        let i = grad.unsigned_abs() as usize;
        let n = pump.read_msb_unary()?;
        let (cb, delta) = if n < p.max_bits - p.raw_bits as i32 - 1 {
            let a = g[i].a.max(1) as u32;
            let bb = g[i].b.max(1) as u32;
            let mut bits = (bb.leading_zeros() as i32 - a.leading_zeros() as i32).max(0);
            if bb.checked_shl(bits as u32).unwrap_or(u32::MAX) < a {
                bits += 1;
            }
            ((bits.min(15)) as u8, n << bits)
        } else {
            (p.raw_bits as u8, 1)
        };
        let code = if cb == 0 { 0 } else { pump.get(cb)? as i32 } + delta;
        if code >= p.total {
            return Err(bad("fuji_decode_sample"));
        }
        let code = if code & 1 != 0 {
            -1 - code / 2
        } else {
            code / 2
        };
        g[i].a += code.abs();
        if g[i].b == 0x40 {
            g[i].a >>= 1;
            g[i].b >>= 1;
        }
        g[i].b += 1;
        interp += if grad < 0 { -code } else { code };
        if interp < 0 {
            interp += p.total
        } else if interp > p.total - 1 {
            interp -= p.total;
        }
        Ok(interp.clamp(0, p.total - 1))
    }
    fn even_interp(&self, r: usize, c: usize) -> (i32, i32) {
        let rb = self.at(r - 1, 1 + 2 * c);
        // RawSpeed's signed 1 + 2 * (col - 1) + 1 reaches the
        // left border at col == 0. Simplify before using a usize index.
        let rc = self.at(r - 1, 2 * c);
        let rd = self.at(r - 1, 1 + 2 * c + 1);
        let rf = self.at(r - 2, 1 + 2 * c);
        let (t1, t2) = if (rc - rb).abs() > (rf - rb).abs().max((rd - rb).abs()) {
            (rf, rd)
        } else if (rd - rb).abs() > (rc - rb).abs().max((rf - rb).abs()) {
            (rf, rc)
        } else {
            (rd, rc)
        };
        let grad = self.p.grad(rb - rf, rc - rb);
        (grad, (2 * rb + t1 + t2) >> 2)
    }
    fn odd_interp(&self, r: usize, c: usize) -> (i32, i32) {
        let ra = self.at(r, 1 + 2 * c);
        let rb = self.at(r - 1, 2 + 2 * c);
        let rc = self.at(r - 1, 1 + 2 * c);
        let rd = self.at(r - 1, 1 + 2 * (c + 1));
        let rg = self.at(r, 1 + 2 * (c + 1));
        let mut v = ra + rg;
        if rb < rc.min(rd) || rb > rc.max(rd) {
            v = (v + 2 * rb) >> 1;
        }
        (self.p.grad(rb - rc, rc - ra), v >> 1)
    }
}

fn decode_strip(
    h: Header,
    p: &Params,
    data: &[u8],
    out: &mut [u16],
    width: usize,
    map: &[Vec<usize>],
) -> Result<()> {
    let mut b = Block::new(p, data)?;
    b.zero();
    for (line, group) in out.chunks_exact_mut(6 * width).enumerate() {
        let mut counters = [0usize; 3];
        for row in 0..6 {
            let colors = if row % 2 == 0 {
                [CfaColor::Red, CfaColor::Green]
            } else {
                [CfaColor::Green, CfaColor::Blue]
            };
            let mut channels = [0usize; 2];
            for comp in 0..2 {
                let base = match colors[comp] {
                    CfaColor::Red => 2,
                    CfaColor::Green => 7,
                    CfaColor::Blue => 15,
                    _ => return Err(bad("Invalid CFA color")),
                };
                let k = colors[comp] as usize;
                channels[comp] = base + counters[k];
                counters[k] += 1;
            }
            let mut pos = [[0usize; 2]; 2];
            let half = p.line_width / 2;
            for i in 0..half + 4 {
                if i < half {
                    for comp in 0..2 {
                        let c = channels[comp];
                        let col = pos[comp][0];
                        let use_interp = h.kind == 16
                            && ((comp == 0
                                && (row == 0
                                    || (row == 2 && i % 2 == 0)
                                    || (row == 4 && i % 2 != 0)
                                    || row == 5))
                                || (comp == 1
                                    && (row == 1
                                        || row == 2
                                        || (row == 3 && i % 2 != 0)
                                        || (row == 5 && i % 2 == 0))));
                        let (g, iv) = b.even_interp(c, col);
                        let s = if use_interp {
                            iv
                        } else {
                            Block::sample(p, &mut b.pump, g, iv, &mut b.ge[row % 3])?
                        };
                        b.set(c, 1 + 2 * col, s);
                        pos[comp][0] += 1;
                    }
                }
                if i >= 4 {
                    for comp in 0..2 {
                        let c = channels[comp];
                        let col = pos[comp][1];
                        let (g, iv) = b.odd_interp(c, col);
                        let s = Block::sample(p, &mut b.pump, g, iv, &mut b.go[row % 3])?;
                        b.set(c, 2 + 2 * col, s);
                        pos[comp][1] += 1;
                    }
                }
            }
            for color in colors {
                let (start, end) = match color {
                    CfaColor::Red => (2, 4),
                    CfaColor::Green => (7, 12),
                    CfaColor::Blue => (15, 17),
                    _ => return Err(bad("Invalid CFA color")),
                };
                let w = p.line_width + 2;
                for r in start..=end {
                    let a = b.at(r - 1, 1);
                    let z = b.at(r - 1, w - 2);
                    b.set(r, 0, a);
                    b.set(r, w - 1, z);
                }
            }
        }
        for (row, indices) in group.chunks_exact_mut(width).zip(map) {
            for (sample, &index) in row.iter_mut().zip(indices) {
                *sample = b.lines[index];
            }
        }
        if line + 1 < h.total_lines {
            for (start, count) in [(0, 5), (5, 8), (13, 5)] {
                let w = p.line_width + 2;
                b.lines.copy_within((start + count - 2) * w..(start + count) * w, start * w);
            }
            let w = p.line_width + 2;
            for r in [2, 7, 15] {
                b.lines[r * w + w - 1] = b.lines[(r - 1) * w + w - 2];
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adt::Point;
    use crate::common::RawImageType;
    use crate::io::{Buffer, Endianness};

    fn header(signature: u16, kind: u8, bits: u8) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend(signature.to_be_bytes());
        v.extend([1, kind, bits]);
        v.extend(6u16.to_be_bytes());
        v.extend(768u16.to_be_bytes());
        v.extend(768u16.to_be_bytes());
        v.extend(768u16.to_be_bytes());
        v.push(1);
        v.extend(1u16.to_be_bytes());
        v
    }
    fn bayer() -> crate::metadata::ColorFilterArray {
        use CfaColor::*;
        crate::metadata::ColorFilterArray::with_colors(Point::new(2, 2), &[Red, Green, Green, Blue])
            .unwrap()
    }
    fn xtrans() -> crate::metadata::ColorFilterArray {
        use CfaColor::*;
        crate::metadata::ColorFilterArray::with_colors(
            Point::new(6, 6),
            &[
                Green, Green, Red, Green, Green, Blue, Green, Green, Blue, Green, Green, Red, Blue,
                Red, Green, Red, Blue, Green, Green, Green, Blue, Green, Green, Red, Green, Green,
                Red, Green, Green, Blue, Red, Blue, Green, Blue, Red, Green,
            ],
        )
        .unwrap()
    }
    fn image(cfa: crate::metadata::ColorFilterArray) -> RawImage {
        let mut raw = RawImage::new(RawImageType::U16);
        raw.dimensions = Point::new(768, 6);
        raw.cfa = cfa;
        raw
    }
    fn run(bytes: &[u8], raw: &mut RawImage) -> Result<()> {
        decode(ByteStream::new(Buffer::new(bytes)?, Endianness::Big), raw)
    }

    #[test]
    fn compressed_header_rejects_bad_signature_for_bayer_and_xtrans() {
        for cfa in [bayer(), xtrans()] {
            let mut raw = image(cfa);
            let err = run(&header(0, 0, 14), &mut raw).unwrap_err();
            assert_eq!(err.message, "compressed RAF header check");
        }
    }

    #[test]
    fn compressed_header_with_rounded_width_below_width_is_rejected() {
        let mut bytes = header(0x4953, 0, 14);
        bytes[9..11].copy_from_slice(&792u16.to_be_bytes());
        let mut raw = image(bayer());
        let err = run(&bytes, &mut raw).unwrap_err();
        assert_eq!(err.message, "compressed RAF header check");
    }

    #[test]
    fn compressed_twelve_bit_rejection_is_explicit_for_both_cfa_paths() {
        for (kind, cfa) in [(0, bayer()), (16, xtrans())] {
            let mut raw = image(cfa);
            let err = run(&header(0x4953, kind, 12), &mut raw).unwrap_err();
            assert!(err
                .message
                .starts_with("Aha, finally, a 12-bit compressed RAF!"));
        }
    }

    #[test]
    fn synthetic_truncated_blocks_fail_safely_on_bayer_and_xtrans_paths() {
        for (kind, cfa) in [(0, bayer()), (16, xtrans())] {
            let mut bytes = header(0x4953, kind, 14);
            bytes.extend(4u32.to_be_bytes());
            bytes.extend([0u8; 4]);
            let mut raw = image(cfa);
            assert!(run(&bytes, &mut raw).is_err());
        }
    }
}
