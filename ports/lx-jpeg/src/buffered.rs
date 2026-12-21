use crate::decoder::DecodeState;
use crate::marker::Input;
use crate::{
    pixels, CoefficientImage, DecodeOptions, Error, ErrorKind, PixelImage, Result, ScanlineDecoder,
    Warning,
};

/// A buffered decoder over a complete input slice. The caller advances by
/// complete scans and can render the current coefficient state at any point.
pub struct BufferedDecoder<'a> {
    input: Input<'a>,
    state: DecodeState,
    options: DecodeOptions,
    failed: Option<Error>,
}

impl<'a> BufferedDecoder<'a> {
    pub fn new(data: &'a [u8], options: DecodeOptions) -> Result<Self> {
        Ok(Self {
            input: Input::new(data)?,
            state: DecodeState::buffered(),
            options,
            failed: None,
        })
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
        render(&self.state, options, self.input.cursor.offset)
    }

    /// Opens a scanline reader for the currently completed scan. The reader
    /// owns its raster and can be read while decoding advances to later scans.
    pub fn start_scanlines(&self, options: DecodeOptions) -> Result<ScanlineDecoder> {
        if let Some(error) = self.failed {
            return Err(error);
        }
        scanlines(
            &self.state,
            options,
            self.input.cursor.offset,
            self.warnings(),
        )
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
