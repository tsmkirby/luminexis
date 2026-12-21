//! Safe access to the pinned darktable 5.6.2 pipeline.
//!
//! `dtbridge.dll`'s render API is not thread-safe and `dt_init` is a process
//! singleton. [`Engine`] owns that singleton on one thread. Callers send it
//! messages and never touch the C API. A swapped process callback is the
//! exception: darktable calls it on the pipe thread during a render, and it
//! must not call back into [`Engine`].

#[cfg(not(windows))]
compile_error!("lx-dtbridge loads a Windows dtbridge.dll");

#[cfg(windows)]
mod engine;
#[cfg(windows)]
mod ffi;

#[cfg(windows)]
pub use engine::{Engine, Error, ExportSize, ImageId, PreparedRuntime, PreviewStats, ProcessArgs, ProcessOutcome, RenderSize, Roi};
#[cfg(windows)]
pub use lx_core::ImageF32;
