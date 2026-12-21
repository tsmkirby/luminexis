use crate::buffered::{render, scanlines};
use crate::decoder::DecodeState;
use crate::marker::{Cursor, Input, StreamProgress};
use crate::{
    CoefficientImage, DecodeOptions, Error, ErrorKind, PixelImage, Result, ScanlineDecoder, Warning,
};

/// Result of advancing a decoder whose source can temporarily run out of bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScanStatus {
    /// More bytes are needed to complete the next scan or find EOI.
    Suspended,
    /// The one-based number of the scan that just finished.
    ScanCompleted(usize),
    /// End of image.
    Complete,
}

/// A buffered JPEG decoder accepting chunks from a suspending source.
///
/// Completed scans are available for rendering while later scans arrive.
/// The decoder retains the compressed input and waits for a scan boundary
/// before entropy decoding that scan. [Self::with_mcu_suspension] also
/// exposes output rows while a scan is arriving.
pub struct StreamingDecoder {
    data: Vec<u8>,
    max_input_bytes: usize,
    cursor: Option<Cursor>,
    progress: StreamProgress,
    state: DecodeState,
    options: DecodeOptions,
    finished: bool,
    failure: Option<Error>,
}

impl StreamingDecoder {
    /// Starts a stream with a limit on compressed bytes accepted by `push`.
    pub fn new(options: DecodeOptions, max_input_bytes: usize) -> Self {
        Self {
            data: Vec::new(),
            max_input_bytes,
            cursor: None,
            progress: StreamProgress::default(),
            state: DecodeState::buffered(),
            options,
            finished: false,
            failure: None,
        }
    }

    /// Enables MCU-granular input suspension for Huffman and arithmetic
    /// DCT scans and predictive lossless scans. Use [Self::render_available]
    /// for output during an active scan.
    pub fn with_mcu_suspension(options: DecodeOptions, max_input_bytes: usize) -> Self {
        Self {
            state: DecodeState::with_mcu_suspension(),
            ..Self::new(options, max_input_bytes)
        }
    }

    /// Load tables for a subsequent abbreviated stream, before pushing input.
    pub fn load_tables(&mut self, tables: &[u8]) -> Result<()> {
        if !self.data.is_empty() || self.finished || self.failure.is_some() {
            return Err(Error { kind: ErrorKind::InvalidFrame, offset: self.data.len() });
        }
        self.state.load_tables(tables)
    }

    /// Abandon queued input and current output while retaining coding tables
    /// and the configured input and rendering limits.
    pub fn abort(&mut self) {
        self.data.clear();
        self.state.reset();
        self.cursor = None;
        self.progress = StreamProgress::default();
        self.finished = false;
        self.failure = None;
    }

    /// Provides more input. A temporary shortage is represented by calling
    /// `advance_scan` without supplying any more bytes.
    pub fn push(&mut self, bytes: &[u8]) -> Result<()> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        if self.finished {
            return Err(Error {
                kind: ErrorKind::InputClosed,
                offset: self.data.len(),
            });
        }
        let limit = Error {
            kind: ErrorKind::ResourceLimit,
            offset: self.data.len(),
        };
        if bytes.len() > self.max_input_bytes - self.data.len() {
            return Err(limit);
        }
        self.data.try_reserve(bytes.len()).map_err(|_| limit)?;
        self.data.extend_from_slice(bytes);
        Ok(())
    }

    /// Signals actual source EOF. The next advance applies the same
    /// truncation recovery as decoding a complete input slice.
    pub fn finish_input(&mut self) {
        self.finished = true;
    }

    pub fn advance_scan(&mut self) -> Result<ScanStatus> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        let result = self.advance();
        if let Err(error) = result {
            self.failure = Some(error);
        }
        result
    }

    fn advance(&mut self) -> Result<ScanStatus> {
        let mut input = if let Some(cursor) = self.cursor.take() {
            Input::resume(&self.data, cursor)
        } else if self.data.len() < 2 && !self.finished {
            return Ok(ScanStatus::Suspended);
        } else {
            Input::new(&self.data)?
        };
        let result = self.state.advance_inner(
            &mut input,
            self.options.max_blocks,
            Some(self.options.max_samples),
            Some(&mut self.progress),
            self.finished,
        );
        self.cursor = Some(input.cursor);
        result
    }

    /// Whether the input controller has reached the image's EOI.
    pub fn input_complete(&self) -> bool {
        self.state.is_complete()
    }

    pub fn coefficients(&self) -> Option<&CoefficientImage> {
        (self.failure.is_none() && !self.state.in_progress())
            .then(|| self.state.current_image())?
            .filter(|image| !image.lossless)
    }

    pub fn render(&self) -> Result<PixelImage> {
        self.render_with_options(self.options)
    }

    pub fn render_with_options(&self, options: DecodeOptions) -> Result<PixelImage> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        let offset = self.cursor.as_ref().map_or(0, |cursor| cursor.offset);
        if self.state.in_progress() {
            return Err(Error {
                kind: ErrorKind::NoOutputScan,
                offset,
            });
        }
        render(&self.state, options, offset)
    }

    /// Returns a raster containing the available rows of the current scan,
    /// with height set to the number of rows returned. The raster starts at
    /// row zero on every call. Returns None when the source has yet to supply
    /// enough data for the first output row, or while a two-pass palette
    /// requires the rest of the scan.
    pub fn render_available(&self) -> Result<Option<PixelImage>> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        if let Some((image, rows)) = self.state.partial_lossless() {
            if rows == 0 {
                return Ok(None);
            }
            return crate::pixels::render_lossless_rows(
                image, self.state.lossless_prefix_planes(rows), self.options, rows,
            ).map(Some);
        }
        if let Some((image, rows, dc, all_rows_ready)) = self.state.partial_image() {
            if all_rows_ready {
                return crate::pixels::render_dct(
                    image, self.options, None, self.state.smoothing(),
                ).map(Some);
            }
            return crate::pixels::render_prefix(
                image,
                self.options,
                self.state.smoothing(),
                rows,
                dc,
            );
        }
        if self.state.current_image().is_none() {
            Ok(None)
        } else {
            self.render().map(Some)
        }
    }

    /// Opens an independent scanline reader for the currently completed scan.
    /// The source can suspend or receive more bytes while rows are read.
    pub fn start_scanlines(&self, options: DecodeOptions) -> Result<ScanlineDecoder> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        let offset = self.cursor.as_ref().map_or(0, |cursor| cursor.offset);
        if self.state.in_progress() {
            return Err(Error {
                kind: ErrorKind::NoOutputScan,
                offset,
            });
        }
        scanlines(&self.state, options, offset, self.warnings())
    }

    pub fn warnings(&self) -> &[Warning] {
        self.cursor.as_ref().map_or(&[], |cursor| &cursor.warnings)
    }
}
