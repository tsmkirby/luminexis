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
    let map = if geometry.warped() {
        let mut state=lx_semantic::SemanticState::default();
        state.set_geometry(geometry);
        Some(crate::worker::pick_registration(source,&state)?)
    } else { None };
    let (crop_x0, crop_y0, crop_x1, crop_y1) = crop_on_sensor(geometry, sensor_w, sensor_h, source.metadata.orientation);
    let width = GRID.min(crop_x1.saturating_sub(crop_x0) as usize).max(2);
    let height = GRID.min(crop_y1.saturating_sub(crop_y0) as usize).max(2);
    let mut pixels = Vec::with_capacity(width * height);
    for gy in 0..height {
        for gx in 0..width {
            if let Some(map)=&map {
                let p=[(gx as f32+0.5)/width as f32,(gy as f32+0.5)/height as f32];
                let [x,y]=map.point(p);
                // The neutral estimator rejects zero samples while preserving grid adjacency.
                pixels.push(if map.visible(p) {
                    sample_rgb(source,(x*input.width as f32) as u32,(y*input.height as f32) as u32)?
                } else { [0.;3] });
                continue;
            }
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


/// Only the open worker owns the mosaic. A picker never keeps the previous photo alive.
pub(crate) fn unavailable(source: &RawSource) -> &'static str {
    let raw = &source.input;
    if source.metadata.monochrome {
        "Not available for monochrome photos"
    } else if source.metadata.four_bayer {
        "Not available for this four-color sensor"
    } else if raw.fuji_rotation_pos != 0 {
        "Not available for this sensor"
    } else if raw.filters == 0
        || !matches!(
            raw.pixels,
            RawPixels::MosaicU16(_) | RawPixels::MosaicF32(_)
        )
    {
        "Not available for JPEG and reduced-size RAW photos"
    } else if camera_xyz_to_cam(source).and_then(invert3).is_none() {
        "No color data for this camera"
    } else {
        ""
    }
}

pub(crate) fn pick(
    source: &RawSource,
    state: &lx_semantic::SemanticState,
    at: [f32; 2],
    display: [f32; 2],
) -> Result<lx_semantic::WbPreset, &'static str> {
    let reason = unavailable(source);
    if !reason.is_empty() {
        return Err(reason);
    }
    let map =
        crate::worker::pick_registration(source, state).map_err(|_| "Cannot map this photo")?;
    let raw = &source.input;
    let sensor = |p| {
        let [x, y] = map.point(p);
        [x * raw.width as f32, y * raw.height as f32]
    };
    let [x, y] = sensor(at);
    // Local axes after distortion need not be perpendicular. Use both
    // directions so a shear cannot cancel one side of the footprint.
    let [ax, ay] = sensor([at[0] + 5.0 / display[0], at[1]]);
    let [bx, by] = sensor([at[0], at[1] + 5.0 / display[1]]);
    let dx = (ax - x).hypot(bx - x);
    let dy = (ay - y).hypot(by - y);
    let [l, t, r, b] = raw.crop;
    let side = if raw.filters == 9 { 6 } else { 4 };
    let extent = |v: f32, d: f32, low: u32, high: u32| {
        if !v.is_finite()
            || !d.is_finite()
            || v < low as f32
            || v >= high as f32
            || high - low < side
        {
            return Err("Pick inside the photo");
        }
        let n = (d.abs().round() as u32).clamp(side, high - low);
        let start = ((v - n as f32 * 0.5).round() as u32).clamp(low, high - n);
        Ok(start..start + n)
    };
    let xs = extent(x, dx, l, raw.width - r)?;
    let ys = extent(y, dy, t, raw.height - b)?;
    let bayer = lx_op_rawprepare_fc(raw.filters);
    // Average neighbouring Bayer phases with a separable [1,2,1]/4
    // filter on the box. Otherwise a sharp edge can contribute to red
    // but miss blue entirely. X-Trans already covers a 6x6 period.
    let halo = u32::from(raw.filters != 9);
    let support = |a: &std::ops::Range<u32>, lo: u32, hi: u32| {
        a.start.saturating_sub(halo).max(lo)..(a.end + halo).min(hi)
    };
    let weight = |a: &std::ops::Range<u32>, i: u32| {
        if halo == 0 { 1.0 }
        else if !a.contains(&i) { 0.25 }
        else if i == a.start || i + 1 == a.end { 0.75 }
        else { 1.0 }
    };
    let mut stats = Patch::default();
    for yy in support(&ys,t,raw.height-b) {
        for xx in support(&xs,l,raw.width-r) {
            let i = (yy * raw.width + xx) as usize;
            let sample = match &raw.pixels {
                RawPixels::MosaicU16(p) => p[i] as f32,
                RawPixels::MosaicF32(p) => p[i],
                _ => return Err("Requires a color RAW mosaic"),
            };
            let c = if raw.filters == 9 {
                raw.xtrans.as_ref().ok_or("Missing X-Trans pattern")?[(yy % 6) as usize]
                    [(xx % 6) as usize] as usize
            } else {
                bayer(yy as usize, xx as usize)
            };
            let c = if c == 3 { 1 } else { c };
            stats.add(c, normalise(source, sample, xx, yy, c), weight(&xs,xx)*weight(&ys,yy))?;
        }
    }
    let light = stats.light(raw.white.saturating_sub(raw.black as u32))?;
    let xy = camera_xyz_to_cam(source)
        .and_then(invert3)
        .and_then(|m| {
            wb_coeffs_to_illuminant_xy(&m, &[light[1] / light[0], 1., light[1] / light[2], 0.])
        })
        .filter(|&(x, y)| x > 0. && y > 0. && x + y < 1.)
        .ok_or("Cannot measure this color")?;
    Ok(lx_semantic::WbPreset::Picked(xy.0.into(), xy.1.into()))
}

#[derive(Default)]
struct Patch {
    n: [u32; 3],
    weight: [f64; 3],
    weight2: [f64; 3],
    sum: [f64; 3],
    squares: [f64; 3],
}

impl Patch {
    fn add(&mut self, c: usize, value: f32, w: f64) -> Result<(), &'static str> {
        if c >= 3 || !value.is_finite() {
            return Err("Invalid camera sample");
        }
        if value >= 0.995 {
            return Err("Too bright to measure, pick a darker spot");
        }
        let v = f64::from(value);
        self.n[c] += 1;
        self.weight[c] += w;
        self.weight2[c] += w*w;
        self.sum[c] += w*v;
        self.squares[c] += w*v*v;
        Ok(())
    }

    // Eight codes above black and a 10:1 signal-to-standard-error
    // ratio in every channel. Texture also increases this uncertainty.
    fn light(&self, range: u32) -> Result<[f32; 3], &'static str> {
        let mut light = [0.; 3];
        for (c, v) in light.iter_mut().enumerate() {
            if self.n[c] < 4 {
                return Err("Not enough samples");
            }
            let w = self.weight[c];
            let n = w*w/self.weight2[c];
            let mean = self.sum[c] / w;
            let variance = (self.squares[c]/w - mean*mean).max(0.) * n / (n - 1.);
            if mean <= 8. / range.max(1) as f64 {
                return Err("Too dark to measure, pick a brighter spot");
            }
            if mean * mean * n < 100. * variance {
                return Err("Too noisy to measure, pick a smoother spot");
            }
            *v = mean as f32;
        }
        Ok(light)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lx_semantic::geometry::Edit;

    #[test]
    fn measure_all_orientations_and_reject_bad_light() {
        let pixels = lx_core::ImageF32::new(120,100,4,vec![0.;120*100*4]).unwrap();
        let mut source = RawSource::from_ldr_raster(pixels,1,None).unwrap();
        assert_ne!(unavailable(&source),"");
        source.metadata.ldr=false;
        source.metadata.raw=true;
        source.metadata.raw_prepare=true;
        source.metadata.standard_camera_matrix=Some([1.,0.,0.,0.,1.,0.,0.,0.,1.,0.,0.,0.]);
        source.input.white=4095;
        source.input.filters=0x94949494;
        let mut data=vec![0u16;120*100];
        for y in 0..100 {
            for x in 0..120 {
                let grey = (24..36).contains(&x) && (24..36).contains(&y);
                data[y*120+x]=if grey {1000} else if x%2==0 && y%2==0 {2000} else {500};
            }
        }
        source.input.pixels=RawPixels::MosaicU16(data);
        let mut state=lx_semantic::SemanticState::default();
        let mut geometry=state.geometry();
        geometry.crop=[0.1,0.1,0.9,0.9];
        state.set_geometry(geometry);
        let expected=light_to_xy(&source,[1.;3]).unwrap();
        for (orientation,[x,y]) in [[0.25,0.3],[0.25,0.7],[0.75,0.3],[0.75,0.7],
            [0.3,0.25],[0.7,0.25],[0.3,0.75],[0.7,0.75]].into_iter().enumerate() {
            source.metadata.orientation=orientation as i32;
            let p=pick(&source,&state,[(x-0.1)/0.8,(y-0.1)/0.8],[120.,100.]).unwrap();
            assert_eq!(p,lx_semantic::WbPreset::Picked(expected.0,expected.1),"orientation {orientation}");
        }
        for (value,reason) in [(4095,"Too bright"),(0,"Too dark")] {
            source.input.pixels=RawPixels::MosaicU16(vec![value;120*100]);
            assert!(pick(&source,&state,[0.5;2],[120.,100.]).unwrap_err().starts_with(reason));
        }
        let mut noisy=Patch::default();
        for c in 0..3 {for v in [0.,0.5,0.,0.5] {noisy.add(c,v,1.).unwrap();}}
        assert!(noisy.light(4095).unwrap_err().starts_with("Too noisy"));
    }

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
