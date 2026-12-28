//! CPU-only analysis shared by both presentation engines.
use super::{LightAutoReq, geometry::line_warp, native::Document};
use lx_op_ashift::{Data, Fit, Line, structure};
use lx_pipe::{raw_input::RawSource, raw_prefix::compose_orientation};
use lx_semantic::geometry::{Edit, Guide};

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Level,
    Auto,
    Guides(bool, bool),
}
pub(crate) fn dimensions(source: &RawSource) -> [f32; 2] {
    lx_pipe::raw_prefix::warp_extent(source).map(|n| n as f32)
}
pub(crate) fn orientation(source: &RawSource, e: Edit) -> i32 {
    compose_orientation(source.metadata.orientation, e.quarter_turns, e.mirror)
}
fn reflect(p: &mut [f32; 2], o: i32) {
    if o & 2 != 0 {
        p[0] = 1. - p[0];
    }
    if o & 1 != 0 {
        p[1] = 1. - p[1];
    }
}
/// Crop mode always displays the entire warped frame.
pub(crate) struct Frame {
    o: i32,
    input: [f32; 2],
    out: [f32; 2],
    warp: Option<lx_op_ashift::Warp>,
}
impl Frame {
    pub(crate) fn new(source: &RawSource, e: Edit) -> Self {
        let input = dimensions(source);
        let warp = line_warp(source, e);
        let out = warp
            .map(|w| [w.output().width as f32, w.output().height as f32])
            .unwrap_or(input);
        Self {
            o: orientation(source, e),
            input,
            out,
            warp,
        }
    }
    pub(crate) fn original(&self, mut p: [f32; 2]) -> [f32; 2] {
        if self.o & 4 != 0 {
            p.swap(0, 1);
        }
        reflect(&mut p, self.o);
        if let Some(w) = self.warp {
            p = [p[0] * self.out[0], p[1] * self.out[1]];
            w.distort_backtransform(std::slice::from_mut(&mut p));
            p = [p[0] / self.input[0], p[1] / self.input[1]];
        }
        p
    }
    pub(crate) fn display(&self, mut p: [f32; 2]) -> [f32; 2] {
        if let Some(w) = self.warp {
            p = [p[0] * self.input[0], p[1] * self.input[1]];
            w.distort_transform(std::slice::from_mut(&mut p));
            p = [p[0] / self.out[0], p[1] / self.out[1]];
        }
        reflect(&mut p, self.o);
        if self.o & 4 != 0 {
            p.swap(0, 1);
        }
        p
    }
}
fn model(source: &RawSource, e: Edit) -> Data {
    let focal = source.metadata.focal_length * source.metadata.exif_crop_factor;
    let known = focal.is_finite() && focal > 0.;
    Data {
        rotation: e.angle,
        lens_shift_v: e.vertical * 0.0046,
        lens_shift_h: e.horizontal * 0.0046,
        shear: e.shear * 0.002,
        focal_length: if known { focal } else { 28. },
        orthocorrection: if known { 100. } else { 0. },
        aspect: 1.,
        crop: [0., 1., 0., 1.],
    }
}
fn guided(guides: &[Guide], [w, h]: [f32; 2]) -> Vec<Line> {
    guides
        .iter()
        .filter_map(|g| {
            let [a, b] = g.points.map(|[x, y]| [x * w, y * h]);
            Line::guide(a, b, g.vertical)
        })
        .collect()
}
fn automatic(image: &lx_core::ImageF32, o: i32) -> Vec<Line> {
    let (iw, ih) = (image.w as usize, image.h as usize);
    let (w, h) = if o & 4 != 0 { (ih, iw) } else { (iw, ih) };
    if w < 3 || h < 3 {
        return vec![];
    }
    let mut gray = vec![0.; w * h];
    // A robust white point lifts dark previews without amplifying flat noise.
    let mut hist = [0usize; 1024];
    for p in image.data.chunks_exact(4).step_by(8) {
        hist[((p[0].max(p[1]).max(p[2]) * 1024.) as usize).min(1023)] += 1;
    }
    let mut count = 0;
    let mut white = 1.;
    for i in (0..1024).rev() {
        count += hist[i];
        if count > w * h / 800 {
            white = (i + 1) as f32 / 1024.;
            break;
        }
    }
    let gain = (1. / white).clamp(1., 64.);
    lx_par::par_bands_mut(&mut gray, w, 4, |row, band| {
        for (j, dst) in band.iter_mut().enumerate() {
            let mut x = j % w;
            let mut y = row + j / w;
            if o & 2 != 0 {
                x = w - 1 - x;
            }
            if o & 1 != 0 {
                y = h - 1 - y;
            }
            if o & 4 != 0 {
                std::mem::swap(&mut x, &mut y);
            }
            let p = &image.data[(x + y * iw) * 4..];
            let channel = |v: f32| (v * gain).clamp(0., 1.).powf(0.45);
            *dst =
                (0.3 * channel(p[0]) + (0.59 * channel(p[1]) + 0.11 * channel(p[2]))) as f64 * 256.;
        }
    });
    let mut lines = structure(&gray, w, h);
    // Unselected lines stay: outlier selection drops a direction with only
    // one or two lines, which is exactly what a clean horizon gives.
    lines.retain(|l| l.relevant && l.length >= 0.04 * w.min(h) as f32);
    lines
}
fn supported(lines: &[Line], vertical: bool, span: f32) -> bool {
    let mut n = 0;
    let mut len = 0.;
    let mut longest = 0f32;
    let mut lo = f32::MAX;
    let mut hi = f32::MIN;
    for l in lines.iter().filter(|l| l.selected && l.vertical == vertical) {
        let i = usize::from(!vertical);
        let mid = (l.start[i] + l.end[i]) * 0.5;
        lo = lo.min(mid);
        hi = hi.max(mid);
        len += l.length;
        longest = longest.max(l.length);
        n += 1;
    }
    n >= 3 && len > span * 0.55 && hi - lo > span * 0.08 && longest >= span * 0.10
}
/// Share of a direction's line length that ends up straight. Natural contours
/// can vote for a vanishing point without forming a coherent axis.
fn straight(lines: &[Line], vertical: bool, result: Data, w: f32, h: f32) -> f32 {
    let warp = result.warp(w as i32, h as i32);
    let mut aligned = 0.;
    let mut total = 0.;
    for l in lines.iter().filter(|l| l.selected && l.vertical == vertical) {
        let mut p = [l.start, l.end];
        if let Some(warp) = warp {
            warp.distort_transform(&mut p);
        }
        let dx = (p[0][0] - p[1][0]).abs();
        let dy = (p[0][1] - p[1][1]).abs();
        let angle = if vertical { dx.atan2(dy) } else { dy.atan2(dx) };
        if angle.to_degrees() <= 1.5 {
            aligned += l.length;
        }
        total += l.length;
    }
    if total > 0. { aligned / total } else { 0. }
}
/// Measured on 41 labelled photos: buildings and interiors reach 0.75 to 1,
/// trees, still lifes and machines stay at or below 0.67.
const STRAIGHT: f32 = 0.72;

/// One long straight line across the frame, usually found in several pieces.
/// Returned twice because the solver wants two lines for a direction. Many
/// short pieces in a row are chance (grass, twigs), so one must be long.
fn horizon(lines: &[Line], vertical: bool, span: f32) -> Option<[Line; 2]> {
    let axis = usize::from(vertical);
    let mut best: Option<(f32, Line)> = None;
    for seed in lines.iter().filter(|l| l.vertical == vertical && l.length >= span * 0.2) {
        let d = [
            (seed.end[0] - seed.start[0]) / seed.length,
            (seed.end[1] - seed.start[1]) / seed.length,
        ];
        let off = |p: [f32; 2]| {
            ((p[0] - seed.start[0]) * d[1] - (p[1] - seed.start[1]) * d[0]).abs()
        };
        // Length-weighted straight line through every piece on the seed.
        let (mut len, mut s, mut t, mut ss, mut st) = (0f64, 0f64, 0f64, 0f64, 0f64);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for l in lines.iter().filter(|l| {
            l.vertical == vertical && off(l.start).max(off(l.end)) <= span * 0.004
        }) {
            len += l.length as f64;
            for p in [l.start, l.end] {
                let (u, v, m) = (p[axis] as f64, p[1 - axis] as f64, l.length as f64 * 0.5);
                s += m * u;
                t += m * v;
                ss += m * u * u;
                st += m * u * v;
                lo = lo.min(p[axis]);
                hi = hi.max(p[axis]);
            }
        }
        if len < span as f64 * 0.45 || best.as_ref().is_some_and(|b| len as f32 <= b.0) {
            continue;
        }
        let slope = (st - s * t / len) / (ss - s * s / len);
        let at = |u: f32| {
            let v = (t / len + slope * (u as f64 - s / len)) as f32;
            if vertical { [v, u] } else { [u, v] }
        };
        if let Some(line) = Line::guide(at(lo), at(hi), vertical) {
            best = Some((len as f32, line));
        }
    }
    best.map(|(_, line)| [line; 2])
}

// Only relevant segments survive the analysis. The baseline is fixed for
// this document and lens settings are the only edit used by the preview.
pub(super) struct Structure {
    lens: lx_semantic::LensOptions,
    profile: Option<[u8; 32]>,
    size: (f32, f32),
    lines: Vec<Line>,
}
impl Document {
    pub(super) fn perspective(&mut self, req: &LightAutoReq, action: Action) -> Option<Edit> {
        let e = req.state.geometry();
        if let Action::Guides(_, four) = action {
            let [w, h] = dimensions(&self.source);
            let lines = guided(req.state.perspective_guides(), [w, h]);
            let v = lines.iter().filter(|l| l.vertical).count();
            let fit = match (v, lines.len() - v) {
                (2.., 2..) => Fit::Both,
                (2.., 0) if !four => Fit::Verticals,
                (0, 2..) if !four => Fit::Horizontals,
                _ => return Some(e),
            };
            if !req.is_current() {
                return None;
            }
            return self.solved(e, [w, h], &lines, fit).map(|s| s.1);
        }

        self.analyse_lines(&req.state, || !req.is_current())?;
        let saved = self.structure.as_ref()?;
        let (w, h) = saved.size;
        let lines = &saved.lines;
        // The lines are in sensor coordinates. On a photo standing on its side
        // the uprights are the sensor's horizontals.
        let upright = orientation(&self.source, e) & 4 == 0;
        let span = |vertical: bool| if vertical { h } else { w };
        let uprights = supported(lines, upright, span(upright));
        let levels = supported(lines, !upright, span(!upright));
        let (up_fit, roll_fit) = if upright {
            (Fit::Verticals, Fit::Level)
        } else {
            (Fit::Horizontals, Fit::Upright)
        };
        let good = |vertical: bool, data: Data| straight(lines, vertical, data, w, h) >= STRAIGHT;

        // Most complete correction first. Buildings seen from an angle have
        // several level directions, so the uprights often stand alone.
        if matches!(action, Action::Auto)
            && uprights
            && levels
            && let Some((data, next)) = self.solved(e, [w, h], lines, Fit::Both)
            && good(true, data)
            && good(false, data)
            && self.restrained(next)
        {
            return Some(next);
        }
        if uprights
            && let Some((data, next)) = self.solved(e, [w, h], lines, up_fit)
            && good(upright, data)
        {
            // The roll solved together with the convergence is the camera's
            // real one. Angle alone would be pulled by off-centre uprights.
            let next = if matches!(action, Action::Level) {
                Edit {
                    angle: next.angle,
                    ..e
                }
            } else {
                next
            };
            if self.restrained(next) {
                return Some(next);
            }
        }
        if levels
            && let Some((data, next)) = self.solved(e, [w, h], lines, roll_fit)
            && good(!upright, data)
            && self.restrained(next)
        {
            return Some(next);
        }
        let line = horizon(lines, !upright, span(!upright))?;
        let (_, next) = self.solved(e, [w, h], &line, roll_fit)?;
        (next.angle.abs() <= 6. && self.restrained(next)).then_some(next)
    }

    /// Find the photo's straight lines once per lens setting. The Crop panel
    /// runs this ahead while the app is idle, so a button only has to solve.
    pub(super) fn analyse_lines(
        &mut self,
        state: &lx_semantic::SemanticState,
        stale: impl Fn() -> bool,
    ) -> Option<()> {
        if !self
            .structure
            .as_ref()
            .is_some_and(|s| s.lens == state.lens_options && s.profile == state.lens_profile)
        {
            let img = self.structure_preview(state).ok()?;
            if stale() {
                return None;
            }
            let o = orientation(&self.source, Edit::default());
            let size = if o & 4 != 0 {
                (img.h as f32, img.w as f32)
            } else {
                (img.w as f32, img.h as f32)
            };
            let lines = automatic(&img, o);
            if stale() {
                return None;
            }
            self.structure = Some(Structure {
                lens: state.lens_options,
                profile: state.lens_profile,
                size,
                lines,
            });
        }
        Some(())
    }

    fn solved(&self, e: Edit, [w, h]: [f32; 2], lines: &[Line], fit: Fit) -> Option<(Data, Edit)> {
        let result = model(&self.source, e).fit(w as i32, h as i32, lines, fit)?;
        if result.rotation.abs() > 45.
            || result.lens_shift_v.abs() > 0.46
            || result.lens_shift_h.abs() > 0.46
        {
            return None;
        }
        let mut next = e;
        next.angle = result.rotation;
        if matches!(fit, Fit::Both | Fit::Verticals) {
            next.vertical = result.lens_shift_v / 0.0046;
        }
        if matches!(fit, Fit::Both | Fit::Horizontals) {
            next.horizontal = result.lens_shift_h / 0.0046;
        }
        Some((result, next))
    }

    /// Limits for the automatic buttons: moderate values, and most of the
    /// photo stays.
    fn restrained(&self, next: Edit) -> bool {
        if next.angle.abs() > 12. || next.vertical.abs() > 45. || next.horizontal.abs() > 45. {
            return false;
        }
        let Some(warp) = line_warp(&self.source, next) else {
            return true;
        };
        let Some([l, r, t, b]) = warp.automatic_crop(None) else {
            return false;
        };
        // Check source coverage too. A large output rectangle can contain
        // very little of the photograph near a vanishing point.
        let out = warp.output();
        let mut corners = [[l, t], [r, t], [r, b], [l, b]]
            .map(|[x, y]| [x * out.width as f32, y * out.height as f32]);
        warp.distort_backtransform(&mut corners);
        let [iw, ih] = dimensions(&self.source);
        let retained = (0..4)
            .map(|i| {
                let [x, y] = corners[i];
                let [u, v] = corners[(i + 1) % 4];
                x * v - y * u
            })
            .sum::<f32>()
            .abs()
            / (2. * iw * ih);
        retained.is_finite() && retained >= 0.60 && (r - l) * (b - t) >= 0.60
    }
}
