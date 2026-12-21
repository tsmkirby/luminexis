// SPDX-License-Identifier: GPL-3.0-or-later
//! Masked exposure instances at the native graph's exposure stage.

use super::GpuPipe;
use crate::gpu::{ColorMaskKernels, ColorMaskRegion, GpuError, Stage};
use lx_blend::{MaskPlane, Roi, drawn::circle::Circle};
use wgpu::util::DeviceExt;

#[derive(Clone, Copy)]
pub struct MaskedExposure {
    pub exposure: lx_op_exposure::Data,
    pub opacity_percent: f32,
}

/// Additional exposure instances evaluated in order after global exposure.
/// Coverage is shared by all instances and registered after flip and before crop.
pub struct NativeExposureLayer<'a> {
    pub coverage: NativeExposureMask<'a>,
    pub exposures: &'a [MaskedExposure],
}

#[derive(Clone, Copy)]
pub enum NativeExposureMask<'a> {
    Plane(MaskPlane<'a>),
    /// A circle expressed in the exposure stage's coordinates.
    Circle {
        circle: Circle,
        image_size: [u32; 2],
        roi: Roi,
    },
}

impl NativeExposureMask<'_> {
    fn roi(self) -> Roi {
        match self {
            Self::Plane(plane) => plane.roi(),
            Self::Circle { roi, .. } => roi,
        }
    }
}

struct ExposureLayer {
    roi: Roi,
    coverage: wgpu::Buffer,
    exposures: Vec<MaskedExposure>,
}

pub(super) struct ExposureLayers {
    kernels: ColorMaskKernels,
    layers: Vec<ExposureLayer>,
}

impl GpuPipe {
    /// Commit exposure layers for the current native source. An empty slice clears them.
    pub fn set_native_exposure_layers(
        &mut self,
        layers: &[NativeExposureLayer<'_>],
    ) -> Result<(), GpuError> {
        if self.native.is_none() {
            return Err(GpuError::Message(
                "exposure layers require a native RAW source".into(),
            ));
        }
        let current = self.native_exposure_layers.as_ref();
        let active: Vec<_> = layers
            .iter()
            .filter(|layer| !layer.exposures.is_empty())
            .collect();
        if active.is_empty() {
            self.native_exposure_layers = None;
            self.plan.touch(Stage::Exposure);
            return Ok(());
        }
        let new_kernels = current
            .is_none()
            .then(|| ColorMaskKernels::new(&self.core.device));
        let kernels = current
            .map(|current| &current.kernels)
            .or(new_kernels.as_ref())
            .unwrap();
        let mut uploaded = Vec::with_capacity(active.len());
        let device = &self.core.device;
        let mut encoder = device.create_command_encoder(&Default::default());
        for layer in active {
            let roi = layer.coverage.roi();
            let size = roi
                .width
                .checked_mul(roi.height)
                .and_then(|count| count.checked_mul(4))
                .filter(|&size| {
                    size > 0 && size <= device.limits().max_storage_buffer_binding_size as usize
                });
            if roi.x != 0
                || roi.y != 0
                || !roi.scale.is_finite()
                || roi.scale <= 0.0
                || layer.exposures.iter().any(|instance| {
                    let (black, scale) = lx_op_exposure::black_scale(&instance.exposure);
                    instance.exposure.deflicker
                        || !black.is_finite()
                        || !scale.is_finite()
                        || !instance.opacity_percent.is_finite()
                })
            {
                return Err(GpuError::Message(
                    "invalid native exposure layer mask or exposure".into(),
                ));
            }
            let size =
                size.ok_or_else(|| GpuError::Message("invalid native exposure mask size".into()))?;
            let coverage = match layer.coverage {
                NativeExposureMask::Plane(plane) => {
                    if plane
                        .weights()
                        .iter()
                        .any(|weight| !(0.0..=1.0).contains(weight))
                    {
                        return Err(GpuError::Message(
                            "invalid native exposure mask coverage".into(),
                        ));
                    }
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("native exposure layer mask"),
                        contents: bytemuck::cast_slice(plane.weights()),
                        usage: wgpu::BufferUsages::STORAGE,
                    })
                }
                NativeExposureMask::Circle {
                    circle,
                    image_size,
                    roi,
                } => {
                    let coverage = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("native exposure circle mask"),
                        size: size as u64,
                        usage: wgpu::BufferUsages::STORAGE,
                        mapped_at_creation: false,
                    });
                    kernels
                        .circle(device, &mut encoder, circle, image_size, roi, &coverage)
                        .map_err(|_| {
                            GpuError::Message("invalid native exposure circle geometry".into())
                        })?;
                    coverage
                }
            };
            uploaded.push(ExposureLayer {
                roi,
                coverage,
                exposures: layer.exposures.to_vec(),
            });
        }
        self.core.queue.submit([encoder.finish()]);
        let kernels = new_kernels
            .or_else(|| {
                self.native_exposure_layers
                    .take()
                    .map(|current| current.kernels)
            })
            .expect("mask pipelines were used to commit the layers");
        self.native_exposure_layers = Some(ExposureLayers {
            kernels,
            layers: uploaded,
        });
        self.plan.touch(Stage::Exposure);
        Ok(())
    }
}

impl ExposureLayers {
    pub(super) fn check_registration(
        &self,
        width: u32,
        height: u32,
        scale: f32,
    ) -> Result<(), GpuError> {
        if self.layers.iter().any(|layer| {
            layer.roi.width != width as usize
                || layer.roi.height != height as usize
                || layer.roi.scale != scale
        }) {
            return Err(GpuError::Message(
                "exposure layer mask ROI differs from the native exposure stage".into(),
            ));
        }
        Ok(())
    }

    pub(super) fn encode(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        [width, height, stride]: [u32; 3],
        image: &wgpu::Buffer,
    ) {
        let region = ColorMaskRegion {
            extent: [width, height],
            input_offset: [0, 0],
            input_stride: stride,
            output_stride: stride,
        };
        for layer in &self.layers {
            for instance in &layer.exposures {
                self.kernels.masked_exposure(
                    device,
                    encoder,
                    region,
                    image,
                    &layer.coverage,
                    instance.exposure,
                    instance.opacity_percent,
                );
            }
        }
    }
}
