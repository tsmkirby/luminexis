// SPDX-License-Identifier: LGPL-2.1-or-later
//! Rust port of the RawSpeed sources vendored by darktable 5.6.2.

#![deny(unsafe_code)]

pub mod adt;
pub mod bitstreams;
pub mod error;
pub mod io;

pub use error::{Error, ErrorKind, Result};
pub mod ciff;
pub mod codes;
pub mod common;
mod common_bad_pixels;
mod common_levels;
pub mod decoders;
pub mod dng_opcodes;
pub mod interpolators;
pub mod ljpeg;
pub mod lookup;
pub mod metadata;
pub mod oracle;
pub mod parsers;
mod pool;
pub mod tiff;
mod tiff_tags;
pub mod uncompressed;
