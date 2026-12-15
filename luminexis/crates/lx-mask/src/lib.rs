//! Mask schema and CPU reference weights.
//!
//! Geometry, brush strokes, and composition are lifted from GreyCard's
//! `greycard-edit/src/mask.rs` and `greycard-edit/src/brush.rs` (GPL-3.0-or-later).

use serde::{Deserialize, Serialize};

pub type Pos = [f32; 2];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub lightness: f32,
    pub a: f32,
    pub b: f32,
}

impl Sample {
    pub fn hue(self) -> f32 {
        self.b.atan2(self.a).to_degrees().rem_euclid(360.0)
    }
    pub fn chroma(self) -> f32 {
        self.a.hypot(self.b)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Linear {
        from: Pos,
        to: Pos,
    },
    Radial {
        center: Pos,
        radius: Pos,
        angle: f32,
        feather: f32,
    },
    Brush {
        strokes: Vec<Stroke>,
    },
    Subject {
        map: WeightMapRef,
    },
    Background {
        map: WeightMapRef,
    },
    Sky {
        map: WeightMapRef,
    },
    Landscape {
        group: LandscapeGroup,
        map: WeightMapRef,
    },
    Object {
        picks: Vec<Pick>,
        boxes: Vec<[Pos; 2]>,
        map: WeightMapRef,
    },
    Part {
        phrase: String,
        route: Route,
        person: Option<Person>,
        map: WeightMapRef,
    },
    Luminance {
        low: f32,
        high: f32,
        low_feather: f32,
        high_feather: f32,
    },
    Color {
        hue: f32,
        width: f32,
        hue_feather: f32,
        chroma: f32,
        chroma_feather: f32,
    },
    Depth {
        near: f32,
        far: f32,
        near_feather: f32,
        far_feather: f32,
        map: WeightMapRef,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeightMapRef {
    pub id: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LandscapeGroup {
    Water,
    Foliage,
    Mountain,
    Building,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    Whole,
    Eye,
    Mouth,
    Other,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub signature: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pick {
    pub pos: Pos,
    pub positive: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Add,
    Subtract,
    Intersect,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stroke {
    pub points: Vec<Pos>,
    pub radius: f32,
    pub feather: f32,
    pub flow: f32,
    pub op: BrushOp,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrushOp {
    #[default]
    Add,
    Subtract,
    Erase,
}
impl Default for Stroke {
    fn default() -> Self {
        Self {
            points: vec![],
            radius: 0.05,
            feather: 0.5,
            flow: 1.0,
            op: BrushOp::Add,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Component {
    pub shape: Shape,
    pub mode: Mode,
    pub invert: bool,
    pub enabled: bool,
}
impl Default for Component {
    fn default() -> Self {
        Self {
            shape: Shape::Linear {
                from: [0., 0.],
                to: [0., 1.],
            },
            mode: Mode::Add,
            invert: false,
            enabled: true,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mask {
    pub components: Vec<Component>,
    pub invert: bool,
    pub opacity: f32,
    pub refine: f32,
}
impl Default for Mask {
    fn default() -> Self {
        Self {
            components: vec![],
            invert: false,
            opacity: 1.0,
            refine: 0.0,
        }
    }
}

/// Placeholder for the future `lx-semantic` adjustment set.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SemanticAdjustments {
    pub schema_version: u32,
    pub values: Vec<(String, f64)>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaskLayer {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub mask: Mask,
    pub adjustments: SemanticAdjustments,
    pub enabled: bool,
}

/// Context supplied to `weight`. `aspect` is photo height / width. Map values are row-major weights at full photo resolution.
pub struct WeightContext<'a> {
    pub sample: Option<Sample>,
    pub depth: Option<f32>,
    pub aspect: f32,
    pub maps: &'a dyn Fn(&str) -> Option<&'a [f32]>,
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    if e1 - e0 < 1e-6 {
        return if x < e1 { 0.0 } else { 1.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
pub fn window(x: f32, low: f32, high: f32, lf: f32, hf: f32) -> f32 {
    smoothstep(low - lf.max(0.0), low, x) * smoothstep(-high - hf.max(0.0), -high, -x)
}
fn open_window(x: f32, low: f32, high: f32, lf: f32, hf: f32) -> f32 {
    let rise = if low <= 0.0 {
        1.0
    } else {
        smoothstep(low - lf.max(0.0), low, x)
    };
    let fall = if high >= 1.0 {
        1.0
    } else {
        smoothstep(-high - hf.max(0.0), -high, -x)
    };
    rise * fall
}

impl Shape {
    pub fn weight(&self, u: f32, v: f32, ctx: &WeightContext<'_>) -> f32 {
        match self {
            Shape::Linear { from, to } => {
                let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
                let l = dx * dx + dy * dy;
                if l < 1e-12 {
                    0.0
                } else {
                    1.0 - smoothstep(0.0, 1.0, ((u - from[0]) * dx + (v - from[1]) * dy) / l)
                }
            }
            Shape::Radial {
                center,
                radius,
                angle,
                feather,
            } => {
                let (s, c) = angle.to_radians().sin_cos();
                let (dx, dy) = (u - center[0], v - center[1]);
                let (x, y) = (c * dx + s * dy, -s * dx + c * dy);
                let (rx, ry) = (radius[0].max(1e-6), radius[1].max(1e-6));
                let e = ((x / rx).powi(2) + (y / ry).powi(2)).sqrt();
                1.0 - smoothstep(1.0 - feather.clamp(0.0, 1.0), 1.0, e)
            }
            Shape::Brush { strokes } => brush_weight(strokes, u, v),
            Shape::Luminance {
                low,
                high,
                low_feather,
                high_feather,
            } => ctx.sample.map_or(0.0, |s| {
                open_window(
                    s.lightness,
                    *low,
                    high.max(*low),
                    *low_feather,
                    *high_feather,
                )
            }),
            Shape::Color {
                hue,
                width,
                hue_feather,
                chroma,
                chroma_feather,
            } => ctx.sample.map_or(0.0, |s| {
                let c = s.chroma();
                if c <= 0.0 {
                    return 0.0;
                }
                let d = (s.hue() - hue + 180.0).rem_euclid(360.0) - 180.0;
                let half = (width * 0.5).max(0.0);
                let h = window(d.abs(), 0.0, half, 0.0, hue_feather.max(0.0));
                let floor = chroma.max(0.0);
                h * smoothstep(floor - chroma_feather.clamp(0.0, floor), floor, c)
            }),
            Shape::Depth {
                near,
                far,
                near_feather,
                far_feather,
                ..
            } => ctx.depth.map_or(0.0, |d| {
                let (n, f, nf, ff) = if near > far {
                    (*far, *near, *far_feather, *near_feather)
                } else {
                    (*near, *far, *near_feather, *far_feather)
                };
                open_window(d, n, f, nf, ff)
            }),
            _ => map_weight(self, u, v, ctx),
        }
    }
}
fn map_ref(shape: &Shape) -> Option<&WeightMapRef> {
    match shape {
        Shape::Subject { map }
        | Shape::Background { map }
        | Shape::Sky { map }
        | Shape::Landscape { map, .. }
        | Shape::Object { map, .. }
        | Shape::Part { map, .. }
        | Shape::Depth { map, .. } => Some(map),
        _ => None,
    }
}
fn map_weight(shape: &Shape, u: f32, v: f32, ctx: &WeightContext<'_>) -> f32 {
    let Some(m) = map_ref(shape) else { return 0.0 };
    let Some(data) = (ctx.maps)(&m.id) else {
        return 0.0;
    };
    if m.width == 0 || m.height == 0 || data.len() < (m.width as usize * m.height as usize) {
        return 0.0;
    }
    let aspect = if ctx.aspect.is_finite() && ctx.aspect > 0.0 {
        ctx.aspect
    } else {
        1.0
    };
    let x = u.clamp(0.0, 1.0) * (m.width.saturating_sub(1)) as f32;
    let y = (v / aspect).clamp(0.0, 1.0) * (m.height.saturating_sub(1)) as f32;
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = (
        (x0 + 1).min(m.width as usize - 1),
        (y0 + 1).min(m.height as usize - 1),
    );
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let at = |xx: usize, yy: usize| data[yy * m.width as usize + xx].clamp(0.0, 1.0);
    let a = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
    let b = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
    (a * (1.0 - fy) + b * fy).clamp(0.0, 1.0)
}
fn brush_planes(strokes: &[Stroke], u: f32, v: f32) -> (f32, f32) {
    let (mut paint, mut cut) = (0.0f32, 0.0f32);
    for s in strokes {
        let r = s.radius.max(1e-4);
        let mut d = f32::INFINITY;
        if s.points.len() == 1 {
            d = ((u - s.points[0][0]).powi(2) + (v - s.points[0][1]).powi(2)).sqrt() / r;
        } else {
            for pair in s.points.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let l = dx * dx + dy * dy;
                let t = if l > 0.0 {
                    (((u - a[0]) * dx + (v - a[1]) * dy) / l).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                d = d.min(((u - a[0] - t * dx).powi(2) + (v - a[1] - t * dy).powi(2)).sqrt() / r);
            }
        }
        if !d.is_finite() {
            continue;
        }
        let feather = if s.op == BrushOp::Erase {
            0.0
        } else {
            s.feather.clamp(0.0, 1.0)
        };
        let k = (1.0 - smoothstep(1.0 - feather, 1.0, d))
            * if s.op == BrushOp::Erase {
                1.0
            } else {
                s.flow.clamp(0.0, 1.0)
            };
        match s.op {
            BrushOp::Add => {
                paint += k * (1.0 - paint);
                cut *= 1.0 - k
            }
            BrushOp::Subtract => {
                paint *= 1.0 - k;
                cut += k * (1.0 - cut)
            }
            BrushOp::Erase => {
                paint = 0.0;
                cut = 0.0
            }
        }
    }
    (paint.clamp(0.0, 1.0), cut.clamp(0.0, 1.0))
}
fn brush_weight(strokes: &[Stroke], u: f32, v: f32) -> f32 {
    brush_planes(strokes, u, v).0
}

impl Mask {
    pub fn weight(&self, x: f32, y: f32, ctx: &WeightContext<'_>) -> f32 {
        if !self
            .components
            .iter()
            .any(|c| c.enabled && !matches!(&c.shape, Shape::Unknown))
        {
            return 0.0;
        }
        let mut acc = 0.0f32;
        for c in self
            .components
            .iter()
            .filter(|c| c.enabled && !matches!(&c.shape, Shape::Unknown))
        {
            if let Shape::Brush { strokes } = &c.shape {
                if c.mode == Mode::Add && !c.invert {
                    let (paint, cut) = brush_planes(strokes, x, y);
                    acc = (acc + paint * (1.0 - acc) - cut * acc).clamp(0.0, 1.0);
                    continue;
                }
            }
            let mut s = c.shape.weight(x, y, ctx);
            if c.invert {
                s = 1.0 - s
            }
            acc = match c.mode {
                Mode::Add => acc + s - acc * s,
                Mode::Subtract => acc * (1.0 - s),
                Mode::Intersect => acc * s,
            };
        }
        if self.invert {
            acc = 1.0 - acc
        }
        (acc * self.opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn no_map(_: &str) -> Option<&'static [f32]> {
        None
    }
    fn ctx(sample: Option<Sample>, depth: Option<f32>) -> WeightContext<'static> {
        WeightContext {
            sample,
            depth,
            aspect: 1.0,
            maps: &no_map,
        }
    }
    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-5, "{a} != {b}")
    }
    // Oracle values/behaviours are covered by GreyCard mask.rs tests:
    // a_linear_gradient_runs_from_one_to_nothing (1747), a_radial_gradient_is_one_inside_and_feathers_to_the_edge (1814).
    #[test]
    fn linear_and_radial() {
        let c = ctx(None, None);
        near(
            Shape::Linear {
                from: [0.2, 0.5],
                to: [0.6, 0.5],
            }
            .weight(0.3, 0.5, &c),
            0.84375,
        );
        // GreyCard a_radial_gradient_is_one_inside_and_feathers_to_the_edge (mask.rs:1814), same points.
        let r = Shape::Radial {
            center: [0.5, 0.3],
            radius: [0.2, 0.1],
            angle: 0.,
            feather: 0.5,
        };
        near(r.weight(0.5, 0.3, &c), 1.0);
        near(r.weight(0.55, 0.3, &c), 1.0);
        let m = r.weight(0.65, 0.3, &c);
        assert!(m > 0.0 && m < 1.0);
        near(r.weight(0.71, 0.3, &c), 0.0);
        near(r.weight(0.5, 0.41, &c), 0.0);
        let t = Shape::Radial {
            center: [0.5, 0.3],
            radius: [0.2, 0.1],
            angle: 90.,
            feather: 0.,
        };
        near(t.weight(0.5, 0.49, &c), 1.0);
        near(t.weight(0.69, 0.3, &c), 0.0);
        near(t.weight(0.5, 0.499, &c), 1.0);
        near(t.weight(0.5, 0.501, &c), 0.0);
    }
    // Brush oracle: greycard-edit/src/brush.rs tests strokes_add_subtract_erase_and_take_their_flow (653).
    #[test]
    fn brush_stroke() {
        let c = ctx(None, None);
        let s = Stroke {
            points: vec![[0.5, 0.5]],
            radius: 0.2,
            feather: 0.0,
            flow: 0.5,
            op: BrushOp::Add,
        };
        near(
            Shape::Brush {
                strokes: vec![s.clone()],
            }
            .weight(0.5, 0.5, &c),
            0.5,
        );
        near(
            Shape::Brush {
                strokes: vec![s.clone(), s],
            }
            .weight(0.5, 0.5, &c),
            0.75,
        );
    }
    // Range oracle: mask.rs a_luminance_window_is_one_inside_and_feathers_outward (2379),
    // a_color_window_goes_round_the_hue_circle_and_keeps_greys_out (2418).
    #[test]
    fn luminance_and_color() {
        let c = ctx(
            Some(Sample {
                lightness: 0.3,
                a: 0.0,
                b: 0.0,
            }),
            None,
        );
        near(
            Shape::Luminance {
                low: 0.4,
                high: 0.6,
                low_feather: 0.2,
                high_feather: 0.1,
            }
            .weight(0., 0., &c),
            0.5,
        );
        let s = Sample {
            lightness: 0.5,
            a: 0.1,
            b: 0.0,
        };
        let c = ctx(Some(s), None);
        near(
            Shape::Color {
                hue: 350.,
                width: 20.,
                hue_feather: 20.,
                chroma: 0.05,
                chroma_feather: 0.04,
            }
            .weight(0., 0., &c),
            1.0,
        );
    }
    // Oracle: mask.rs a_depth_window_is_one_inside_and_feathers_outward (3013).
    #[test]
    fn depth_window() {
        let c = ctx(None, Some(0.3));
        near(
            Shape::Depth {
                near: 0.4,
                far: 0.6,
                near_feather: 0.2,
                far_feather: 0.1,
                map: WeightMapRef {
                    id: "d".into(),
                    width: 1,
                    height: 1,
                },
            }
            .weight(0., 0., &c),
            0.5,
        );
    }
    // Oracle: mask.rs components_join_subtract_intersect_and_invert (1842).
    #[test]
    fn composition_operators_invert_opacity() {
        let c = ctx(None, None);
        let disc = |center| Shape::Radial {
            center,
            radius: [0.2, 0.2],
            angle: 0.,
            feather: 0.,
        };
        let mut m = Mask {
            components: vec![
                Component {
                    shape: disc([0.3, 0.5]),
                    ..Default::default()
                },
                Component {
                    shape: disc([0.6, 0.5]),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        near(m.weight(0.45, 0.5, &c), 1.0);
        m.components[1].mode = Mode::Subtract;
        near(m.weight(0.45, 0.5, &c), 0.0);
        m.components[1].mode = Mode::Intersect;
        near(m.weight(0.45, 0.5, &c), 1.0);
        m.components[1].invert = true;
        near(m.weight(0.45, 0.5, &c), 0.0);
        m.components.truncate(1);
        m.components[0].invert = true;
        near(m.weight(0.3, 0.5, &c), 0.0);
        near(m.weight(0.9, 0.5, &c), 1.0);
        m.components[0].invert = false;
        m.invert = true;
        m.opacity = 0.5;
        near(m.weight(0.3, 0.5, &c), 0.0);
        near(m.weight(0.9, 0.5, &c), 0.5);
    }
    #[test]
    fn serde_round_trip() {
        let x = MaskLayer {
            version: 1,
            id: "a".into(),
            name: "Local".into(),
            mask: Mask {
                components: vec![Component {
                    shape: Shape::Subject {
                        map: WeightMapRef {
                            id: "m".into(),
                            width: 6000,
                            height: 4000,
                        },
                    },
                    ..Default::default()
                }],
                ..Default::default()
            },
            adjustments: SemanticAdjustments::default(),
            enabled: true,
        };
        let j = serde_json::to_string(&x).unwrap();
        assert_eq!(serde_json::from_str::<MaskLayer>(&j).unwrap(), x);
    }
}
