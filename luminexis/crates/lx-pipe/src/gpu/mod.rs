//! Native editing pipe: a headless wgpu device, a buffer pool, and a stage
//! graph in darktable pipe order.
//!
//! The bridge still produces the cached linear Rec.2020 working image (the
//! `pre:exposure` tap, with exposure disabled). This module uploads that
//! image once and runs the GPU twins from the edited stage onward.
//! Wiring it into `lx-app` is a later task.
//!
//! v0 stages, in pipe order:
//! - rawprepare, temperature, highlights (before demosaic; mosaic twins run
//!   through `eval_*`, and a four-channel `set_*` joins the RGBA graph)
//! - exposure (`iop_order` 2500)
//! - colorin (`iop_order` 3300)
//! - sigmoid (`iop_order` 5900)
//! - native display-referred lx-grade (after all tone mappers)
//! - display encode (after the pixelpipe; the matrix and sRGB TRC from
//!   `lx-app/src/display.rs`, copied here so this crate does not depend on the app)

pub mod allocation;
mod color_mask;
mod denoiseprofile;
mod denoiseprofile_wavelet;
mod native_lut;
mod raw_blend;
mod device;

#[cfg(test)]
mod stride_test;
mod display_ref;
mod layout;
mod metrics;
mod pipe;
mod plan;
mod pool;

pub use color_mask::{ColorMaskKernels, ColorMaskRegion};
pub use denoiseprofile::DenoiseProfile;
pub use denoiseprofile_wavelet::DenoiseWaveletKernels;
pub use device::{Core, SMALL_BUDGET};
pub use display_ref::{encode_rgba8, EncodeLut, REC2020_TO_SRGB};
pub use pipe::{AnalysisGpu, AnalysisImage, AnalysisMeasurement, AnalysisMixerEdit, AnalysisMixerParams};
pub use pipe::DefringeGpu;
pub(crate) use pipe::{FringeWindow, Fringes};
pub use metrics::{compare_display, compare_linear, ErrorStats};
pub use pipe::{OverlayPlane, BayerDualOptions, BayerMode, BayerPreview, GpuMemory, GpuPipe, MaskedExposure, NativeExposureLayer, NativeExposureMask, NativeOptions, RawBench, RunReport, XTrans, XTransMode};
pub use plan::Stage;
pub use raw_blend::{RawBlendKernels, RawBlendLayout, RawBlendRegion};

use std::fmt;

#[derive(Debug)]
pub enum GpuError {
    NoAdapter,
    Message(String),
}

impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GpuError::NoAdapter => f.write_str("no discrete GPU adapter for a headless wgpu device"),
            GpuError::Message(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for GpuError {}
