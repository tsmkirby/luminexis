// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/metadata/cr3_parser.cpp and src/decoders/crx.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

mod entropy;
mod media;
mod metadata;
mod reconstruct;
mod wavelet;

use super::Family;
use crate::Error;

pub use media::{Component, QuantizationStep, Subband, Tile};
pub use metadata::{
    read_metadata, CanonAreas, CanonColor, CanonSensor, CanonSettings, Color, Cr3, ExifExposure,
    FrameMakerNote, Gps, Identification, InsetCrop, LensInfo, Metadata, Other, Preview,
    PreviewFormat, PreviewSource, Raw2ImageOptions, ShootingInfo, Sizes, Thumbnail, ThumbnailError,
    ThumbnailFormat, ThumbnailSession, TiffDirectory, TiffTag, UnpackedCr3,
};
pub use reconstruct::Mosaic;

pub(super) const FAMILY: Family = Family {
    matches: |bytes| bytes.get(4..12) == Some(b"ftypcrx "),
    select_media,
};

const MAX_TRACKS: usize = 16;
const MAX_TABLE_ENTRIES: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Compression {
    pub version: u16,
    pub width: u32,
    pub height: u32,
    pub tile_width: u32,
    pub tile_height: u32,
    pub bits: u8,
    pub planes: u8,
    pub cfa_layout: u8,
    pub encoding: u8,
    pub levels: u8,
    pub has_tile_columns: bool,
    pub has_tile_rows: bool,
    pub media_header_size: u32,
    pub median_bits: u8,
}

impl Compression {
    fn parse(data: &[u8]) -> Result<Self, Error> {
        if data.len() < 40 {
            return Err(Error::InvalidCrxHeader);
        }
        let flags = data[25];
        let mode = data[26];
        let mut header = Self {
            version: be16(&data[4..]),
            width: be32(&data[8..]),
            height: be32(&data[12..]),
            tile_width: be32(&data[16..]),
            tile_height: be32(&data[20..]),
            bits: data[24],
            planes: flags >> 4,
            cfa_layout: flags & 15,
            encoding: mode >> 4,
            levels: mode & 15,
            has_tile_columns: data[27] & 0x80 != 0,
            has_tile_rows: data[27] & 0x40 != 0,
            media_header_size: be32(&data[28..]),
            median_bits: data[24],
        };
        if data[32] & 0x80 != 0 && header.planes == 4 && data.len() >= 85 && data[56] & 0x40 != 0 {
            header.median_bits = data[84];
        }
        let valid_planes = match header.planes {
            1 => header.cfa_layout == 0 && header.encoding == 0 && header.bits == 8,
            4 => {
                (header.width | header.height | header.tile_width | header.tile_height) & 1 == 0
                    && header.cfa_layout <= 3
                    && header.bits != 8
            }
            _ => false,
        };
        let valid_encoding = match header.encoding {
            1 => header.bits <= 15,
            0 | 3 => header.bits <= 14,
            _ => false,
        };
        if !matches!(header.version, 0x100 | 0x200)
            || header.media_header_size == 0
            || !valid_planes
            || !valid_encoding
            || header.tile_width > header.width
            || header.tile_height > header.height
            || header.levels > 3
        {
            return Err(Error::InvalidCrxHeader);
        }
        Ok(header)
    }

    fn bit_count(self) -> u128 {
        u128::from(self.width) * u128::from(self.height) * u128::from(self.bits)
    }
}

#[derive(Debug)]
pub struct Media<'a> {
    pub track_index: usize,
    pub raw_count: u32,
    pub offset: u64,
    pub sample: &'a [u8],
    pub compression: Compression,
}

impl<'a> Media<'a> {
    pub fn tiles(&self) -> Result<Vec<Tile<'a>>, Error> {
        media::parse_tiles(self)
    }

    /// Reconstruct the selected sample into row-major sensor coordinates.
    pub fn unpack(&self, workers: usize) -> Result<Mosaic, Error> {
        reconstruct::unpack(self, workers)
    }
}

struct Atom<'a> {
    tag: [u8; 4],
    data: &'a [u8],
}

struct Atoms<'a> {
    rest: &'a [u8],
    root: bool,
}

impl<'a> Atoms<'a> {
    fn next(&mut self) -> Result<Option<Atom<'a>>, Error> {
        if self.rest.len() < 8 {
            return Ok(None);
        }
        let tag = self.rest[4..8].try_into().unwrap();
        let (size, header_size) = match be32(self.rest) {
            0 if self.root => (self.rest.len() as u64, 8),
            0 => return Err(Error::InvalidAtom),
            1 if self.rest.len() >= 16 => (be64(&self.rest[8..]) & i64::MAX as u64, 16),
            1 => return Err(Error::InvalidAtom),
            size => (u64::from(size), 8),
        };
        let size = usize::try_from(size).map_err(|_| Error::InvalidAtom)?;
        let data = self.rest.get(header_size..size).ok_or(Error::InvalidAtom)?;
        self.rest = &self.rest[size..];
        Ok(Some(Atom { tag, data }))
    }
}

fn child<'a>(data: &'a [u8], tag: &[u8; 4]) -> Result<Option<&'a [u8]>, Error> {
    let mut atoms = Atoms {
        rest: data,
        root: false,
    };
    while let Some(atom) = atoms.next()? {
        if &atom.tag == tag {
            return Ok(Some(atom.data));
        }
    }
    Ok(None)
}

#[derive(Default)]
struct Track<'a> {
    compression: Option<Compression>,
    jpeg: bool,
    ctmd: bool,
    cdi1: Option<&'a [u8]>,
    sample_count: u32,
    fixed_sample_size: u32,
    sample_sizes: &'a [u8],
    chunk_offsets: &'a [u8],
    samples_to_chunks: &'a [u8],
}

impl<'a> Track<'a> {
    fn parse(data: &'a [u8]) -> Result<Self, Error> {
        let mut track = Self::default();
        let Some(mdia) = child(data, b"mdia")? else {
            return Ok(track);
        };
        let Some(handler) = child(mdia, b"hdlr")? else {
            return Ok(track);
        };
        let handler = handler.get(8..12);
        let Some(minf) = child(mdia, b"minf")? else {
            return Ok(track);
        };
        let Some(stbl) = child(minf, b"stbl")? else {
            return Ok(track);
        };
        let mut atoms = Atoms {
            rest: stbl,
            root: false,
        };
        while let Some(atom) = atoms.next()? {
            match &atom.tag {
                b"stsd" if handler == Some(b"vide") && atom.data.get(12..16) == Some(b"CRAW") => {
                    let descriptions = atom.data.get(8..).ok_or(Error::InvalidAtom)?;
                    let Some(craw) = child(descriptions, b"CRAW")? else {
                        continue;
                    };
                    let children = craw.get(82..).ok_or(Error::InvalidAtom)?;
                    if let Some(cmp1) = child(children, b"CMP1")? {
                        if cmp1.len() < 40 {
                            return Err(Error::InvalidCrxHeader);
                        }
                        track.compression = Compression::parse(cmp1).ok();
                    }
                    track.jpeg = child(children, b"JPEG")?.is_some();
                    track.cdi1 = child(children, b"CDI1")?;
                }
                b"stsd" if handler == Some(b"meta") && atom.data.get(12..16) == Some(b"CTMD") => {
                    track.ctmd = true;
                }
                b"stsz" if atom.data.len() >= 12 => {
                    track.fixed_sample_size = be32(&atom.data[4..]);
                    track.sample_count = be32(&atom.data[8..]);
                    if track.fixed_sample_size == 0 {
                        track.sample_sizes = table(atom.data, 12, track.sample_count, 4)?;
                    }
                }
                b"co64" if atom.data.len() >= 16 => {
                    track.chunk_offsets = table(atom.data, 8, be32(&atom.data[4..]), 8)?;
                }
                b"stsc" if atom.data.len() >= 12 => {
                    track.samples_to_chunks = table(atom.data, 8, be32(&atom.data[4..]), 12)?;
                }
                _ => {}
            }
        }
        Ok(track)
    }

    // selectCRXTrack uses the first offset and first size directly for frame 0.
    fn sample(&self, frame: u32) -> Result<(u64, u32), Error> {
        let size_at = |index: u32| {
            if self.fixed_sample_size != 0 {
                Ok(self.fixed_sample_size)
            } else {
                let offset = usize::try_from(index)
                    .ok()
                    .and_then(|n| n.checked_mul(4))
                    .ok_or(Error::InvalidSampleTable)?;
                self.sample_sizes
                    .get(offset..)
                    .filter(|data| data.len() >= 4)
                    .map(be32)
                    .ok_or(Error::InvalidSampleTable)
            }
        };
        if frame == 0 {
            let offset = self.chunk_offsets.get(..8).map(be64).unwrap_or(0);
            return Ok((offset, size_at(0).unwrap_or(0)));
        }
        if frame >= self.sample_count {
            return Err(Error::MissingRawTrack);
        }
        let mut runs = self.samples_to_chunks.as_chunks::<12>().0.iter().peekable();
        let mut run = runs.next().ok_or(Error::InvalidSampleTable)?;
        let mut index = 0u32;
        for (chunk, bytes) in self.chunk_offsets.as_chunks::<8>().0.iter().enumerate() {
            while runs
                .peek()
                .is_some_and(|next| be32(*next) as usize == chunk + 1)
            {
                run = runs.next().unwrap();
            }
            let count = be32(&run[4..]);
            let mut offset = be64(bytes);
            for _ in 0..count {
                if index >= self.sample_count {
                    return Err(Error::InvalidSampleTable);
                }
                let size = size_at(index)?;
                if index == frame {
                    return Ok((offset, size));
                }
                offset = offset
                    .checked_add(u64::from(size))
                    .ok_or(Error::InvalidSampleTable)?;
                index += 1;
            }
        }
        Err(Error::MissingRawTrack)
    }
}

fn table(data: &[u8], header: usize, count: u32, entry_size: usize) -> Result<&[u8], Error> {
    let count = count as usize;
    if !(1..=MAX_TABLE_ENTRIES).contains(&count) {
        return Err(Error::InvalidSampleTable);
    }
    data.get(header..header + count * entry_size)
        .ok_or(Error::InvalidSampleTable)
}

fn tracks(file: &[u8]) -> Result<Vec<Track<'_>>, Error> {
    let mut tracks = Vec::new();
    let mut root = Atoms {
        rest: file,
        root: true,
    };
    while let Some(atom) = root.next()? {
        if &atom.tag != b"moov" {
            continue;
        }
        let mut movie = Atoms {
            rest: atom.data,
            root: false,
        };
        while let Some(entry) = movie.next()? {
            if &entry.tag == b"trak" && tracks.len() < MAX_TRACKS {
                tracks.push(Track::parse(entry.data)?);
            }
        }
    }
    Ok(tracks)
}

fn select_track(tracks: &[Track<'_>], shot_select: u32) -> Result<(usize, u32, u32), Error> {
    let maximum = tracks
        .iter()
        .filter_map(|track| track.compression)
        .map(Compression::bit_count)
        .max()
        .filter(|bits| *bits >= 8)
        .ok_or(Error::MissingRawTrack)?;
    let candidates: Vec<_> = tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| {
            track
                .compression
                .is_some_and(|hdr| hdr.bit_count() == maximum)
        })
        .collect();
    let frames = candidates
        .iter()
        .map(|(_, track)| track.sample_count)
        .max()
        .unwrap_or(0);
    let (selected, frame, raw_count) = if frames > 1 {
        if candidates.len() > 1 {
            return Err(Error::MissingRawTrack);
        }
        (candidates[0], shot_select.min(frames), frames)
    } else {
        let index = (shot_select as usize).min(candidates.len() - 1);
        (candidates[index], 0, candidates.len() as u32)
    };
    Ok((selected.0, frame, raw_count))
}

fn select_media(file: &[u8], shot_select: u32) -> Result<Media<'_>, Error> {
    let tracks = tracks(file)?;
    let (track_index, frame, raw_count) = select_track(&tracks, shot_select)?;
    let track = &tracks[track_index];
    let (offset, size) = track.sample(frame)?;
    let sample = sample_slice(file, offset, size)?;
    Ok(Media {
        track_index,
        raw_count,
        offset,
        sample,
        compression: track.compression.unwrap(),
    })
}

fn sample_slice(file: &[u8], offset: u64, size: u32) -> Result<&[u8], Error> {
    let start = usize::try_from(offset).map_err(|_| Error::InvalidSampleTable)?;
    let end = start
        .checked_add(size as usize)
        .ok_or(Error::InvalidSampleTable)?;
    file.get(start..end).ok_or(Error::InvalidSampleTable)
}

fn be16(bytes: &[u8]) -> u16 {
    u16::from_be_bytes(bytes[..2].try_into().unwrap())
}

fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

fn be64(bytes: &[u8]) -> u64 {
    u64::from_be_bytes(bytes[..8].try_into().unwrap())
}
