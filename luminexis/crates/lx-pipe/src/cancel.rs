//! Cooperative cancellation for an in-flight Develop or prefetch.
//!
//! The UI bumps the generation when a newer revision is issued. A walk that
//! started on an older generation gives way between stages so the newer edit
//! is not stuck behind work it will not use.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

static GENERATION: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static STARTED: Cell<u64> = const { Cell::new(0) };
}

/// Generation captured at the start of a walk.
pub fn current() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// Record the generation this worker walk belongs to.
pub fn begin() {
    STARTED.with(|started| started.set(current()));
}

/// A newer revision has been issued. In-flight work should stop at the next stage.
pub fn bump() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

pub fn superseded_here() -> bool {
    let started = STARTED.with(|started| started.get());
    started != 0 && current() > started
}

pub fn check() -> Result<(), String> {
    if superseded_here() {
        Err("superseded".into())
    } else {
        Ok(())
    }
}

pub fn check_gpu() -> Result<(), crate::gpu::GpuError> {
    if superseded_here() {
        Err(crate::gpu::GpuError::Message("superseded".into()))
    } else {
        Ok(())
    }
}
