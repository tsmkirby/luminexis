use std::io::{self, Write};

use crate::{ColorSpace, ErrorKind, Result};

use super::lossless::{encode_lossless, LosslessSettings};
use super::{
    encode, encode_12, encode_abbreviated, encode_abbreviated_12, error, validate_image,
    EncodeOptions, Marker, MAX_MARKER,
};

/// Sample precision and process for a packed scanline source.
#[derive(Clone, Copy, Debug)]
pub enum ScanlineEncoding {
    Dct8,
    Dct12,
    Lossless(LosslessSettings),
}

enum Samples {
    Bytes(Vec<u8>),
    Words(Vec<u16>),
}

/// Accepts top-to-bottom packed scanlines and buffers the raster until finish.
pub struct ScanlineEncoder<'a> {
    width: usize,
    height: usize,
    row_samples: usize,
    next_row: usize,
    input: ColorSpace,
    encoding: ScanlineEncoding,
    samples: Samples,
    options: EncodeOptions<'a>,
    markers: Vec<(u8, Vec<u8>)>,
    pending_marker: Option<(u8, usize, Vec<u8>)>,
}

impl<'a> ScanlineEncoder<'a> {
    pub fn start(
        width: usize,
        height: usize,
        input: ColorSpace,
        encoding: ScanlineEncoding,
        options: &EncodeOptions<'a>,
    ) -> Result<Self> {
        validate_image(width, height, options)?;
        let channels = if let Some((_, channels)) = input.rgb_input_layout() {
            channels
        } else {
            match input {
                ColorSpace::Gray => 1,
                ColorSpace::YCbCr => 3,
                ColorSpace::Cmyk | ColorSpace::Ycck => 4,
                _ => return Err(error(ErrorKind::UnsupportedColorConversion)),
            }
        };
        let words = match encoding {
            ScanlineEncoding::Dct8 => false,
            ScanlineEncoding::Dct12 => true,
            ScanlineEncoding::Lossless(settings) => settings.precision > 8,
        };
        Ok(Self {
            width,
            height,
            row_samples: width * channels,
            next_row: 0,
            input,
            encoding,
            samples: if words {
                Samples::Words(Vec::new())
            } else {
                Samples::Bytes(Vec::new())
            },
            options: options.clone(),
            markers: Vec::new(),
            pending_marker: None,
        })
    }

    pub fn next_scanline(&self) -> usize {
        self.next_row
    }

    /// Discard the uncommitted image and return to the first scanline.
    /// Dimensions, encoding options and their static markers remain configured.
    pub fn abort(&mut self) {
        self.next_row = 0;
        match &mut self.samples {
            Samples::Bytes(samples) => samples.clear(),
            Samples::Words(samples) => samples.clear(),
        }
        self.markers.clear();
        self.pending_marker = None;
    }

    /// Append an APP or COM marker before the first scanline.
    pub fn write_marker(&mut self, code: u8, payload: &[u8]) -> Result<()> {
        self.start_marker(code, payload.len())?;
        if !payload.is_empty() {
            self.write_marker_bytes(payload)?;
        }
        Ok(())
    }

    /// Start an APP or COM marker whose payload will be supplied in chunks.
    pub fn start_marker(&mut self, code: u8, length: usize) -> Result<()> {
        if self.next_row != 0
            || self.pending_marker.is_some()
            || !matches!(code, 0xe0..=0xef | 0xfe)
            || length > MAX_MARKER
        {
            return Err(error(ErrorKind::InvalidMarker));
        }
        self.markers
            .try_reserve(1)
            .map_err(|_| error(ErrorKind::ResourceLimit))?;
        let mut payload = Vec::new();
        payload
            .try_reserve_exact(length)
            .map_err(|_| error(ErrorKind::ResourceLimit))?;
        if length == 0 {
            self.markers.push((code, payload));
        } else {
            self.pending_marker = Some((code, length, payload));
        }
        Ok(())
    }

    pub fn write_marker_bytes(&mut self, bytes: &[u8]) -> Result<()> {
        let (code, length, payload) = self
            .pending_marker
            .as_mut()
            .ok_or_else(|| error(ErrorKind::InvalidMarker))?;
        if bytes.len() > *length - payload.len() {
            return Err(error(ErrorKind::InvalidMarker));
        }
        payload.extend_from_slice(bytes);
        if payload.len() == *length {
            let marker = (*code, std::mem::take(payload));
            self.markers.push(marker);
            self.pending_marker = None;
        }
        Ok(())
    }

    /// Accept byte rows, ignoring trailing padding in each row.
    pub fn write_scanlines(&mut self, rows: &[&[u8]]) -> Result<usize> {
        let rows = self.check_rows(rows)?;
        let Samples::Bytes(samples) = &mut self.samples else {
            return Err(error(ErrorKind::UnsupportedPrecision));
        };
        append_rows(samples, rows, self.row_samples)?;
        self.next_row += rows.len();
        Ok(rows.len())
    }

    /// Accept 12-bit DCT or 9- through 16-bit predictive rows.
    pub fn write_word_scanlines(&mut self, rows: &[&[u16]]) -> Result<usize> {
        let rows = self.check_rows(rows)?;
        let Samples::Words(samples) = &mut self.samples else {
            return Err(error(ErrorKind::UnsupportedPrecision));
        };
        append_rows(samples, rows, self.row_samples)?;
        self.next_row += rows.len();
        Ok(rows.len())
    }

    fn check_rows<'b, T>(&self, rows: &'b [&'b [T]]) -> Result<&'b [&'b [T]]> {
        if self.pending_marker.is_some() {
            return Err(error(ErrorKind::InvalidMarker));
        }
        let rows = &rows[..rows.len().min(self.height - self.next_row)];
        if rows.iter().any(|row| row.len() < self.row_samples) {
            return Err(error(ErrorKind::InvalidFrame));
        }
        Ok(rows)
    }

    /// Build a complete or abbreviated DCT JPEG, or a complete predictive JPEG.
    /// A caller can supply missing rows and retry if finishing is premature.
    pub fn finish(&self, abbreviated: bool) -> Result<Vec<u8>> {
        if self.next_row != self.height || self.pending_marker.is_some() {
            return Err(error(ErrorKind::InvalidFrame));
        }
        let mut markers = self.options.markers.to_vec();
        markers.extend(self.markers.iter().map(|(code, bytes)| Marker {
            code: *code,
            payload: bytes,
        }));
        let options = EncodeOptions {
            markers: &markers,
            ..self.options.clone()
        };
        let (w, h, input) = (self.width, self.height, self.input);
        match (&self.samples, self.encoding, abbreviated) {
            (Samples::Bytes(samples), ScanlineEncoding::Dct8, false) => {
                encode(samples, w, h, input, &options)
            }
            (Samples::Bytes(samples), ScanlineEncoding::Dct8, true) => {
                encode_abbreviated(samples, w, h, input, &options)
            }
            (Samples::Words(samples), ScanlineEncoding::Dct12, false) => {
                encode_12(samples, w, h, input, &options)
            }
            (Samples::Words(samples), ScanlineEncoding::Dct12, true) => {
                encode_abbreviated_12(samples, w, h, input, &options)
            }
            (Samples::Bytes(samples), ScanlineEncoding::Lossless(settings), false) => {
                encode_lossless(samples, w, h, input, settings, &options)
            }
            (Samples::Words(samples), ScanlineEncoding::Lossless(settings), false) => {
                encode_lossless(samples, w, h, input, settings, &options)
            }
            _ => Err(error(ErrorKind::UnsupportedProcess)),
        }
    }

    /// Attach a destination to the finished JPEG. Call `JpegDestination::flush`
    /// to deliver the bytes. Short writes and temporary I/O errors are resumable.
    pub fn finish_to<W: Write>(&self, abbreviated: bool, writer: W) -> Result<JpegDestination<W>> {
        Ok(JpegDestination {
            writer,
            bytes: self.finish(abbreviated)?,
            written: 0,
        })
    }
}

fn append_rows<T: Copy>(samples: &mut Vec<T>, rows: &[&[T]], width: usize) -> Result<()> {
    let incoming = rows
        .len()
        .checked_mul(width)
        .ok_or_else(|| error(ErrorKind::ResourceLimit))?;
    samples
        .try_reserve(incoming)
        .map_err(|_| error(ErrorKind::ResourceLimit))?;
    for row in rows {
        samples.extend_from_slice(&row[..width]);
    }
    Ok(())
}

/// Owns a JPEG and a destination, retaining the byte offset after an I/O error.
pub struct JpegDestination<W> {
    writer: W,
    bytes: Vec<u8>,
    written: usize,
}

impl<W: Write> JpegDestination<W> {
    /// Deliver remaining bytes and flush the underlying writer.
    pub fn flush(&mut self) -> io::Result<()> {
        while self.written < self.bytes.len() {
            match self.writer.write(&self.bytes[self.written..]) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(count) => self.written += count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        self.writer.flush()
    }

    pub fn into_inner(self) -> W {
        self.writer
    }
}
