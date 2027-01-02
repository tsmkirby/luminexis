//! An independent Fit for instruments. The main worker never waits for it.
//! Keep the reduced camera warm between nearby drags of the same photo.
//! Each drag owns a separate reply channel, so late work cannot reach the next one.
use super::{Frame, RenderReq, SemanticState, native::Document};
use crate::display::EncodeLut;
use lx_pipe::{cancel::Generation, raw_input::RawSource};
use std::sync::{
    Arc,
    mpsc::{SyncSender, sync_channel},
};
use std::time::{Duration, Instant};

/// Immutable identity of the real Fit used by the Navigator and scopes.
/// This is the most recently displayed analysis, never a canvas cache hit.
pub(crate) struct OverviewFrame {
    pub state: SemanticState,
    pub chosen: super::profiles::Chosen,
    pub frame: Frame,
}

pub(crate) struct Overview {
    tx: SyncSender<(SemanticState, SyncSender<OverviewFrame>)>,
    last: Instant,
    cancel: Generation,
}

impl Overview {
    pub fn start(source: Arc<RawSource>) -> Self {
        let (tx, requests) = sync_channel::<(SemanticState, SyncSender<OverviewFrame>)>(1);
        let cancel = Generation::default();
        let token = cancel.clone();
        std::thread::spawn(move || {
            let lut = EncodeLut::new();
            let Ok(mut doc) = Document::from_source(source) else {
                return;
            };
            let _walk = token.begin();
            while let Ok((state, results)) = requests.recv() {
                if lx_pipe::cancel::superseded_here() {
                    break;
                }
                // Share the normal CPU pool. No GPU queue, display slot,
                // guide cache or camera checkpoint belongs to both views.
                let q = RenderReq {
                    rev: 0,
                    full: false,
                };
                let chosen = super::profiles::Chosen::new(&state);
                match doc.frame(&state, q, &lut, (512, 512)) {
                    Ok(frame) => {
                        let _ = results.try_send(OverviewFrame { state, chosen, frame });
                    }
                    Err(e) if !lx_pipe::cancel::superseded_here() => eprintln!("Overview: {e}"),
                    Err(_) => break,
                }
            }
        });
        Self {
            tx,
            last: Instant::now(),
            cancel,
        }
    }

    pub fn submit(&mut self, state: SemanticState, reply: SyncSender<OverviewFrame>) {
        self.last = Instant::now();
        let _ = self.tx.try_send((state, reply));
    }

    pub fn idle(&self) -> bool {
        self.last.elapsed() >= Duration::from_secs(3)
    }
}

impl Drop for Overview {
    fn drop(&mut self) {
        self.cancel.bump();
    }
}
