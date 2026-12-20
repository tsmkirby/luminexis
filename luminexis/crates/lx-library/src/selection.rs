use super::*;
use std::collections::HashSet;

/// Explicit selection with a stable range anchor, shared by all views.
#[derive(Default)]
pub struct Selection {
    ids: HashSet<PhotoId>,
    anchor: Option<PhotoId>,
}
impl Selection {
    pub fn contains(&self, id: PhotoId) -> bool {
        self.ids.contains(&id)
    }
    pub fn ids(&self) -> &HashSet<PhotoId> {
        &self.ids
    }
    pub fn clear(&mut self) {
        self.ids.clear();
        self.anchor = None;
    }
    pub fn retain_matching(&mut self, order: &[PhotoId]) {
        if self.ids.len() <= 4 {
            self.ids.retain(|id| order.contains(id));
        } else {
            let matching: HashSet<_> = order.iter().copied().collect();
            self.ids.retain(|id| matching.contains(id));
        }
        if self.anchor.is_some_and(|id| !order.contains(&id)) {
            self.anchor = None;
        }
    }
    pub fn all(&mut self, order: &[PhotoId]) {
        self.ids = order.iter().copied().collect();
        self.anchor = order.first().copied();
    }
    pub fn click(&mut self, order: &[PhotoId], id: PhotoId, shift: bool, control: bool) {
        let Some(end) = order.iter().position(|p| *p == id) else {
            return;
        };
        if shift {
            let start = self
                .anchor
                .and_then(|anchor| order.iter().position(|p| *p == anchor))
                .unwrap_or(end);
            if !control {
                self.ids.clear();
            }
            self.ids
                .extend(order[start.min(end)..=start.max(end)].iter().copied());
        } else {
            if !control {
                self.ids.clear();
            }
            if !control || !self.ids.remove(&id) {
                self.ids.insert(id);
            }
            self.anchor = Some(id);
        }
    }
}
