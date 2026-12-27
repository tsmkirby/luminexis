// SPDX-License-Identifier: GPL-3.0-or-later
//! Masked exposure instances at the native graph's exposure stage.

use crate::gpu::allocation::CheckedBuffer as _;
mod grouped;
pub(super) use grouped::GroupedCoverage;

use super::GpuPipe;
use crate::gpu::{ColorMaskKernels, ColorMaskRegion, GpuError, Stage};
use crate::masks::{
    MaskGeometry, MaskStage,
    history::{BlendStage, HistoryMasks},
};
use lx_blend::{MaskPlane, Roi, drawn::circle::Circle};
use lx_blend::{mask_profile::MaskProfile, rgb_mask::RgbMaskSpace};
use lx_history::{BlendParams, History, Instance};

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
    invert: bool,
    /// Ranges of the stage's input that narrow the coverage.
    ranges: Option<(lx_blend::ranges::Parameters, lx_blend::rgb_mask::MaskSettings)>,
}

pub(super) struct ExposureLayers {
    kernels: std::sync::Arc<ColorMaskKernels>,
    layers: Vec<ExposureLayer>,
    /// The RGB profile and the weights of a layer with ranges.
    parametric: Option<[wgpu::Buffer; 2]>,
}

pub(super) struct ExposureHistory {
    history: History,
    instances: Vec<Instance>,
    exposures: Vec<lx_op_exposure::Data>,
    profile: Option<MaskProfile<'static>>,
}

impl GpuPipe {
    /// Use history for the post-flip native exposure checkpoint, including the base
    /// instance. The optional matrix maps the checkpoint's linear camera RGB to XYZ D50.
    /// Passing no history restores the ordinary exposure control.
    pub fn set_native_exposure_history(
        &mut self,
        history: Option<&History>,
        bias: lx_op_exposure::ImageBias,
        camera_matrix: Option<[[f32; 3]; 3]>,
    ) -> Result<(), GpuError> {
        let native = self.native.as_mut().ok_or_else(|| {
            GpuError::Message("exposure history requires a native RAW source".into())
        })?;
        if history.is_some() && self.native_exposure_layers.is_some() {
            return Err(GpuError::Message(
                "clear the native exposure layers before committing history".into(),
            ));
        }
        native.exposure_history = history
            .map(|history| ExposureHistory::new(history, bias, camera_matrix))
            .transpose()?;
        self.plan.touch(Stage::Exposure);
        Ok(())
    }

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
        if !active.is_empty()
            && self
                .native
                .as_ref()
                .is_some_and(|native| native.exposure_history.is_some())
        {
            return Err(GpuError::Message(
                "clear the native exposure history before committing layers".into(),
            ));
        }
        if active.is_empty() {
            self.native_exposure_layers = None;
            self.plan.touch(Stage::Exposure);
            return Ok(());
        }
        let new_kernels = current
            .is_none()
            .then(|| std::sync::Arc::new(ColorMaskKernels::new(&self.core.device)));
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
                    device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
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
                    let coverage = device.checked_buffer(&wgpu::BufferDescriptor {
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
                invert: false,
                ranges: None,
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
            parametric: None,
        });
        self.plan.touch(Stage::Exposure);
        Ok(())
    }
}

impl ExposureHistory {
    fn new(
        history: &History,
        bias: lx_op_exposure::ImageBias,
        matrix: Option<[[f32; 3]; 3]>,
    ) -> Result<Self, GpuError> {
        let order = history.order();
        let position = |op| order.position(&Instance::base(op));
        let start = position("flip")
            .ok_or_else(|| GpuError::Message("history is missing flip order".into()))?;
        let end = ["toneequal", "crop", "colorin"]
            .into_iter()
            .filter_map(position)
            .min()
            .ok_or_else(|| GpuError::Message("history is missing post-exposure order".into()))?;
        if history.import_issues().iter().any(|issue| {
            matches!(issue, lx_history::HistoryError::UnsupportedVersion { operation, .. }
                if operation == "blend" || operation == "exposure")
        }) {
            return Err(GpuError::Message(
                "history contains an unsupported exposure or blend version".into(),
            ));
        }
        let mut instances = Vec::new();
        let mut exposures = Vec::new();
        for instance in order
            .entries()
            .iter()
            .filter(|id| id.operation == "exposure")
        {
            let state = history.effective(instance).map_err(history_error)?;
            if !state.enabled {
                continue;
            }
            let index = order.position(instance).unwrap();
            if index <= start || index >= end {
                return Err(GpuError::Message(
                    "exposure is outside the native post-flip checkpoint".into(),
                ));
            }
            let blend = history.blend_params(instance).map_err(history_error)?;
            let blended = blend.mask_mode & BlendParams::UNIFORM != 0;
            let conditional = blended && blend.mask_mode & BlendParams::PARAMETRIC != 0;
            if blended && (!matches!(blend.space, 3 | 4) || blend.details.abs() > 1e-6) {
                return Err(GpuError::Message(
                    "exposure history requires RGB blending without a details source".into(),
                ));
            }
            if blended
                && blend
                    .raster_source
                    .as_ref()
                    .is_some_and(|source| source.operation != "exposure")
            {
                return Err(GpuError::Message(
                    "native exposure history only has exposure raster producers".into(),
                ));
            }
            if conditional
                && blend.space == 4
                && blend.channel_flags & 0x77ff != 0
                && matrix.is_none()
            {
                return Err(GpuError::Message(
                    "scene parametric exposure requires a camera profile matrix".into(),
                ));
            }
            if conditional && blend.space == 3 && blend.channel_flags & 0x11 != 0 {
                return Err(GpuError::Message(
                    "display parametric gray requires the native work profile".into(),
                ));
            }
            let bytes = &state.params;
            if bytes.len() != 28 {
                return Err(GpuError::Message(
                    "invalid version-7 exposure record".into(),
                ));
            }
            let word = |offset| <[u8; 4]>::try_from(&bytes[offset..offset + 4]).unwrap();
            let f = |offset| f32::from_le_bytes(word(offset));
            let params = lx_op_exposure::Params {
                mode: i32::from_le_bytes(word(0)),
                black: f(4),
                exposure: f(8),
                deflicker_percentile: f(12),
                deflicker_target_level: f(16),
                compensate_exposure_bias: i32::from_le_bytes(word(20)) != 0,
                compensate_hilite_pres: i32::from_le_bytes(word(24)) != 0,
            };
            if params.mode != 0 {
                return Err(GpuError::Message(
                    "native exposure history requires manual exposure".into(),
                ));
            }
            let data = lx_op_exposure::commit_params(&params, bias, true, 4, false);
            let (black, gain) = lx_op_exposure::black_scale(&data);
            if !black.is_finite() || !gain.is_finite() {
                return Err(GpuError::Message(
                    "invalid committed history exposure".into(),
                ));
            }
            instances.push(instance.clone());
            exposures.push(data);
        }
        Ok(Self {
            history: history.clone(),
            instances,
            exposures,
            profile: matrix.map(|matrix| MaskProfile::new(matrix, [None; 3])),
        })
    }

    pub(super) fn render(
        &self,
        pipe: &GpuPipe,
        image_size: [u32; 2],
        scale: f32,
        geometry: Vec<(&str, MaskGeometry<'_>)>,
    ) -> Result<(), GpuError> {
        let images = pipe.images.as_ref().expect("native exposure image");
        let roi = Roi {
            x: 0,
            y: 0,
            width: pipe.width as usize,
            height: pipe.height as usize,
            scale,
        };
        let area = roi.width * roi.height;
        let mut instances = Vec::new();
        let mut stages = Vec::new();
        for (op, geometry) in geometry {
            instances.push(Instance::base(op));
            stages.push(MaskStage {
                instance: stages.len() as u64,
                active: true,
                writes_raster: false,
                input: roi,
                output: roi,
                geometry,
            });
        }
        let prefix = instances.len();
        for instance in &self.instances {
            instances.push(instance.clone());
            stages.push(MaskStage {
                instance: stages.len() as u64,
                active: true,
                writes_raster: true,
                input: roi,
                output: roi,
                geometry: MaskGeometry::None,
            });
        }
        if self.instances.is_empty() {
            pipe.restore_native_exposure();
            return Ok(());
        }
        let mut masks = HistoryMasks::new(&self.history, image_size, &stages, &instances)
            .map_err(history_error)?;
        let pitch = pipe.stride as usize * 4;
        let row = roi.width * 4;
        let mut input = super::with_readback(
            &pipe.core,
            images.source.as_ref().expect("native exposure source"),
            images.f32_bytes,
            |mapped| {
                bytemuck::cast_slice::<_, f32>(mapped)
                    .chunks_exact(pitch)
                    .take(roi.height)
                    .flat_map(|padded| padded[..row].iter().copied())
                    .collect::<Vec<_>>()
            },
        )?;
        let mut output = vec![0.0; input.len()];
        for (instance, data) in instances[prefix..].iter().zip(&self.exposures) {
            masks
                .process(
                    instance,
                    BlendStage {
                        input: &input,
                        output: &mut output,
                        input_scale: 1.0,
                        scene: RgbMaskSpace::Scene(self.profile.as_ref()),
                        display: RgbMaskSpace::Display(None),
                        details: None,
                    },
                    |input, output| lx_op_exposure::process(data, input, area, 4, output),
                )
                .map_err(history_error)?;
            std::mem::swap(&mut input, &mut output);
        }
        let mut padded = vec![0.0; pitch * roi.height];
        for (source, dest) in input.chunks_exact(row).zip(padded.chunks_exact_mut(pitch)) {
            dest[..row].copy_from_slice(source);
        }
        pipe.core
            .queue
            .write_buffer(&images.exposure, 0, bytemuck::cast_slice(&padded));
        Ok(())
    }
}

fn history_error(error: impl std::fmt::Display) -> GpuError {
    GpuError::Message(format!("native exposure history: {error}"))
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
            let mut coverage = &layer.coverage;
            if let (Some((ranges, settings)), Some([profile, weights])) = (&layer.ranges, &self.parametric) {
                // The ranges read the input only, so the picture stands in for the processed one.
                self.kernels.rgb_mask(device, encoder, region, ranges, *settings, profile, true,
                    image, image, coverage, weights).expect("ranges were checked at commit");
                coverage = weights;
            }
            for instance in &layer.exposures {
                self.kernels.masked_exposure(
                    device,
                    encoder,
                    region,
                    image,
                    coverage,
                    instance.exposure,
                    instance.opacity_percent,
                    layer.invert,
                );
            }
        }
    }
}
