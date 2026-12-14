//! Undo/redo history of edit snapshots. The controller stores `SemanticState`
//! snapshots (never native values), so undo replays the same composition.

/// Linear history with a cursor. A new push after an undo drops the redo tail
/// (branching comes with the edit river, slice 5). `same` decides whether a
/// pushed snapshot is a duplicate of the current one.
#[derive(Debug)]
pub struct History<T> {
    stack: Vec<T>,
    cursor: usize,
    same: fn(&T, &T) -> bool,
}

impl<T: Clone> History<T> {
    pub fn new(initial: T, same: fn(&T, &T) -> bool) -> Self {
        Self { stack: vec![initial], cursor: 0, same }
    }
    pub fn current(&self) -> T {
        self.stack[self.cursor].clone()
    }
    pub fn initial(&self) -> T {
        self.stack[0].clone()
    }
    pub fn len(&self) -> usize {
        self.stack.len()
    }
    pub fn is_empty(&self) -> bool {
        false
    }
    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }
    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.stack.len()
    }
    /// Returns false (and records nothing) when the state equals the current one.
    pub fn push(&mut self, state: T) -> bool {
        if (self.same)(&state, &self.stack[self.cursor]) {
            return false;
        }
        self.stack.truncate(self.cursor + 1);
        self.stack.push(state);
        self.cursor += 1;
        true
    }
    pub fn undo(&mut self) -> Option<T> {
        if self.can_undo() {
            self.cursor -= 1;
            Some(self.current())
        } else {
            None
        }
    }
    pub fn redo(&mut self) -> Option<T> {
        if self.can_redo() {
            self.cursor += 1;
            Some(self.current())
        } else {
            None
        }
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
    fn push_after_undo_drops_redo_tail() {
        let mut h = History::new(0.0, eq);
        h.push(1.0);
        h.push(2.0);
        h.undo();
        h.undo();
        assert!(h.push(5.0));
        assert!(!h.can_redo());
        assert_eq!(h.len(), 2);
        assert_eq!(h.current(), 5.0);
        assert_eq!(h.initial(), 0.0);
    }
}
