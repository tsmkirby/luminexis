//! Branch-preserving history of canonical edit snapshots.

#[derive(Debug)]
pub struct Node<T> {
    pub state: T,
    pub parent: Option<usize>,
    pub pinned: bool,
    pub label: String,
    next: Option<usize>,
}

#[derive(Debug)]
pub struct History<T> {
    nodes: Vec<Node<T>>,
    cursor: usize,
    same: fn(&T, &T) -> bool,
}

impl<T: Clone> History<T> {
    pub fn new(initial: T, same: fn(&T, &T) -> bool) -> Self {
        let root = Node {
            state: initial,
            parent: None,
            next: None,
            pinned: false,
            label: "Opened".into(),
        };
        Self {
            nodes: vec![root],
            cursor: 0,
            same,
        }
    }

    pub fn nodes(&self) -> &[Node<T>] {
        &self.nodes
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn current(&self) -> T {
        self.nodes[self.cursor].state.clone()
    }
    pub fn initial(&self) -> T {
        self.nodes[0].state.clone()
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

    pub fn restore(&mut self, id: usize) -> Option<T> {
        let state = self.nodes.get(id)?.state.clone();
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
            state,
            label,
            parent: Some(self.cursor),
            next: None,
            pinned: false,
        });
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
