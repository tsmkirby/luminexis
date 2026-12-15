//! Which stages a frame must re-run.
//!
//! A parameter edit dirties that stage and every stage after it. The working
//! image is not a stage: replacing it dirties the whole graph, and leaving it
//! alone keeps the upload.

/// Darktable scene-referred order for the v0 pipe. Variants are declared in
/// pipe order, which is the `Ord`. Fixture `module_iop_order` values:
/// exposure 2500, sigmoid 5900. Display is the encode after the pixelpipe,
/// not a darktable iop. Sharpen (4600), colorbalancergb and colorequal (5300)
/// sit between exposure and sigmoid; they are not in this graph yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    Exposure,
    Sigmoid,
    Display,
}

impl Stage {
    pub const ALL: [Stage; 3] = [Stage::Exposure, Stage::Sigmoid, Stage::Display];

    pub fn name(self) -> &'static str {
        match self {
            Stage::Exposure => "exposure",
            Stage::Sigmoid => "sigmoid",
            Stage::Display => "display",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Plan {
    exposure: Option<u64>,
    sigmoid: Option<u64>,
    dirty: Option<Stage>,
}

impl Plan {
    pub fn new() -> Self {
        Self { exposure: None, sigmoid: None, dirty: None }
    }

    /// The cached working image was replaced. Every stage re-runs; the
    /// parameter keys stay, because the edit did not change.
    pub fn source_replaced(&mut self) {
        self.mark(Stage::Exposure);
    }

    /// Record the exposure uniform key. A repeat of the same bits does not
    /// dirty the graph.
    pub fn set_exposure(&mut self, key: u64) {
        if self.exposure == Some(key) {
            return;
        }
        self.exposure = Some(key);
        self.mark(Stage::Exposure);
    }

    pub fn set_sigmoid(&mut self, key: u64) {
        if self.sigmoid == Some(key) {
            return;
        }
        self.sigmoid = Some(key);
        self.mark(Stage::Sigmoid);
    }

    /// Stages to dispatch, in pipe order, and clears the dirty flag.
    /// Empty when nothing since the last take has changed.
    pub fn take(&mut self) -> Vec<Stage> {
        let Some(from) = self.dirty.take() else {
            return Vec::new();
        };
        Stage::ALL.into_iter().filter(|stage| *stage >= from).collect()
    }

    fn mark(&mut self, stage: Stage) {
        self.dirty = Some(match self.dirty {
            Some(earlier) if earlier < stage => earlier,
            _ => stage,
        });
    }
}

impl Default for Plan {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_order_is_exposure_sigmoid_display() {
        assert!(Stage::Exposure < Stage::Sigmoid && Stage::Sigmoid < Stage::Display);
    }

    #[test]
    fn slider_reruns_from_the_edited_stage() {
        let mut plan = Plan::new();
        plan.set_exposure(1);
        plan.set_sigmoid(2);
        plan.source_replaced();
        assert_eq!(plan.take(), Stage::ALL);
        assert!(plan.take().is_empty(), "a second take with no edit dispatches nothing");

        plan.set_exposure(1);
        assert!(plan.take().is_empty(), "the same exposure bits are not a change");

        plan.set_sigmoid(3);
        assert_eq!(plan.take(), vec![Stage::Sigmoid, Stage::Display]);

        plan.set_exposure(4);
        assert_eq!(plan.take(), Stage::ALL.to_vec());
    }

    #[test]
    fn an_earlier_dirty_stage_is_kept_when_a_later_one_is_edited() {
        let mut plan = Plan::new();
        plan.set_exposure(1);
        plan.set_sigmoid(2);
        assert_eq!(plan.take(), Stage::ALL);
    }
}
