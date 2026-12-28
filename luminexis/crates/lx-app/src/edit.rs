//! Branch-preserving history of canonical edit snapshots.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub struct Node<T> {
    pub state: Arc<T>,
    pub parent: Option<usize>,
    pub pinned: bool,
    pub label: String,
    pub timestamp_us: i64,
    id: i64,
    next: Option<usize>,
}

#[derive(Debug)]
pub struct History<T> {
    nodes: Vec<Node<T>>,
    cursor: usize,
    same: fn(&T, &T) -> bool,
    next_id: i64,
}

fn timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_micros() as i64)
}

impl<T: Clone> History<T> {
    pub fn new(initial: T, same: fn(&T, &T) -> bool) -> Self {
        let root = Node {
            state: Arc::new(initial),
            parent: None,
            next: None,
            pinned: false,
            label: "Opened".into(),
            timestamp_us: timestamp(),
            id: 0,
        };
        Self {
            nodes: vec![root],
            cursor: 0,
            same,
            next_id: 1,
        }
    }

    pub(crate) fn from_saved(
        saved: lx_library::SavedHistory<T>,
        same: fn(&T, &T) -> bool,
    ) -> Option<Self> {
        if saved.steps.is_empty() {
            return None;
        }
        let indices: HashMap<_, _> = saved
            .steps
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id, i))
            .collect();
        let nodes = saved
            .steps
            .into_iter()
            .map(|step| Node {
                state: Arc::new(step.state),
                parent: step.parent.and_then(|id| indices.get(&id).copied()),
                next: saved
                    .preferred
                    .get(&step.id)
                    .and_then(|id| indices.get(id).copied()),
                pinned: false,
                label: step.label,
                timestamp_us: step.timestamp_us,
                id: step.id,
            })
            .collect();
        let mut history = Self {
            nodes,
            cursor: 0,
            same,
            next_id: saved.next_id,
        };
        history.restore(*indices.get(&saved.cursor)?)?;
        Some(history)
    }

    pub(crate) fn stored_cursor(&self) -> i64 {
        self.nodes[self.cursor].id
    }

    pub(crate) fn restore_stored(&mut self, id: i64) -> bool {
        self.nodes.iter().position(|node| node.id == id)
            .is_some_and(|index| self.restore(index).is_some())
    }

    pub(crate) fn stored_step(&self, index: usize) -> lx_library::EditStep<Arc<T>> {
        let node = &self.nodes[index];
        lx_library::EditStep {
            id: node.id,
            parent: node.parent.map(|i| self.nodes[i].id),
            label: node.label.clone(),
            timestamp_us: node.timestamp_us,
            state: node.state.clone(),
        }
    }

    pub fn nodes(&self) -> &[Node<T>] {
        &self.nodes
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn current(&self) -> T {
        (*self.nodes[self.cursor].state).clone()
    }

    /// Replace the current snapshot without adding a history entry.
    pub fn replace_current(&mut self, state: T) {
        self.nodes[self.cursor].state = Arc::new(state);
    }
    pub fn initial(&self) -> T {
        (*self.nodes[0].state).clone()
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        false
    }
    pub fn can_undo(&self) -> bool {
        self.nodes[self.cursor].parent.is_some()
    }
    pub fn can_redo(&self) -> bool {
        self.nodes[self.cursor].next.is_some()
    }

    pub fn pin(&mut self) {
        let node = &mut self.nodes[self.cursor];
        node.pinned = !node.pinned;
    }

    pub(crate) fn pinned_ids(&self) -> Vec<i64> {
        self.nodes
            .iter()
            .filter(|node| node.pinned)
            .map(|node| node.id)
            .collect()
    }

    pub(crate) fn restore_pins(&mut self, pins: &[i64]) {
        for node in &mut self.nodes {
            node.pinned = pins.binary_search(&node.id).is_ok();
        }
    }

    pub fn restore(&mut self, id: usize) -> Option<T> {
        let state = (*self.nodes.get(id)?.state).clone();
        self.cursor = id;
        let mut child = id;
        while let Some(parent) = self.nodes[child].parent {
            self.nodes[parent].next = Some(child);
            child = parent;
        }
        Some(state)
    }

    pub fn push(&mut self, state: T) -> bool {
        self.push_named(state, "Edit".into())
    }

    pub fn push_named(&mut self, state: T, label: String) -> bool {
        if (self.same)(&state, &self.nodes[self.cursor].state) {
            return false;
        }
        let id = self.nodes.len();
        self.nodes[self.cursor].next = Some(id);
        self.nodes.push(Node {
            state: Arc::new(state),
            label,
            parent: Some(self.cursor),
            next: None,
            pinned: false,
            timestamp_us: timestamp(),
            id: self.next_id,
        });
        self.next_id += 1;
        self.cursor = id;
        true
    }

    pub fn undo(&mut self) -> Option<T> {
        self.restore(self.nodes[self.cursor].parent?)
    }
    pub fn redo(&mut self) -> Option<T> {
        self.restore(self.nodes[self.cursor].next?)
    }

    pub fn active_path(&self) -> Vec<bool> {
        let mut active = vec![false; self.len()];
        let mut id = Some(self.cursor);
        while let Some(n) = id {
            active[n] = true;
            id = self.nodes[n].parent;
        }
        active
    }

    pub fn preferred_path(&self) -> Vec<bool> {
        let mut preferred = self.active_path();
        let mut id = self.nodes[self.cursor].next;
        while let Some(n) = id {
            preferred[n] = true;
            id = self.nodes[n].next;
        }
        preferred
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn eq(a: &f64, b: &f64) -> bool {
        a == b
    }

    #[test]
    fn push_undo_redo() {
        let mut h = History::new(0.7, eq);
        assert!(!h.can_undo() && !h.can_redo());
        assert!(h.push(1.0));
        assert!(h.push(2.0));
        assert_eq!(h.undo(), Some(1.0));
        assert_eq!(h.undo(), Some(0.7));
        assert_eq!(h.undo(), None);
        assert_eq!(h.redo(), Some(1.0));
        assert_eq!(h.redo(), Some(2.0));
        assert_eq!(h.redo(), None);
    }

    #[test]
    fn duplicate_push_is_ignored() {
        let mut h = History::new(0.0, eq);
        assert!(!h.push(0.0));
        assert!(h.push(1.0));
        assert!(!h.push(1.0));
        assert_eq!(h.len(), 2);
    }

    #[test]
    fn branching_preserves_the_redo_tail_and_its_pin() {
        let mut h = History::new(0.0, eq);
        h.push(1.0);
        h.push(2.0);
        h.pin();
        h.undo();
        h.undo();
        assert!(h.push(5.0));
        assert!(!h.can_redo());
        assert_eq!(h.len(), 4);
        assert_eq!(h.current(), 5.0);
        assert_eq!(h.initial(), 0.0);
        assert_eq!(h.active_path(), [true, false, false, true]);
        assert_eq!(h.restore(2), Some(2.0));
        assert!(h.nodes()[2].pinned);
        assert_eq!(h.active_path(), [true, true, true, false]);
        assert_eq!(h.undo(), Some(1.0));
        assert_eq!(h.undo(), Some(0.0));
        assert_eq!(h.redo(), Some(1.0));
    }
}

#[test]
fn camera_profile_undo_redo() {
    let mut state = lx_semantic::SemanticState::default();
    let mut history = History::new(state.clone(), crate::controller::same_edit);
    state.set_camera_profile(Some([5;32]));
    assert!(history.push(state.clone()));
    state.set_camera_profile_curve(false);
    assert!(history.push(state));
    assert!(history.undo().unwrap().camera_profile_curve);
    assert!(!history.redo().unwrap().camera_profile_curve);
    assert!(history.undo().unwrap().camera_profile_curve);
    assert_eq!(history.undo().unwrap().camera_profile, None);
    assert_eq!(history.redo().unwrap().camera_profile, Some([5;32]));
}

#[test]
fn lens_profile_undo_redo() {
    let mut state = lx_semantic::SemanticState::default();
    let mut history = History::new(state.clone(), crate::controller::same_edit);
    state.set_lens_profile(Some([5;32]));
    assert!(history.push(state));
    assert_eq!(history.undo().unwrap().lens_profile, None);
    assert_eq!(history.redo().unwrap().lens_profile, Some([5;32]));
}

#[test]
fn look_profile_undo_redo() {
    let mut state=lx_semantic::SemanticState::default();
    let mut history=History::new(state.clone(),crate::controller::same_edit);
    state.set_look(Some(lx_semantic::LookEdit{hash:[5;32],cube:true,amount:Some(150.),base:None}));
    assert!(history.push(state.clone()));
    state.set_lens_options(lx_semantic::LensOptions{fringing:false,..Default::default()});
    assert!(history.push(state.clone()));
    assert!(history.undo().unwrap().lens_options.fringing);
    assert_eq!(history.undo().unwrap().look,None);
    assert_eq!(history.redo().unwrap().look,state.look);
    assert!(!history.redo().unwrap().lens_options.fringing);
}
