//! Display tone curve. Adapted from GreyCard greycard-edit/src/curve.rs,
//! GPL-3.0-or-later. See docs/THIRD_PARTY.md.
use serde::{Deserialize, Serialize};
/// A point on a curve, x and y in 0 to 1: of the encoded value for
/// the point curves; for a color curve, x the Oklab lightness and y
/// the shift about a neutral middle.
pub type Point = [f32; 2];
/// How far a color curve at its top or bottom moves Oklab's a or b:
/// half this either way of the middle. Full deflection is a strong
/// cast, about the chroma of a saturated display primary.
pub const COLOR_RANGE: f32 = 0.4;
/// Which curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Rgb,
    Red,
    Green,
    Blue,
    /// Oklab's a against lightness: up is red, down is green.
    RedGreen,
    /// Oklab's b against lightness: up is yellow, down is blue.
    BlueYellow,
}

impl Channel {
    pub const ALL: [Channel; 6] = [
        Channel::Rgb,
        Channel::Red,
        Channel::Green,
        Channel::Blue,
        Channel::RedGreen,
        Channel::BlueYellow,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Channel::Rgb => "RGB",
            Channel::Red => "Red",
            Channel::Green => "Green",
            Channel::Blue => "Blue",
            Channel::RedGreen => "R/G",
            Channel::BlueYellow => "B/Y",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }

    /// A color curve, against lightness, rather than a point curve.
    pub fn is_color(self) -> bool {
        matches!(self, Channel::RedGreen | Channel::BlueYellow)
    }

    /// The curve that does nothing on this channel.
    pub fn identity(self) -> Vec<Point> {
        if self.is_color() { flat() } else { identity() }
    }
}

/// How close, in curve units, a press has to come to a point or a
/// split to take hold of it: an editor a couple of hundred pixels
/// square, so a twentieth of it is a comfortable target.
pub const HIT: f32 = 0.05;

/// How close two points' x may come. Nearer than this and the curve
/// between them is a cliff, and neither can be pressed apart from the
/// other.
pub const MIN_GAP: f32 = 0.01;

/// The point of `points` within reach of (x, y), the nearest first
/// where two are in reach.
pub fn nearest_point(points: &[Point], x: f32, y: f32) -> Option<usize> {
    points
        .iter()
        .enumerate()
        .map(|(i, p)| (i, ((p[0] - x).powi(2) + (p[1] - y).powi(2)).sqrt()))
        .filter(|(_, d)| *d < HIT)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// How close a split point may come to its neighbor, or to an end of
/// the axis.
pub const SPLIT_GAP: f32 = 0.05;

/// How far a region's node moves at full amount, as a fraction of the
/// region's width. Under a third, so the curve's slope never falls
/// under a tenth: between two nodes the offset changes by at most
/// `REACH` times the two widths, over half their sum, and the
/// smoothstep's slope peaks at one and a half times the secant's.
pub const REACH: f32 = 0.3;

/// The parametric curve: a smooth curve on the master channel from
/// four region amounts and three split points, Lightroom's model.
/// Each region's node sits at its middle and is lifted or lowered by
/// its amount times `REACH` times the region's width; the curve is
/// the diagonal plus that offset, blended with a smoothstep between
/// neighboring nodes and falling to nothing at the ends. A node's
/// amount reaches its neighbors' middles and no further, and the
/// blend is a mix of the two, so a lift never dips on its way out.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Parametric {
    /// The four amounts, -100 to 100: above the highlight split, between
    /// the midtone and highlight splits, between the shadow and
    /// midtone splits, below the shadow split.
    pub highlights: f32,
    pub lights: f32,
    pub darks: f32,
    pub shadows: f32,
    /// The shadow, midtone and highlight splits, fractions of the
    /// encoded axis, in order with `SPLIT_GAP` between them.
    pub splits: [f32; 3],
}

impl Default for Parametric {
    fn default() -> Self {
        Self {
            highlights: 0.0,
            lights: 0.0,
            darks: 0.0,
            shadows: 0.0,
            splits: Self::DEFAULT_SPLITS,
        }
    }
}

impl Parametric {
    pub const DEFAULT_SPLITS: [f32; 3] = [0.25, 0.5, 0.75];

    /// The amounts in the nodes' order, from the shadows up.
    pub fn amounts(&self) -> [f32; 4] {
        [self.shadows, self.darks, self.lights, self.highlights]
    }

    pub fn is_identity(&self) -> bool {
        self.amounts().iter().all(|a| a.abs() < 1e-6)
    }

    /// The split within reach of `x`, the nearest first where two
    /// are in reach, indexed as [`Parametric::ordered_splits`] has
    /// them and so as [`Parametric::set_split`] wants them.
    pub fn nearest_split(&self, x: f32) -> Option<usize> {
        self.ordered_splits()
            .iter()
            .enumerate()
            .map(|(i, s)| (i, (s - x).abs()))
            .filter(|(_, d)| *d < HIT)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// The splits in order with the gap kept, whatever the sidecar
    /// says: each clamped between its neighbors and the ends.
    pub fn ordered_splits(&self) -> [f32; 3] {
        let mut s = self.splits.map(|v| if v.is_finite() { v } else { 0.5 });
        s[0] = between(s[0], SPLIT_GAP, 1.0 - 3.0 * SPLIT_GAP);
        s[1] = between(s[1], s[0] + SPLIT_GAP, 1.0 - 2.0 * SPLIT_GAP);
        s[2] = between(s[2], s[1] + SPLIT_GAP, 1.0 - SPLIT_GAP);
        s
    }

    /// Move one split, kept between its neighbors and the ends.
    pub fn set_split(&mut self, index: usize, x: f32) {
        let s = self.ordered_splits();
        let lo = if index == 0 { 0.0 } else { s[index - 1] } + SPLIT_GAP;
        let hi = if index == 2 { 1.0 } else { s[index + 1] } - SPLIT_GAP;
        self.splits = s;
        self.splits[index] = between(x, lo, hi);
    }

    /// The six nodes the curve goes through: the ends, and one at the
    /// middle of each region, moved by its amount.
    pub fn nodes(&self) -> [Point; 6] {
        let s = self.ordered_splits();
        let edges = [0.0, s[0], s[1], s[2], 1.0];
        let amounts = self.amounts();
        let mut nodes = [[0.0f32; 2]; 6];
        nodes[5] = [1.0, 1.0];
        for i in 0..4 {
            let (lo, hi) = (edges[i], edges[i + 1]);
            let mid = (lo + hi) / 2.0;
            let amount = if amounts[i].is_finite() {
                amounts[i].clamp(-100.0, 100.0) * 0.01
            } else {
                0.0
            };
            nodes[i + 1] = [mid, mid + amount * REACH * (hi - lo)];
        }
        nodes
    }

    /// The curve's value at `x`.
    pub fn at(&self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        if self.is_identity() {
            return x;
        }
        let nodes = self.nodes();
        let k = (1..nodes.len())
            .find(|&k| x < nodes[k][0])
            .unwrap_or(nodes.len())
            - 1;
        if k + 1 >= nodes.len() {
            return 1.0;
        }
        let (a, b) = (nodes[k], nodes[k + 1]);
        let t = (x - a[0]) / (b[0] - a[0]).max(1e-6);
        let s = t * t * (3.0 - 2.0 * t);
        let offset = (a[1] - a[0]) * (1.0 - s) + (b[1] - b[0]) * s;
        (x + offset).clamp(0.0, 1.0)
    }
}

/// `v` held between `lo` and `hi`; `hi` when rounding puts `lo` past
/// it, where `clamp` would panic.
fn between(v: f32, lo: f32, hi: f32) -> f32 {
    v.max(lo).min(hi)
}
/// The straight line: the point curve that does nothing.
pub fn identity() -> Vec<Point> {
    vec![[0.0, 0.0], [1.0, 1.0]]
}

/// The level line through the middle: the color curve that does
/// nothing.
pub fn flat() -> Vec<Point> {
    vec![[0.0, 0.5], [1.0, 0.5]]
}
/// The value of a curve through `points` at `x`, in 0 to 1.
pub fn evaluate(points: &[Point], x: f32) -> f32 {
    Spline::new(points).at(x)
}
/// A monotone cubic through points sorted by x: Fritsch and Carlson's
/// tangents, so the curve never overshoots between two points and a
/// rising set of points gives a rising curve. Flat beyond the ends:
/// an end slid in along its edge sets where black or white begins,
/// everything past it taking its Out.
struct Spline {
    xs: Vec<f32>,
    ys: Vec<f32>,
    tangents: Vec<f32>,
}

impl Spline {
    fn new(points: &[Point]) -> Self {
        let mut sorted: Vec<Point> = points.to_vec();
        sorted.sort_by(|a, b| a[0].total_cmp(&b[0]));
        sorted.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6);
        if sorted.len() < 2 {
            sorted = identity();
        }
        let n = sorted.len();
        let xs: Vec<f32> = sorted.iter().map(|p| p[0]).collect();
        let ys: Vec<f32> = sorted.iter().map(|p| p[1]).collect();
        let secants: Vec<f32> = (0..n - 1)
            .map(|k| (ys[k + 1] - ys[k]) / (xs[k + 1] - xs[k]).max(1e-6))
            .collect();
        let mut tangents = vec![0.0f32; n];
        tangents[0] = secants[0];
        tangents[n - 1] = secants[n - 2];
        for k in 1..n - 1 {
            tangents[k] = if secants[k - 1] * secants[k] <= 0.0 {
                0.0
            } else {
                (secants[k - 1] + secants[k]) / 2.0
            };
        }
        for k in 0..n - 1 {
            if secants[k] == 0.0 {
                tangents[k] = 0.0;
                tangents[k + 1] = 0.0;
                continue;
            }
            let a = tangents[k] / secants[k];
            let b = tangents[k + 1] / secants[k];
            let s = a * a + b * b;
            if s > 9.0 {
                let t = 3.0 / s.sqrt();
                tangents[k] = t * a * secants[k];
                tangents[k + 1] = t * b * secants[k];
            }
        }
        Self { xs, ys, tangents }
    }

    fn at(&self, x: f32) -> f32 {
        let n = self.xs.len();
        if x <= self.xs[0] {
            return self.ys[0].clamp(0.0, 1.0);
        }
        if x >= self.xs[n - 1] {
            return self.ys[n - 1].clamp(0.0, 1.0);
        }
        let k = self.xs.partition_point(|&v| v <= x) - 1;
        let h = self.xs[k + 1] - self.xs[k];
        let t = (x - self.xs[k]) / h;
        let (t2, t3) = (t * t, t * t * t);
        let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
        let h10 = t3 - 2.0 * t2 + t;
        let h01 = -2.0 * t3 + 3.0 * t2;
        let h11 = t3 - t2;
        let y = h00 * self.ys[k]
            + h10 * h * self.tangents[k]
            + h01 * self.ys[k + 1]
            + h11 * h * self.tangents[k + 1];
        y.clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Handling {
    #[default]
    Natural,
    PerChannel,
    LuminanceOnly,
}

/// Only live anchors appear in a saved edit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Point>", into = "Vec<Point>")]
pub struct Points {
    data: [Point; 16],
    len: u8,
}
impl From<Points> for Vec<Point> {
    fn from(p: Points) -> Self {
        p.as_slice().to_vec()
    }
}
impl TryFrom<Vec<Point>> for Points {
    type Error = &'static str;
    fn try_from(v: Vec<Point>) -> Result<Self, Self::Error> {
        if !(2..=16).contains(&v.len())
            || !v.iter().flatten().all(|x| (0.0..=1.0).contains(x))
            || v.windows(2).any(|w| w[1][0] - w[0][0] < MIN_GAP - 1e-6)
        {
            return Err("Invalid tone curve anchors");
        }
        let mut data = [[0.; 2]; 16];
        data[..v.len()].copy_from_slice(&v);
        Ok(Self {
            data,
            len: v.len() as u8,
        })
    }
}
impl Points {
    pub fn as_slice(&self) -> &[Point] {
        &self.data[..self.len as usize]
    }
    pub fn add(&mut self, p: Point) -> Option<usize> {
        if self.len == 16 {
            return None;
        }
        let mut v = self.as_slice().to_vec();
        let i = v.partition_point(|q| q[0] < p[0]);
        v.insert(i, p);
        *self = v.try_into().ok()?;
        Some(i)
    }
    pub fn move_point(&mut self, i: usize, p: Point) -> bool {
        let mut v = self.as_slice().to_vec();
        let Some(q) = v.get_mut(i) else { return false };
        *q = p;
        let Ok(new) = v.try_into() else { return false };
        *self = new;
        true
    }
    pub fn remove(&mut self, i: usize) -> bool {
        let mut v = self.as_slice().to_vec();
        if v.len() <= 2 || i >= v.len() {
            return false;
        }
        v.remove(i);
        *self = v.try_into().unwrap();
        true
    }
    pub fn evaluate(&self, x: f32) -> f32 {
        evaluate(self.as_slice(), x)
    }
    fn ends(a: f32, b: f32) -> Self {
        let mut data = [[0.; 2]; 16];
        data[0] = [0., a];
        data[1] = [1., b];
        Self { data, len: 2 }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curves {
    pub handling: Handling,
    pub parametric: Parametric,
    pub points: [Points; 6],
}
impl Default for Curves {
    fn default() -> Self {
        let diag = Points::ends(0., 1.);
        let level = Points::ends(0.5, 0.5);
        Self {
            handling: Handling::Natural,
            parametric: Default::default(),
            points: [diag, diag, diag, diag, level, level],
        }
    }
}
impl Parametric {
    /// Shadows, Darks, Lights, Highlights, in ascending order.
    pub fn region(&self, x: f32) -> usize {
        self.ordered_splits().partition_point(|s| x >= *s)
    }
}
impl Curves {
    pub fn channel(&self, c: Channel) -> &Points {
        &self.points[c as usize]
    }
    pub fn channel_mut(&mut self, c: Channel) -> &mut Points {
        &mut self.points[c as usize]
    }
    pub fn is_identity(&self) -> bool {
        self.flags() == 0
    }
    fn flags(&self) -> u32 {
        let mut flags = u32::from(!self.parametric.is_identity());
        for (i, p) in self.points.iter().enumerate() {
            let v = p.as_slice();
            let neutral = if i >= 4 {
                v.iter().all(|q| q[1] == 0.5)
            } else {
                v[0][0] == 0. && v.last().unwrap()[0] == 1. && v.iter().all(|q| q[0] == q[1])
            };
            if !neutral {
                flags |= 1 << i
            }
        }
        flags
    }
}
pub fn encode(linear: f32) -> f32 {
    linear.clamp(0., 1.).sqrt()
}
/// Input is display-linear Rec.2020 RGBA immediately before the curve.
pub fn histogram(input: &[f32]) -> [[u32; 256]; 3] {
    let mut bins = [[0; 256]; 3];
    for px in input.chunks_exact(4) {
        for c in 0..3 {
            bins[c][(encode(px[c]) * 255.).round() as usize] += 1
        }
    }
    bins
}

/// Shared by the camera profile and user curves, for scalar and vector pixels.
/// The caller supplies the mapped extrema and a safe denominator for grey.
#[macro_export]
macro_rules! natural_rgb {
    ($r:expr,$g:expr,$b:expr,$lo:expr,$y:expr,$z:expr,$den:expr) => {{
        let scale = ($z - $y) / $den;
        [
            $y + ($r - $lo) * scale,
            $y + ($g - $lo) * scale,
            $y + ($b - $lo) * scale,
        ]
    }};
}
const N: usize = 8192;
pub const MAX_WORDS: usize = 6 + 6 * (N + 1);
/// Six offsets (zero for identity), followed by active tables only.
/// Shared with grade.wgsl. Tone tables store encoded outputs.
pub struct Tables {
    pub data: Vec<f32>,
    pub handling: Handling,
}
impl Curves {
    pub fn bake(&self) -> Tables {
        let flags = self.flags();
        let mut data = Vec::with_capacity(6 + flags.count_ones() as usize * (N + 1));
        data.resize(6, 0.);
        for i in 0..6 {
            if flags & (1 << i) == 0 {
                continue;
            }
            data[i] = data.len() as f32;
            let spline = Spline::new(self.points[i].as_slice());
            for k in 0..=N {
                let x = k as f32 / N as f32;
                let v = spline.at(if i == 0 { self.parametric.at(x) } else { x });
                data.push(if i >= 4 { (v - 0.5) * COLOR_RANGE } else { v });
            }
        }
        Tables {
            data,
            handling: self.handling,
        }
    }
}
impl Tables {
    fn table(&self, i: usize) -> &[f32] {
        let k = self.data[i] as usize;
        if k == 0 { &[] } else { &self.data[k..=k + N] }
    }
    fn shade(&self, px: [f32; 4]) -> [f32; 4] {
        use super::{TO_LAB, TO_LMS, TO_REC, cube_root, lab_lms, transform};
        if self.data[4] == 0. && self.data[5] == 0. {
            return px;
        }
        let mut lab = transform(
            TO_LAB,
            transform(TO_LMS, [px[0], px[1], px[2]]).map(cube_root),
        );
        for i in 4..6 {
            let t = self.table(i);
            if !t.is_empty() {
                lab[i - 3] += scalar::lookup(t, lab[0]);
            }
        }
        let [r, g, b] = transform(TO_REC, lab_lms(lab));
        [r, g, b, px[3]]
    }
    pub fn pixel(&self, px: [f32; 4]) -> [f32; 4] {
        let [r, g, b] = scalar::tone(self, px[0], px[1], px[2]);
        self.shade([r, g, b, px[3]])
    }
    pub(super) fn strip(&self, input: &[f32], output: &mut [f32]) {
        let mut done = 0;
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("fma")
            && self.data[4] == 0.
            && self.data[5] == 0.
        {
            done = unsafe { wide::run(self, input, output) };
        }
        for (s, d) in input[done..]
            .chunks_exact(4)
            .zip(output[done..].chunks_exact_mut(4))
        {
            d.copy_from_slice(&self.pixel(s.try_into().unwrap()));
        }
    }
}
macro_rules! kernel {
    () => {
        #[inline(always)]
        pub(super) fn lookup(t: &[f32], x: F) -> F {
            let u = min(max(x, f(0.)), f(1.)) * f(N as f32);
            let i = min(u.floor(), f((N - 1) as f32));
            let a = get(t, i);
            let b = get(t, i + f(1.));
            a + (b - a) * (u - i)
        }
        #[inline(always)]
        fn value(t: &[f32], x: F) -> F {
            if t.is_empty() {
                return x;
            }
            let shoulder = t[N] * (t[N] - t[N - 1]) * N as f32;
            let over = max(x - f(1.), f(0.)) * f(shoulder);
            let below = le(x, f(0.));
            if t[0] == 0. {
                // Mirror the curve below zero. A straight line with a steep
                // first slope would blow up small out-of-gamut values.
                let y = lookup(t, max(x, f(0.) - x).sqrt());
                let y = y * y;
                pick(below, f(0.) - y, y) + over
            } else {
                // Lifted black: the mirror would jump, so continue at slope one.
                let y = lookup(t, max(x, f(0.)).sqrt());
                y * y + min(x, f(0.)) + over
            }
        }
        #[inline(always)]
        pub(super) fn tone(t: &Tables, r: F, g: F, b: F) -> [F; 3] {
            let master = t.table(0);
            let [r, g, b] = if master.is_empty() {
                [r, g, b]
            } else {
                let hi = max(r, max(g, b));
                match t.handling {
                    Handling::Natural => {
                        let lo = min(r, min(g, b));
                        let y = value(master, lo);
                        let z = value(master, hi);
                        let span = hi - lo;
                        natural_rgb!(r, g, b, lo, y, z, pick(le(span, f(0.)), f(1.), span))
                    }
                    Handling::PerChannel => [value(master, r), value(master, g), value(master, b)],
                    Handling::LuminanceOnly => {
                        let black = f(master[0] * master[0]);
                        let gain = pick(
                            le(hi, f(0.)),
                            f(1.),
                            (value(master, hi) - black) / max(hi, f(1e-12)),
                        );
                        [black + r * gain, black + g * gain, black + b * gain]
                    }
                }
            };
            [
                value(t.table(1), r),
                value(t.table(2), g),
                value(t.table(3), b),
            ]
        }
    };
}
mod scalar {
    use super::{Handling, N, Tables};
    type F = f32;
    fn f(v: F) -> F {
        v
    }
    fn min(a: F, b: F) -> F {
        a.min(b)
    }
    fn max(a: F, b: F) -> F {
        a.max(b)
    }
    fn le(a: F, b: F) -> bool {
        a <= b
    }
    fn pick(m: bool, a: F, b: F) -> F {
        if m { a } else { b }
    }
    fn get(t: &[f32], i: F) -> F {
        t[i as usize]
    }
    kernel!();
}
#[cfg(target_arch = "x86_64")]
mod wide {
    use super::{Handling, N, Tables};
    use lx_vmath::lanes::*;
    use std::arch::x86_64::*;
    #[inline(always)]
    fn le(a: F, b: F) -> F {
        a.le(b)
    }
    #[inline(always)]
    fn get(t: &[f32], i: F) -> F {
        // lookup clamps the lower index to 0..N-1 and each table has N+1 entries.
        unsafe {
            F(_mm256_i32gather_ps::<4>(
                t.as_ptr(),
                _mm256_cvttps_epi32(i.0),
            ))
        }
    }
    kernel!();
    #[target_feature(enable = "avx2,fma")]
    pub(super) unsafe fn run(t: &Tables, src: &[f32], dst: &mut [f32]) -> usize {
        for (s, d) in src.chunks_exact(32).zip(dst.chunks_exact_mut(32)) {
            let [r, g, b, a] = load(s.try_into().unwrap());
            let [r, g, b] = tone(t, r, g, b);
            store([r, g, b, a], d.try_into().unwrap());
        }
        src.len() / 32 * 32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GradeV1, process};
    #[test]
    fn panel_and_neutral() {
        let mut c = Curves::default();
        assert_eq!(c.parametric.region(0.25), 1);
        c.parametric.set_split(0, 0.3);
        assert_eq!(c.parametric.region(0.25), 0);
        let p = c.channel_mut(Channel::Rgb);
        assert_eq!(p.add([0.4, 0.5]), Some(1));
        assert!(!p.move_point(1, [1., 0.]));
        assert!(p.move_point(1, [0.45, 0.55]));
        assert_eq!(p.evaluate(0.45), 0.55);
        assert!(p.remove(1));
        assert!(!p.remove(0));
        for i in 1..15 {
            let x = i as f32 / 16.;
            p.add([x, x]).unwrap();
        }
        assert_eq!(p.add([0.95, 0.95]), None);
        assert!(c.is_identity());
        let input = [-0., 0.25, 2., f32::NAN];
        let mut out = [0.; 4];
        process(
            &input,
            &mut out,
            &GradeV1 {
                curve: c,
                ..Default::default()
            },
        );
        assert_eq!(input.map(f32::to_bits), out.map(f32::to_bits));
        let h = histogram(&input);
        assert_eq!([h[0][0], h[1][128], h[2][255]], [1; 3]);
    }
    // Independent Hermite polynomial for knots at (0,0), (1/2,5/8), (1,1).
    fn reference(x: f64) -> f64 {
        let (base, t, m, d, n) = if x < 0.5 {
            (0., x * 2., 1.25, 1.25, 1.)
        } else {
            (0.625, x * 2. - 1., 1., 0.75, 0.75)
        };
        base + 0.5 * t * (m + t * (3. * d - 2. * m - n + t * (m + n - 2. * d)))
    }
    #[test]
    fn gradient_16_bit() {
        for i in 0..4 {
            let mut c = Curves::default();
            c.points[i].add([0.5, 0.625]).unwrap();
            let t = c.bake();
            let mut last = 0.;
            for j in 0..=65535 {
                let x = j as f64 / 65535.;
                let actual = t.pixel([x as f32; 4])[i.saturating_sub(1)];
                let expected = reference(x.sqrt()).powi(2);
                assert!((actual as f64 - expected).abs() < 1e-5 && actual >= last);
                last = actual;
            }
        }
    }
    #[test]
    fn parametric_reference() {
        let mut c = Curves::default();
        c.parametric.darks = 80.;
        let t = c.bake();
        for j in 0..=1024 {
            let x = j as f64 / 1024.;
            let u = (1. - 4. * (x - 0.375).abs()).max(0.);
            let y = x + 0.06 * u * u * (3. - 2. * u);
            assert!((t.pixel([(x * x) as f32; 4])[0] as f64 - y * y).abs() < 1e-5);
        }
    }
    #[test]
    fn opponent_reference() {
        for i in 4..6 {
            let mut c = Curves::default();
            c.points[i].add([0.5, 0.625]).unwrap();
            let rgb = c.bake().pixel([0.125; 4]);
            // The Rec.2020 matrix white is slightly off the Oklab axis.
            let l0 = (0.125_f64 * (0.6167389255 + 0.3601543979 + 0.0230383550)).cbrt();
            let m0 = (0.125_f64 * (0.2651619013 + 0.6358482354 + 0.0990090098)).cbrt();
            let s0 = (0.125_f64 * (0.1001588437 + 0.2040016768 + 0.6961754436)).cbrt();
            let light = 0.2104542553 * l0 + 0.793617785 * m0 - 0.0040720468 * s0;
            let u = 2. * (light - 0.5).abs();
            let shift = 0.05 * (1. - 2. * u * u + u * u * u);
            let a = 1.9779984951 * l0 - 2.428592205 * m0
                + 0.4505937099 * s0
                + if i == 4 { shift } else { 0. };
            let b = 0.0259040371 * l0 + 0.7827717662 * m0 - 0.808675766 * s0
                + if i == 5 { shift } else { 0. };
            let l = (light + 0.3963377922_f64 * a + 0.2158037581 * b).powi(3);
            let m = (light - 0.1055613423_f64 * a - 0.0638541748 * b).powi(3);
            let s = (light - 0.0894841821_f64 * a - 1.2914855379 * b).powi(3);
            let expected = [
                2.1399652277 * l - 1.2462539288 * m + 0.1064230138 * s,
                -0.8848439323 * l + 2.163200785 * m - 0.2783652035 * s,
                -0.0485894715 * l - 0.4545883337 * m + 1.5026783433 * s,
            ];
            for j in 0..3 {
                assert!((rgb[j] as f64 - expected[j]).abs() < 1e-5);
            }
        }
    }
    #[test]
    fn steep_shadows_keep_small_negatives_small() {
        let mut c = Curves::default();
        c.points[0].add([0.05, 0.3]).unwrap();
        let t = c.bake();
        for x in [1e-6, 1e-4, 0.001, 0.01, 0.1] {
            let (up, down) = (t.pixel([x; 4])[0], t.pixel([-x; 4])[0]);
            assert!((up + down).abs() < 1e-6, "{x} {up} {down}");
        }
    }
    #[test]
    fn lanes_and_tails() {
        for handling in [
            Handling::Natural,
            Handling::PerChannel,
            Handling::LuminanceOnly,
        ] {
            let mut c = Curves {
                handling,
                ..Default::default()
            };
            c.parametric.lights = 65.;
            c.points[0].add([0.5, 0.625]).unwrap();
            let t = c.bake();
            let input: Vec<_> = [-0., -0.1, 0.1, 0.35, 0.7, 1., 1.5, 2., 0.6]
                .into_iter()
                .flat_map(|x| [x, 0.25, 0.65, f32::NAN])
                .collect();
            let mut out = vec![0.; input.len()];
            t.strip(&input, &mut out);
            for (s, d) in input.chunks_exact(4).zip(out.chunks_exact(4)) {
                let expected = t.pixel(s.try_into().unwrap());
                for i in 0..4 {
                    assert_eq!(expected[i].to_bits(), d[i].to_bits());
                }
                assert!(d[..3].iter().all(|v| v.is_finite()));
            }
        }
    }
}
