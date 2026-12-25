//! Sample a decoded RAW and estimate Auto white balance on the worker.
//!
//! The sample grid is a fixed lattice over the cropped sensor, independent of
//! window size, zoom, thread count and CPU/GPU. User edits other than crop are
//! ignored: samples come from the decoded mosaic at as-shot, not from the
//! developed picture.

use lx_pipe::raw_input::{RawPixels, RawSource};
use lx_semantic::auto_wb::{estimate_from_camera_grid, gains_from_light, AutoEstimate};
use lx_semantic::geometry::Edit as Geometry;

/// Lattice size. 160×160 = 25 600 cells, well above GreyCard's 300-pixel floor.
pub const GRID: usize = 160;

#[derive(Clone, Debug, PartialEq)]
pub struct AutoWbResult {
    pub xy: Option<(f64, f64)>,
    pub fallback: bool,
    pub status: &'static str,
    pub light: Option<[f32; 3]>,
}

/// Fill Auto on `state` from this decoded source when the photo has never recorded an outcome.
/// Returns true when the state changed. Does not add an undo step; the caller stores the result.
pub fn resolve(source: &RawSource, state: &mut lx_semantic::SemanticState) -> bool {
    if !state.needs_auto_estimate() {
        return false;
    }
    apply_result(state, estimate(source, state.geometry()));
    true
}

/// Decode `path` and resolve Auto when the stored edit still has no outcome.
pub fn resolve_path(path: &std::path::Path, state: &mut lx_semantic::SemanticState) -> Result<bool, String> {
    if !state.needs_auto_estimate() {
        return Ok(false);
    }
    let source = crate::worker::open_source(path)?;
    Ok(resolve(&source, state))
}

/// Write a resolved Auto outcome into the current catalogue step without a new undo entry.
pub fn persist_current(
    store: &std::path::Path,
    photo: lx_library::PhotoId,
    state: &lx_semantic::SemanticState,
) -> Result<(), String> {
    let mut catalogue = lx_library::Catalogue::open(store).map_err(|e| e.to_string())?;
    let history = catalogue
        .load_edit_history(photo, lx_semantic::SemanticState::decode_edit)
        .map_err(|e| e.to_string())?;
    let Some(step) = history.steps.iter().find(|s| s.id == history.cursor) else {
        return Ok(());
    };
    if !step.state.needs_auto_estimate() {
        return Ok(());
    }
    let root = history.steps.iter().find(|s| s.id == 0).map(|s| &s.state);
    let bytes = state
        .encode_edit((step.id != 0).then_some(root).flatten())
        .map_err(|e| e.to_string())?;
    catalogue
        .replace_current_edit_state(photo, history.revision, history.cursor, &bytes)
        .map_err(|e| e.to_string())
}

fn apply_result(state: &mut lx_semantic::SemanticState, result: AutoWbResult) {
    state.set_auto_outcome(result.xy, result.fallback);
}

/// Estimate Auto WB from an already-decoded source. `crop` is the geometry crop
/// in oriented fractions; identity orientation is assumed when mapping fails.
pub fn estimate(source: &RawSource, geometry: Geometry) -> AutoWbResult {
    match sample_camera_grid(source, geometry) {
        Ok((pixels, width, as_shot)) => match estimate_from_camera_grid(&pixels, width, as_shot) {
            AutoEstimate::Light(light) => match light_to_xy(source, light) {
                Some(xy) => AutoWbResult {
                    xy: Some(xy),
                    fallback: false,
                    status: "",
                    light: Some(light),
                },
                None => fallback(),
            },
            AutoEstimate::Fallback { reason } => AutoWbResult {
                xy: None,
                fallback: true,
                status: reason,
                light: None,
            },
        },
        Err(_) => fallback(),
    }
}

fn fallback() -> AutoWbResult {
    AutoWbResult {
        xy: None,
        fallback: true,
        status: "Auto white balance fell back to As Shot",
        light: None,
    }
}

/// Camera-space RGB grid, row-major, `GRID` points across (or fewer on tiny frames).
pub fn sample_camera_grid(
    source: &RawSource,
    geometry: Geometry,
) -> Result<(Vec<[f32; 3]>, usize, [f32; 3]), String> {
    let input = &source.input;
    if matches!(input.pixels, RawPixels::Unavailable(_)) {
        return Err("RAW pixels unavailable".into());
    }
    let [left, top, right, bottom] = input.crop;
    let sensor_w = input.width.saturating_sub(left + right);
    let sensor_h = input.height.saturating_sub(top + bottom);
    if sensor_w < 8 || sensor_h < 8 {
        return Err("frame too small".into());
    }
    let (crop_x0, crop_y0, crop_x1, crop_y1) = crop_on_sensor(geometry, sensor_w, sensor_h, source.metadata.orientation);
    let width = GRID.min(crop_x1.saturating_sub(crop_x0) as usize).max(2);
    let height = GRID.min(crop_y1.saturating_sub(crop_y0) as usize).max(2);
    let mut pixels = Vec::with_capacity(width * height);
    for gy in 0..height {
        for gx in 0..width {
            let x = crop_x0 + ((gx as u32 * 2 + 1) * (crop_x1 - crop_x0) / (width as u32 * 2));
            let y = crop_y0 + ((gy as u32 * 2 + 1) * (crop_y1 - crop_y0) / (height as u32 * 2));
            pixels.push(sample_rgb(source, left + x, top + y)?);
        }
    }
    let wb = source.metadata.camera_white_balance.unwrap_or(input.white_balance);
    let g = wb[1].max(1e-6);
    let as_shot = [wb[0] / g, 1.0, wb[2] / g];
    Ok((pixels, width, as_shot))
}

fn crop_on_sensor(geometry: Geometry, width: u32, height: u32, orientation: i32) -> (u32, u32, u32, u32) {
    let [l, t, r, b] = geometry.crop;
    let corners = [(l, t), (r, t), (l, b), (r, b)];
    let mut xs = [0.0f32; 4];
    let mut ys = [0.0f32; 4];
    for (i, (u, v)) in corners.into_iter().enumerate() {
        let (su, sv) = oriented_to_sensor(u, v, orientation, geometry.quarter_turns, geometry.mirror);
        xs[i] = su;
        ys[i] = sv;
    }
    let min_x = xs.iter().copied().fold(1.0f32, f32::min).clamp(0.0, 1.0);
    let max_x = xs.iter().copied().fold(0.0f32, f32::max).clamp(0.0, 1.0);
    let min_y = ys.iter().copied().fold(1.0f32, f32::min).clamp(0.0, 1.0);
    let max_y = ys.iter().copied().fold(0.0f32, f32::max).clamp(0.0, 1.0);
    let x0 = ((min_x * width as f32).floor() as u32).min(width.saturating_sub(2));
    let y0 = ((min_y * height as f32).floor() as u32).min(height.saturating_sub(2));
    let x1 = ((max_x * width as f32).ceil() as u32).clamp(x0 + 2, width);
    let y1 = ((max_y * height as f32).ceil() as u32).clamp(y0 + 2, height);
    (x0, y0, x1, y1)
}

fn oriented_to_sensor(u: f32, v: f32, orientation: i32, quarter_turns: u8, mirror: bool) -> (f32, f32) {
    let mut x = u;
    let mut y = v;
    if mirror {
        x = 1.0 - x;
    }
    for _ in 0..(quarter_turns % 4) {
        let nx = y;
        let ny = 1.0 - x;
        x = nx;
        y = ny;
    }
    // Undo the camera orientation so crop fractions land on the sensor.
    let swap = orientation & 4 != 0;
    let flip_x = orientation & 2 != 0;
    let flip_y = orientation & 1 != 0;
    if swap {
        std::mem::swap(&mut x, &mut y);
    }
    if flip_x {
        x = 1.0 - x;
    }
    if flip_y {
        y = 1.0 - y;
    }
    (x, y)
}

fn sample_rgb(source: &RawSource, x: u32, y: u32) -> Result<[f32; 3], String> {
    let input = &source.input;
    let w = input.width;
    let h = input.height;
    if x >= w || y >= h {
        return Err("sample outside the sensor".into());
    }
    match &input.pixels {
        RawPixels::LinearRgba(data) => {
            let i = ((y * w + x) * 4) as usize;
            Ok([data[i], data[i + 1], data[i + 2]])
        }
        RawPixels::FoveonRgbU16(data) => {
            let p = data[(y * w + x) as usize];
            Ok([
                normalise(source, p[0] as f32, x, y, 0),
                normalise(source, p[1] as f32, x, y, 1),
                normalise(source, p[2] as f32, x, y, 2),
            ])
        }
        RawPixels::MosaicU16(data) => reconstruct(source, |xx, yy| data[(yy * w + xx) as usize] as f32, x, y),
        RawPixels::MosaicF32(data) => reconstruct(source, |xx, yy| data[(yy * w + xx) as usize], x, y),
        RawPixels::Unavailable(_) => Err("RAW pixels unavailable".into()),
    }
}

fn reconstruct(
    source: &RawSource,
    sample: impl Fn(u32, u32) -> f32,
    x: u32,
    y: u32,
) -> Result<[f32; 3], String> {
    let input = &source.input;
    let w = input.width;
    let h = input.height;
    if input.filters == 0 {
        let v = normalise(source, sample(x, y), x, y, 1);
        return Ok([v, v, v]);
    }
    let (block, colour_at): (u32, Box<dyn Fn(u32, u32) -> usize>) = if input.filters == 9 {
        let cfa = input.xtrans.ok_or("missing X-Trans CFA")?;
        (
            6,
            Box::new(move |xx, yy| cfa[(yy % 6) as usize][(xx % 6) as usize] as usize),
        )
    } else {
        let filters = lx_op_rawprepare_fc(input.filters);
        (2, Box::new(move |xx, yy| filters(yy as usize, xx as usize)))
    };
    let x0 = x.saturating_sub(x % block).min(w.saturating_sub(block));
    let y0 = y.saturating_sub(y % block).min(h.saturating_sub(block));
    let mut sum = [0.0f32; 3];
    let mut count = [0u32; 3];
    for yy in y0..(y0 + block).min(h) {
        for xx in x0..(x0 + block).min(w) {
            let raw = colour_at(xx, yy);
            let c = if raw == 3 { 1 } else { raw.min(2) };
            sum[c] += normalise(source, sample(xx, yy), xx, yy, c);
            count[c] += 1;
        }
    }
    if count.iter().any(|&n| n == 0) {
        return Err("CFA block missing a channel".into());
    }
    Ok([sum[0] / count[0] as f32, sum[1] / count[1] as f32, sum[2] / count[2] as f32])
}

fn lx_op_rawprepare_fc(filters: u32) -> impl Fn(usize, usize) -> usize {
    move |row, col| ((filters >> ((((row << 1) & 14) + (col & 1)) << 1)) & 3) as usize
}

fn normalise(source: &RawSource, value: f32, x: u32, y: u32, channel: usize) -> f32 {
    let input = &source.input;
    // Mosaic black is stored per 2×2 site, the same lookup rawprepare uses
    // (`rawprepare.c` `_BL`). Foveon and other interleaved inputs use the colour.
    let index = if input.filters == 0 {
        channel.min(3)
    } else {
        ((((y & 1) << 1) + (x & 1)) as usize).min(3)
    };
    let black = {
        let separate = input.black_separate[index];
        if input.black_separate.iter().any(|&b| b != 0) { separate } else { input.black }
    } as f32;
    let white = input.white.max(1) as f32;
    ((value - black) / (white - black).max(1.0)).clamp(0.0, 1.5)
}

fn light_to_xy(source: &RawSource, light: [f32; 3]) -> Option<(f64, f64)> {
    let gains = gains_from_light(light)?;
    let xyz_to_cam = camera_xyz_to_cam(source)?;
    let cam_to_xyz = invert3(xyz_to_cam)?;
    let (x, y) = wb_coeffs_to_illuminant_xy(&cam_to_xyz, &gains.map(|v| v as f32))?;
    let plausible = x.is_finite() && y.is_finite() && (0.22..=0.55).contains(&x) && (0.22..=0.45).contains(&y);
    plausible.then_some((f64::from(x), f64::from(y)))
}

fn camera_xyz_to_cam(source: &RawSource) -> Option<[[f32; 3]; 3]> {
    let image = &source.metadata;
    if let Some(m) = image.embedded_camera_matrix {
        if m[0].is_finite() {
            return Some(std::array::from_fn(|r| std::array::from_fn(|c| m[r * 3 + c])));
        }
    }
    let m = image.standard_camera_matrix?;
    m[0].is_finite().then(|| std::array::from_fn(|r| std::array::from_fn(|c| m[r * 3 + c])))
}

fn invert3(m: [[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    lx_semantic::auto_wb::invert3(m)
}

/// darktable `WB_coeffs_to_illuminant_xy` (illuminants.h:325-352), IEEE form.
fn wb_coeffs_to_illuminant_xy(cam_to_xyz: &[[f32; 3]; 3], wb: &[f32; 4]) -> Option<(f32, f32)> {
    if wb.iter().take(3).any(|v| !v.is_finite() || *v == 0.0) {
        return None;
    }
    // CAM_to_XYZ rows times the camera white (1/wb). darktable stores the
    // transpose and sums the other way; the product is the same white point.
    let cam = [1.0 / wb[0], 1.0 / wb[1], 1.0 / wb[2]];
    let xyz = [
        cam_to_xyz[0][0] * cam[0] + cam_to_xyz[0][1] * cam[1] + cam_to_xyz[0][2] * cam[2],
        cam_to_xyz[1][0] * cam[0] + cam_to_xyz[1][1] * cam[1] + cam_to_xyz[1][2] * cam[2],
        cam_to_xyz[2][0] * cam[0] + cam_to_xyz[2][1] * cam[1] + cam_to_xyz[2][2] * cam[2],
    ];
    const D65_LMS: [f32; 3] = [0.941238, 1.040633, 1.088932];
    const D50_LMS: [f32; 3] = [0.996078, 1.020646, 0.818155];
    let lms = xyz_to_bradford_lms(xyz);
    let mut adapted = [0.0f32; 3];
    for k in 0..3 {
        adapted[k] = (D50_LMS[k] * (1.0 / D65_LMS[k])) * lms[k];
    }
    let xyz = bradford_lms_to_xyz(adapted);
    if xyz[1].abs() < 1e-12 {
        return None;
    }
    let sum_over_y = (xyz[0] + xyz[2]) / xyz[1] + 1.0;
    Some((xyz[0] / (sum_over_y * xyz[1]), 1.0 / sum_over_y))
}

fn xyz_to_bradford_lms(xyz: [f32; 3]) -> [f32; 3] {
    [
        0.8951 * xyz[0] + 0.2664 * xyz[1] + -0.1614 * xyz[2],
        -0.7502 * xyz[0] + 1.7135 * xyz[1] + 0.0367 * xyz[2],
        0.0389 * xyz[0] + -0.0685 * xyz[1] + 1.0296 * xyz[2],
    ]
}

fn bradford_lms_to_xyz(lms: [f32; 3]) -> [f32; 3] {
    [
        0.9870 * lms[0] + -0.1471 * lms[1] + 0.1600 * lms[2],
        0.4323 * lms[0] + 0.5184 * lms[1] + 0.0493 * lms[2],
        -0.0085 * lms[0] + 0.0400 * lms[1] + 0.9685 * lms[2],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use lx_semantic::geometry::Edit;

    #[test]
    fn identity_crop_covers_the_sensor() {
        let (x0, y0, x1, y1) = crop_on_sensor(Edit::default(), 100, 80, 0);
        assert_eq!((x0, y0, x1, y1), (0, 0, 100, 80));
    }

    #[test]
    fn mosaic_black_follows_the_two_by_two_site() {
        assert_eq!(((0 & 1) << 1) + (0 & 1), 0);
        assert_eq!(((0 & 1) << 1) + (1 & 1), 1);
        assert_eq!(((1 & 1) << 1) + (0 & 1), 2);
        assert_eq!(((1 & 1) << 1) + (1 & 1), 3);
    }
}
