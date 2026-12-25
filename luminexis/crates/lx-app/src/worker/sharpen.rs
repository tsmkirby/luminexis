use lx_core::ImageF32;
use lx_pipe::sharpening::{Output, Sharpening};
use lx_semantic::{SemanticState, sharpening::Control};

#[derive(Clone, Copy)]
pub(super) struct Edit {
    pub(super) controls: Sharpening,
    pub(super) output: Output,
}

impl Edit {
    pub(super) fn new(state: &SemanticState) -> Self {
        let values = state.sharpening();
        let controls = Sharpening {
            amount: values.amount,
            radius: values.radius,
            detail: values.detail,
            masking: values.masking,
        };
        let output = match state.sharpening_preview() {
            None => Output::Image,
            Some(Control::Amount) => Output::Amount,
            Some(Control::Radius) => Output::Radius,
            Some(Control::Detail) => Output::Detail,
            Some(Control::Masking) => Output::Masking,
        };
        Self { controls, output }
    }

    pub(super) fn active(self) -> bool {
        self.controls.amount != 0.0 || self.output != Output::Image
    }

    pub(super) fn grade(self, state: &SemanticState) -> lx_grade::GradeV1 {
        if self.output == Output::Image {
            state.live_grade()
        } else {
            Default::default()
        }
    }

    pub(super) fn develop(
        self,
        image: &ImageF32,
        scale: f32,
        grade: lx_grade::GradeV1,
    ) -> ImageF32 {
        self.develop_into(image, scale, grade, Vec::new())
    }

    /// [`Self::develop`] writing over a retired picture.
    pub(super) fn develop_into(
        self,
        image: &ImageF32,
        scale: f32,
        grade: lx_grade::GradeV1,
        spare: Vec<f32>,
    ) -> ImageF32 {
        let mut sharpened = self.controls.render_rec2020_into(image, scale, self.output, spare);
        if !grade.is_identity() {
            let mut graded = vec![0.0; sharpened.data.len()];
            lx_grade::process(&sharpened.data, &mut graded, &grade);
            sharpened.data = graded;
        }
        sharpened
    }
}
