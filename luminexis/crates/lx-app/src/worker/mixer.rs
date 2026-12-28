use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use lx_chroma::harmony::Harmony;
use lx_history::Instance;
use lx_pipe::{
    gpu::AnalysisGpu,
    raw_input::{self, RawSource},
    raw_prefix,
};
use lx_semantic::SemanticState;

use crate::mixer_auto::{MixerAutoRequest, MixerAutoResult};

use super::Applier;
use super::native_gpu::PreparedGpu;

pub struct Request {
    pub rev: u64,
    pub current: Arc<AtomicU64>,
    pub state: SemanticState,
    pub relationship: Option<Harmony>,
}

impl Request {
    pub(super) fn is_current(&self) -> bool {
        self.rev == self.current.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
pub(super) struct Session {
    source_path: Option<PathBuf>,
    profile: super::profiles::Resolver,
    source: Option<Arc<RawSource>>,
    gpu: Option<(PreparedGpu, AnalysisGpu)>,
    prewarm: Option<std::thread::JoinHandle<Result<PreparedGpu, String>>>,
}

impl Session {
    pub(super) fn open(&mut self, path: PathBuf) {
        self.source_path = Some(path);
        self.source = None;
        self.profile = Default::default();
    }

    pub(super) fn prewarm(&mut self, cache: &std::path::Path) {
        if self.gpu.is_none() && self.prewarm.is_none()
            && std::env::var("LX_GPU").as_deref() != Ok("off")
        {
            self.prewarm = Some(PreparedGpu::start(cache.to_path_buf(), true));
        }
    }

    pub(super) fn use_source(&mut self, source: Arc<RawSource>) {
        self.profile = Default::default();
        self.source = Some(source);
    }

    pub(super) fn finish_prewarm(&mut self) {
        if let Some(start) = self.prewarm.take() {
            let _ = start.join();
        }
    }

    pub(super) fn solve(
        &mut self,
        request: &Request,
        bounds: [u32; 2],
    ) -> Result<Option<MixerAutoResult>, String> {
        if self.source.is_none() {
            let path = self.source_path.as_ref().ok_or("Open a photo first")?;
            self.source =
                Some(Arc::new(raw_input::open(path, lx_par::threads()).map_err(|e| e.to_string())?));
        }
        let source = self.source.as_ref().expect("native source loaded");
        let mut history = source
            .history(Default::default())
            .map_err(|e| e.to_string())?;
        let loaded_mixer_enabled = history
            .effective(&Instance::base("colorequal"))
            .map_err(|e| e.to_string())?
            .enabled;
        let (mut applier, _) = Applier::prepare_history(&mut history)?;
        self.profile.attach(source, &mut history, &request.state);

        applier.apply_history(&mut history, &request.state)?;
        super::geometry::apply(source,&mut history,request.state.geometry())?;
        let (settings, sigmoid) = raw_prefix::mixer_analysis_settings(&history)?;
        if self.gpu.is_none() {
            let gpu = if let Some(start) = self.prewarm.take() {
                start.join().map_err(|_| "native GPU prewarm panicked")??
            } else {
                PreparedGpu::open(crate::default_paths().cache, false, true)?
            };
            let analysis = gpu.pipe.analysis().map_err(|e| e.to_string())?;
            self.gpu = Some((gpu, analysis));
        }
        let (gpu, analysis) = self.gpu.as_mut().expect("native analysis initialized");
        let pipe = &mut gpu.pipe;
        raw_prefix::prepare_gpu(pipe, source, &history, Some(bounds))?;
        let edit = request.state.geometry();
        let registration = (edit.warped() && !edit.keep_inside)
            .then(|| crate::masks::native::Registration::new(source, &history)).transpose()?;
        MixerAutoRequest {
            baseline: &request.state,
            relationship: request.relationship,
            wheel_grade: None,
        }
        .solve_native_visible(
            pipe,
            analysis,
            settings,
            &sigmoid,
            256,
            loaded_mixer_enabled,
            registration.as_ref(),
        )
    }
}
