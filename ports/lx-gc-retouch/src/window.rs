// SPDX-License-Identifier: GPL-3.0-or-later
//! Sparse replay on a detail window or export band. All rectangles are in
//! uncropped image coordinates. No buffer spans the gap to a distant source.
use super::{Image, Patch, Retouch, Scratch, layout};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Rect {
    fn intersects(self, b: Self) -> bool {
        self.x < b.x + b.w && b.x < self.x + self.w && self.y < b.y + b.h && b.y < self.y + self.h
    }
    fn shifted(self, (dx, dy): (i32, i32), (w, h): (usize, usize)) -> Self {
        let sx = |x: usize| x.saturating_add_signed(dx as isize).min(w - 1);
        let sy = |y: usize| y.saturating_add_signed(dy as isize).min(h - 1);
        let (x, y) = (sx(self.x), sy(self.y));
        Self {
            x,
            y,
            w: sx(self.x + self.w - 1) - x + 1,
            h: sy(self.y + self.h - 1) - y + 1,
        }
    }
    fn len(self) -> usize {
        4 * self.w * self.h
    }
}

struct Tile {
    rect: Rect,
    spans: Vec<[usize; 4]>,
    used: u64,
    pixels: Vec<f32>,
    patch: Patch,
    parents: Vec<u64>,
    revision: u64,
}

impl Tile {
    fn runs(&self, r: Rect, mut emit: impl FnMut(usize, &[f32])) {
        let t = self.rect;
        if !r.intersects(t) {
            return;
        }
        for &[y, x0, x1, offset] in &self.spans {
            if y < r.y || y >= r.y + r.h {
                continue;
            }
            let left = x0.max(r.x);
            let end = x1.min(r.x + r.w);
            if left < end {
                let i = 4 * ((y - r.y) * r.w + left - r.x);
                let j = offset + 4 * (left - x0);
                emit(i, &self.pixels[j..j + 4 * (end - left)]);
            }
        }
    }
    fn overlay(&self, r: Rect, out: &mut [f32]) {
        self.runs(r, |i, pixels| {
            out[i..i + pixels.len()].copy_from_slice(pixels)
        });
    }
}

/// One cache per view. The caller changes input_key whenever the pre-repair
/// pixels change, including a change of photo, lens, fringe or denoise state.
#[derive(Default)]
pub struct Replay {
    key: Option<(u64, (usize, usize))>,
    tiles: Vec<Option<Tile>>,
    serial: u64,
    active: Vec<usize>,
    pair: Vec<f32>,
    clipped: Vec<f32>,
    scratch: Scratch,
}

impl Replay {
    /// Overlay onto the unmodified window. read supplies tightly packed RGBA
    /// from the same pre-repair stage, with no edits applied by this module.
    /// On a read error the output is untouched. Returns patches recomputed.
    pub fn render<E>(
        &mut self,
        input_key: u64,
        size: (usize, usize),
        edit: &Retouch,
        view: Rect,
        out: &mut [f32],
        read: impl FnMut(Rect, &mut [f32]) -> Result<(), E>,
    ) -> Result<usize, E> {
        assert_eq!(view.len(), out.len());
        let count = self.prepare(input_key, size, edit, view, read)?;
        self.runs(view, |i, pixels| {
            out[i..i + pixels.len()].copy_from_slice(pixels)
        });
        self.trim(64 << 20);
        Ok(count)
    }
    /// Visit covered spans in edit order. Offsets count floats in the supplied view.
    pub fn runs(&self, view: Rect, mut emit: impl FnMut(usize, &[f32])) {
        for &i in &self.active {
            self.tiles[i].as_ref().unwrap().runs(view, &mut emit);
        }
    }
    /// Evict only after consuming this view, so even oversized strokes render correctly.
    pub fn trim(&mut self, limit: usize) {
        self.active.clear();
        let mut total = 0;
        let mut sizes = Vec::new();
        for (i, t) in self.tiles.iter().enumerate() {
            if let Some(t) = t {
                let bytes = 4 * t.pixels.capacity()
                    + std::mem::size_of::<[usize; 4]>() * t.spans.capacity();
                total += bytes;
                sizes.push((t.used, i, bytes));
            }
        }
        if total > limit {
            sizes.sort_unstable();
            for (_, i, n) in sizes {
                self.tiles[i] = None;
                total -= n;
                if total <= limit {
                    break;
                }
            }
        }
    }
    fn plan(
        size: (usize, usize),
        edit: &Retouch,
        view: Rect,
    ) -> Vec<(usize, &Patch, super::Operation, (i32, i32), Rect, Rect)> {
        // Walk backwards. An earlier repair can affect the source or the
        // neighbourhood of a later one without touching the output window.
        let mut needed = vec![view];
        let mut plan = Vec::new();
        for (i, p) in edit.patches.iter().enumerate().rev() {
            if p.points.is_empty() || p.opacity <= 0. {
                continue;
            }
            if let Some(fill) = &p.fill {
                let dst = fill.rect;
                if needed.iter().any(|r| r.intersects(dst)) {
                    needed.push(dst);
                    plan.push((i, p, super::Operation::Clone, (0, 0), dst, dst));
                }
                continue;
            }
            let (Some(op), Some(delta)) = (p.operation(), p.offset(size.0)) else {
                continue;
            };
            let Some((dst, _)) = layout(p.strokes(), p.feather, size.0, size.1) else {
                continue;
            };
            if !needed.iter().any(|r| r.intersects(dst)) {
                continue;
            }
            let src = dst.shifted(delta, size);
            needed.extend([src, dst]);
            plan.push((i, p, op, delta, dst, src));
        }
        plan
    }

    /// Exact input footprint, including dependencies outside the viewport.
    pub fn inputs(size: (usize, usize), edit: &Retouch, view: Rect) -> Vec<Rect> {
        Self::plan(size, edit, view)
            .into_iter()
            .flat_map(|(_, _, _, _, a, b)| [a, b])
            .collect()
    }

    /// Revision changes when this patch or any contributing parent changes.
    pub fn versioned_runs(&self, view: Rect, mut emit: impl FnMut(u64, usize, &[f32])) {
        for &i in &self.active {
            let tile = self.tiles[i].as_ref().unwrap();
            tile.runs(view, |offset, pixels| emit(tile.revision, offset, pixels));
        }
    }

    pub fn prepare<E>(
        &mut self,
        input_key: u64,
        size: (usize, usize),
        edit: &Retouch,
        view: Rect,
        mut read: impl FnMut(Rect, &mut [f32]) -> Result<(), E>,
    ) -> Result<usize, E> {
        self.active.clear();
        if edit.is_empty() {
            *self = Self::default();
            return Ok(0);
        }
        assert!(view.x + view.w <= size.0 && view.y + view.h <= size.1);
        if self.key != Some((input_key, size)) {
            self.tiles.clear();
            self.key = Some((input_key, size));
        }
        let plan = Self::plan(size, edit, view);
        self.tiles.resize_with(edit.patches.len(), || None);
        let mut active: Vec<usize> = Vec::new();
        let mut count = 0;
        for (i, p, op, delta, dst, src) in plan.into_iter().rev() {
            let (earlier, rest) = self.tiles.split_at_mut(i);
            let parents = || {
                active
                    .iter()
                    .filter_map(|&j| earlier[j].as_ref())
                    .filter(|t| t.rect.intersects(dst) || t.rect.intersects(src))
            };
            let deps: Vec<_> = parents().map(|t| t.revision).collect();
            if rest[0]
                .as_ref()
                .is_none_or(|t| t.patch != *p || t.parents != deps)
            {
                let mut r = if p.fill.is_some() {
                    super::Region {
                        x: 0,
                        y: 0,
                        width: dst.w,
                        height: dst.h,
                        cover: vec![0.; dst.w * dst.h],
                        ring: vec![],
                    }
                } else {
                    p.region(size.0, size.1).expect("planned region")
                };
                r.x = 0;
                r.y = 0;
                self.pair.resize(2 * dst.len(), 0.);
                let (target, source) = self.pair.split_at_mut(dst.len());
                self.clipped.resize(src.len(), 0.);
                read(dst, target)?;
                if let Some(fill) = &p.fill {
                    for t in parents() {
                        t.overlay(dst, target);
                    }
                    for (j, (pixel, rgb)) in target
                        .chunks_exact_mut(4)
                        .zip(fill.rgb.chunks_exact(3))
                        .enumerate()
                    {
                        if rgb.iter().all(|x| x & 0x7fff == 0) {
                            continue;
                        }
                        r.cover[j] = 1.;
                        for c in 0..3 {
                            pixel[c] += half::f16::from_bits(rgb[c]).to_f32()
                                * fill.gains[c]
                                * p.opacity.clamp(0., 1.);
                        }
                    }
                } else {
                    read(src, &mut self.clipped)?;
                    for t in parents() {
                        t.overlay(dst, target);
                        t.overlay(src, &mut self.clipped);
                    }
                    // Repeat only true photo borders. A window border is never
                    // a clamping boundary.
                    for y in 0..dst.h {
                        let sy = (dst.y + y)
                            .saturating_add_signed(delta.1 as isize)
                            .min(size.1 - 1)
                            - src.y;
                        for x in 0..dst.w {
                            let sx = (dst.x + x)
                                .saturating_add_signed(delta.0 as isize)
                                .min(size.0 - 1)
                                - src.x;
                            let j = 4 * (sy * src.w + sx);
                            let k = 4 * (y * dst.w + x);
                            source[k..k + 4].copy_from_slice(&self.clipped[j..j + 4]);
                        }
                    }
                    let mut pair = Image {
                        w: dst.w,
                        h: 2 * dst.h,
                        data: &mut self.pair,
                    };
                    self.scratch
                        .apply(&mut pair, &r, (0, dst.h as i32), op, p.opacity);
                }
                self.serial += 1;
                // Compact coverage once on a miss. A hit should not have to scan
                // every zero of a large ring or of a diagonal stroke's box.
                let (mut pixels, mut spans) = rest[0]
                    .take()
                    .map(|t| (t.pixels, t.spans))
                    .unwrap_or_default();
                pixels.clear();
                spans.clear();
                for (y, row) in r.cover.chunks_exact(dst.w).enumerate() {
                    let mut x = 0;
                    while x < row.len() {
                        if !(row[x] > 0.) {
                            x += 1;
                            continue;
                        }
                        let start = x;
                        while x < row.len() && row[x] > 0. {
                            x += 1;
                        }
                        spans.push([dst.y + y, dst.x + start, dst.x + x, pixels.len()]);
                        pixels.extend_from_slice(
                            &self.pair[4 * (y * dst.w + start)..4 * (y * dst.w + x)],
                        );
                    }
                }
                rest[0] = Some(Tile {
                    rect: dst,
                    spans,
                    used: self.serial,
                    pixels,
                    patch: p.clone(),
                    parents: deps,
                    revision: self.serial,
                });
                count += 1;
            }
            self.serial += 1;
            rest[0].as_mut().unwrap().used = self.serial;
            active.push(i);
        }
        self.active = active;
        Ok(count)
    }
}
