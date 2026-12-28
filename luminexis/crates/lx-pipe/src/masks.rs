//! Registered CPU mask transport through an ordered native render.

use std::collections::HashMap;
use std::sync::Arc;

use lx_blend::drawn::PointTransform;
use lx_blend::{BlendError, MaskPlane, Roi};

pub mod history;

/// The committed geometry, with the full buffer metadata used by its point hook.
pub enum MaskGeometry<'a> {
    None,
    /// Unit-scale rawprepare point offset. Raster producers start after it.
    RawPrepare {
        left: u32,
        top: u32,
    },
    Ashift(lx_op_ashift::Warp),
    RotatePixels {
        data: lx_op_rotatepixels::Committed,
        buffer_scale: f32,
        input_scale: f32,
    },
    Lens {
        data: &'a lx_op_lens::LensCorrection,
        pipe: lx_op_lens::Pipe,
    },
    Flip {
        orientation: i32,
        buffer_dimensions: [i32; 2],
    },
    Crop {
        data: lx_op_crop::Data,
        buffer: lx_op_crop::Roi,
        pipe: lx_op_crop::Pipe,
    },
}

impl MaskGeometry<'_> {
    fn transform(&self, points: &mut [[f32; 2]], backward: bool) {
        match *self {
            Self::None => {}
            Self::RawPrepare { left, top } => {
                for point in points {
                    if backward {
                        point[0] += left as f32;
                        point[1] += top as f32;
                    } else {
                        point[0] -= left as f32;
                        point[1] -= top as f32;
                    }
                }
            }
            Self::RotatePixels {
                data,
                buffer_scale,
                input_scale,
            } => {
                if backward {
                    data.distort_backtransform(points, buffer_scale, input_scale);
                } else {
                    data.distort_transform(points, buffer_scale, input_scale);
                }
            }
            Self::Lens { data, pipe } => {
                if backward {
                    data.distort_backtransform(pipe, points);
                } else {
                    data.distort_transform(pipe, points);
                }
            }
            Self::Ashift(warp) => {
                if backward { warp.distort_backtransform(points); }
                else { warp.distort_transform(points); }
            }
            Self::Flip {
                orientation,
                buffer_dimensions: [width, height],
            } => {
                let transform = if backward {
                    lx_op_flip::distort_backtransform
                } else {
                    lx_op_flip::distort_transform
                };
                transform(orientation, width, height, points.as_flattened_mut());
            }
            Self::Crop { data, buffer, pipe } => {
                let transform = if backward {
                    lx_op_crop::distort_backtransform
                } else {
                    lx_op_crop::distort_transform
                };
                transform(&data, &buffer, pipe, points.as_flattened_mut());
            }
        }
    }

    fn distort(&self, input: &[f32], ri: Roi, ro: Roi) -> Result<Vec<f32>, MaskTransportError> {
        let iw = i32::try_from(ri.width).map_err(|_| MaskTransportError::Registration)?;
        let ih = i32::try_from(ri.height).map_err(|_| MaskTransportError::Registration)?;
        let ow = i32::try_from(ro.width).map_err(|_| MaskTransportError::Registration)?;
        let oh = i32::try_from(ro.height).map_err(|_| MaskTransportError::Registration)?;
        let area = ro
            .width
            .checked_mul(ro.height)
            .ok_or(MaskTransportError::Registration)?;
        let mut output = vec![0.0; area];
        let error = |_| MaskTransportError::Distortion;
        match *self {
            Self::None => unreachable!(),
            Self::RawPrepare { .. } => return Err(MaskTransportError::MissingDistortion),
            Self::RotatePixels { .. } => {
                let roi = lx_op_rotatepixels::Roi::new(ro.x, ro.y, ow, oh, ro.scale);
                lx_op_rotatepixels::distort_mask(&mut output, roi)
                    .map_err(|_| MaskTransportError::Distortion)?;
            }
            Self::Lens { data, pipe } => {
                let ri = lx_op_lens::Roi::new(ri.x, ri.y, iw, ih, ri.scale);
                let ro = lx_op_lens::Roi::new(ro.x, ro.y, ow, oh, ro.scale);
                data.distort_mask(pipe, input, ri, &mut output, ro)
                    .map_err(error)?;
            }
            Self::Ashift(warp) => {
                let ri = lx_op_ashift::Roi::new(ri.x, ri.y, iw, ih, ri.scale);
                let ro = lx_op_ashift::Roi::new(ro.x, ro.y, ow, oh, ro.scale);
                warp.distort_mask(input, ri, &mut output, ro, lx_op_ashift::DEFAULT_WARP_FILTER)
                    .map_err(|_| MaskTransportError::Distortion)?;
            }
            Self::Flip { orientation, .. } => {
                let rect = lx_op_flip::Rect::new(iw, ih);
                if rect.swapped(orientation) != lx_op_flip::Rect::new(ow, oh) {
                    return Err(MaskTransportError::Registration);
                }
                lx_op_flip::distort_mask(orientation, rect, input, &mut output)
                    .map_err(|_| MaskTransportError::Distortion)?;
            }
            Self::Crop { .. } => {
                let ri = lx_op_crop::Roi::with_scale(ri.x, ri.y, iw, ih, ri.scale);
                let ro = lx_op_crop::Roi::with_scale(ro.x, ro.y, ow, oh, ro.scale);
                lx_op_crop::distort_mask(input, &ri, &mut output, &ro)
                    .map_err(|_| MaskTransportError::Distortion)?;
            }
        }
        Ok(output)
    }
}

pub type MaskInstance = u64;
pub type RasterMaskId = i32;

/// One instance in processing order. Use `active` after resolving the pipe's
/// enabled state and tag filtering. The ROIs describe the actual processed tile.
pub struct MaskStage<'a> {
    pub instance: MaskInstance,
    pub active: bool,
    pub writes_raster: bool,
    pub input: Roi,
    pub output: Roi,
    pub geometry: MaskGeometry<'a>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MaskTransportError {
    DuplicateInstance,
    UnknownInstance,
    Registration,
    MissingDistortion,
    Distortion,
}

impl std::fmt::Display for MaskTransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::DuplicateInstance => "duplicate mask stage instance",
            Self::UnknownInstance => "unknown mask stage instance",
            Self::Registration => "mask plane does not match stage registration",
            Self::MissingDistortion => "stage changes its ROI without a mask distortion hook",
            Self::Distortion => "mask distortion failed",
        })
    }
}

impl std::error::Error for MaskTransportError {}

#[derive(Clone)]
pub struct RasterMask {
    roi: Roi,
    weights: Arc<[f32]>,
}

impl RasterMask {
    pub fn plane(&self) -> MaskPlane<'_> {
        MaskPlane::new(self.roi, &self.weights).expect("validated raster registration")
    }
}

/// Owns published and transformed planes for one render and tile. Create a new
/// render when the stage sequence, parameters or processed ROIs change.
pub struct MaskRender<'a> {
    stages: &'a [MaskStage<'a>],
    indices: HashMap<MaskInstance, usize>,
    published: HashMap<(usize, RasterMaskId), RasterMask>,
    distorted: HashMap<(usize, RasterMaskId, usize), RasterMask>,
}

impl<'a> MaskRender<'a> {
    pub fn new(stages: &'a [MaskStage<'a>]) -> Result<Self, MaskTransportError> {
        let mut indices = HashMap::with_capacity(stages.len());
        for (index, stage) in stages.iter().enumerate() {
            if indices.insert(stage.instance, index).is_some() {
                return Err(MaskTransportError::DuplicateInstance);
            }
        }
        Ok(Self {
            stages,
            indices,
            published: HashMap::new(),
            distorted: HashMap::new(),
        })
    }

    /// Compose points through the blend piece inclusively, in either direction.
    pub fn points_through(
        &self,
        instance: MaskInstance,
    ) -> Result<impl PointTransform + 'a, MaskTransportError> {
        let end = self.index(instance)?;
        Ok(MaskPoints(&self.stages[..=end]))
    }

    /// Publish the exact stored plane. Replacing it invalidates its derived planes.
    pub fn publish(
        &mut self,
        source: MaskInstance,
        id: RasterMaskId,
        roi: Roi,
        weights: Arc<[f32]>,
    ) -> Result<(), MaskTransportError> {
        let source = self.index(source)?;
        let stage = &self.stages[source];
        if stage.output != roi || MaskPlane::new(roi, &weights).is_err() {
            return Err(MaskTransportError::Registration);
        }
        self.evict_distorted(source, id);
        if stage.active && stage.writes_raster {
            self.published
                .insert((source, id), RasterMask { roi, weights });
        }
        Ok(())
    }

    pub fn remove(
        &mut self,
        source: MaskInstance,
        id: RasterMaskId,
    ) -> Result<(), MaskTransportError> {
        let source = self.index(source)?;
        self.published.remove(&(source, id));
        self.evict_distorted(source, id);
        Ok(())
    }

    /// Read from an earlier module instance, including the consumer's distortion.
    /// Missing, inactive and forward references have no mask.
    pub fn raster(
        &mut self,
        source: MaskInstance,
        id: RasterMaskId,
        consumer: MaskInstance,
    ) -> Result<Option<RasterMask>, MaskTransportError> {
        let consumer = self.index(consumer)?;
        let Some(&source) = self.indices.get(&source).filter(|&&i| i < consumer) else {
            return Ok(None);
        };
        let Some(mut mask) = self.published.get(&(source, id)).cloned() else {
            return Ok(None);
        };
        let mut start = source + 1;
        for index in (start..=consumer).rev() {
            if let Some(cached) = self.distorted.get(&(source, id, index)) {
                start = index + 1;
                mask = cached.clone();
                break;
            }
        }
        for index in start..=consumer {
            let step = &self.stages[index];
            if !step.active {
                continue;
            }
            if matches!(step.geometry, MaskGeometry::None) {
                if step.input != step.output {
                    return Err(MaskTransportError::MissingDistortion);
                }
                continue;
            }
            if (mask.roi.width, mask.roi.height) != (step.input.width, step.input.height) {
                return Err(MaskTransportError::Registration);
            }
            let weights = step
                .geometry
                .distort(&mask.weights, step.input, step.output)?;
            mask = RasterMask {
                roi: step.output,
                weights: weights.into(),
            };
            self.distorted.insert((source, id, index), mask.clone());
        }
        let roi = self.stages[consumer].output;
        if (mask.roi.width, mask.roi.height) != (roi.width, roi.height) {
            return Err(MaskTransportError::Registration);
        }
        mask.roi = roi;
        Ok(Some(mask))
    }

    fn index(&self, instance: MaskInstance) -> Result<usize, MaskTransportError> {
        self.indices
            .get(&instance)
            .copied()
            .ok_or(MaskTransportError::UnknownInstance)
    }

    fn evict_distorted(&mut self, source: usize, id: RasterMaskId) {
        self.distorted
            .retain(|&(producer, mask, _), _| (producer, mask) != (source, id));
    }
}

struct MaskPoints<'a>(&'a [MaskStage<'a>]);

impl PointTransform for MaskPoints<'_> {
    fn forward(&self, points: &mut [[f32; 2]]) -> bool {
        for stage in self.0.iter().filter(|stage| stage.active) {
            stage.geometry.transform(points, false);
        }
        true
    }

    fn backward(&self, points: &mut [[f32; 2]]) -> bool {
        for stage in self.0.iter().rev().filter(|stage| stage.active) {
            stage.geometry.transform(points, true);
        }
        true
    }
}

/// Apply the consuming instance's raster inversion and opacity. An unavailable
/// source produces zero coverage, independently of inversion.
pub fn prepare_raster(
    output: &mut [f32],
    roi: Roi,
    raster: Option<MaskPlane<'_>>,
    opacity_percent: f32,
    invert: bool,
) -> Result<(), BlendError> {
    MaskPlane::new(roi, output)?;
    if let Some(source) = raster {
        if source.roi() != roi {
            return Err(BlendError::IncompatibleRoi);
        }
        output.copy_from_slice(source.weights());
        lx_blend::raw::prepare_mask(output, opacity_percent, invert);
    } else {
        output.fill(0.0);
    }
    Ok(())
}
