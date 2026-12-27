//! GPU coverage and exposure for nested drawn histories.

use crate::gpu::allocation::CheckedBuffer as _;
use std::collections::HashMap;
use std::sync::Arc;

use lx_blend::{BlendMode, Roi, drawn};
use lx_history::{BlendParams, History, StoredForm};

use super::{ExposureHistory, ExposureLayer, ExposureLayers, GpuError, GpuPipe, MaskedExposure};
use crate::gpu::{ColorMaskKernels, Stage};
use crate::masks::{
    MaskGeometry, MaskRender, MaskStage,
    history::{stored_circle, stored_ellipse, stored_group_children, stored_path},
};

pub(in crate::gpu::pipe) struct GroupedCoverage {
    forms: Vec<StoredForm>,
    sensor: [u32; 2],
    crop: [u32; 4],
    roi: Roi,
    buffers: HashMap<i32, wgpu::Buffer>,
}

impl GpuPipe {
    pub(crate) fn try_set_grouped_exposures(
        &mut self,
        history: &History,
        bias: lx_op_exposure::ImageBias,
        sensor: [u32; 2],
        crop: [u32; 4],
        roi: Roi,
    ) -> Result<bool, GpuError> {
        let forms: HashMap<_, _> = history
            .active_forms()
            .iter()
            .map(|form| (form.id, form))
            .collect();
        if forms.is_empty() {
            return Ok(false);
        }
        let committed = ExposureHistory::new(history, bias, None)?;
        let Some((base, local)) = committed.instances.split_first() else {
            return Ok(false);
        };
        if base.priority != 0
            || history
                .blend_params(base)
                .map_err(super::history_error)?
                .mask_mode
                != 0
            || local.is_empty()
        {
            return Ok(false);
        }
        let blends = local
            .iter()
            .map(|id| history.blend_params(id).map_err(super::history_error))
            .collect::<Result<Vec<_>, _>>()?;
        if !blends.iter().all(supported_blend) {
            return Ok(false);
        }
        let stages = [MaskStage {
            instance: 0,
            active: true,
            writes_raster: false,
            input: roi,
            output: roi,
            geometry: MaskGeometry::RawPrepare {
                left: crop[0],
                top: crop[1],
            },
        }];
        let render = MaskRender::new(&stages).map_err(super::history_error)?;
        let transform = render.points_through(0).map_err(super::history_error)?;
        let device = &self.core.device;
        let Some(size) = roi
            .width
            .checked_mul(roi.height)
            .and_then(|pixels| pixels.checked_mul(4))
            .filter(|&bytes| {
                bytes > 0 && bytes <= device.limits().max_storage_buffer_binding_size as usize
            })
        else {
            return Ok(false);
        };
        let kernels = self
            .grouped_mask_kernels
            .get_or_init(|| Arc::new(ColorMaskKernels::new(device)))
            .clone();
        let cached = self.grouped_coverage.as_ref().filter(|cached| {
            cached.forms == history.active_forms()
                && cached.sensor == sensor
                && cached.crop == crop
                && cached.roi == roi
        });
        let reuse_all = cached.is_some_and(|cached| {
            blends
                .iter()
                .all(|blend| cached.buffers.contains_key(&blend.form_id))
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("native drawn mask groups"),
        });
        let mut coverage = GroupCoverage {
            forms,
            buffers: cached.map_or_else(HashMap::new, |cached| cached.buffers.clone()),
            device,
            encoder: &mut encoder,
            kernels: &kernels,
            sensor,
            roi,
            size: size as u64,
            transform,
        };
        let mut layers = Vec::with_capacity(local.len());
        for (blend, &exposure) in blends.iter().zip(&committed.exposures[1..]) {
            let Some(plane) = coverage.render(blend.form_id, &mut Vec::new()) else {
                return Ok(false);
            };
            layers.push(ExposureLayer {
                roi,
                coverage: plane,
                exposures: vec![MaskedExposure {
                    exposure,
                    opacity_percent: blend.opacity,
                }],
                invert: blend.combine & BlendParams::DRAWN_INVERT != 0,
            });
        }
        if !reuse_all {
            coverage
                .buffers
                .retain(|id, _| blends.iter().any(|blend| blend.form_id == *id));
            let buffers = coverage.buffers;
            self.core.queue.submit([encoder.finish()]);
            self.grouped_coverage = Some(GroupedCoverage {
                forms: history.active_forms().to_vec(),
                sensor,
                crop,
                roi,
                buffers,
            });
        }
        self.set_exposure(&committed.exposures[0])?;
        self.native_exposure_layers = Some(ExposureLayers { kernels, layers });
        // Layer exposures are not part of the base exposure key. A grouped
        // drag must rebuild the prefix even when the base exposure is unchanged.
        self.plan.touch(Stage::Exposure);
        Ok(true)
    }
}

fn supported_blend(blend: &BlendParams) -> bool {
    blend.mask_mode == BlendParams::UNIFORM | BlendParams::DRAWN
        && blend.space == 4
        && BlendMode::from_bits(blend.mode) == BlendMode::NORMAL
        && blend.combine & !BlendParams::DRAWN_INVERT == 0
        && blend.opacity.is_finite()
        && [
            blend.parameter,
            blend.feather_radius,
            blend.blur_radius,
            blend.contrast,
            blend.brightness,
            blend.details,
        ]
        .into_iter()
        .all(|value| value == 0.0)
}

struct GroupCoverage<'a, T> {
    forms: HashMap<i32, &'a StoredForm>,
    buffers: HashMap<i32, wgpu::Buffer>,
    device: &'a wgpu::Device,
    encoder: &'a mut wgpu::CommandEncoder,
    kernels: &'a ColorMaskKernels,
    sensor: [u32; 2],
    roi: Roi,
    size: u64,
    transform: T,
}

impl<T: drawn::PointTransform> GroupCoverage<'_, T> {
    fn render(&mut self, id: i32, ancestors: &mut Vec<i32>) -> Option<wgpu::Buffer> {
        if let Some(buffer) = self.buffers.get(&id) {
            return Some(buffer.clone());
        }
        if ancestors.len() >= 64 || ancestors.contains(&id) {
            return None;
        }
        let form = *self.forms.get(&id)?;
        if form.version != 6 {
            return None;
        }
        let bytes = form.points.as_slice();
        let buffer = self.device.checked_buffer(&wgpu::BufferDescriptor {
            label: Some("native drawn coverage"),
            size: self.size,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let (kernels, device, sensor, roi, transform) = (
            self.kernels,
            self.device,
            self.sensor,
            self.roi,
            &self.transform,
        );
        match (form.kind, form.point_count, bytes.len()) {
            (1, 1, 16) => kernels
                .transformed_circle(
                    device,
                    self.encoder,
                    stored_circle(bytes),
                    sensor,
                    roi,
                    transform,
                    &buffer,
                )
                .ok()?,
            (32, 1, 28) => kernels
                .ellipse(
                    device,
                    self.encoder,
                    stored_ellipse(bytes),
                    sensor,
                    roi,
                    transform,
                    &buffer,
                )
                .ok()?,
            (2, count, len) if count.checked_mul(36) == Some(len) => {
                let samples =
                    drawn::path::sample_stored(&stored_path(bytes), sensor, transform).ok()?;
                kernels
                    .path(device, self.encoder, &samples.outline(), roi, &buffer)
                    .ok()?;
            }
            (4, count, len) if count > 0 && count.checked_mul(16) == Some(len) => {
                ancestors.push(id);
                for (child, state, opacity) in stored_group_children(bytes) {
                    if state & !(3 | 4 | 8 | 32) != 0 || !(0.0..=1.0).contains(&opacity) {
                        return None;
                    }
                    let child = self.render(child, ancestors)?;
                    kernels.combine_drawn_group(
                        device,
                        self.encoder,
                        [roi.width as u32, roi.height as u32],
                        &child,
                        &buffer,
                        state,
                        opacity,
                    );
                }
                ancestors.pop();
            }
            _ => return None,
        }
        self.buffers.insert(id, buffer.clone());
        Some(buffer)
    }
}
