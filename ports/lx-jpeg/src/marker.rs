// Derived from libjpeg-turbo 3.2.1 jdmarker.c, jdinput.c and jutils.c.
// Copyright (C) 1991-1998, Thomas G. Lane.
// Copyright (C) 2012-2026, D. R. Commander and libjpeg-turbo contributors.
// See LICENSE.md and README.ijg.

use crate::{Error, ErrorKind, Marker, Result, Warning, WarningKind};

pub(crate) const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// A saved APP or COM segment. The payload can be truncated by the save limit.
#[derive(Clone, Copy, Debug)]
pub struct SavedMarker<'a> {
    pub marker: Marker<'a>,
    pub original_length: usize,
}

/// A restart marker mismatch reported to a custom source recovery policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RestartMismatch {
    /// The full marker byte, for example 0xd0 for RST0.
    pub actual: u8,
    /// Expected restart index, from 0 to 7.
    pub expected: u8,
    pub offset: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RestartAction {
    /// Use the default JPEG recovery policy, including its warning.
    Default,
    /// Discard the marker and resume decoding the next MCU.
    Discard,
    /// Leave the marker for the next restart or scan.
    LeaveUnread,
    /// Read the next marker and call the policy again.
    ScanNext,
}

type MarkerProcessor<'a> = Box<dyn FnMut(Marker<'a>) -> Result<()> + Send + Sync + 'a>;
type RestartProcessor<'a> = Box<dyn FnMut(RestartMismatch) -> RestartAction + Send + Sync + 'a>;

#[derive(Default)]
struct MarkerHandlers<'a> {
    saved: Vec<SavedMarker<'a>>,
    processors: [Option<MarkerProcessor<'a>>; 17],
    limits: [usize; 17],
}

fn app_com_index(code: u8) -> Option<usize> {
    match code {
        0xe0..=0xef => Some(usize::from(code - 0xe0)),
        0xfe => Some(16),
        _ => None,
    }
}

pub(crate) struct Input<'a> {
    data: &'a [u8],
    pub(crate) cursor: Cursor,
    pub(crate) suspend_entropy: bool,
    marker_handlers: Option<Box<MarkerHandlers<'a>>>,
    restart_processor: Option<RestartProcessor<'a>>,
}

pub(crate) struct Cursor {
    pub(crate) offset: usize,
    pub(crate) warnings: Vec<Warning>,
    pending_marker: Option<u8>,
    discarded_bytes: usize,
    eof_reported: bool,
    dht_eof_low_byte: bool,
    marker_search: Option<MarkerSearch>,
}

#[derive(Clone, Copy)]
struct MarkerSearch {
    start: usize,
    after_ff: bool,
}

pub(crate) struct EntropyCheckpoint {
    offset: usize,
    pending_marker: Option<u8>,
    discarded_bytes: usize,
    eof_reported: bool,
    marker_search: Option<MarkerSearch>,
    warnings: usize,
}

#[derive(Default)]
pub(crate) struct StreamProgress {
    pub(crate) marker: Option<u8>,
    entropy_offset: usize,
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
            suspend_entropy: false,
            marker_handlers: None,
            restart_processor: None,
            cursor: Cursor {
                offset: 2,
                warnings: Vec::new(),
                pending_marker: None,
                discarded_bytes: 0,
                eof_reported: false,
                dht_eof_low_byte: false,
                marker_search: None,
            },
        })
    }

    pub(crate) fn resume(data: &'a [u8], cursor: Cursor) -> Self {
        Self { data, cursor, suspend_entropy: false, marker_handlers: None, restart_processor: None }
    }

    pub(crate) fn set_marker_limit(&mut self, code: u8, limit: usize) -> Result<()> {
        let index = app_com_index(code)
            .ok_or_else(|| self.error(ErrorKind::UnknownMarker { marker: code }))?;
        let handlers = self.marker_handlers.get_or_insert_with(Box::default);
        handlers.processors[index] = None;
        let minimum = match code {
            0xe0 => 14,
            0xee => 12,
            _ => 0,
        };
        handlers.limits[index] = if limit == 0 { 0 } else { limit.max(minimum) };
        Ok(())
    }

    pub(crate) fn set_marker_processor(
        &mut self, code: u8, handler: MarkerProcessor<'a>,
    ) -> Result<()> {
        let index = app_com_index(code)
            .ok_or_else(|| self.error(ErrorKind::UnknownMarker { marker: code }))?;
        let handlers = self.marker_handlers.get_or_insert_with(Box::default);
        handlers.processors[index] = Some(handler);
        handlers.limits[index] = 0;
        Ok(())
    }

    pub(crate) fn saved_markers(&self) -> &[SavedMarker<'a>] {
        self.marker_handlers.as_ref().map_or(&[], |handlers| &handlers.saved)
    }

    /// Returns true when the built-in processing of this segment should run.
    pub(crate) fn process_marker(&mut self, code: u8, payload: &'a [u8]) -> Result<bool> {
        let Some(handlers) = &mut self.marker_handlers else {
            return Ok(true);
        };
        let index = app_com_index(code).expect("APP or COM");
        if let Some(processor) = &mut handlers.processors[index] {
            processor(Marker { code, payload })?;
            return Ok(false);
        }
        let limit = handlers.limits[index];
        if limit != 0 {
            handlers.saved.push(SavedMarker {
                marker: Marker { code, payload: &payload[..limit.min(payload.len())] },
                original_length: payload.len(),
            });
        }
        Ok(true)
    }

    pub(crate) fn set_restart_processor(&mut self, handler: RestartProcessor<'a>) {
        self.restart_processor = Some(handler);
    }

    pub(crate) fn replace_data(&mut self, data: &'a [u8]) -> Result<()> {
        let mut input = Self::new(data)?;
        input.marker_handlers = self.marker_handlers.take();
        if let Some(handlers) = &mut input.marker_handlers {
            handlers.saved.clear();
        }
        input.restart_processor = self.restart_processor.take();
        *self = input;
        Ok(())
    }

    pub(crate) fn entropy_checkpoint(&self) -> EntropyCheckpoint {
        EntropyCheckpoint {
            offset: self.cursor.offset,
            pending_marker: self.cursor.pending_marker,
            discarded_bytes: self.cursor.discarded_bytes,
            eof_reported: self.cursor.eof_reported,
            marker_search: self.cursor.marker_search,
            warnings: self.cursor.warnings.len(),
        }
    }

    pub(crate) fn restore_entropy(&mut self, checkpoint: EntropyCheckpoint) {
        self.cursor.offset = checkpoint.offset;
        self.cursor.pending_marker = checkpoint.pending_marker;
        self.cursor.discarded_bytes = checkpoint.discarded_bytes;
        self.cursor.eof_reported = checkpoint.eof_reported;
        self.cursor.marker_search = checkpoint.marker_search;
        self.cursor.warnings.truncate(checkpoint.warnings);
    }

    pub(crate) fn error(&self, kind: ErrorKind) -> Error {
        Error {
            kind,
            offset: self.cursor.offset,
        }
    }

    pub(crate) fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self.cursor.offset + len;
        let bytes = self
            .data
            .get(self.cursor.offset..end)
            .ok_or_else(|| self.error(ErrorKind::Truncated))?;
        self.cursor.offset = end;
        Ok(bytes)
    }

    pub(crate) fn warn(&mut self, kind: WarningKind) {
        self.cursor.warnings.push(Warning {
            kind,
            offset: self.cursor.offset,
        });
    }

    fn eof_marker(&mut self) -> u8 {
        if !self.cursor.eof_reported {
            self.warn(WarningKind::PrematureEndOfFile);
            self.cursor.eof_reported = true;
        }
        0xd9
    }

    pub(crate) fn entropy_window(&self, minimum: usize) -> Option<&'a [u8]> {
        let input = self.data.get(self.cursor.offset..)?;
        (self.cursor.pending_marker.is_none() && input.len() >= minimum).then_some(input)
    }
    /// Takes up to eight plain entropy bytes, or leaves input untouched when
    /// a stuffed byte, marker, or the end of the slice may be encountered.
    #[inline]
    pub(crate) fn plain_entropy(&mut self, count: u8) -> Option<u64> {
        if self.cursor.pending_marker.is_some() {
            return None;
        }
        let bytes = self.data.get(self.cursor.offset..)?.first_chunk::<8>()?;
        let word = u64::from_be_bytes(*bytes);
        let inverted = !word;
        // Detect a zero byte in the inverted word, hence an FF in the input.
        if inverted.wrapping_sub(0x0101_0101_0101_0101) & !inverted & 0x8080_8080_8080_8080 != 0 {
            return None;
        }
        self.cursor.offset += usize::from(count);
        Some(word >> (64 - count * 8))
    }

    #[inline]
    pub(crate) fn fast_entropy(&mut self) -> Option<u64> {
        self.plain_entropy(6).or_else(|| self.stuffed_entropy())
    }

    #[cold]
    fn stuffed_entropy(&mut self) -> Option<u64> {
        if self.cursor.pending_marker.is_some() {
            return None;
        }
        // jdhuff.c's 64-bit fast refill reads six data bytes. Twelve input
        // bytes suffice even if each byte is stuffed. A marker or short
        // buffer leaves the cursor untouched for the ordinary reader.
        let input = self.data.get(self.cursor.offset..)?.first_chunk::<12>()?;
        let (word, offset) = unstuff_six(input)?;
        self.cursor.offset += offset;
        Some(word)
    }

    /// Reads a stuffed entropy byte or records the marker ending the segment.
    pub(crate) fn entropy_byte(&mut self) -> Result<Option<u8>> {
        if self.cursor.pending_marker.is_some() {
            return Ok(None);
        }
        if self.cursor.offset == self.data.len() {
            if self.suspend_entropy {
                return Err(self.error(ErrorKind::Truncated));
            }
            self.cursor.pending_marker = Some(self.eof_marker());
            return Ok(None);
        }
        let value = self.byte()?;
        if value == 0xff {
            let marker = self.after_ff_or_eoi()?;
            if marker != 0 {
                self.cursor.pending_marker = Some(marker);
                return Ok(None);
            }
        }
        Ok(Some(value))
    }

    pub(crate) fn marker(&mut self) -> Result<u8> {
        self.read_marker(!self.suspend_entropy)?
            .ok_or_else(|| self.error(ErrorKind::Truncated))
    }

    pub(crate) fn read_marker(&mut self, finished: bool) -> Result<Option<u8>> {
        if let Some(marker) = self.cursor.pending_marker.take() {
            return Ok(Some(marker));
        }
        let mut search = self.cursor.marker_search.take().unwrap_or(MarkerSearch {
            start: self.cursor.offset,
            after_ff: false,
        });
        let marker = loop {
            if self.cursor.offset == self.data.len() {
                if !finished {
                    self.cursor.marker_search = Some(search);
                    return Ok(None);
                }
                break self.eof_marker();
            }
            let byte = self.byte()?;
            if byte == 0xff {
                search.after_ff = true;
            } else if !search.after_ff {
                self.cursor.discarded_bytes += 1;
            } else if byte == 0 {
                self.cursor.discarded_bytes += 2;
                search.after_ff = false;
            } else {
                break byte;
            }
        };
        let count = std::mem::take(&mut self.cursor.discarded_bytes);
        if count != 0 {
            self.cursor.warnings.push(Warning {
                kind: WarningKind::ExtraneousBytes {
                    count,
                    next_marker: marker,
                },
                offset: search.start,
            });
        }
        Ok(Some(marker))
    }

    /// Returns whether resynchronization left an unread marker for later.
    pub(crate) fn restart(&mut self, expected: u8, discarded: usize) -> Result<bool> {
        self.cursor.discarded_bytes += discarded;
        let mut marker = self.marker()?;
        if marker == 0xd0 + expected {
            return Ok(false);
        }
        while let Some(processor) = &mut self.restart_processor {
            let mismatch = RestartMismatch { actual: marker, expected, offset: self.cursor.offset };
            match processor(mismatch) {
                RestartAction::Default => break,
                RestartAction::Discard => return Ok(false),
                RestartAction::LeaveUnread => {
                    self.cursor.pending_marker = Some(marker);
                    return Ok(true);
                }
                RestartAction::ScanNext => marker = self.marker()?,
            }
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
                self.cursor.pending_marker = Some(marker);
                return Ok(true);
            }
            return Ok(false);
        }
    }

    fn after_ff_or_eoi(&mut self) -> Result<u8> {
        loop {
            if self.cursor.offset == self.data.len() {
                if self.suspend_entropy {
                    return Err(self.error(ErrorKind::Truncated));
                }
                return Ok(self.eof_marker());
            }
            let byte = self.byte()?;
            if byte != 0xff {
                return Ok(byte);
            }
        }
    }

    pub(crate) fn dht_byte(&mut self) -> Result<u8> {
        if self.cursor.offset < self.data.len() {
            return self.byte();
        }
        self.cursor.dht_eof_low_byte = !self.cursor.dht_eof_low_byte;
        if self.cursor.dht_eof_low_byte {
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

impl StreamProgress {
    // The entropy engines use synthetic EOI when a slice ends. Wait for a
    // real scan boundary before running them on a source that can still grow.
    pub(crate) fn has_payload(&mut self, input: &Input<'_>, marker: u8, wait_for_entropy: bool) -> bool {
        let offset = input.cursor.offset;
        let Some(length) = input.data[offset..].first_chunk::<2>() else {
            return false;
        };
        let length = usize::from(u16::from_be_bytes(*length));
        if length < 2 {
            return true;
        }
        let end = offset + length;
        if end > input.data.len() {
            return false;
        }
        if marker != 0xda || !wait_for_entropy {
            return true;
        }

        let mut position = self.entropy_offset.max(end);
        while position + 1 < input.data.len() {
            if input.data[position] == 0xff {
                match input.data[position + 1] {
                    0 | 0xd0..=0xd7 => position += 1,
                    0xff => {}
                    _ => {
                        self.entropy_offset = 0;
                        return true;
                    }
                }
            }
            position += 1;
        }
        self.entropy_offset = position;
        false
    }
}

#[cold]
pub(crate) fn unstuff_six(input: &[u8; 12]) -> Option<(u64, usize)> {
    let mut offset = 0;
    let mut word = 0;
    for _ in 0..6 {
        let byte = input[offset];
        offset += 1;
        if byte == 0xff {
            if input[offset] != 0 {
                return None;
            }
            offset += 1;
        }
        word = (word << 8) | u64::from(byte);
    }
    Some((word, offset))
}

