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
    gpu::{AnalysisGpu, GpuPipe},
    raw_input::{self, RawSource},
    raw_prefix,
};
use lx_semantic::SemanticState;

use crate::mixer_auto::{MixerAutoRequest, MixerAutoResult};

use super::Applier;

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
    source: Option<RawSource>,
    gpu: Option<(GpuPipe, AnalysisGpu)>,
}

impl Session {
    pub(super) fn open(&mut self, path: PathBuf) {
        self.source_path = Some(path);
        self.source = None;
    }

    pub(super) fn solve(
        &mut self,
        request: &Request,
        bounds: [u32; 2],
    ) -> Result<Option<MixerAutoResult>, String> {
        if self.source.is_none() {
            let path = self.source_path.as_ref().ok_or("Open a photo first")?;
            self.source =
                Some(raw_input::open(path, lx_par::threads()).map_err(|e| e.to_string())?);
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
        applier.apply_history(&mut history, &request.state)?;
        let (settings, sigmoid) = raw_prefix::mixer_analysis_settings(&history)?;
        if self.gpu.is_none() {
            let pipe = GpuPipe::new().map_err(|e| e.to_string())?;
            let analysis = pipe.analysis().map_err(|e| e.to_string())?;
            self.gpu = Some((pipe, analysis));
        }
        let (pipe, analysis) = self.gpu.as_mut().expect("native analysis initialized");
        raw_prefix::prepare_gpu(pipe, source, &history, Some(bounds))?;
        MixerAutoRequest {
            baseline: &request.state,
            relationship: request.relationship,
            wheel_grade: None,
        }
        .solve_native(
            pipe,
            analysis,
            settings,
            &sigmoid,
            256,
            loaded_mixer_enabled,
        )
    }
}
