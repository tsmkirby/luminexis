//! Local RAW AI denoise for Develop. Inference lives in `lx-ai`; the
//! native GPU pipe consumes the camera RGB this module produces.

use lx_ai::denoise::RawMosaic;
use lx_ai::{Denoiser, Provider, Store, denoiser_for};

/// WebGPU first on Windows x64 when the runtime offers it, with the CPU
/// as fallback. A macOS build inserts Core ML ahead of this list.
pub fn providers() -> &'static [Provider] {
    if cfg!(all(windows, target_arch = "x86_64")) && Provider::is_available(Provider::WebGpu) {
        &[Provider::WebGpu, Provider::Cpu]
    } else {
        &[Provider::Cpu]
    }
}

/// The registered Bayer or X-Trans network for `tier` (`fast`,
/// `balanced` or `best`).
pub fn model(tier: &str, xtrans: bool) -> Result<&'static lx_ai::Model, String> {
    denoiser_for(tier, xtrans).ok_or_else(|| format!("unknown AI denoise tier {tier}"))
}

/// Open the tier from `store` on [`providers`].
pub fn load(store: &Store, tier: &str, xtrans: bool) -> Result<Denoiser, String> {
    Denoiser::from_store(store, model(tier, xtrans)?, providers()).map_err(|error| error.to_string())
}

/// Demosaic and denoise a prepared mosaic. `stop` is asked before each tile.
pub fn run(
    denoiser: &mut Denoiser,
    mosaic: RawMosaic<'_>,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<f32>, String> {
    denoiser
        .run_prepared(mosaic, stop)
        .map_err(|error| error.to_string())
}

/// Replace demosaic with the loaded denoiser on a native GPU pipe.
/// Pass `None` to return to the regular demosaic.
pub fn apply_to_pipe(
    pipe: &mut lx_pipe::gpu::GpuPipe,
    setup: Option<(&mut Denoiser, RawMosaic<'_>)>,
    stop: &dyn Fn() -> bool,
) -> Result<(), String> {
    pipe.set_native_ai_denoise(setup, stop)
        .map_err(|error| error.to_string())
}
