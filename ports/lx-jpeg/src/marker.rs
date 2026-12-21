// Derived from libjpeg-turbo 3.2.1 jdmarker.c, jdinput.c and jutils.c.
// Copyright (C) 1991-1998, Thomas G. Lane.
// Copyright (C) 2012-2026, D. R. Commander and libjpeg-turbo contributors.
// See LICENSE.md and README.ijg.

use crate::{Error, ErrorKind, Result, Warning, WarningKind};

pub(crate) const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

pub(crate) struct Input<'a> {
    data: &'a [u8],
    pub(crate) offset: usize,
    pub(crate) warnings: Vec<Warning>,
    pending_marker: Option<u8>,
    discarded_bytes: usize,
    eof_reported: bool,
    dht_eof_low_byte: bool,
}

impl<'a> Input<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Result<Self> {
        if !data.starts_with(&[0xff, 0xd8]) {
            return Err(Error {
                kind: if data.is_empty() {
                    ErrorKind::EmptyInput
                } else {
                    ErrorKind::MissingSoi
                },
                offset: 0,
            });
        }
        Ok(Self {
            data,
            offset: 2,
            warnings: Vec::new(),
            pending_marker: None,
            discarded_bytes: 0,
            eof_reported: false,
            dht_eof_low_byte: false,
        })
    }

    pub(crate) fn error(&self, kind: ErrorKind) -> Error {
        Error {
            kind,
            offset: self.offset,
        }
    }

    pub(crate) fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self.offset + len;
        let bytes = self
            .data
            .get(self.offset..end)
            .ok_or_else(|| self.error(ErrorKind::Truncated))?;
        self.offset = end;
        Ok(bytes)
    }

    pub(crate) fn warn(&mut self, kind: WarningKind) {
        self.warnings.push(Warning {
            kind,
            offset: self.offset,
        });
    }

    fn eof_marker(&mut self) -> u8 {
        if !self.eof_reported {
            self.warn(WarningKind::PrematureEndOfFile);
            self.eof_reported = true;
        }
        0xd9
    }

    /// Takes up to eight plain entropy bytes, or leaves input untouched when
    /// a stuffed byte, marker, or the end of the slice may be encountered.
    #[inline]
    pub(crate) fn plain_entropy(&mut self, count: u8) -> Option<u64> {
        if self.pending_marker.is_some() {
            return None;
        }
        let bytes = self.data.get(self.offset..)?.first_chunk::<8>()?;
        let word = u64::from_be_bytes(*bytes);
        let inverted = !word;
        // Detect a zero byte in the inverted word, hence an FF in the input.
        if inverted.wrapping_sub(0x0101_0101_0101_0101) & !inverted & 0x8080_8080_8080_8080 != 0 {
            return None;
        }
        self.offset += usize::from(count);
        Some(word >> (64 - count * 8))
    }

    /// Reads a stuffed entropy byte or records the marker ending the segment.
    pub(crate) fn entropy_byte(&mut self) -> Result<Option<u8>> {
        if self.pending_marker.is_some() {
            return Ok(None);
        }
        if self.offset == self.data.len() {
            self.pending_marker = Some(self.eof_marker());
            return Ok(None);
        }
        let value = self.byte()?;
        if value == 0xff {
            let marker = self.after_ff_or_eoi()?;
            if marker != 0 {
                self.pending_marker = Some(marker);
                return Ok(None);
            }
        }
        Ok(Some(value))
    }

    pub(crate) fn marker(&mut self) -> Result<u8> {
        if let Some(marker) = self.pending_marker.take() {
            return Ok(marker);
        }
        let start = self.offset;
        let marker = loop {
            if self.offset == self.data.len() {
                break self.eof_marker();
            }
            if self.byte()? != 0xff {
                self.discarded_bytes += 1;
                continue;
            }
            let marker = self.after_ff_or_eoi()?;
            if marker != 0 {
                break marker;
            }
            self.discarded_bytes += 2;
        };
        let count = std::mem::take(&mut self.discarded_bytes);
        if count != 0 {
            self.warnings.push(Warning {
                kind: WarningKind::ExtraneousBytes {
                    count,
                    next_marker: marker,
                },
                offset: start,
            });
        }
        Ok(marker)
    }

    /// Returns whether resynchronization left an unread marker for later.
    pub(crate) fn restart(&mut self, expected: u8, discarded: usize) -> Result<bool> {
        self.discarded_bytes += discarded;
        let mut marker = self.marker()?;
        if marker == 0xd0 + expected {
            return Ok(false);
        }
        self.warn(WarningKind::RestartResync {
            actual: marker,
            expected,
        });
        loop {
            let restart = (0xd0..=0xd7).contains(&marker);
            let distance = marker.wrapping_sub(0xd0 + expected) & 7;
            if marker < 0xc0 || restart && matches!(distance, 6 | 7) {
                marker = self.marker()?;
                continue;
            }
            if !restart || matches!(distance, 1 | 2) {
                self.pending_marker = Some(marker);
                return Ok(true);
            }
            return Ok(false);
        }
    }

    fn after_ff_or_eoi(&mut self) -> Result<u8> {
        loop {
            if self.offset == self.data.len() {
                return Ok(self.eof_marker());
            }
            let byte = self.byte()?;
            if byte != 0xff {
                return Ok(byte);
            }
        }
    }

    pub(crate) fn dht_byte(&mut self) -> Result<u8> {
        if self.offset < self.data.len() {
            return self.byte();
        }
        self.dht_eof_low_byte = !self.dht_eof_low_byte;
        if self.dht_eof_low_byte {
            self.warn(WarningKind::PrematureEndOfFile);
            Ok(0xff)
        } else {
            Ok(0xd9)
        }
    }

    pub(crate) fn segment(&mut self) -> Result<&'a [u8]> {
        let length = u16::from_be_bytes([self.byte()?, self.byte()?]);
        if length < 2 {
            return Err(self.error(ErrorKind::InvalidMarker));
        }
        self.take(usize::from(length - 2))
    }
}
