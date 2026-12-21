use crate::decoder::DecodeState;
use crate::marker::Input;
use crate::{
    pixels, CoefficientImage, DecodeOptions, Error, ErrorKind, PixelImage, Result, ScanlineDecoder,
    Marker, RestartAction, RestartMismatch, SavedMarker, Warning,
};

/// Reads through the first SOS and reports whether libjpeg expects multiple scans.
pub fn has_multiple_scans(data: &[u8]) -> Result<bool> {
    Ok(crate::decoder::read_header(data)?.multiple_scans)
}

/// A buffered decoder over a complete input slice. The caller advances by
/// complete scans and can render the current coefficient state at any point.
pub struct BufferedDecoder<'a> {
    input: Input<'a>,
    state: DecodeState,
    options: DecodeOptions,
    failed: Option<Error>,
    palette: Option<Vec<[u16; 3]>>,
}

impl<'a> BufferedDecoder<'a> {
    pub fn new(data: &'a [u8], options: DecodeOptions) -> Result<Self> {
        Ok(Self {
            input: Input::new(data)?,
            state: DecodeState::buffered(),
            options,
            failed: None,
            palette: None,
        })
    }

    /// Load a tables-only JPEG before advancing the image input. A valid
    /// stream replaces the slots that it supplies and leaves other slots intact.
    pub fn load_tables(&mut self, tables: &[u8]) -> Result<()> {
        if self.input.cursor.offset != 2 || self.failed.is_some() {
            return Err(Error { kind: ErrorKind::InvalidFrame, offset: self.input.cursor.offset });
        }
        self.state.load_tables(tables)
    }

    /// Abandon the current image and attach a fresh source. Quantization and
    /// Huffman slots, marker registrations, and the restart policy survive.
    /// Saved markers, palette, diagnostics, and image state are cleared.
    pub fn abort_and_restart(&mut self, data: &'a [u8]) -> Result<()> {
        self.input.replace_data(data)?;
        self.state.reset();
        self.failed = None;
        self.palette = None;
        Ok(())
    }

    /// Consumes the next complete scan. Returns its one-based number, or
    /// `None` at EOI. Decoding errors are retained for subsequent calls.
    pub fn advance_scan(&mut self) -> Result<Option<usize>> {
        if let Some(error) = self.failed {
            return Err(error);
        }
        match self.state.advance(
            &mut self.input,
            self.options.max_blocks,
            Some(self.options.max_samples),
        ) {
            Ok(true) => Ok(Some(self.state.scans())),
            Ok(false) => Ok(None),
            Err(error) => {
                self.failed = Some(error);
                Err(error)
            }
        }
    }

    /// The accumulated DCT coefficients as of the current scan.
    /// Whether the input controller has reached the image's EOI.
    pub fn input_complete(&self) -> bool {
        self.state.is_complete()
    }

    pub fn coefficients(&self) -> Option<&CoefficientImage> {
        if self.failed.is_some() {
            return None;
        }
        self.state.current_image().filter(|image| !image.lossless)
    }

    /// Renders the loaded scan using the configured output options.
    pub fn render(&self) -> Result<PixelImage> {
        self.render_with_options(self.options)
    }

    /// Renders again with different output options. Decode-time resource
    /// limits remain those passed to the constructor.
    pub fn render_with_options(&self, options: DecodeOptions) -> Result<PixelImage> {
        if let Some(error) = self.failed {
            return Err(error);
        }
        if let Some(palette) = &self.palette {
            let image = current_image(&self.state, self.input.cursor.offset)?;
            pixels::render_dct(image, options, Some(palette), self.state.smoothing())
        } else {
            render(&self.state, options, self.input.cursor.offset)
        }
    }

    /// Replace the external colormap for future output passes of this
    /// decoder. Supply three samples per entry in the configured output
    /// component order. Existing scanline readers own their previous pass.
    /// Pass `None` to resume rendering with the configured quantization.
    pub fn set_palette(&mut self, palette: Option<&[[u16; 3]]>) -> Result<()> {
        if let Some(error) = self.failed {
            return Err(error);
        }
        if let Some(entries) = palette {
            let image = current_image(&self.state, self.input.cursor.offset)?;
            pixels::validate_external_palette(image, self.options, entries)?;
        }
        self.palette = palette.map(<[_]>::to_vec);
        Ok(())
    }

    /// Opens a scanline reader for the currently completed scan. The reader
    /// owns its raster and can be read while decoding advances to later scans.
    pub fn start_scanlines(&self, options: DecodeOptions) -> Result<ScanlineDecoder> {
        if let Some(error) = self.failed {
            return Err(error);
        }
        if self.palette.is_some() {
            let image = self.render_with_options(options)?;
            return Ok(ScanlineDecoder::from_indexed(image, 0, false, self.warnings().to_vec()));
        }
        scanlines(
            &self.state,
            options,
            self.input.cursor.offset,
            self.warnings(),
        )
    }

    /// Save up to `limit` payload bytes for each subsequent marker of this
    /// code. A zero limit disables saving. Positive APP0 and APP14 limits
    /// are raised to 14 and 12 bytes respectively for header processing.
    pub fn save_marker(&mut self, code: u8, limit: usize) -> Result<()> {
        self.input.set_marker_limit(code, limit)
    }

    /// Replace the built-in handling of one APP or COM code. The callback
    /// receives the complete payload and can return an error to stop decoding.
    pub fn set_marker_processor(
        &mut self,
        code: u8,
        processor: impl FnMut(Marker<'a>) -> Result<()> + Send + Sync + 'a,
    ) -> Result<()> {
        self.input.set_marker_processor(code, Box::new(processor))
    }

    /// Markers retained so far, in input order.
    pub fn saved_markers(&self) -> &[SavedMarker<'a>] {
        self.input.saved_markers()
    }

    /// Install a policy invoked when the next restart marker is unexpected.
    /// The default recovery and its diagnostic remain available to the policy.
    pub fn set_restart_resync(
        &mut self, processor: impl FnMut(RestartMismatch) -> RestartAction + Send + Sync + 'a,
    ) {
        self.input.set_restart_processor(Box::new(processor));
    }

    pub fn warnings(&self) -> &[Warning] {
        &self.input.cursor.warnings
    }
}

pub(crate) fn render(
    state: &DecodeState,
    options: DecodeOptions,
    offset: usize,
) -> Result<PixelImage> {
    let image = current_image(state, offset)?;
    if let Some(planes) = state.lossless_planes() {
        pixels::render_lossless(image, planes, options)
    } else {
        pixels::render_dct(image, options, None, state.smoothing())
    }
}

pub(crate) fn scanlines(
    state: &DecodeState,
    options: DecodeOptions,
    offset: usize,
    warnings: &[Warning],
) -> Result<ScanlineDecoder> {
    let image = current_image(state, offset)?;
    if let Some(planes) = state.lossless_planes() {
        ScanlineDecoder::from_lossless(image, planes, options, warnings.to_vec())
    } else {
        ScanlineDecoder::from_dct(image, options, None, state.smoothing(), warnings.to_vec())
    }
}

fn current_image(state: &DecodeState, offset: usize) -> Result<&CoefficientImage> {
    state.current_image().ok_or(Error {
        kind: ErrorKind::NoOutputScan,
        offset,
    })
}
