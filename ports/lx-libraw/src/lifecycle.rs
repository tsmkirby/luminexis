// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's utils/open.cpp, utils/init_close_utils.cpp and
// decoders/unpack.cpp. Copyright 2019-2025 LibRaw LLC (info@libraw.org).

//! Stateful buffer API for the native Phase One decoder.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use crate::{
    decoders::phase_one::{Iiq, IiqProcessing, PhaseOneMetadata},
    processing::{BayerCfa, ProcessMode, RgbHistogram},
    raw2image::Image,
    Error,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Status {
    Success = 0,
    MissingStream = 2,
    UnsupportedFormat = -2,
    OutOfOrder = -4,
    NoThumbnail = -5,
    InputClosed = -7,
    NotImplemented = -8,
    DataError = -100008,
    IoError = -100009,
    Cancelled = -100010,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Stage {
    Open = 1,
    Identify = 1 << 1,
    SizeAdjust = 1 << 2,
    LoadRaw = 1 << 3,
    Raw2Image = 1 << 4,
    RemoveZeroes = 1 << 5,
    ScaleColors = 1 << 9,
    PreInterpolate = 1 << 10,
    Interpolate = 1 << 11,
    MixGreen = 1 << 12,
    FujiRotate = 1 << 15,
    ConvertRgb = 1 << 18,
    Stretch = 1 << 19,
}

type ProgressCallback<'a> = dyn FnMut(Stage, i32, i32) -> bool + 'a;

#[derive(Default)]
pub(crate) struct Progress<'a> {
    flags: u32,
    callback: Option<&'a mut dyn FnMut(Stage, i32, i32) -> bool>,
}

impl Progress<'_> {
    pub(crate) fn has_callback(&self) -> bool {
        self.callback.is_some()
    }

    pub(crate) fn notify(
        &mut self,
        stage: Stage,
        iteration: i32,
        expected: i32,
    ) -> Result<(), Error> {
        if self
            .callback
            .as_mut()
            .is_some_and(|callback| callback(stage, iteration, expected))
        {
            return Err(Error::Cancelled);
        }
        Ok(())
    }

    pub(crate) fn complete(&mut self, stage: Stage) {
        self.flags |= stage as u32;
    }

    pub(crate) fn finish(&mut self, stage: Stage) -> Result<(), Error> {
        self.notify(stage, 1, 2)?;
        self.complete(stage);
        Ok(())
    }
}

#[derive(Clone, Default)]
pub struct CancelFlag(Arc<AtomicBool>);

impl CancelFlag {
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn clear(&self) {
        self.0.store(false, Ordering::Relaxed);
    }

    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.0.swap(false, Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

enum Stream<'a> {
    Borrowed(&'a [u8]),
    Owned(Vec<u8>),
}

impl Stream<'_> {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Borrowed(bytes) => bytes,
            Self::Owned(bytes) => bytes,
        }
    }
}

type Processed = (Image, BayerCfa, RgbHistogram);

enum Output {
    Raw2Image(Image),
    Processed(Processed),
}

const UNPACKED: u32 =
    Stage::Open as u32 | Stage::Identify as u32 | Stage::SizeAdjust as u32 | Stage::LoadRaw as u32;

/// A reusable handle. Options, warnings and the progress callback survive recycle.
#[derive(Default)]
pub struct Handle<'a> {
    stream: Option<Stream<'a>>,
    metadata: Option<PhaseOneMetadata>,
    mosaic: Option<Vec<u16>>,
    processing: Option<Result<IiqProcessing<'static>, Error>>,
    image: Option<Output>,
    callback: Option<Box<ProgressCallback<'a>>>,
    cancel: CancelFlag,
    flags: u32,
    warnings: u32,
    quality: Option<i32>,
}

impl<'a> Handle<'a> {
    pub fn set_progress_handler(&mut self, callback: impl FnMut(Stage, i32, i32) -> bool + 'a) {
        self.callback = Some(Box::new(callback));
    }

    pub fn clear_progress_handler(&mut self) {
        self.callback = None;
    }

    pub fn cancel_flag(&self) -> CancelFlag {
        self.cancel.clone()
    }

    pub fn set_quality(&mut self, quality: i32) {
        self.quality = Some(quality);
    }

    pub fn progress_flags(&self) -> u32 {
        self.flags
    }

    pub fn process_warnings(&self) -> u32 {
        self.warnings
    }

    pub fn metadata(&self) -> Option<&PhaseOneMetadata> {
        self.metadata.as_ref()
    }

    pub fn raw_image(&self) -> Option<&[u16]> {
        self.mosaic.as_deref()
    }

    pub fn processed(&self) -> Option<&Processed> {
        match self.image.as_ref()? {
            Output::Processed(processed) => Some(processed),
            Output::Raw2Image(_) => None,
        }
    }

    pub fn image(&self) -> Option<&Image> {
        match self.image.as_ref()? {
            Output::Raw2Image(image) | Output::Processed((image, _, _)) => Some(image),
        }
    }

    pub fn recycle_datastream(&mut self) {
        if matches!(self.stream, Some(Stream::Owned(_))) {
            self.stream = None;
        }
    }

    pub fn recycle(&mut self) {
        self.stream = None;
        self.metadata = None;
        self.mosaic = None;
        self.processing = None;
        self.image = None;
        self.flags = 0;
        self.cancel.clear();
    }

    pub fn open_datastream(&mut self, stream: Option<&'a [u8]>) -> Status {
        match stream {
            Some(bytes) => self.open(Stream::Borrowed(bytes)),
            None => Status::MissingStream,
        }
    }

    pub fn open_buffer(&mut self, bytes: Vec<u8>) -> Status {
        self.open(Stream::Owned(bytes))
    }

    fn open(&mut self, stream: Stream<'a>) -> Status {
        self.recycle();
        self.flags = Stage::Open as u32;
        let raw = match Iiq::open(stream.bytes()) {
            Ok(raw) => raw,
            Err(Error::UnsupportedFormat) => return Status::UnsupportedFormat,
            Err(_) => {
                self.recycle();
                return Status::IoError;
            }
        };
        let mut progress = Progress {
            flags: self.flags,
            callback: self.callback.as_deref_mut().map(|callback| callback as _),
        };
        if let Err(error) = progress.finish(Stage::Identify) {
            return self.fail(error);
        }
        progress.complete(Stage::SizeAdjust);
        self.flags = progress.flags;
        self.metadata = Some(raw.metadata());
        self.stream = Some(stream);
        Status::Success
    }

    pub fn unpack(&mut self, workers: usize) -> Status {
        if !(Stage::Identify as u32..Stage::LoadRaw as u32).contains(&self.flags) {
            return Status::OutOfOrder;
        }
        let Some(stream) = &self.stream else {
            return Status::InputClosed;
        };
        let result = (|| {
            let mut progress = Progress {
                flags: self.flags,
                callback: self.callback.as_deref_mut().map(|callback| callback as _),
            };
            progress.notify(Stage::LoadRaw, 0, 2)?;
            let raw = Iiq::open(stream.bytes())?;
            let mosaic = raw.unpack_inner(workers, Some(&self.cancel))?;
            progress.finish(Stage::LoadRaw)?;
            Ok((
                mosaic,
                raw.processing().map(IiqProcessing::into_owned),
                progress.flags,
            ))
        })();
        match result {
            Ok((mosaic, processing, flags)) => {
                self.flags = flags;
                self.mosaic = Some(mosaic);
                self.processing = Some(processing);
                Status::Success
            }
            Err(error) => self.fail(error),
        }
    }

    pub fn process(&mut self, mode: ProcessMode, workers: usize) -> Status {
        let (Some(raw), Some(processing)) = (&self.mosaic, &self.processing) else {
            return Status::OutOfOrder;
        };
        let quality = self.quality.unwrap_or(3);
        if mode != ProcessMode::CameraHalfSize && matches!(quality, 0..=2 | 4 | 11 | 12) {
            return Status::NotImplemented;
        }
        let mut progress = Progress {
            flags: UNPACKED,
            callback: self.callback.as_deref_mut().map(|callback| callback as _),
        };
        match processing
            .as_ref()
            .map_err(|&error| error)
            .and_then(|processing| processing.run(raw.clone(), mode, workers, &mut progress))
        {
            Ok(result) => {
                if mode != ProcessMode::CameraHalfSize && quality > 3 {
                    self.warnings |= 1 << 15; // LIBRAW_WARN_FALLBACK_TO_AHD
                }
                self.flags = progress.flags;
                self.image = Some(Output::Processed(result));
                Status::Success
            }
            Err(error) => self.fail(error),
        }
    }

    pub fn raw2image(&mut self, half_size: bool, workers: usize) -> Status {
        let (Some(raw), Some(processing)) = (&self.mosaic, &self.processing) else {
            return Status::OutOfOrder;
        };
        match processing
            .as_ref()
            .map_err(|&error| error)
            .and_then(|processing| processing.raw2image(raw, half_size, workers))
        {
            Ok(image) => {
                self.image = Some(Output::Raw2Image(image));
                self.flags = UNPACKED | Stage::Raw2Image as u32;
                Status::Success
            }
            Err(error) => self.fail(error),
        }
    }

    pub fn unpack_thumbnail(&self) -> Status {
        if self.flags < Stage::Identify as u32 {
            return Status::OutOfOrder;
        }
        match &self.stream {
            None => Status::InputClosed,
            // An IIQ starting with its native header has no enclosing TIFF preview.
            Some(stream) if matches!(stream.bytes().get(..4), Some(b"IIII" | b"MMMM")) => {
                Status::NoThumbnail
            }
            Some(_) => Status::NotImplemented,
        }
    }

    fn fail(&mut self, error: Error) -> Status {
        self.recycle();
        match error {
            Error::Cancelled => Status::Cancelled,
            Error::UnsupportedFormat => Status::UnsupportedFormat,
            _ => Status::DataError,
        }
    }
}
