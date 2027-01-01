// SPDX-License-Identifier: GPL-3.0-or-later
// Port of GreyCard 0.14.1 retouch by Jess Olmstead and contributors.
use serde::{Deserialize, Serialize};
pub type Pos = [f32; 2];
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// The source's texture with the destination's color and light.
    #[default]
    Heal,
    /// The source as it is.
    Clone,
    /// Made up by a model from what is around it; no source.
    Fill,
    AiRemove,
    AiHeal,
}
/// One repair: a spot (one point) or a stroke, `radius` wide, its
/// edge softened over the outer `feather` of the radius, taken from
/// `source` away, and blended at `opacity`. A Fill may be several
/// strokes painted as one area: the first is `points` and `radius`,
/// the rest are `more`, and the area is their union.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Patch {
    /// Render-only data. History stores the recipe, never the pixels.
    #[serde(skip)]
    pub fill: Option<super::Fill>,
    pub id: u64,
    pub method: Method,
    pub points: Vec<Pos>,
    pub radius: f32,
    pub feather: f32,
    pub opacity: f32,
    /// The source's offset from the patch. None until the engine has
    /// chosen one.
    pub source: Option<Pos>,
    /// A Fill's variation: the generative remove makes another fill
    /// for each seed. Left out of the sidecar at 0.
    #[serde(skip_serializing_if = "is_zero")]
    pub seed: u32,
    /// A Fill made by the generative remove rather than LaMa, set when
    /// the patch is drawn where the remove can run. Where it cannot
    /// (no model, no GPU), the patch is left as it was rather than
    /// made by the other engine, which would be another picture.
    /// Left out of the sidecar when false.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub remove: bool,
    /// A remove's Fill made in four steps rather than 25: quicker,
    /// rougher on large areas. Only with `remove`; an older build
    /// reads it as the full remove and makes it so. Left out of the
    /// sidecar when false.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fast: bool,
    /// A Fill's strokes after its first, each with its own radius;
    /// the feather and the opacity are the repair's. Left out of the
    /// sidecar when empty, so a repair of one stroke writes what it
    /// wrote before version 9. Heal and Clone are never given any; one
    /// read with some is the union all the same.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Stroke>,
}

/// A stroke of a repair after its first ([`Patch::more`]): its points
/// and its radius, in units of the picture's width.
/// A field missing from one read from a file takes a patch's default
/// (no points, the default radius) rather than failing the sidecar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stroke {
    pub points: Vec<Pos>,
    pub radius: f32,
}

impl Default for Stroke {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            radius: Patch::default().radius,
        }
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Default for Patch {
    fn default() -> Self {
        Self {
            id: 0,
            fill: None,
            method: Method::Heal,
            points: Vec::new(),
            radius: 0.02,
            feather: 0.3,
            opacity: 1.0,
            source: None,
            seed: 0,
            remove: false,
            fast: false,
            more: Vec::new(),
        }
    }
}
impl Patch {
    /// Its strokes' points and radii: the first, then [`Self::more`].
    pub fn strokes(&self) -> impl Iterator<Item = (&[Pos], f32)> {
        std::iter::once((self.points.as_slice(), self.radius))
            .chain(self.more.iter().map(|s| (s.points.as_slice(), s.radius)))
    }

    /// Its strokes, owned: the first, then [`Self::more`].
    pub fn stroke_list(&self) -> Vec<Stroke> {
        self.strokes()
            .map(|(points, radius)| Stroke {
                points: points.to_vec(),
                radius,
            })
            .collect()
    }

    /// `strokes` made its strokes, the first as `points` and `radius`;
    /// none changes nothing.
    pub fn set_strokes(&mut self, mut strokes: Vec<Stroke>) {
        if strokes.is_empty() {
            return;
        }
        let first = strokes.remove(0);
        self.points = first.points;
        self.radius = first.radius;
        self.more = strokes;
    }

    /// The first stroke's radius made `radius` and every other's
    /// scaled with it: the Size slider on a repair of several strokes
    /// keeps them in proportion.
    ///
    /// The source stays, and a source chosen by the engine is then
    /// recorded with the patch as if placed by hand (§724): the person
    /// sees it stay with the spot, and what is written is what they
    /// saw.
    pub fn resize(&mut self, radius: f32) {
        if self.radius > 0.0 && radius != self.radius {
            let k = radius / self.radius;
            for s in &mut self.more {
                s.radius = (s.radius * k).clamp(0.002, 0.3);
            }
        }
        self.radius = radius;
    }

    /// The patch moved so its first point is at `to`. The source moves
    /// with it, and one the engine chose is recorded with it as if
    /// placed by hand (§724), as [`Self::resize`] has it.
    pub fn moved_to(&self, to: Pos) -> Self {
        let Some(first) = self.points.first().copied() else {
            return self.clone();
        };
        let (dx, dy) = (to[0] - first[0], to[1] - first[1]);
        let by = |points: &[Pos]| points.iter().map(|p| [p[0] + dx, p[1] + dy]).collect();
        Self {
            points: by(&self.points),
            more: self
                .more
                .iter()
                .map(|s| Stroke {
                    points: by(&s.points),
                    radius: s.radius,
                })
                .collect(),
            ..self.clone()
        }
    }

    /// The patch's center: the middle of its points' extent, every
    /// stroke's.
    pub fn center(&self) -> Pos {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in self.strokes().flat_map(|(points, _)| points) {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if self.points.is_empty() {
            return [0.0, 0.0];
        }
        [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]
    }

    /// The patch's region in a picture `w`×`h`: its window, each
    /// pixel's coverage, and the ring around it. None when the patch
    /// has no points or lies wholly outside. A patch of several strokes
    /// is their union: each pixel's cover the most any stroke gives it.
    pub fn region(&self, w: usize, h: usize) -> Option<super::Region> {
        if self.points.is_empty() {
            return None;
        }
        super::region(self.strokes(), self.feather, w, h)
    }

    pub fn offset(&self, width: usize) -> Option<(i32, i32)> {
        let [x, y] = self.source?;
        Some((
            (x * width as f32).round() as i32,
            (y * width as f32).round() as i32,
        ))
    }

    /// Called on stroke completion, never during replay.
    pub fn choose_source(&mut self, image: &super::Image) {
        if self.source.is_some() || self.operation().is_none() {
            return;
        }
        if let Some(region) = self.region(image.w, image.h) {
            let (dx, dy) = super::find_source(image, &region);
            self.source = Some([dx as f32 / image.w as f32, dy as f32 / image.w as f32]);
        }
    }

    /// Explicit New source action. Cycle distinct offsets by ascending score,
    /// preserving GreyCard's candidate order for ties.
    pub fn next_source(&mut self, image: &super::Image) -> bool {
        let Some(_) = self.operation() else {
            return false;
        };
        let Some(region) = self.region(image.w, image.h) else {
            return false;
        };
        self.next_source_region(image, &region, image.w)
    }

    /// Score an already translated window, retaining the full photo's offset units.
    pub fn next_source_region(
        &mut self,
        image: &super::Image,
        region: &super::Region,
        width: usize,
    ) -> bool {
        let mut scores = super::scores(image, region);
        scores.retain(|s| s.1.is_finite());
        scores.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut offsets = Vec::new();
        for (offset, _) in scores {
            if !offsets.contains(&offset) {
                offsets.push(offset);
            }
        }
        if offsets.is_empty() {
            return false;
        }
        let current = self.offset(width);
        let index = offsets
            .iter()
            .position(|&s| Some(s) == current)
            .map_or(0, |i| (i + 1) % offsets.len());
        let (dx, dy) = offsets[index];
        if current == Some((dx, dy)) {
            return false;
        }
        self.source = Some([dx as f32 / width as f32, dy as f32 / width as f32]);
        true
    }

    pub fn operation(&self) -> Option<super::Operation> {
        match self.method {
            Method::Heal => Some(super::Operation::Heal),
            Method::Clone => Some(super::Operation::Clone),
            _ => None,
        }
    }
}
/// Every repair, in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Retouch {
    /// The section's switch: off, the patches stay but do nothing.
    pub enabled: bool,
    pub patches: Vec<Patch>,
}

impl Default for Retouch {
    fn default() -> Self {
        Self {
            enabled: true,
            patches: Vec::new(),
        }
    }
}

impl Retouch {
    /// Whether there is nothing to apply: no patches, or the switch off.
    pub fn is_empty(&self) -> bool {
        !self.enabled || self.patches.is_empty()
    }

    /// Append to a pipeline key. Inactive histories leave existing keys alone.
    pub fn hash_into(&self, state: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        if self.is_empty() {
            return;
        }
        "retouch".hash(state);
        self.patches.len().hash(state);
        for p in &self.patches {
            if let Some(fill) = &p.fill {
                fill.key.hash(state);
                fill.gains.map(f32::to_bits).hash(state);
            }
            (p.id, p.method, p.seed, p.remove, p.fast).hash(state);
            (p.feather.to_bits(), p.opacity.to_bits()).hash(state);
            p.source.map(|s| s.map(f32::to_bits)).hash(state);
            p.more.len().hash(state);
            for (points, radius) in p.strokes() {
                radius.to_bits().hash(state);
                points.len().hash(state);
                for point in points {
                    point.map(f32::to_bits).hash(state);
                }
            }
        }
    }

    pub fn next_id(&self) -> u64 {
        self.patches.iter().map(|p| p.id).max().unwrap_or(0) + 1
    }

    pub fn apply(&self, image: &mut super::Image) {
        if self.is_empty() {
            return;
        }
        let mut scratch = super::Scratch::default();
        for patch in &self.patches {
            if let Some(fill) = &patch.fill {
                let a = fill.rect;
                if a.x + a.w <= image.w && a.y + a.h <= image.h {
                    for (j, v) in fill.rgb.chunks_exact(3).enumerate() {
                        if v.iter().all(|x| x & 0x7fff == 0) {
                            continue;
                        }
                        let k = 4 * ((a.y + j / a.w) * image.w + a.x + j % a.w);
                        for c in 0..3 {
                            image.data[k + c] += half::f16::from_bits(v[c]).to_f32()
                                * fill.gains[c]
                                * patch.opacity.clamp(0., 1.);
                        }
                    }
                }
                continue;
            }
            let (Some(method), Some(offset)) = (patch.operation(), patch.offset(image.w)) else {
                continue;
            };
            if let Some(r) = patch.region(image.w, image.h) {
                scratch.apply(image, &r, offset, method, patch.opacity);
            }
        }
    }
}
