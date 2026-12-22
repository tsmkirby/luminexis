use lx_history::History;
use lx_pipe::{raw_input::RawSource, raw_prefix::compose_orientation};
use lx_semantic::geometry::{Aspect, Edit};

pub(super) fn apply(source: &RawSource, history: &mut History, edit: Edit) -> Result<(), String> {
    if edit.quarter_turns != 0 || edit.mirror {
        history.add_module("flip").map_err(error)?;
        let orientation =
            compose_orientation(source.metadata.orientation, edit.quarter_turns, edit.mirror);
        history
            .set_param("flip", "orientation", f64::from(orientation))
            .map_err(error)?;
        history.set_enabled("flip", true).map_err(error)?;
    }

    if edit.crop != Edit::FULL {
        history.add_module("crop").map_err(error)?;
        for (field, value) in ["cx", "cy", "cw", "ch"].into_iter().zip(edit.crop) {
            history
                .set_param("crop", field, f64::from(value))
                .map_err(error)?;
        }
        let (width, height) = match edit.aspect {
            Aspect::Free => (0, 0),
            Aspect::Original => (1, 0),
            Aspect::Square => (1, 1),
            Aspect::FourFive => (4, 5),
            Aspect::ThreeTwo => (3, 2),
            Aspect::SixteenNine => (16, 9),
            Aspect::Custom { width, height } => (width.max(1), height.max(1)),
        };
        history
            .set_param("crop", "ratio_n", f64::from(width.min(height)))
            .map_err(error)?;
        history
            .set_param("crop", "ratio_d", f64::from(width.max(height)))
            .map_err(error)?;
        history.set_enabled("crop", true).map_err(error)?;
    }
    Ok(())
}

fn error(error: lx_history::HistoryError) -> String {
    error.to_string()
}
