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
}

impl<'a> Input<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Result<Self> {
        if !data.starts_with(&[0xff, 0xd8]) {
            return Err(Error {
                kind: ErrorKind::MissingSoi,
                offset: 0,
            });
        }
        Ok(Self {
            data,
            offset: 2,
            warnings: Vec::new(),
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

    /// Reads a stuffed entropy byte, leaving a marker for the marker reader.
    pub(crate) fn entropy_byte(&mut self) -> Result<Option<u8>> {
        let offset = self.offset;
        let value = self.byte()?;
        if value == 0xff && self.after_ff()? != 0 {
            self.offset = offset;
            Ok(None)
        } else {
            Ok(Some(value))
        }
    }

    pub(crate) fn marker(&mut self) -> Result<u8> {
        let start = self.offset;
        let mut discarded = 0;
        loop {
            let value = self.byte()?;
            if value != 0xff {
                discarded += 1;
                continue;
            }
            let marker = self.after_ff()?;
            if marker == 0 {
                discarded += 2;
                continue;
            }
            if discarded != 0 {
                self.warnings.push(Warning {
                    kind: WarningKind::ExtraneousBytes {
                        count: discarded,
                        next_marker: marker,
                    },
                    offset: start,
                });
            }
            return Ok(marker);
        }
    }

    pub(crate) fn at_eof(&self) -> bool {
        self.offset == self.data.len()
    }

    pub(crate) fn after_ff(&mut self) -> Result<u8> {
        loop {
            let byte = self.byte()?;
            if byte != 0xff {
                return Ok(byte);
            }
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
