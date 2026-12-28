//! Adobe `dng_big_table` payloads, as Camera Raw stores them in XMP `crs:Table_*`.
//!
//! A look's colour data is not written into the XMP as plain numbers. Adobe serialises a
//! `dng_big_table` to binary, deflates it behind a four-byte uncompressed-size prefix, then
//! text-encodes the result with the DNG SDK's own base-85 variant
//! (`dng_big_table::ASCIItoBinary`). The XMP carries that text under `crs:Table_<md5>`, and
//! `crs:LookTable` / `crs:RGBTable` name the table by the MD5 of the *uncompressed* bytes.
//!
//! Only the table structures the first build can evaluate are decoded: the hue/sat/value look
//! table and the RGB table. Anything else is reported as unsupported rather than guessed at.

use crate::{MAX_TABLE_SAMPLES, MAX_LUT_EDGE};

/// `btt_LookTable`, from `dng_tag_values.h`.
const BTT_LOOK_TABLE: u32 = 0;
/// `btt_RGBTable`.
const BTT_RGB_TABLE: u32 = 1;

/// Look table limits, from `dng_look_table` in `dng_big_table.h`.
const MAX_LOOK_HUE: u32 = 360;
const MAX_LOOK_SAT: u32 = 256;
const MAX_LOOK_VAL: u32 = 256;
const MAX_LOOK_SAMPLES: u64 = 36 * 32 * 16;

/// `dng_hue_sat_map` encoding values.
pub const ENCODING_LINEAR: u32 = 0;
pub const ENCODING_SRGB: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BigTableError {
    /// The text is not valid in the DNG SDK alphabet, or its length cannot carry a table.
    BadEncoding,
    /// The declared uncompressed size is not plausible for a table this build can hold.
    BadSize(u32),
    /// The deflate stream is damaged or truncated.
    BadStream,
    /// The table structure is understood but its parameters are out of range.
    BadFormat(&'static str),
    /// A table type this build does not evaluate.
    Unsupported(u32),
}

impl std::fmt::Display for BigTableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadEncoding => write!(f, "table text is not valid Camera Raw base-85"),
            Self::BadSize(n) => write!(f, "table declares an implausible size of {n} bytes"),
            Self::BadStream => write!(f, "table stream is damaged"),
            Self::BadFormat(reason) => write!(f, "table is malformed: {reason}"),
            Self::Unsupported(tag) => write!(f, "table type {tag} is not supported"),
        }
    }
}

impl std::error::Error for BigTableError {}

/// A hue/sat/value look table: per-cell hue shift in degrees, saturation and value scales.
#[derive(Clone, Debug, PartialEq)]
pub struct LookTableData {
    pub hue_divs: u32,
    pub sat_divs: u32,
    pub val_divs: u32,
    pub encoding: u32,
    /// `hue_divs * sat_divs * val_divs` triples, hue slowest then saturation then value.
    pub deltas: Vec<[f32; 3]>,
    pub min_amount: f64,
    pub max_amount: f64,
    /// True when the table removes all saturation, so the look is monochrome at full amount.
    pub monochrome: bool,
}

/// An RGB table: a 1D tone curve or a 3D lattice, in the table's own primaries and transfer.
#[derive(Clone, Debug, PartialEq)]
pub struct RgbTableData {
    pub dimensions: u32,
    pub divisions: u32,
    pub primaries: u32,
    pub gamma: u32,
    pub gamut: u32,
    pub min_amount: f64,
    pub max_amount: f64,
    pub monochrome: bool,
    /// `divisions` entries for a 1D table, `divisions³` for a 3D table, RGB triples.
    pub samples: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BigTable {
    Look(LookTableData),
    Rgb(RgbTableData),
}

/// The DNG SDK's base-85 alphabet: digit value 0..=84 maps to these characters.
const ALPHABET: &[u8; 85] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?`'|()[]{}@%$#";

/// `dng_big_table::ASCIItoBinary`. Characters outside the alphabet are skipped, exactly as the
/// SDK skips them, and a trailing partial group contributes its low bytes in ascending order.
///
/// The SDK accumulates in a `uint32`, so a group of five top-digit characters wraps rather than
/// saturating; the same wrapping arithmetic is used here.
fn ascii_to_binary(text: &[u8], out: &mut Vec<u8>) {
    let mut phase = 0u32;
    let mut value = 0u32;
    for &ch in text {
        let Some(digit) = digit_of(ch) else { continue };
        phase += 1;
        let digit = u32::from(digit);
        match phase {
            1 => value = digit,
            2 => value = value.wrapping_add(digit.wrapping_mul(85)),
            3 => value = value.wrapping_add(digit.wrapping_mul(85 * 85)),
            4 => value = value.wrapping_add(digit.wrapping_mul(85 * 85 * 85)),
            _ => {
                value = value.wrapping_add(digit.wrapping_mul(85u32.wrapping_pow(4)));
                out.extend_from_slice(&value.to_le_bytes());
                phase = 0;
            }
        }
    }
    // The SDK writes the leftover bytes at their final positions, leaving the high ones unset.
    if phase > 1 {
        out.push(value as u8);
    }
    if phase > 2 {
        out.push((value >> 8) as u8);
    }
    if phase > 3 {
        out.push((value >> 16) as u8);
    }
}

fn digit_of(ch: u8) -> Option<u8> {
    // `kDecodeTable` in `dng_big_table.cpp`, inverted. A linear scan over 85 bytes is cheaper
    // than a 96-entry table for the handful of tables a scan decodes.
    ALPHABET.iter().position(|&a| a == ch).map(|i| i as u8)
}

/// Largest uncompressed table this build will inflate: the biggest legal RGB lattice.
fn max_uncompressed_bytes() -> u64 {
    // 16-byte header, `64³` RGB triples at 16 bits each, then the trailer.
    let samples = (MAX_LUT_EDGE as u64).pow(3) * 3 * 2;
    samples + 16 + 64
}

/// Decode one `crs:Table_*` payload.
///
/// The XMP names a table by the MD5 of its uncompressed bytes. Adobe's own files always agree,
/// but third-party look files reuse a name across revisions, so the name is reported by
/// [`table_fingerprint`] rather than treated as a validation of the content.
pub fn decode_big_table(text: &str) -> Result<BigTable, BigTableError> {
    let raw = inflate_table(text)?;
    parse_table(&raw)
}

/// The MD5 the DNG SDK would name this payload by, upper-case hex.
pub fn table_fingerprint(text: &str) -> Result<String, BigTableError> {
    inflate_table(text).map(|raw| format!("{:032X}", u128::from_be_bytes(md5_bytes(&raw))))
}

fn inflate_table(text: &str) -> Result<Vec<u8>, BigTableError> {
    let mut binary = Vec::new();
    ascii_to_binary(text.as_bytes(), &mut binary);
    if binary.len() < 5 {
        return Err(BigTableError::BadEncoding);
    }
    let declared = u32::from_le_bytes([binary[0], binary[1], binary[2], binary[3]]);
    if u64::from(declared) > max_uncompressed_bytes() {
        return Err(BigTableError::BadSize(declared));
    }
    let mut raw = Vec::with_capacity(declared as usize);
    let mut decoder = flate2::Decompress::new(true);
    decoder
        .decompress_vec(&binary[4..], &mut raw, flate2::FlushDecompress::Finish)
        .map_err(|_| BigTableError::BadStream)?;
    if raw.len() != declared as usize {
        return Err(BigTableError::BadStream);
    }
    Ok(raw)
}

fn parse_table(raw: &[u8]) -> Result<BigTable, BigTableError> {
    let tag = read_u32(raw, 0)?;
    match tag {
        BTT_LOOK_TABLE => parse_look_table(raw).map(BigTable::Look),
        BTT_RGB_TABLE => parse_rgb_table(raw).map(BigTable::Rgb),
        other => Err(BigTableError::Unsupported(other)),
    }
}

fn parse_look_table(raw: &[u8]) -> Result<LookTableData, BigTableError> {
    let version = read_u32(raw, 4)?;
    if version != 1 && version != 2 {
        return Err(BigTableError::BadFormat("unknown look table version"));
    }
    let hue_divs = read_u32(raw, 8)?;
    let sat_divs = read_u32(raw, 12)?;
    let val_divs = read_u32(raw, 16)?;
    if hue_divs < 1
        || hue_divs > MAX_LOOK_HUE
        || sat_divs < 1
        || sat_divs > MAX_LOOK_SAT
        || val_divs < 1
        || val_divs > MAX_LOOK_VAL
    {
        return Err(BigTableError::BadFormat("look table divisions out of range"));
    }
    let count = u64::from(hue_divs) * u64::from(sat_divs) * u64::from(val_divs);
    if count > MAX_LOOK_SAMPLES || count as usize * 3 > MAX_TABLE_SAMPLES {
        return Err(BigTableError::BadFormat("look table is too large"));
    }
    let mut offset = 20;
    let mut deltas = Vec::with_capacity(count as usize);
    let mut monochrome = true;
    for _ in 0..count {
        let hue_shift = read_f32(raw, offset)?;
        let sat_scale = read_f32(raw, offset + 4)?;
        let val_scale = read_f32(raw, offset + 8)?;
        if sat_scale != 0.0 {
            monochrome = false;
        }
        deltas.push([hue_shift, sat_scale, val_scale]);
        offset += 12;
    }
    let encoding = read_u32(raw, offset)?;
    if encoding != ENCODING_LINEAR && encoding != ENCODING_SRGB {
        return Err(BigTableError::BadFormat("unknown look table encoding"));
    }
    offset += 4;
    let (min_amount, max_amount) = if version != 1 {
        let min = read_f64(raw, offset)?;
        let max = read_f64(raw, offset + 8)?;
        if !min.is_finite() || !max.is_finite() || !(0.0..=1.0).contains(&min) || max < 1.0 {
            return Err(BigTableError::BadFormat("look table amount range"));
        }
        offset += 16;
        (min, max)
    } else {
        (1.0, 1.0)
    };
    // A trailing flags word is optional; the SDK reads it only when four bytes remain.
    let _flags = if offset + 4 <= raw.len() { read_u32(raw, offset)? } else { 0 };
    Ok(LookTableData {
        hue_divs,
        sat_divs,
        val_divs,
        encoding,
        deltas,
        min_amount,
        max_amount,
        monochrome,
    })
}

fn parse_rgb_table(raw: &[u8]) -> Result<RgbTableData, BigTableError> {
    let version = read_u32(raw, 4)?;
    if version != 1 {
        return Err(BigTableError::BadFormat("unknown RGB table version"));
    }
    let dimensions = read_u32(raw, 8)?;
    let divisions = read_u32(raw, 12)?;
    if dimensions != 1 && dimensions != 3 {
        return Err(BigTableError::BadFormat("RGB table dimensions"));
    }
    let edge = divisions as usize;
    if edge < 2 || edge > MAX_LUT_EDGE {
        return Err(BigTableError::BadFormat("RGB table divisions out of range"));
    }
    let count = if dimensions == 1 { edge } else { edge * edge * edge };
    if count * 3 > MAX_TABLE_SAMPLES {
        return Err(BigTableError::BadFormat("RGB table is too large"));
    }
    // Each stored sample is a 16-bit delta from the identity ramp, R slowest and B fastest.
    let nop = |index: usize| -> u16 {
        // For a two-node table rounding 65535 up would wrap white to zero.
        if divisions == 2 { return if index == 0 {0} else {u16::MAX}; }
        (((index as u32) * 0xFFFF + (divisions >> 1)) / (divisions - 1)) as u16
    };
    let mut samples = Vec::with_capacity(count);
    let mut offset = 16;
    let mut monochrome = true;
    for r in 0..if dimensions == 1 { 1 } else { edge } {
        for g in 0..if dimensions == 1 { 1 } else { edge } {
            for b in 0..if dimensions == 1 { 1 } else { edge } {
                let dr = read_u16(raw, offset)?;
                let dg = read_u16(raw, offset + 2)?;
                let db = read_u16(raw, offset + 4)?;
                offset += 6;
                let rgb = [
                    f32::from(dr.wrapping_add(nop(if dimensions == 1 { b } else { r }))) / 65535.0,
                    f32::from(dg.wrapping_add(nop(if dimensions == 1 { b } else { g }))) / 65535.0,
                    f32::from(db.wrapping_add(nop(if dimensions == 1 { b } else { b }))) / 65535.0,
                ];
                if rgb[0] != rgb[1] || rgb[1] != rgb[2] {
                    monochrome = false;
                }
                samples.push(rgb);
            }
        }
    }
    let primaries = read_u32(raw, offset)?;
    let gamma = read_u32(raw, offset + 4)?;
    let gamut = read_u32(raw, offset + 8)?;
    if primaries >= 5 || gamma >= 5 || gamut >= 2 {
        return Err(BigTableError::BadFormat("RGB table colour metadata"));
    }
    let min_amount = read_f64(raw, offset + 12)?;
    let max_amount = read_f64(raw, offset + 20)?;
    if !min_amount.is_finite()
        || !max_amount.is_finite()
        || !(0.0..=1.0).contains(&min_amount)
        || max_amount < 1.0
    {
        return Err(BigTableError::BadFormat("RGB table amount range"));
    }
    Ok(RgbTableData {
        dimensions,
        divisions,
        primaries,
        gamma,
        gamut,
        min_amount,
        max_amount,
        monochrome,
        samples,
    })
}

fn read_u16(raw: &[u8], offset: usize) -> Result<u16, BigTableError> {
    raw.get(offset..offset + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or(BigTableError::BadFormat("truncated table"))
}

fn read_u32(raw: &[u8], offset: usize) -> Result<u32, BigTableError> {
    raw.get(offset..offset + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or(BigTableError::BadFormat("truncated table"))
}

fn read_f32(raw: &[u8], offset: usize) -> Result<f32, BigTableError> {
    read_u32(raw, offset).map(f32::from_bits)
}

fn read_f64(raw: &[u8], offset: usize) -> Result<f64, BigTableError> {
    raw.get(offset..offset + 8)
        .map(|s| f64::from_le_bytes(s.try_into().expect("eight bytes")))
        .ok_or(BigTableError::BadFormat("truncated table"))
}

/// MD5, as the DNG SDK's `dng_fingerprint` computes it for big-table names.
fn md5_bytes(data: &[u8]) -> [u8; 16] {
    md5::compute(data)
}

pub(crate) mod md5 {
    //! The MD5 needed for big-table fingerprints, in the DNG SDK's own formulation.
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];

    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];

    pub fn compute(data: &[u8]) -> [u8; 16] {
        let mut state: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
        let mut chunks = data.chunks_exact(64);
        for block in &mut chunks {
            absorb(&mut state, block);
        }
        let rest = chunks.remainder();
        let mut tail = [0u8; 128];
        tail[..rest.len()].copy_from_slice(rest);
        tail[rest.len()] = 0x80;
        let tail_len = if rest.len() < 56 { 64 } else { 128 };
        let bits = (data.len() as u64).wrapping_mul(8);
        tail[tail_len - 8..tail_len].copy_from_slice(&bits.to_le_bytes());
        for block in tail[..tail_len].chunks_exact(64) {
            absorb(&mut state, block);
        }
        let mut out = [0u8; 16];
        for (i, word) in state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        out
    }

    fn absorb(state: &mut [u32; 4], block: &[u8]) {
        let mut words = [0u32; 16];
        for (i, word) in words.iter_mut().enumerate() {
            *word = u32::from_le_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        let [mut a, mut b, mut c, mut d] = *state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let rotated = a
                .wrapping_add(f)
                .wrapping_add(K[i])
                .wrapping_add(words[g])
                .rotate_left(S[i]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(rotated);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The DNG SDK's own alphabet, round-tripped through a known MD5.
    #[test]
    fn alphabet_is_bijective() {
        let mut seen = [false; 85];
        for &ch in ALPHABET {
            let digit = digit_of(ch).expect("alphabet character");
            assert!(!seen[digit as usize], "duplicate digit {digit}");
            seen[digit as usize] = true;
        }
        assert!(seen.iter().all(|s| *s));
    }

    #[test]
    fn md5_matches_known_vectors() {
        assert_eq!(
            format!("{:032x}", u128::from_be_bytes(md5_bytes(b""))),
            "d41d8cd98f00b204e9800998ecf8427e"
        );
        assert_eq!(
            format!("{:032x}", u128::from_be_bytes(md5_bytes(b"abc"))),
            "900150983cd24fb0d6963f7d28e17f72"
        );
        let long = vec![b'a'; 1000];
        assert_eq!(
            format!("{:032x}", u128::from_be_bytes(md5_bytes(&long))),
            "cabe45dcc9ae5b66ba86600cca6b8ba8"
        );
    }

    #[test]
    fn base85_tail_keeps_low_bytes_ascending() {
        // Three digits carry two bytes; the SDK writes the low one first.
        let mut out = Vec::new();
        ascii_to_binary(b"012", &mut out);
        let value = 0 + 85 + 2 * 85 * 85;
        assert_eq!(out, vec![value as u8, (value >> 8) as u8]);
        // Four digits carry three bytes; five digits carry the whole word.
        let mut out = Vec::new();
        ascii_to_binary(b"0123", &mut out);
        assert_eq!(out.len(), 3);
        let mut out = Vec::new();
        ascii_to_binary(b"01234", &mut out);
        assert_eq!(out.len(), 4);
        let value = 0 + 85 + 2 * 85u32.pow(2) + 3 * 85u32.pow(3) + 4 * 85u32.pow(4);
        assert_eq!(out, value.to_le_bytes().to_vec());
    }

    /// Characters the SDK's decode table rejects are skipped, not treated as zero.
    #[test]
    fn rejected_characters_are_skipped() {
        let mut out = Vec::new();
        ascii_to_binary(b"0 1\t2", &mut out);
        let mut plain = Vec::new();
        ascii_to_binary(b"012", &mut plain);
        assert_eq!(out, plain);
    }
}
