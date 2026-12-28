//! Tone Curve editor. Only the semantic edit travels through history.
use super::{Controller, same_edit};
use crate::{
    CurveAnchor, CurveState, MainWindow,
    worker::{CurveInput, LightAutoReq, Req, profiles::Chosen},
};
use lx_grade::curve::{self, Channel, Curves, Handling, MIN_GAP, Parametric, Points};
use lx_semantic::SemanticState;
use slint::{ComponentHandle, Image, ModelRc, VecModel};
use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

const REGIONS: [&str; 4] = ["Shadows", "Darks", "Lights", "Highlights"];
const HANDLING: [Handling; 3] = [
    Handling::Natural,
    Handling::PerChannel,
    Handling::LuminanceOnly,
];
#[derive(Default)]
pub(super) struct Panel {
    current: Arc<AtomicU64>,
    key: Option<(u64, Chosen, SemanticState)>,
    input: Option<Box<CurveInput>>,
    shown: Option<(Curves, i32)>,
    drag: Option<Drag>,
    slider_start: Option<Curves>,
}

#[derive(Clone, Copy)]
enum Target {
    Region(usize),
    Point(Channel, usize),
    Split(usize),
}
#[derive(Clone, Copy)]
struct Drag {
    start: Curves,
    target: Target,
    last: [f32; 2],
    value: [f32; 2],
}

fn model<T: 'static + Clone>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}
fn amount(p: &mut Parametric, i: usize) -> &mut f32 {
    match i {
        0 => &mut p.shadows,
        1 => &mut p.darks,
        2 => &mut p.lights,
        _ => &mut p.highlights,
    }
}
fn channel(view: i32) -> Option<Channel> {
    Channel::ALL.get(view as usize).copied()
}
fn move_anchor(points: &mut Points, i: usize, mut q: [f32; 2]) {
    let v = points.as_slice();
    let lo = if i == 0 { 0. } else { v[i - 1][0] + MIN_GAP };
    let hi = v.get(i + 1).map_or(1., |p| p[0] - MIN_GAP);
    q[0] = q[0].max(lo).min(hi);
    q[1] = q[1].clamp(0., 1.);
    points.move_point(i, q);
}
fn remove(points: &mut Points, i: usize) {
    if i > 0 && i + 1 < points.as_slice().len() {
        points.remove(i);
    }
}
fn sample(input: &CurveInput, x: f32, y: f32) -> [f32; 3] {
    let im = &input.image;
    let col = ((x * im.w as f32) as u32).min(im.w - 1);
    let row = ((y * im.h as f32) as u32).min(im.h - 1);
    let i = ((row * im.w + col) * im.channels) as usize;
    im.data[i..i + 3].try_into().unwrap()
}
fn tone(rgb: [f32; 3], view: i32) -> f32 {
    match view {
        1..=3 => curve::encode(rgb[view as usize - 1]),
        4 | 5 => (lx_chroma::colour::linear_rec2020_to_oklab(rgb)[0]).clamp(0., 1.),
        _ => curve::encode(crate::photo::luma(&rgb)),
    }
}
impl Controller {
    pub(super) fn clear_curve_input(&self) {
        let mut panel = self.curve.borrow_mut();
        panel.key = None;
        panel.input = None;
        panel.drag = None;
        panel.slider_start = None;
        panel.current.fetch_add(1, Ordering::Relaxed);
        if let Some(ui) = self.ui.upgrade() {
            let g = ui.global::<CurveState>();
            g.set_marker(-1.);
            g.set_histogram(0);
        }
    }
    pub(super) fn request_curve_input(&self, state: &SemanticState) {
        let Some(ui) = self.ui.upgrade() else { return };
        // A closed card shows nothing, so it costs nothing.
        if !self.is_loaded() || !ui.get_curve_open() {
            if self.curve.borrow().key.is_some() {
                self.clear_curve_input();
            }
            return;
        }
        let photo = self.edit_key.get();
        let mut input = state.clone().with_sharpening_preview(None);
        input.set_tone_curve(Default::default());
        input.set_live_grade(Default::default());
        let profiles = Chosen::new(&input);
        let mut p = self.curve.borrow_mut();
        if p.key
            .as_ref()
            .is_some_and(|(id, k, s)| *id == photo && profiles == *k && same_edit(&input, s))
        {
            return;
        }
        let rev = p.current.fetch_add(1, Ordering::Relaxed) + 1;
        p.input = None;
        let g = ui.global::<CurveState>();
        g.set_marker(-1.);
        g.set_histogram(0);
        p.key = Some((photo, profiles, input.clone()));
        let _ = self.worker.tx.send(Req::CurveInput(Box::new(LightAutoReq {
            rev,
            photo,
            current: p.current.clone(),
            state: input,
        })));
    }
    pub(super) fn receive_curve(
        &self,
        rev: u64,
        photo: u64,
        result: Result<Box<CurveInput>, String>,
    ) {
        if photo != self.edit_key.get()
            || rev != self.curve.borrow().current.load(Ordering::Relaxed)
        {
            return;
        }
        self.request_curve_input(&self.state());
        if rev != self.curve.borrow().current.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(input) = result {
            self.curve.borrow_mut().input = Some(input);
            if let Some(ui) = self.ui.upgrade() {
                ui.global::<CurveState>().set_histogram(rev as i32);
                self.curve_marker(&ui);
            }
        }
    }
    pub(super) fn curve_marker(&self, ui: &MainWindow) {
        let g = ui.global::<CurveState>();
        let p = self.curve.borrow();
        let inner = self.inner.borrow();
        let (Some(input), Some((x, y))) = (&p.input, inner.photo.curve_position) else {
            g.set_marker(-1.);
            return;
        };
        let rgb = sample(input, x, y);
        let t = tone(rgb, g.get_view());
        let c = inner.state.tone_curve();
        g.set_marker(t);
        g.set_output(
            channel(g.get_view())
                .map_or_else(|| c.parametric.at(t), |ch| c.channel(ch).evaluate(t)),
        );
        if g.get_view() == 0 {
            g.set_rgb(model(rgb.map(curve::encode).to_vec()));
        }
    }

    pub(super) fn show_curve(&self, ui: &MainWindow, c: Curves) {
        let g = ui.global::<CurveState>();
        let view = g.get_view();
        if self.curve.borrow().shown == Some((c, view)) {
            return;
        }
        self.curve.borrow_mut().shown = Some((c, view));
        let mut changes = vec![];
        let mut dots = vec![!c.parametric.is_identity()];
        for (name, v) in REGIONS.into_iter().zip(c.parametric.amounts()) {
            if v != 0. {
                changes.push(format!("{name} {v:+.0}"));
            }
        }
        if c.parametric.splits != Parametric::DEFAULT_SPLITS {
            changes.push("Splits".to_string());
        }
        let default = Curves::default();
        for ch in Channel::ALL {
            let pts = c.channel(ch);
            let mut single = default;
            *single.channel_mut(ch) = *pts;
            dots.push(!single.is_identity());
            if pts != default.channel(ch) {
                changes.push(format!("{} {} points", ch.name(), pts.as_slice().len()));
            }
        }
        if c.handling != Handling::Natural {
            changes.push(
                if c.handling == Handling::PerChannel {
                    "Per channel"
                } else {
                    "Luminance only"
                }
                .to_string(),
            );
        }
        g.set_count(changes.len() as i32);
        g.set_summary(if changes.is_empty() {
            "Linear".into()
        } else {
            changes.join(" · ").into()
        });
        g.set_dots(model(dots));
        g.set_handling(c.handling as i32);
        g.set_amounts(model(c.parametric.amounts().to_vec()));
        g.set_splits(model(c.parametric.splits.to_vec()));
        if let Some(ch) = channel(view) {
            let v = c.channel(ch).as_slice();
            g.set_selected(g.get_selected().clamp(0, v.len() as i32 - 1));
            g.set_points(model(
                v.iter()
                    .enumerate()
                    .map(|(i, &[x, y])| CurveAnchor {
                        x,
                        y,
                        label: format!(
                            "{} point {}, In {:.0}, Out {:.0}",
                            ch.name(),
                            i + 1,
                            x * 255.,
                            y * 255.
                        )
                        .into(),
                    })
                    .collect(),
            ));
        }
        g.set_revision(g.get_revision().wrapping_add(1));
        self.curve_marker(ui);
    }

    fn curve_value(&self) -> Curves {
        *self.inner.borrow().state.tone_curve()
    }
    fn curve_live(&self, c: Curves) {
        if c == self.curve_value() || !self.is_loaded() {
            return;
        }
        let now = Instant::now();
        self.inner.borrow_mut().state.set_tone_curve(c);
        self.sync_slider(now);
        if let Some(ui) = self.ui.upgrade() {
            self.show_curve(&ui, c);
        }
    }
    fn curve_commit(&self, c: Curves) {
        self.edit(|state| state.set_tone_curve(c));
    }
    fn curve_adjust(&self, i: i32, v: f32, commit: bool) {
        let mut c = self.curve_value();
        if !commit {
            self.curve.borrow_mut().slider_start.get_or_insert(c);
        }
        if i < 4 {
            *amount(&mut c.parametric, i as usize) = v.round().clamp(-100., 100.);
        } else {
            c.parametric.set_split(i as usize - 4, v);
        }
        if commit {
            self.curve.borrow_mut().slider_start = None;
            self.curve_commit(c);
        } else {
            self.curve_live(c);
        }
    }

    pub(super) fn wire_curve(self: &Rc<Self>, ui: &MainWindow) {
        let g = ui.global::<CurveState>();
        let c = self.clone();
        g.on_plot(move |_, size, scale, region, _| {
            let p = c.curve.borrow();
            let Some((curves, view)) = p.shown else {
                return Image::default();
            };
            plot(curves, view, size, scale, region, p.input.as_deref())
        });
        let c = self.clone();
        g.on_switch_view(move |view| {
            if let Some(ui) = c.ui.upgrade() {
                let g = ui.global::<CurveState>();
                g.set_view(view);
                g.set_selected(0);
                g.set_region(-1);
                c.show_curve(&ui, c.curve_value());
            }
        });
        let c = self.clone();
        g.on_action(move |i| {
            if let Some(ui) = c.ui.upgrade() {
                let mut edit = c.curve_value();
                match i {
                    0..=2 => edit.handling = HANDLING[i as usize],
                    3 => {
                        if let Some(ch) = channel(ui.global::<CurveState>().get_view()) {
                            *edit.channel_mut(ch) = *Curves::default().channel(ch);
                        } else {
                            edit.parametric = Parametric::default();
                        }
                    }
                    4 => edit = Curves::default(),
                    5 => edit.parametric.splits = Parametric::DEFAULT_SPLITS,
                    _ => return,
                }
                c.curve_commit(edit);
            }
        });
        let c = self.clone();
        g.on_adjust(move |i, v, end| c.curve_adjust(i, v, end));
        let c = self.clone();
        g.on_typed(move |i, s| {
            let Some(v) = s.trim().parse::<f32>().ok().filter(|v| v.is_finite()) else {
                return;
            };
            if i < 4 {
                c.curve_adjust(i, v, true);
            } else {
                c.curve_key(i - 4, 0, Some(v.round() / 255.));
            }
        });
        let c = self.clone();
        g.on_key(move |key, delta, shift| {
            c.curve_key(key, delta * if shift { 10 } else { 1 }, None)
        });
        let c = self.clone();
        g.on_pointer(move |kind, x, y, alt| c.curve_pointer(kind, x, y, alt));
    }
    fn curve_key(&self, key: i32, delta: i32, typed: Option<f32>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<CurveState>();
        let Some(ch) = channel(g.get_view()) else {
            return;
        };
        let mut c = self.curve_value();
        let points = c.channel_mut(ch);
        let v = points.as_slice();
        let i = g.get_selected() as usize;
        match key {
            2 => {
                g.set_selected(delta.clamp(0, v.len() as i32 - 1));
                return;
            }
            3 => remove(points, i),
            4 => {
                let j = i.min(v.len() - 2);
                let x = (v[j][0] + v[j + 1][0]) * 0.5;
                if let Some(n) = points.add([x, points.evaluate(x)]) {
                    g.set_selected(n as i32);
                }
            }
            _ => {
                let mut q = v[i];
                let a = key as usize;
                q[a] = typed.unwrap_or(q[a] + delta as f32 / 255.);
                move_anchor(points, i, q);
            }
        }
        if c != self.curve_value() {
            self.curve_commit(c);
        }
    }

    fn curve_pointer(&self, kind: i32, x: f32, y: f32, alt: bool) {
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<CurveState>();
        let mut c = self.curve_value();
        let start = c;
        let view = g.get_view();
        match kind {
            0 | 7..=9 => {
                let (target, value) = if kind >= 7 {
                    (Target::Split(kind as usize - 7), [x, 0.])
                } else if let Some(ch) = channel(view) {
                    let pts = c.channel_mut(ch);
                    let q = [x.clamp(0., 1.), y.clamp(0., 1.)];
                    let Some(i) = curve::nearest_point(pts.as_slice(), x, y).or_else(|| pts.add(q))
                    else {
                        return;
                    };
                    g.set_selected(i as i32);
                    (Target::Point(ch, i), pts.as_slice()[i])
                } else {
                    let i = c.parametric.region(x);
                    g.set_region(i as i32);
                    (Target::Region(i), [0., c.parametric.amounts()[i]])
                };
                self.curve.borrow_mut().drag = Some(Drag {
                    start,
                    target,
                    last: [x, y],
                    value,
                });
                self.curve_live(c);
            }
            1 => {
                let Some(mut d) = self.curve.borrow().drag else {
                    return;
                };
                let k = if alt { 0.1 } else { 1. };
                let dx = (x - d.last[0]) * k;
                let dy = (y - d.last[1]) * k;
                d.last = [x, y];
                match d.target {
                    Target::Region(i) => {
                        d.value[1] = (d.value[1] + dy * 200.).clamp(-100., 100.);
                        *amount(&mut c.parametric, i) = d.value[1].round();
                    }
                    Target::Split(i) => c.parametric.set_split(i, x),
                    Target::Point(ch, i) => {
                        let pts = c.channel_mut(ch);
                        move_anchor(pts, i, [d.value[0] + dx, d.value[1] + dy]);
                        d.value = pts.as_slice()[i];
                    }
                }
                self.curve.borrow_mut().drag = Some(d);
                self.curve_live(c);
            }
            2 => {
                let drag = self.curve.borrow_mut().drag.take();
                if drag.is_some_and(|d| d.start != c) {
                    self.commit_current();
                }
                g.set_region(if view < 0 && (0.0..=1.).contains(&y) {
                    c.parametric.region(x) as i32
                } else {
                    -1
                });
            }
            3 => {
                if view < 0 {
                    g.set_region(c.parametric.region(x) as i32);
                }
            }
            4 => {
                if let Some(ch) = channel(view) {
                    let pts = c.channel_mut(ch);
                    if let Some(i) = curve::nearest_point(pts.as_slice(), x, y) {
                        remove(pts, i);
                        if c != start {
                            self.curve_commit(c);
                        }
                    }
                }
            }
            5 => {
                let mut p = self.curve.borrow_mut();
                let old = p.drag.take().map(|d| d.start).or(p.slider_start.take());
                drop(p);
                if let Some(old) = old {
                    self.curve_live(old);
                    self.sync_render(true, Instant::now());
                }
                g.set_region(-1);
            }
            _ => {
                if self.curve.borrow().drag.is_none() {
                    g.set_region(-1);
                }
            }
        }
    }
}

// Sample at physical pixel centres. The stroke spans consecutive samples even
// when neighbouring anchors are only a few pixels apart.
fn plot(
    c: Curves,
    view: i32,
    size: i32,
    scale: f32,
    region: i32,
    input: Option<&CurveInput>,
) -> Image {
    let n = size.clamp(2, 4096) as usize;
    let last = (n - 1) as f32;
    let ch = channel(view);
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(n as u32, n as u32);
    let pixels = buf.make_mut_slice();
    let hist: [u32; 256] = std::array::from_fn(|i| {
        input.map_or(0, |s| match view {
            1..=3 => s.bins[view as usize - 1][i],
            4 | 5 => s.light[i],
            _ => s.bins.iter().map(|row| row[i]).sum(),
        })
    });
    let peak = hist[1..255].iter().copied().max().unwrap_or(1).max(1) as f32;
    let mut lower = c.parametric;
    let mut upper = lower;
    let shade = view < 0 && (0..4).contains(&region);
    if shade {
        *amount(&mut lower, region as usize) = -100.;
        *amount(&mut upper, region as usize) = 100.;
    }
    let ink = match view {
        1 => [255, 130, 130],
        2 => [124, 231, 161],
        3 => [130, 179, 255],
        _ => [239, 241, 246],
    };
    let mut prev = None;
    for col in 0..n {
        let x = col as f32 / last;
        let h = last
            * (hist[(x * 255.).round() as usize] as f32 / peak)
                .sqrt()
                .min(1.)
            * 0.92;
        let mut span = |top: f32, bottom: f32, color: [u8; 3], alpha: u8| {
            for row in top.max(0.) as usize..=(bottom as usize).min(n - 1) {
                let coverage = (bottom.min(row as f32 + 1.) - top.max(row as f32)).clamp(0., 1.);
                if coverage > 0. {
                    pixels[row * n + col] = slint::Rgba8Pixel::new(
                        color[0],
                        color[1],
                        color[2],
                        (alpha as f32 * coverage) as u8,
                    );
                }
            }
        };
        span(n as f32 - h, n as f32, [168, 181, 202], 65);
        if shade {
            let inside = c.parametric.region(x) == region as usize;
            span(
                last * (1. - upper.at(x)),
                last * (1. - lower.at(x)),
                [124, 191, 245],
                if inside { 105 } else { 57 },
            );
        }
        let ref_y = if view >= 4 {
            last * 0.5
        } else {
            last - col as f32
        };
        span(ref_y, ref_y + scale, [201, 213, 227], 110);
        let y =
            last * (1. - ch.map_or_else(|| c.parametric.at(x), |a| c.channel(a).evaluate(x))) + 0.5;
        let old = prev.unwrap_or(y);
        let r = scale * 0.9;
        span(y.min(old) - r, y.max(old) + r, ink, 255);
        prev = Some(y);
    }
    Image::from_rgba8(buf)
}

/// The input whose output is nearest to a displayed tone.
fn before_curve(c: &Curves, view: i32, shown: f32) -> f32 {
    let out = |x: f32| {
        let y = c.channel(Channel::Rgb).evaluate(c.parametric.at(x));
        channel(view).filter(|&ch| ch != Channel::Rgb).map_or(y, |ch| c.channel(ch).evaluate(y))
    };
    if (out(shown) - shown).abs() < 1e-5 {
        return shown;
    }
    (0..=1023)
        .map(|i| i as f32 / 1023.)
        .min_by(|a, b| (out(*a) - shown).abs().total_cmp(&(out(*b) - shown).abs()))
        .unwrap_or(shown)
}

pub(super) struct PhotoDrag {
    value: f32,
    target: Target,
    last_y: f32,
    edit: Curves,
}
impl Controller {
    pub(super) fn photo_curve(&self, x: f32, y: f32, press_y: f32) -> Option<PhotoDrag> {
        let ui = self.ui.upgrade()?;
        let g = ui.global::<CurveState>();
        let view = if ui.get_curve_open() {
            g.get_view()
        } else {
            -1
        };
        let view = if view > 3 { 0 } else { view };
        let mut edit = self.curve_value();
        let t = match &self.curve.borrow().input {
            Some(input) => tone(sample(input, x, y), view),
            // The card is closed, or its picture is not ready yet: read the
            // photo as shown and look the tone up through the curve.
            None => before_curve(&edit, view, tone(self.shown_rgb(x, y)?, view)),
        };
        let (target, value) = if let Some(ch) = channel(view) {
            let pts = edit.channel_mut(ch);
            let v = pts.as_slice();
            let i = v
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| (a[0] - t).abs().total_cmp(&(b[0] - t).abs()))?
                .0;
            let i = if (v[i][0] - t).abs() <= curve::HIT {
                i
            } else {
                pts.add([t, pts.evaluate(t)])?
            };
            (Target::Point(ch, i), pts.as_slice()[i][1])
        } else {
            let i = edit.parametric.region(t);
            (Target::Region(i), edit.parametric.amounts()[i])
        };
        Some(PhotoDrag {
            target,
            value,
            last_y: press_y,
            edit,
        })
    }
    pub(super) fn apply_photo_curve(&self, edit: Curves, selected: Option<(Channel, usize)>) {
        if let Some((ch, i)) = selected
            && let Some(ui) = self.ui.upgrade()
        {
            let g = ui.global::<CurveState>();
            g.set_view(ch as i32);
            g.set_selected(i as i32);
        }
        self.curve_live(edit);
    }
}
impl PhotoDrag {
    pub(super) fn step(&mut self, y: f32, fine: f32) -> (Curves, Option<(Channel, usize)>, String) {
        let delta = (self.last_y - y) * fine;
        self.last_y = y;
        match self.target {
            Target::Region(i) => {
                self.value = (self.value + delta * 0.5).clamp(-100., 100.);
                *amount(&mut self.edit.parametric, i) = self.value.round();
                (
                    self.edit,
                    None,
                    format!("{} {:+.0}", REGIONS[i], self.value),
                )
            }
            Target::Point(ch, i) => {
                self.value = (self.value + delta / 255.).clamp(0., 1.);
                let pts = self.edit.channel_mut(ch);
                let x = pts.as_slice()[i][0];
                pts.move_point(i, [x, self.value]);
                (
                    self.edit,
                    Some((ch, i)),
                    format!(
                        "{} point {:.0} → {:.0}",
                        ch.name(),
                        x * 255.,
                        self.value * 255.
                    ),
                )
            }
            Target::Split(_) => unreachable!(),
        }
    }
}

#[test]
fn tone_curve_marker_reads_input() {
    let rgb = [0.04, 0.25, 0.81];
    let image =
        lx_core::ImageF32::new(2, 1, 4, vec![0., 0., 0., 1., rgb[0], rgb[1], rgb[2], 1.]).unwrap();
    let input = CurveInput::new(Arc::new(image));
    assert_eq!(sample(&input, 0.75, 0.5), rgb);
    assert_eq!(tone(rgb, -1), curve::encode(crate::photo::luma(&rgb)));
    for i in 1..=3 {
        let x = tone(rgb, i);
        assert_eq!(x, curve::encode(rgb[i as usize - 1]));
        assert_eq!(input.bins[i as usize - 1][(x * 255.).round() as usize], 1);
    }
    for view in [4, 5] {
        assert_eq!(
            tone(rgb, view),
            lx_chroma::colour::linear_rec2020_to_oklab(rgb)[0]
        );
        assert_eq!(input.light[(tone(rgb, view) * 255.).round() as usize], 1);
    }
    let mut c = Curves::default();
    assert_eq!(before_curve(&c, -1, 0.3), 0.3);
    c.parametric.darks = 70.;
    c.channel_mut(Channel::Rgb).add([0.5, 0.6]).unwrap();
    for x in [0.2, 0.4, 0.7] {
        let y = c.channel(Channel::Rgb).evaluate(c.parametric.at(x));
        assert!((before_curve(&c, -1, y) - x).abs() < 2e-3);
    }
}
