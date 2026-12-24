//! Revision tags for preview requests, request coalescing and stale-frame dropping.

/// Issues revision IDs and decides which finished frames may be shown.
/// A frame is shown only if it is newer than the last one shown, so a slow
/// older render never overwrites a newer picture, and a newer-but-not-latest
/// frame still shows during a drag (no starvation).
#[derive(Debug, Default)]
pub struct RevisionGate {
    issued: u64,
    shown: u64,
}

impl RevisionGate {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn next(&mut self) -> u64 {
        self.issued += 1;
        self.issued
    }
    pub fn is_latest_pending(&self, rev: u64) -> bool {
        rev == self.issued && !self.settled()
    }
    /// During a live crossing, keep completed frames eligible and queue
    /// the return position. Release can retire all older work immediately.
    pub fn reuse_matching_frame(&mut self, committed: bool) -> bool {
        if !committed && !self.settled() {
            return false;
        }
        self.keep_shown();
        true
    }

    /// The displayed state already matches the edit. Discard any outstanding revisions.
    pub fn keep_shown(&mut self) {
        self.shown = self.issued;
    }
    /// True when `rev` may be displayed; records it as shown.
    pub fn accept(&mut self, rev: u64) -> bool {
        if rev > self.shown {
            self.shown = rev;
            true
        } else {
            false
        }
    }
    /// True once the latest issued revision has been shown.
    pub fn settled(&self) -> bool {
        self.shown == self.issued
    }
    pub fn issued(&self) -> u64 {
        self.issued
    }
    pub fn shown(&self) -> u64 {
        self.shown
    }
}

/// A queued render request: revision and frame kind. The semantic state travels beside it (`worker::Req::Render`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderReq {
    pub rev: u64,
    /// true: committed frame; false: live drag frame. Both render at the full fit size.
    pub full: bool,
}

/// Cancellation of queued work: of several waiting render requests only the
/// newest is run. Returns `(run, cancelled_revisions)`.
pub fn coalesce(reqs: &[RenderReq]) -> (Option<RenderReq>, Vec<u64>) {
    let Some(newest) = reqs.iter().copied().max_by_key(|r| r.rev) else {
        return (None, Vec::new());
    };
    let cancelled = reqs.iter().filter(|r| r.rev != newest.rev).map(|r| r.rev).collect();
    (Some(newest), cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_crossings_allow_progress_and_release_retires_older_frames() {
        let mut gate = RevisionGate::new();
        assert!(gate.reuse_matching_frame(false));
        for _ in 0..21 {
            let away = gate.next();
            assert!(!gate.reuse_matching_frame(false));
            let back = gate.next();
            assert!(gate.accept(away));
            assert!(gate.is_latest_pending(back));
            assert!(gate.accept(back));
            assert!(!gate.accept(away));
        }
        let pending = gate.next();
        assert!(gate.reuse_matching_frame(true));
        assert!(gate.settled());
        assert!(!gate.accept(pending));
    }

    #[test]
    fn stale_frames_are_dropped() {
        let mut g = RevisionGate::new();
        let (a, b, c) = (g.next(), g.next(), g.next());
        assert!(g.accept(b)); // newer than shown shows even though c is latest
        assert!(!g.settled());
        assert!(!g.accept(a)); // older than shown: dropped
        assert!(!g.accept(b)); // duplicate: dropped
        assert!(g.accept(c));
        assert!(g.settled());
        assert!(!g.accept(a));
    }
    #[test]
    fn coalesce_keeps_newest_and_cancels_rest() {
        let q = [
            RenderReq { rev: 4, full: true },
            RenderReq { rev: 6, full: true },
            RenderReq { rev: 5, full: true },
        ];
        let (run, cancelled) = coalesce(&q);
        assert_eq!(run, Some(RenderReq { rev: 6, full: true }));
        assert_eq!(cancelled, vec![4, 5]);
        assert_eq!(coalesce(&[]), (None, vec![]));
    }
}
