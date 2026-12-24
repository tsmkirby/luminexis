//! Cooperative cancellation for an in-flight Develop or prefetch.
//!
//! The UI bumps the generation when a newer revision is issued. A walk that
//! started on an older generation gives way between stages so the newer edit
//! is not stuck behind work it will not use.

use std::cell::RefCell;
use std::sync::{Arc, atomic::{AtomicU64, Ordering}};

#[derive(Clone, Default)]
pub struct Generation(Arc<AtomicU64>);

thread_local! {
    static ACTIVE: RefCell<Option<(Generation, u64)>> = const { RefCell::new(None) };
}

/// A cancellation scope belongs to the calling worker and ends on every exit.
#[must_use]
pub struct Walk(Option<(Generation, u64)>, std::marker::PhantomData<std::rc::Rc<()>>);

impl Generation {
    pub fn bump(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    pub fn begin(&self) -> Walk {
        let entry = (self.clone(), self.0.load(Ordering::Relaxed));
        Walk(ACTIVE.replace(Some(entry)), std::marker::PhantomData)
    }
}

impl Drop for Walk {
    fn drop(&mut self) {
        ACTIVE.set(self.0.take());
    }
}

/// Snapshot the caller's walk for parallel strips. Workers must not consult
/// their own thread-local state or inherit unrelated generations.
pub(crate) fn strip_cancelled() -> impl Fn() -> bool + Sync {
    let active = ACTIVE.with_borrow(Clone::clone);
    move || active.as_ref().is_some_and(|(generation, start)| {
        generation.0.load(Ordering::Relaxed) != *start
    })
}

pub fn superseded_here() -> bool {
    ACTIVE.with_borrow(|active| active.as_ref().is_some_and(|(generation, start)| {
        generation.0.load(Ordering::Relaxed) != *start
    }))
}

#[test]
fn supersession_is_local_to_one_worker_and_one_walk() {
    let edit = Generation::default();
    let other = Generation::default();
    {
        let _walk = edit.begin();
        other.bump();
        assert!(check().is_ok());
        edit.bump();
        assert!(check().is_err());
    }
    edit.bump();
    assert!(check().is_ok());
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
