// SPDX-License-Identifier: GPL-3.0-or-later
//! Drawn mask planes and geometry at a module's output registration.

use crate::{BlendError, MaskPlane, Roi};

pub mod brush;
pub mod circle;
pub mod ellipse;
pub mod gradient;
pub mod path;

mod grid;
pub use grid::ShapeGrid;
mod stroke;

/// The composed point transforms from input to the blend stage and back.
/// Coordinates on both sides of the transform are unscaled.
pub trait PointTransform {
    fn forward(&self, points: &mut [[f32; 2]]) -> bool;
    fn backward(&self, points: &mut [[f32; 2]]) -> bool;
}

/// A pipeline with no geometry between the input and the blend stage.
pub struct Identity;

impl PointTransform for Identity {
    fn forward(&self, _: &mut [[f32; 2]]) -> bool {
        true
    }

    fn backward(&self, _: &mut [[f32; 2]]) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RasterError {
    InvalidGeometry,
    TransformFailed,
}

/// One child registered to the group ROI. The state holds serialized darktable flags.
#[derive(Clone, Copy, Debug)]
pub struct GroupChild<'a> {
    pub plane: MaskPlane<'a>,
    pub state: u32,
    pub opacity: f32,
}

/// Combine the successfully rendered children, in group order, into the supplied plane.
/// Missing or failed children can be omitted. Returns whether a child was rendered.
pub fn combine_group_roi(
    roi: Roi,
    output: &mut [f32],
    children: &[GroupChild<'_>],
) -> Result<bool, BlendError> {
    if roi.area() != Some(output.len()) {
        return Err(BlendError::BufferSize);
    }
    if children.iter().any(|child| child.plane.roi != roi) {
        return Err(BlendError::IncompatibleRoi);
    }

    for child in children {
        let op = ROI_PRECEDENCE
            .into_iter()
            .find(|flag| child.state & flag != 0);
        let invert = child.state & INVERSE != 0;
        lx_par::par_bands_mut(output, 1, 16_384, |start, band| {
            let input = &child.plane.weights[start..start + band.len()];
            for (old, &sample) in band.iter_mut().zip(input) {
                let value = child.opacity * if invert { 1.0 - sample } else { sample };
                let both_positive = *old > 0.0 && value > 0.0;
                *old = match op {
                    Some(UNION) => old.max(value),
                    Some(INTERSECTION) => old.max(0.0).min(value.max(0.0)),
                    Some(DIFFERENCE) => *old * (1.0 - if both_positive { value } else { 0.0 }),
                    Some(SUM) => (*old + value).min(1.0),
                    Some(EXCLUSION) => {
                        let pos = u8::from(both_positive) as f32;
                        let overlap = ((1.0 - *old) * value).max(*old * (1.0 - value));
                        pos * overlap + (1.0 - pos) * old.max(value)
                    }
                    _ => value,
                };
            }
        });
    }
    Ok(!children.is_empty())
}

const INVERSE: u32 = 1 << 2;
const UNION: u32 = 1 << 3;
const INTERSECTION: u32 = 1 << 4;
const DIFFERENCE: u32 = 1 << 5;
const EXCLUSION: u32 = 1 << 6;
const SUM: u32 = 1 << 7;
const ROI_PRECEDENCE: [u32; 5] = [UNION, INTERSECTION, DIFFERENCE, SUM, EXCLUSION];

/// Combine full-area children at their own unscaled bounds. An inverted child
/// covers the entire module input extent, with its origin at (0, 0).
pub fn combine_group_full(
    module_extent: [usize; 2],
    children: &[GroupChild<'_>],
) -> Result<Option<(Roi, Vec<f32>)>, BlendError> {
    if children.is_empty() {
        return Ok(None);
    }
    if module_extent.iter().any(|&dim| dim > i32::MAX as usize)
        || children.iter().any(|child| {
            let roi = child.plane.roi;
            roi.scale != 1.0 || roi.width > i32::MAX as usize || roi.height > i32::MAX as usize
        })
    {
        return Err(BlendError::IncompatibleRoi);
    }
    let module = Bounds {
        left: 0,
        top: 0,
        right: module_extent[0] as i64,
        bottom: module_extent[1] as i64,
    };
    let child_bounds = |child: &GroupChild<'_>| {
        if child.state & INVERSE != 0 {
            module
        } else {
            Bounds::from(child.plane.roi)
        }
    };
    let mut bounds = child_bounds(&children[0]);
    for child in &children[1..] {
        let next = child_bounds(child);
        bounds.left = bounds.left.min(next.left);
        bounds.top = bounds.top.min(next.top);
        bounds.right = bounds.right.max(next.right);
        bounds.bottom = bounds.bottom.max(next.bottom);
    }
    let roi = Roi {
        x: bounds.left as i32,
        y: bounds.top as i32,
        width: (bounds.right - bounds.left) as usize,
        height: (bounds.bottom - bounds.top) as usize,
        scale: 1.0,
    };
    let mut output = vec![0.0; roi.area().ok_or(BlendError::BufferSize)?];
    if output.is_empty() {
        return Ok(Some((roi, output)));
    }
    for child in children {
        let op = [UNION | SUM, INTERSECTION, DIFFERENCE, EXCLUSION]
            .into_iter()
            .find(|flag| child.state & flag != 0);
        let covered = child_bounds(child);
        let source = Bounds::from(child.plane.roi);
        let invert = child.state & INVERSE != 0;
        lx_par::par_bands_mut(&mut output, roi.width, 16_384 / roi.width, |start, band| {
            for (row, values) in (start..).zip(band.chunks_exact_mut(roi.width)) {
                let y = bounds.top + row as i64;
                for (column, old) in values.iter_mut().enumerate() {
                    let x = bounds.left + column as i64;
                    if !covered.contains(x, y) {
                        if op.is_none() || op == Some(INTERSECTION) {
                            *old = 0.0;
                        }
                        continue;
                    }
                    let sample = if source.contains(x, y) {
                        let offset = (y - source.top) as usize * child.plane.roi.width
                            + (x - source.left) as usize;
                        child.plane.weights[offset]
                    } else {
                        0.0
                    };
                    let sample = if invert { 1.0 - sample } else { sample };
                    let value = sample * child.opacity;
                    *old = match op {
                        Some(INTERSECTION) => {
                            if *old > 0.0 && sample > 0.0 {
                                old.min(value)
                            } else {
                                0.0
                            }
                        }
                        Some(DIFFERENCE) => {
                            if *old > 0.0 && value > 0.0 {
                                *old * (1.0 - value)
                            } else {
                                *old
                            }
                        }
                        Some(EXCLUSION) if *old > 0.0 && value > 0.0 => {
                            ((1.0 - *old) * value).max(*old * (1.0 - value))
                        }
                        Some(_) => old.max(value),
                        None => value,
                    };
                }
            }
        });
    }
    Ok(Some((roi, output)))
}

#[derive(Clone, Copy)]
struct Bounds {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl Bounds {
    fn contains(self, x: i64, y: i64) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

impl From<Roi> for Bounds {
    fn from(roi: Roi) -> Self {
        let left = i64::from(roi.x);
        let top = i64::from(roi.y);
        Self {
            left,
            top,
            right: left + roi.width as i64,
            bottom: top + roi.height as i64,
        }
    }
}
