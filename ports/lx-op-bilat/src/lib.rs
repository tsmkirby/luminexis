//! CPU local contrast, based on darktable 5.6.2 (GPL-3.0-or-later).
//! Arithmetic follows the shipped GCC lowering; bilateral uses six logical slices.
mod bilateral;
mod laplacian;
pub use laplacian::process_window;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Mode {
    Bilateral = 0,
    LocalLaplacian = 1,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Params {
    pub mode: Mode,
    pub sigma_r: f32,
    pub sigma_s: f32,
    pub detail: f32,
    pub midtone: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            mode: Mode::LocalLaplacian,
            sigma_r: 0.5,
            sigma_s: 0.5,
            detail: 0.25,
            midtone: 0.5,
        }
    }
}

/// Module buffer is interleaved Labx; Laplacian preserves the destination x lane.
pub fn process(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    params: &Params,
    iscale: f32,
    roi_scale: f32,
) {
    let len = width.checked_mul(height).unwrap().checked_mul(4).unwrap();
    assert_eq!(input.len(), len);
    assert_eq!(output.len(), len);
    match params.mode {
        Mode::LocalLaplacian => laplacian::process(input, output, width, height, params),
        Mode::Bilateral => {
            let scale = (iscale / roi_scale).max(1.0);
            bilateral::process(input, output, width, height, params, scale, lx_bilateral_grid::Oracle::LocalContrast);
        }
    }
}

/// Process a frame with the shipped one-worker bilateral grid partition.
pub fn process_single_thread_reference(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    params: &Params,
    iscale: f32,
    roi_scale: f32,
) {
    match params.mode {
        Mode::LocalLaplacian => process(input, output, width, height, params, iscale, roi_scale),
        Mode::Bilateral => bilateral::process(
            input, output, width, height, params, (iscale / roi_scale).max(1.0),
            lx_bilateral_grid::Oracle::LocalContrastSingleThread,
        ),
    }
}
