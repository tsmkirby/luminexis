use lx_history::History;
use lx_pipe::{raw_input::RawSource, raw_prefix::compose_orientation};
use lx_semantic::geometry::{Aspect, Edit};

pub(super) fn apply(
    source: &RawSource,
    history: &mut History,
    mut edit: Edit,
) -> Result<(), String> {
    if edit.quarter_turns != 0 || edit.mirror {
        history.add_module("flip").map_err(error)?;
        let orientation =
            compose_orientation(source.metadata.orientation, edit.quarter_turns, edit.mirror);
        history
            .set_param("flip", "orientation", f64::from(orientation))
            .map_err(error)?;
        history.set_enabled("flip", true).map_err(error)?;
    }

    if edit.warped() {
        history.add_module("ashift").map_err(error)?;
        let equivalent = source.metadata.focal_length * source.metadata.exif_crop_factor;
        let known = equivalent.is_finite() && equivalent > 0.;
        for (field, value) in [
            ("rotation", edit.angle),
            ("lensshift_v", edit.vertical * 0.0046),
            ("lensshift_h", edit.horizontal * 0.0046),
            ("shear", edit.shear * 0.002),
            ("mode", if known { 1. } else { 0. }),
            ("f_length", if known { equivalent } else { 28. }),
            ("crop_factor", 1.),
            ("cropmode", 0.),
        ] {
            history
                .set_param("ashift", field, f64::from(value))
                .map_err(error)?;
        }
        history.set_enabled("ashift", true).map_err(error)?;
        if edit.keep_inside
            && let Some(warp) = lx_pipe::raw_prefix::committed_warp(source, history)?
        {
            edit.crop = inside(source, edit, warp);
        }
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

pub(super) fn line_warp(source: &RawSource, mut edit: Edit) -> Option<lx_pipe::raw_prefix::Warp> {
    edit.keep_inside = false;
    edit.crop = Edit::FULL;
    let mut history = source.history(Default::default()).ok()?;
    apply(source, &mut history, edit).ok()?;
    lx_pipe::raw_prefix::committed_warp(source, &history).ok()?
}

/// The panel shows the complete frame. Undo its orientation and current
/// homography once, then keep the same two original points for every trial.
pub(crate) fn straighten(
    source: &RawSource,
    mut edit: Edit,
    mut line: [[f32; 2]; 2],
) -> Option<f32> {
    let o = compose_orientation(source.metadata.orientation, edit.quarter_turns, edit.mirror);
    let initial = line_warp(source, edit)?;
    let out = initial.output();
    for p in &mut line {
        if o & 4 != 0 {
            p.swap(0, 1);
        }
        if o & 2 != 0 {
            p[0] = 1. - p[0];
        }
        if o & 1 != 0 {
            p[1] = 1. - p[1];
        }
        p[0] *= out.width as f32;
        p[1] *= out.height as f32;
    }
    let direction = |[a, b]: [[f32; 2]; 2]| (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
    let target = (direction(line) / 90.).round() * 90.;
    initial.distort_backtransform(&mut line);
    let residual = |angle: f32| {
        let mut trial = line;
        line_warp(source, Edit { angle, ..edit })?.distort_transform(&mut trial);
        Some((direction(trial) - target + 90.).rem_euclid(180.) - 90.)
    };
    for _ in 0..7 {
        let error = residual(edit.angle)?;
        if error.abs() < 0.001 {
            break;
        }
        let step = if edit.angle > 44.5 { -0.5 } else { 0.5 };
        let slope = (residual(edit.angle + step)? - error) / step;
        if !slope.is_finite() || slope.abs() < 0.01 {
            return None;
        }
        edit.angle = (edit.angle - error / slope).clamp(-45., 45.);
    }
    edit.angle.is_finite().then_some(edit.angle)
}

fn error(error: lx_history::HistoryError) -> String {
    error.to_string()
}

fn inside(source: &RawSource, edit: Edit, warp: lx_pipe::raw_prefix::Warp) -> [f32; 4] {
    let orientation =
        compose_orientation(source.metadata.orientation, edit.quarter_turns, edit.mirror);
    let swap = orientation & 4 != 0;
    let reflect = |mut x: [f32; 2], mut y: [f32; 2]| {
        if orientation & 2 != 0 {
            x = [1. - x[1], 1. - x[0]];
        }
        if orientation & 1 != 0 {
            y = [1. - y[1], 1. - y[0]];
        }
        (x, y)
    };
    let [l, t, r, b] = edit.crop;
    let (x, y) = if swap {
        reflect([t, b], [l, r])
    } else {
        reflect([l, r], [t, b])
    };
    let mut bounds = [x[0], x[1], y[0], y[1]];
    let [left, top, right, bottom] = source.input.crop;
    let original =
        (source.input.width - left - right) as f32 / (source.input.height - top - bottom) as f32;
    let aspect = edit
        .aspect
        .ratio(if swap { 1. / original } else { original })
        .map(|a| if swap { [1., a] } else { [a, 1.] });
    if edit.crop == Edit::FULL {
        bounds = warp.automatic_crop(aspect).unwrap_or(bounds);
    } else if edit.locked
        && let Some([aw, ah]) = aspect
    {
        // A fixed fraction of two differently warped frames changes its
        // pixel aspect. Fit the lock before the minimum-displacement step.
        let out = warp.output();
        let ratio = aw * out.height as f32 / (ah * out.width as f32);
        let [l, r, t, b] = bounds;
        let w = (r - l).min((b - t) * ratio);
        let h = (b - t).min((r - l) / ratio);
        bounds = [
            (l + r - w) * 0.5,
            (l + r + w) * 0.5,
            (t + b - h) * 0.5,
            (t + b + h) * 0.5,
        ];
    }
    let [l, r, t, b] = warp.constrain_crop(bounds);
    let ([l, r], [t, b]) = reflect([l, r], [t, b]);
    if swap { [t, l, b, r] } else { [l, t, r, b] }
}

pub(crate) fn preview_crop(source: &RawSource, edit: Edit) -> Option<[f32; 4]> {
    let mut history = source.history(Default::default()).ok()?;
    apply(source, &mut history, edit).ok()?;
    let crop = history
        .effective(&lx_history::Instance::base("crop"))
        .ok()?;
    crop.enabled.then(|| {
        std::array::from_fn(|i| {
            f32::from_le_bytes(crop.params[i * 4..i * 4 + 4].try_into().unwrap())
        })
    })
}

pub(crate) fn projected<'a>(
    source: &RawSource,
    state: &'a lx_semantic::SemanticState,
    image: &lx_core::ImageF32,
) -> Result<std::borrow::Cow<'a, lx_semantic::SemanticState>, String> {
    let mut result = std::borrow::Cow::Borrowed(state);
    let edit = state.geometry();
    if edit.changes_pixels() && !state.mask_layers.is_empty() {
        if !edit.warped() {
            crate::masks::reframe(image, &mut result.to_mut().mask_layers, edit);
            return Ok(result);
        }
        let mut history = source.history(Default::default()).map_err(error)?;
        apply(source, &mut history, state.geometry())?;
        if let Some(plan) =
            lx_pipe::raw_prefix::MaskWarp::new(source, &history, [image.w, image.h])?
        {
            crate::masks::project_layers(image, &mut result.to_mut().mask_layers, &plan)?;
        }
    }
    Ok(result)
}
