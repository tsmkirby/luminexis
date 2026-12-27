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
    /// Commit drawn and, with a camera matrix, parametric exposure instances.
    /// False if one of them needs the CPU.
    pub(crate) fn try_set_grouped_exposures(
        &mut self,
        history: &History,
        bias: lx_op_exposure::ImageBias,
        sensor: [u32; 2],
        crop: [u32; 4],
        roi: Roi,
        matrix: Option<[[f32; 3]; 3]>,
    ) -> Result<bool, GpuError> {
        let forms: HashMap<_, _> = history
            .active_forms()
            .iter()
            .map(|form| (form.id, form))
            .collect();
        if forms.is_empty() && matrix.is_none() {
            return Ok(false);
        }
        let committed = ExposureHistory::new(history, bias, matrix)?;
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
        let precise = self.core.device.features().contains(wgpu::Features::SHADER_F64);
        if !blends.iter().all(|blend| supported_blend(blend, matrix.is_some(), precise)) {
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
                .all(|blend| !is_drawn(blend) || cached.buffers.contains_key(&blend.form_id))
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
        let mut parametric = None;
        for (blend, &exposure) in blends.iter().zip(&committed.exposures[1..]) {
            let inclusive = blend.combine & BlendParams::INCLUSIVE != 0;
            let plane = if is_drawn(blend) {
                match coverage.render(blend.form_id, &mut Vec::new()) {
                    Some(plane) => plane,
                    None => return Ok(false),
                }
            } else {
                device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("mask without a drawn form"),
                    contents: bytemuck::cast_slice(&[if inclusive { 0.0f32 } else { 1.0 }; 4]),
                    usage: wgpu::BufferUsages::STORAGE,
                })
            };
            let ranges = is_parametric(blend).then(|| {
                parametric.get_or_insert_with(|| [
                    ColorMaskKernels::prepare_rgb_profile(device, committed.profile.as_ref()),
                    device.checked_buffer(&wgpu::BufferDescriptor {
                        label: Some("native parametric weights"),
                        size: size as u64,
                        usage: wgpu::BufferUsages::STORAGE,
                        mapped_at_creation: false,
                    }),
                ]);
                (lx_blend::ranges::Parameters { flags: blend.channel_flags, points: blend.ranges, boosts: blend.boosts },
                 lx_blend::rgb_mask::MaskSettings {
                    opacity_percent: blend.opacity, conditional: true, inclusive,
                    invert: blend.combine & BlendParams::INVERT != 0,
                })
            });
            layers.push(ExposureLayer {
                roi,
                coverage: plane,
                exposures: vec![MaskedExposure {
                    exposure,
                    // The weights of the ranges include the opacity.
                    opacity_percent: if ranges.is_some() { 100.0 } else { blend.opacity },
                }],
                invert: blend.combine & BlendParams::DRAWN_INVERT != 0,
                ranges,
            });
        }
        if !reuse_all {
            coverage
                .buffers
                .retain(|id, _| blends.iter().any(|blend| is_drawn(blend) && blend.form_id == *id));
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
        self.native_exposure_layers = Some(ExposureLayers { kernels, layers, parametric });
        // Layer exposures are not part of the base exposure key. A grouped
        // drag must rebuild the prefix even when the base exposure is unchanged.
        self.plan.touch(Stage::Exposure);
        Ok(true)
    }
}

fn is_drawn(blend: &BlendParams) -> bool {
    blend.mask_mode & BlendParams::DRAWN != 0
}

fn is_parametric(blend: &BlendParams) -> bool {
    blend.mask_mode & BlendParams::PARAMETRIC != 0
}

fn supported_blend(blend: &BlendParams, matrix: bool, precise: bool) -> bool {
    // Input ranges only. Those of the output would need the processed picture.
    const OUTPUT_RANGES: u32 = 0x70f0;
    const PERCEPTUAL: u32 = 0x0700;
    let mode = if is_parametric(blend) {
        matrix
            && blend.mask_mode & !BlendParams::DRAWN == BlendParams::UNIFORM | BlendParams::PARAMETRIC
            && blend.combine & !(BlendParams::INVERT | BlendParams::INCLUSIVE) == 0
            && blend.channel_flags & OUTPUT_RANGES == 0
            && (precise || blend.channel_flags & PERCEPTUAL == 0)
    } else {
        blend.mask_mode == BlendParams::UNIFORM | BlendParams::DRAWN
            && blend.combine & !BlendParams::DRAWN_INVERT == 0
    };
    mode
        && blend.space == 4
        && BlendMode::from_bits(blend.mode) == BlendMode::NORMAL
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::NativeOptions;
    use lx_history::{Instance, LoadOptions};

    /// CIE Lab, whose plain distance is within 1.5 of the CIEDE2000 difference.
    fn lab(matrix: &[[f32; 3]; 3], rgb: &[f32]) -> [f64; 3] {
        let [x, y, z] = std::array::from_fn(|i| {
            let white: f64 = matrix[i].iter().map(|&v| f64::from(v)).sum();
            let t = (0..3).map(|j| f64::from(matrix[i][j]) * f64::from(rgb[j])).sum::<f64>() / white;
            if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 }
        });
        [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
    }

    /// The masks the device draws are those of the CPU.
    #[test]
    fn device_masks_match_the_cpu() {
        let circle = StoredForm {
            id: 7, kind: 1, name: String::new(), version: 6, point_count: 1,
            points: [0.5f32, 0.45, 0.2, 0.15].into_iter().flat_map(f32::to_le_bytes).collect(),
            source: [0; 8],
        };
        let [width, height] = [147u32, 127];
        let mosaic: Vec<_> = (0..width * height)
            .map(|i| 0.02 + (i / width * 3 + i % width * 2) as f32 / 900.0 + (i * 7919 % 97) as f32 / 1500.0)
            .collect();
        let roi = Roi { x: 0, y: 0, width: width as usize, height: height as usize, scale: 1.0 };
        let bias = lx_op_exposure::ImageBias { exposure_bias: None, highlight_preservation: 0.0 };
        let matrix = [[0.6, 0.2, 0.15], [0.25, 0.7, 0.05], [0.02, 0.1, 0.7]];
        let mut pipe = GpuPipe::new().expect("offscreen GPU");
        pipe.upload_native_bayer(&mosaic, width, height, 0x94949494, 1.0, NativeOptions::default()).unwrap();
        let precise = pipe.core.device.features().contains(wgpu::Features::SHADER_F64);

        let (drawn, ranged) = (BlendParams::DRAWN, BlendParams::PARAMETRIC);
        let range = [0.1f32, 0.2, 0.35, 0.5];
        // Mask mode, combine, active channels, inverted channels.
        let mut cases = vec![
            (drawn, 0, 0u32, 0u32),
            (drawn, BlendParams::DRAWN_INVERT, 0, 0),
            (ranged, 0, 0, 0),
            (ranged, 0, 0, 1),
        ];
        for mode in [ranged, ranged | drawn] {
            for combine in [0, BlendParams::INVERT, BlendParams::INCLUSIVE, BlendParams::INVERT | BlendParams::INCLUSIVE] {
                cases.extend([(mode, combine, 0x1, 0), (mode, combine, 0xe, 0x4)]);
                if precise { cases.push((mode, combine, 0x700, 0x200)); }
            }
        }
        for (mode, combine, active, inverted) in cases {
            let mut history = History::load(
                lx_history::ImageMetadata { raw: true, raw_prepare: true, matrix_correction: true, ..Default::default() },
                LoadOptions::default(),
            ).unwrap();
            // Two instances: the second reads what the first one wrote.
            for (exposure, opacity) in [(1.0, 80.0), (-0.6, 100.0)] {
                let mut blend = history.blend_params(&Instance::base("exposure")).unwrap();
                blend.mask_mode = BlendParams::UNIFORM | mode;
                blend.space = 4;
                blend.mode = 0x18;
                blend.combine = combine;
                blend.opacity = opacity;
                blend.form_id = if mode & drawn != 0 { circle.id } else { 0 };
                blend.channel_flags = active | inverted << 16;
                for channel in 0..11 { blend.ranges[channel] = range; }
                let id = history
                    .add_masked_instance("exposure", "mask".into(), None, &blend, std::slice::from_ref(&circle))
                    .unwrap();
                history.set_instance_param(&id, "exposure", exposure).unwrap();
            }
            pipe.native_exposure_layers = None;
            pipe.set_native_exposure_history(Some(&history), bias, Some(matrix)).unwrap();
            let (expected, _) = pipe.capture_native_pre_mixer().unwrap();
            pipe.set_native_exposure_history(None, bias, None).unwrap();
            assert!(pipe.try_set_grouped_exposures(&history, bias, [width, height], [0; 4], roi, Some(matrix)).unwrap());
            let (actual, _) = pipe.capture_native_pre_mixer().unwrap();
            let error = expected.data.iter().zip(&actual.data).enumerate()
                .filter(|(i, _)| i % 4 != 3)
                .map(|(_, (a, b))| (a - b).abs()).fold(0.0f32, f32::max);
            // Lightness, chroma and hue go through a power of 134, so a hue range on
            // near-greys may pass 1e-5. There the colour difference decides.
            let difference = expected.data.chunks_exact(4).zip(actual.data.chunks_exact(4))
                .map(|(a, b)| {
                    let (a, b) = (lab(&matrix, a), lab(&matrix, b));
                    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
                })
                .fold(0.0, f64::max);
            let case = format!("mode {mode} combine {combine} channels {active:#x}/{inverted:#x}: {error:e}, colour {difference:.4}");
            eprintln!("{case}");
            assert!(error <= 1e-5 || active & 0x700 != 0 && difference < 0.3, "{case}");
        }
    }
}
