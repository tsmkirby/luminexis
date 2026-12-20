// SPDX-License-Identifier: LGPL-2.1-or-later

use std::fmt;

/// Exception classes exposed by the vendored RawSpeed library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    RawSpeed,
    Io,
    FileIo,
    CameraMetadata,
    RawParser,
    TiffParser,
    CiffParser,
    FiffParser,
    RawDecoder,
    OutOfRange,
    InvalidArgument,
    Allocation,
    StdException,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
}

impl Error {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub(crate) fn io(message: &'static str) -> Self {
        Self::new(ErrorKind::Io, message)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
