// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed codes/{AbstractPrefixCode*,HuffmanCode,PrefixCode*}.h.
// Copyright (C) 2017 Axel Waggershauser
// Copyright (C) 2017-2023 Roman Lebedev
// See NOTICE for the original PrefixCodeLookupDecoder.h attribution.

use crate::bitstreams::{BitOrder, BitPump, BitWriter};
use crate::{Error, ErrorKind, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeKind {
    Baseline,
    Vc5,
}

impl CodeKind {
    fn limits(self) -> (u8, usize, u32) {
        match self {
            Self::Baseline => (16, 162, 255),
            Self::Vc5 => (26, 264, 524287),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeSymbol {
    pub bits: u32,
    pub len: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefixCode {
    kind: CodeKind,
    entries: Vec<(CodeSymbol, u32)>,
    canonical: bool,
}

impl PrefixCode {
    pub fn huffman_count(kind: CodeKind, counts: &[u8]) -> Result<usize> {
        let (max_len, max_count, _) = kind.limits();
        if counts.len() != usize::from(max_len) {
            return Err(code_error("Wrong codes-per-length table size"));
        }
        let count: usize = counts.iter().map(|&value| usize::from(value)).sum();
        if count == 0 {
            return Err(code_error("Codes-per-length table is empty"));
        }
        if count > max_count {
            return Err(code_error("Too big code-values table"));
        }
        let mut available = 2;
        for (index, &used) in counts.iter().enumerate() {
            let used = u32::from(used);
            let len = index + 1;
            if used > (1 << len) {
                return Err(code_error(format!(
                    "Corrupt Huffman. Can never have {used} codes in {len}-bit len"
                )));
            }
            if used > available {
                return Err(code_error(format!("Corrupt Huffman. Can only fit {available} out of {used} codes in {len}-bit len")));
            }
            available = 2 * (available - used);
        }
        Ok(count)
    }

    pub fn huffman(kind: CodeKind, counts: &[u8], values: &[u32]) -> Result<Self> {
        if Self::huffman_count(kind, counts)? != values.len() {
            return Err(code_error("Wrong number of Huffman code values"));
        }
        let mut symbols = Vec::with_capacity(values.len());
        let mut bits = 0;
        for (index, &count) in counts.iter().enumerate() {
            let len = (index + 1) as u8;
            for _ in 0..count {
                symbols.push(CodeSymbol { bits, len });
                bits += 1;
            }
            bits <<= 1;
        }
        let mut code = Self::explicit(kind, &symbols, values)?;
        code.canonical = true;
        Ok(code)
    }

    pub fn explicit(kind: CodeKind, symbols: &[CodeSymbol], values: &[u32]) -> Result<Self> {
        let (max_len, _, max_value) = kind.limits();
        if symbols.is_empty() || symbols.len() != values.len() {
            return Err(code_error("Malformed code"));
        }
        if symbols
            .iter()
            .any(|s| s.len == 0 || s.len > max_len || s.bits >= 1 << s.len)
        {
            return Err(code_error("Invalid prefix symbol"));
        }
        if let Some(&value) = values.iter().find(|&&value| value > max_value) {
            return Err(code_error(format!(
                "Corrupt Huffman code: code value {value} is larger than maximum {max_value}"
            )));
        }
        if symbols.windows(2).any(|pair| pair[0].len > pair[1].len) {
            return Err(code_error("Code symbols are not globally ordered"));
        }
        for (i, symbol) in symbols.iter().enumerate() {
            for prefix in &symbols[..i] {
                if symbol.bits >> (symbol.len - prefix.len) == prefix.bits {
                    return Err(code_error("Not prefix codes!"));
                }
            }
        }
        Ok(Self {
            kind,
            entries: symbols
                .iter()
                .copied()
                .zip(values.iter().copied())
                .collect(),
            canonical: false,
        })
    }

    pub fn entries(&self) -> &[(CodeSymbol, u32)] {
        &self.entries
    }

    fn check_mode(&self, mode: DecodeMode) -> Result<()> {
        if let DecodeMode::Difference { .. } = mode {
            if self.kind != CodeKind::Baseline {
                return Err(code_error("Code kind does not support difference decoding"));
            }
            if let Some((_, value)) = self.entries.iter().find(|(_, value)| *value > 16) {
                return Err(code_error(format!(
                    "Corrupt Huffman code: difference length {value} longer than 16"
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeMode {
    Value,
    Difference { dng_bug_16: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Vector,
    Tree,
    Lookup,
}

#[derive(Debug, Default, Clone)]
struct TreeNode {
    children: [Option<usize>; 2],
    value: Option<u32>,
}

#[derive(Debug, Clone)]
enum Search {
    Vector,
    Tree(Vec<TreeNode>),
    Lookup(Vec<Option<LookupLevel>>),
}

#[derive(Debug, Clone)]
struct LookupLevel {
    first: u32,
    last: u32,
    first_index: usize,
}

const LUT_BITS: u8 = 11;
const LUT_SIZE: usize = 1 << LUT_BITS;
const LUT_LENGTH_MASK: i32 = 0xff;
const LUT_RESOLVED: i32 = 0x100;
const LUT_VALUE_SHIFT: u32 = 9;

#[derive(Debug, Clone)]
pub struct PrefixDecoder {
    code: PrefixCode,
    mode: DecodeMode,
    search: Search,
    lut: Option<Box<[i32; LUT_SIZE]>>,
}

#[derive(Clone, Copy)]
pub(crate) struct HuffmanLut<'a> {
    decoder: &'a PrefixDecoder,
    entries: &'a [i32; LUT_SIZE],
}

impl HuffmanLut<'_> {
    #[inline(always)]
    pub(crate) fn decode<const JPEG: bool>(self, pump: &mut BitPump<'_>) -> Result<i32> {
        pump.fill_huffman::<JPEG>()?;
        self.decode_cached(pump)
    }

    /// Decode after the caller has already filled at least 32 bits.
    #[inline(always)]
    pub(crate) fn decode_cached(self, pump: &mut BitPump<'_>) -> Result<i32> {
        let index = pump.peek_filled_msb(LUT_BITS) as usize;
        debug_assert!(index < self.entries.len());
        // The top eleven bits are always in the fixed 2048-entry table.
        #[allow(unsafe_code)]
        let entry = unsafe { *self.entries.get_unchecked(index) };
        pump.skip_filled_msb(entry as u8);
        let value = entry >> LUT_VALUE_SHIFT;
        if entry & LUT_RESOLVED != 0 {
            Ok(value)
        } else if entry != 0 {
            Ok(pump.get_filled_difference(value as u8))
        } else {
            self.decoder.decode_fallback(pump, LUT_BITS)
        }
    }
}

impl PrefixDecoder {
    pub fn new(
        code: PrefixCode,
        mode: DecodeMode,
        backend: Backend,
        use_lut: bool,
    ) -> Result<Self> {
        code.check_mode(mode)?;
        let search = match backend {
            Backend::Vector => Search::Vector,
            Backend::Tree => {
                let mut nodes = vec![TreeNode::default()];
                for &(symbol, value) in &code.entries {
                    let mut parent = 0;
                    for shift in (0..symbol.len).rev() {
                        let branch = ((symbol.bits >> shift) & 1) as usize;
                        parent = match nodes[parent].children[branch] {
                            Some(child) => child,
                            None => {
                                let child = nodes.len();
                                nodes[parent].children[branch] = Some(child);
                                nodes.push(TreeNode::default());
                                child
                            }
                        };
                    }
                    nodes[parent].value = Some(value);
                }
                Search::Tree(nodes)
            }
            Backend::Lookup => {
                if !code.canonical {
                    return Err(code_error("Lookup requires canonical Huffman codes"));
                }
                let mut levels: Vec<Option<LookupLevel>> =
                    vec![None; usize::from(code.kind.limits().0) + 1];
                for (index, &(symbol, _)) in code.entries.iter().enumerate() {
                    let level = &mut levels[usize::from(symbol.len)];
                    match level {
                        Some(level) => level.last = symbol.bits,
                        None => {
                            *level = Some(LookupLevel {
                                first: symbol.bits,
                                last: symbol.bits,
                                first_index: index,
                            })
                        }
                    }
                }
                Search::Lookup(levels)
            }
        };
        let lut = use_lut.then(|| Self::build_lut::<LUT_BITS, LUT_SIZE>(&code, mode));
        Ok(Self {
            code,
            mode,
            search,
            lut,
        })
    }

    pub fn mode(&self) -> DecodeMode {
        self.mode
    }

    /// The vendored default is an 11-bit LUT with a canonical lookup backend.
    pub fn huffman(code: PrefixCode, mode: DecodeMode) -> Result<Self> {
        Self::new(code, mode, Backend::Lookup, true)
    }

    pub(crate) fn huffman_lut(&self) -> HuffmanLut<'_> {
        HuffmanLut {
            decoder: self,
            entries: self
                .lut
                .as_deref()
                .expect("Huffman decoder with lookup table"),
        }
    }

    fn build_lut<const WIDTH: u8, const SIZE: usize>(
        code: &PrefixCode,
        mode: DecodeMode,
    ) -> Box<[i32; SIZE]> {
        // Zero marks a miss. A hit packs a nonzero length, a flag indicating
        // a fully resolved payload, and a signed value in one 32-bit entry.
        let mut lut = Box::new([0; SIZE]);
        for &(symbol, value) in &code.entries {
            if symbol.len > WIDTH {
                break;
            }
            let suffix = WIDTH - symbol.len;
            let first = (symbol.bits << suffix) as usize;
            for offset in 0..(1 << suffix) {
                let (bits, flags, decoded) = match mode {
                    DecodeMode::Value => (symbol.len, LUT_RESOLVED, value as i32),
                    DecodeMode::Difference { dng_bug_16 } if value == 16 => (
                        symbol.len + if dng_bug_16 { 16 } else { 0 },
                        LUT_RESOLVED,
                        -32768,
                    ),
                    DecodeMode::Difference { .. } if value <= u32::from(suffix) => {
                        let bits = value as u8;
                        let diff = (offset as u32 >> (suffix - bits)) & ((1 << bits) - 1);
                        (symbol.len + bits, LUT_RESOLVED, extend(diff, bits))
                    }
                    DecodeMode::Difference { .. } => (symbol.len, 0, value as i32),
                };
                lut[first + offset] = (decoded << LUT_VALUE_SHIFT) | flags | i32::from(bits);
            }
        }
        lut
    }

    #[inline]
    pub fn decode(&self, pump: &mut BitPump<'_>) -> Result<i32> {
        check_order(pump.order())?;
        self.decode_msb(pump)
    }

    #[inline(always)]
    pub(crate) fn decode_msb(&self, pump: &mut BitPump<'_>) -> Result<i32> {
        if let Some(lut) = &self.lut {
            return self.decode_msb_lut::<LUT_BITS>(pump, &lut[..]);
        }
        pump.fill_32()?;
        self.decode_fallback(pump, 0)
    }

    #[inline(always)]
    pub(crate) fn decode_msb_lut<const WIDTH: u8>(
        &self,
        pump: &mut BitPump<'_>,
        lut: &[i32],
    ) -> Result<i32> {
        pump.fill_32()?;
        let entry = lut[pump.peek_filled_msb(WIDTH) as usize];
        // A resolved symbol consumes its prefix and residual in one skip.
        pump.skip_filled_msb((entry & LUT_LENGTH_MASK) as u8);
        let value = entry >> LUT_VALUE_SHIFT;
        if entry & LUT_RESOLVED != 0 {
            return Ok(value);
        }
        if entry != 0 {
            return Ok(extend(pump.get_filled_msb(value as u8), value as u8));
        }
        self.decode_fallback(pump, WIDTH)
    }

    #[inline(never)]
    fn decode_fallback(&self, pump: &mut BitPump<'_>, ruled_out: u8) -> Result<i32> {
        let value = match &self.search {
            Search::Tree(nodes) => {
                let mut node = &nodes[0];
                while node.value.is_none() {
                    let branch = pump.get_no_fill(1)? as usize;
                    let child = node.children[branch].ok_or_else(invalid_prefix)?;
                    node = &nodes[child];
                }
                node.value.expect("matched leaf")
            }
            Search::Lookup(levels) => {
                let prefix = pump.peek_filled_msb(32);
                let mut found = None;
                for (bits, level) in levels.iter().enumerate().skip(usize::from(ruled_out) + 1) {
                    if let Some(level) = level {
                        let code = prefix >> (32 - bits);
                        if (level.first..=level.last).contains(&code) {
                            pump.skip_filled_msb(bits as u8);
                            found = Some(
                                self.code.entries
                                    [level.first_index + (code - level.first) as usize]
                                    .1,
                            );
                            break;
                        }
                    }
                }
                if found.is_none() {
                    pump.skip_filled_msb((levels.len() - 1) as u8);
                }
                found.ok_or_else(invalid_prefix)?
            }
            Search::Vector => {
                let mut len = 0;
                let mut code = 0;
                let mut found = None;
                for &(symbol, value) in &self.code.entries {
                    let step = symbol.len - len;
                    if step != 0 {
                        code = (code << step) | pump.get_no_fill(step)?;
                        len = symbol.len;
                    }
                    if code == symbol.bits {
                        found = Some(value);
                        break;
                    }
                }
                found.ok_or_else(invalid_prefix)?
            }
        };
        self.process_value(pump, value)
    }

    fn process_value(&self, pump: &mut BitPump<'_>, value: u32) -> Result<i32> {
        match self.mode {
            DecodeMode::Value => Ok(value as i32),
            DecodeMode::Difference { dng_bug_16 } if value == 16 => {
                if dng_bug_16 {
                    pump.skip_no_fill(16)?;
                }
                Ok(-32768)
            }
            DecodeMode::Difference { .. } if value == 0 => Ok(0),
            DecodeMode::Difference { .. } => {
                let len = value as u8;
                Ok(extend(pump.get_no_fill(len)?, len))
            }
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct DummyPrefixDecoder;

impl DummyPrefixDecoder {
    pub fn decode(self, _pump: &mut BitPump<'_>) -> i32 {
        0
    }
}

#[derive(Debug, Clone)]
pub struct PrefixVectorEncoder {
    code: PrefixCode,
    mode: DecodeMode,
}

impl PrefixVectorEncoder {
    pub fn new(code: PrefixCode, mode: DecodeMode) -> Result<Self> {
        code.check_mode(mode)?;
        Ok(Self { code, mode })
    }

    pub fn encode(&self, writer: &mut BitWriter, value: i32) -> Result<()> {
        check_order(writer.order())?;
        match self.mode {
            DecodeMode::Value => self.write_symbol(writer, value as u32),
            DecodeMode::Difference { dng_bug_16 } => {
                if !(-32768..=32767).contains(&value) {
                    return Err(code_error("Difference is outside the JPEG range"));
                }
                let len = (32 - value.unsigned_abs().leading_zeros()) as u8;
                self.write_symbol(writer, u32::from(len))?;
                if len == 16 && !dng_bug_16 {
                    return Ok(());
                }
                let bits = if value >= 0 {
                    value as u32
                } else {
                    ((1 << len) - 1) - value.unsigned_abs()
                };
                writer.put(bits, len)
            }
        }
    }

    fn write_symbol(&self, writer: &mut BitWriter, value: u32) -> Result<()> {
        let (symbol, _) = self
            .code
            .entries
            .iter()
            .find(|(_, entry)| *entry == value)
            .ok_or_else(|| code_error("Value is absent from the prefix code"))?;
        writer.put(symbol.bits, symbol.len)
    }
}

fn extend(diff: u32, len: u8) -> i32 {
    if len == 0 || diff & (1 << (len - 1)) != 0 {
        diff as i32
    } else {
        diff as i32 - ((1 << len) - 1)
    }
}

fn check_order(order: BitOrder) -> Result<()> {
    match order {
        BitOrder::Msb | BitOrder::Msb32 | BitOrder::Jpeg => Ok(()),
        _ => Err(code_error("Bit order does not support prefix codes")),
    }
}

fn invalid_prefix() -> Error {
    code_error("Corrupt Huffman code: invalid prefix")
}

fn code_error(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::RawDecoder, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_backends_decode_short_symbols_fallbacks_and_dng_sentinel() {
        let mut counts = [0; 16];
        counts[0] = 1;
        counts[1] = 1;
        counts[2] = 1;
        counts[11] = 1;
        let code = PrefixCode::huffman(CodeKind::Baseline, &counts, &[0, 4, 16, 9]).unwrap();
        for dng_bug_16 in [false, true] {
            let mode = DecodeMode::Difference { dng_bug_16 };
            let encoder = PrefixVectorEncoder::new(code.clone(), mode).unwrap();
            let expected = [0, 9, -13, -32768, 257, -435, -32768, 0];
            let mut writer = BitWriter::new(BitOrder::Msb);
            for value in expected {
                encoder.encode(&mut writer, value).unwrap();
            }
            let encoded = writer.finish();
            for backend in [Backend::Vector, Backend::Tree, Backend::Lookup] {
                for use_lut in [false, true] {
                    let decoder = PrefixDecoder::new(code.clone(), mode, backend, use_lut).unwrap();
                    let mut pump = BitPump::new(&encoded, BitOrder::Msb).unwrap();
                    for value in expected {
                        assert_eq!(decoder.decode(&mut pump).unwrap(), value);
                    }
                }
            }
        }
    }

    #[test]
    fn vc5_explicit_values_are_not_limited_to_baseline_bytes() {
        let code =
            PrefixCode::explicit(CodeKind::Vc5, &[CodeSymbol { bits: 1, len: 3 }], &[524287])
                .unwrap();
        let decoder = PrefixDecoder::new(code, DecodeMode::Value, Backend::Tree, true).unwrap();
        let mut pump = BitPump::new(&[0x20, 0, 0, 0], BitOrder::Msb).unwrap();
        assert_eq!(decoder.decode(&mut pump).unwrap(), 524287);
    }

    #[test]
    fn invalid_huffman_counts_and_overlapping_prefixes_are_decoder_errors() {
        let mut counts = [0; 16];
        counts[0] = 2;
        counts[1] = 1;
        assert_eq!(
            PrefixCode::huffman_count(CodeKind::Baseline, &counts)
                .unwrap_err()
                .kind,
            ErrorKind::RawDecoder
        );
        let symbols = [
            CodeSymbol { bits: 0, len: 1 },
            CodeSymbol { bits: 1, len: 2 },
        ];
        assert!(PrefixCode::explicit(CodeKind::Baseline, &symbols, &[0, 1]).is_err());
    }
}
