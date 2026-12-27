use std::{path::PathBuf, thread::{self, JoinHandle}, time::Instant};

use lx_pipe::gpu::{Core, GpuPipe};

use crate::pipeline_cache::Cache;

pub(super) struct PreparedGpu {
    pub pipe: GpuPipe,
    cache: Option<Cache>,
    prewarm: Option<JoinHandle<()>>,
}

impl PreparedGpu {
    pub(super) fn rebuild(core: Core) -> Result<Self, String> {
        let mut pipe = GpuPipe::with_core(core).map_err(|error| error.to_string())?;
        // The card was full a moment ago, so keep less this time.
        pipe.set_memory_budget(lx_pipe::gpu::SMALL_BUDGET);
        Ok(Self { pipe, cache: None, prewarm: None })
    }

    pub fn open(cache_dir: PathBuf, prewarm: bool, use_cache: bool) -> Result<Self, String> {
        Self::open_with(cache_dir, prewarm, use_cache, false, Core::headless)
    }

    fn open_with(
        cache_dir: PathBuf, prewarm: bool, use_cache: bool, develop: bool,
        open_core: fn() -> Result<Core, lx_pipe::gpu::GpuError>,
    ) -> Result<Self, String> {
        let started = Instant::now();
        let (mut core, cache, device) = thread::scope(|scope| {
            let build_key = use_cache.then(|| scope.spawn(Cache::build_key));
            let core = crate::library_viewport::engine_core()
                .map(Ok)
                .unwrap_or_else(|| open_core().map_err(|error| error.to_string()))?;
            let device = started.elapsed();
            let cache = build_key.and_then(|task| task.join().ok().flatten())
                .and_then(|key| Cache::open_for_build(&core, cache_dir.join("native-vulkan-pipelines"), key));
            Ok::<_, String>((core, cache, device))
        })?;
        if let Some(cache) = &cache { core.pipeline_cache = Some(cache.gpu.clone()); }
        let cache_setup = started.elapsed().saturating_sub(device);
        let mut pipe = GpuPipe::with_core(core).map_err(|error| error.to_string())?;
        let budget = pipe.core().frame_budget();
        pipe.set_memory_budget(budget);
        let pipe_setup = started.elapsed() - device - cache_setup;
        let prewarm = prewarm.then(|| {
            if develop { pipe.start_native_develop_prewarm() } else { pipe.start_native_bayer_prewarm() }
        }).flatten();
        if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
            eprintln!("native startup device={device:?} cache={cache_setup:?} pipe setup={pipe_setup:?} total={:?}", started.elapsed());
        }
        Ok(Self { pipe, cache, prewarm })
    }

    pub fn start(cache_dir: PathBuf, use_cache: bool) -> JoinHandle<Result<Self, String>> {
        thread::spawn(move || {
            crate::library_viewport::catch_shared_gpu(|| Self::open(cache_dir, true, use_cache))
                .unwrap_or_else(Err)
        })
    }

    pub fn start_vulkan(cache_dir: PathBuf) -> JoinHandle<Result<Self, String>> {
        thread::spawn(move || {
            crate::library_viewport::catch_shared_gpu(|| {
                Self::open_with(cache_dir, true, true, true, Core::headless_vulkan)
            })
            .unwrap_or_else(Err)
        })
    }
}

impl Drop for PreparedGpu {
    fn drop(&mut self) {
        if let Some(task) = self.prewarm.take() {
            if task.join().is_err() { eprintln!("native Bayer pipeline preparation panicked"); }
        }
        if let Some(cache) = &self.cache {
            cache.save();
        }
    }
}

/// Replay the native ordered history with the resident Presence kernels.
pub(super) fn render_presence(
    pipe: &mut GpuPipe,
    preview: &mut lx_pipe::raw_prefix::PresencePreview,
    source: &lx_pipe::raw_input::RawSource,
    base: &lx_history::History,
    history: &lx_history::History,
    fit: Option<super::FitBounds>,
    adjust_colorout: impl FnOnce(&mut Vec<f32>),
) -> Result<(lx_core::ImageF32, u64), String> {
    preview.render(pipe, source, base, history, fit.map(|(w, h)| [w, h]), adjust_colorout)
}
