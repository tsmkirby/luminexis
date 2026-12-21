// SPDX-License-Identifier: GPL-3.0-or-later
//! Resident color and mask kernels operating on registered GPU buffers.

use bytemuck::{Pod, Zeroable};
use lx_blend::{ColorSpace, lab::MaskSettings, ranges::Parameters};
use wgpu::util::DeviceExt;

/// Pixel pitches and offset for a four-channel stage. Mask rows are tightly packed.
#[derive(Clone, Copy, Debug)]
pub struct ColorMaskRegion {
    pub extent: [u32; 2],
    pub input_offset: [u32; 2],
    pub input_stride: u32,
    pub output_stride: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Params {
    extent: [u32; 2],
    offset: [u32; 2],
    input_stride: u32,
    output_stride: u32,
    active: u32,
    polarities: u32,
    flags: u32,
    opacity: f32,
    contrast_gain: f32,
    brightness: f32,
    exposure_black: f32,
    exposure_scale: f32,
    pad: [u32; 2],
    circle_origin: [i32; 2],
    circle_step: u32,
    inverse_scale: f32,
    circle_center: [f32; 2],
    outer_squared: f32,
    inverse_feather: f32,
}

pub struct ColorMaskKernels {
    lab_mask: wgpu::ComputePipeline,
    rgb_mask: wgpu::ComputePipeline,
    normal: wgpu::ComputePipeline,
    scene_blend: wgpu::ComputePipeline,
    lab_display_blend: wgpu::ComputePipeline,
    tone: wgpu::ComputePipeline,
    exposure: wgpu::ComputePipeline,
    circle: wgpu::ComputePipeline,
    gradient: wgpu::ComputePipeline,
    blur: wgpu::ComputePipeline,
    detail_luminance: wgpu::ComputePipeline,
    detail_scharr: wgpu::ComputePipeline,
    detail_response: wgpu::ComputePipeline,
    detail_blur: wgpu::ComputePipeline,
    apply_detail: wgpu::ComputePipeline,
    detail_coefficients: wgpu::Buffer,
}

impl ColorMaskKernels {
    pub fn new(device: &wgpu::Device) -> Self {
        let has_f64 = device.features().contains(wgpu::Features::SHADER_F64);
        let source = concat!(
            include_str!("color_mask.wgsl"),
            "\n",
            include_str!("color_blend.wgsl"),
            "\n",
            include_str!("detail_mask.wgsl"),
        );
        let shader_source = if has_f64 {
            format!("{source}\n{}", include_str!("mask_math64.wgsl"))
        } else {
            format!(
                "{source}\n
                fn mask_add(a: f32, b: f32) -> f32 {{ return a + b; }}
                fn mask_sub(a: f32, b: f32) -> f32 {{ return a - b; }}
                fn mask_mul(a: f32, b: f32) -> f32 {{ return a * b; }}
                fn mask_div(a: f32, b: f32) -> f32 {{ return a / b; }}
                fn mask_pow(base: f32, power: f32) -> f32 {{ return pow(base, power); }}
            "
            )
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("color and mask"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });
        let pipeline = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self {
            lab_mask: pipeline("lab_mask"),
            rgb_mask: pipeline("rgb_mask"),
            normal: pipeline("scene_normal"),
            scene_blend: pipeline("scene_blend"),
            lab_display_blend: pipeline("lab_display_blend"),
            tone: pipeline("mask_tone"),
            exposure: pipeline("masked_exposure"),
            circle: pipeline("circle_roi"),
            gradient: pipeline("gradient_roi"),
            blur: pipeline("mask_blur"),
            detail_luminance: pipeline("detail_luminance"),
            detail_scharr: pipeline("detail_scharr"),
            detail_response: pipeline("detail_response"),
            detail_blur: pipeline("detail_blur"),
            apply_detail: pipeline("apply_detail"),
            detail_coefficients: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("sigma-two details blur coefficients"),
                contents: bytemuck::bytes_of(&detail_coefficients()),
                usage: wgpu::BufferUsages::STORAGE,
            }),
        }
    }

    /// Upload the luminance matrix row and optional nonlinear input curves once.
    pub fn prepare_rgb_profile(
        device: &wgpu::Device,
        profile: Option<&lx_blend::mask_profile::MaskProfile<'_>>,
    ) -> wgpu::Buffer {
        let (gray, curves) = profile.map_or(([0.3, 0.59, 0.11], [None; 3]), |profile| {
            profile.luminance_coefficients()
        });
        let mut data = vec![0.0; 25];
        data[..3].copy_from_slice(&gray);
        if let Some(profile) = profile {
            data[15] = 1.0;
            data[16..25].copy_from_slice(profile.xyz_d65_matrix().as_flattened());
        }
        for (channel, curve) in curves.into_iter().enumerate() {
            if let Some(curve) = curve {
                let (lut, extrapolate) = curve.coefficients();
                data[3 + channel] = f32::from_bits(lut.len() as u32);
                data[6 + channel * 3..9 + channel * 3].copy_from_slice(&extrapolate);
                data.extend_from_slice(lut);
            }
        }
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("RGB masking profile"),
            contents: bytemuck::cast_slice(&data),
            usage: wgpu::BufferUsages::STORAGE,
        })
    }

    /// Combine a resident drawn form with matrix-profile or profile-free RGB ranges.
    pub fn rgb_mask(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        region: ColorMaskRegion,
        ranges: &Parameters,
        settings: MaskSettings,
        profile: &wgpu::Buffer,
        scene_referred: bool,
        input: &wgpu::Buffer,
        processed: &wgpu::Buffer,
        form: &wgpu::Buffer,
        weights: &wgpu::Buffer,
    ) -> Result<(), super::GpuError> {
        if scene_referred
            && settings.conditional
            && ranges.flags & 0x7700 != 0
            && !device.features().contains(wgpu::Features::SHADER_F64)
        {
            return Err(super::GpuError::Message(
                "scene perceptual mask channels require GPU f64 rounding".into(),
            ));
        }
        let space = if scene_referred {
            ColorSpace::SceneRgb
        } else {
            ColorSpace::DisplayRgb
        };
        let coefficients = ranges.prepare(space).map(|range| range.coefficients());
        let range_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("RGB blend ranges"),
            contents: bytemuck::bytes_of(&coefficients),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let channels = 0x77ff;
        let polarities =
            ((ranges.flags >> 16) ^ if settings.inclusive { channels } else { 0 }) & channels;
        let flags = u32::from(settings.conditional)
            | (u32::from(settings.inclusive) << 1)
            | (u32::from(settings.invert) << 2)
            | (u32::from(scene_referred) << 3);
        dispatch(
            device,
            encoder,
            &self.rgb_mask,
            Params {
                active: ranges.flags & channels,
                polarities,
                flags,
                opacity: (settings.opacity_percent * 0.01).clamp(0.0, 1.0),
                ..Params::from(region)
            },
            &[
                (1, input),
                (2, processed),
                (3, form),
                (4, weights),
                (5, &range_buffer),
                (7, profile),
            ],
        );
        Ok(())
    }

    /// Combine a resident form with the Lab input and output ranges.
    pub fn lab_mask(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        region: ColorMaskRegion,
        ranges: &Parameters,
        settings: MaskSettings,
        input: &wgpu::Buffer,
        processed: &wgpu::Buffer,
        form: &wgpu::Buffer,
        weights: &wgpu::Buffer,
    ) {
        let coefficients = ranges
            .prepare(ColorSpace::Lab)
            .map(|range| range.coefficients());
        let range_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Lab blend ranges"),
            contents: bytemuck::bytes_of(&coefficients),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let channels = 0x3377;
        let polarities =
            ((ranges.flags >> 16) ^ if settings.inclusive { channels } else { 0 }) & channels;
        let flags = u32::from(settings.conditional)
            | (u32::from(settings.inclusive) << 1)
            | (u32::from(settings.invert) << 2);
        dispatch(
            device,
            encoder,
            &self.lab_mask,
            Params {
                active: ranges.flags & channels,
                polarities,
                flags,
                opacity: (settings.opacity_percent * 0.01).clamp(0.0, 1.0),
                ..Params::from(region)
            },
            &[
                (1, input),
                (2, processed),
                (3, form),
                (4, weights),
                (5, &range_buffer),
            ],
        );
    }

    /// Unbounded scene RGB Normal, with the fourth lane set to mask or inherited input alpha.
    pub fn scene_normal(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        region: ColorMaskRegion,
        reverse: bool,
        inherit_mask: bool,
        input: &wgpu::Buffer,
        processed: &wgpu::Buffer,
        weights: &wgpu::Buffer,
        output: &wgpu::Buffer,
    ) {
        dispatch(
            device,
            encoder,
            &self.normal,
            Params {
                flags: u32::from(reverse) | (u32::from(inherit_mask) << 1),
                ..Params::from(region)
            },
            &[(1, input), (2, processed), (3, weights), (6, output)],
        );
    }

    /// Scene RGB selectors and mask alpha semantics from the scene OpenCL kernel.
    pub fn scene_blend(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        region: ColorMaskRegion,
        settings: lx_blend::scene::Settings,
        input: &wgpu::Buffer,
        processed: &wgpu::Buffer,
        weights: &wgpu::Buffer,
        output: &wgpu::Buffer,
    ) {
        dispatch(
            device,
            encoder,
            &self.scene_blend,
            Params {
                flags: settings.mode.bits(),
                active: u32::from(settings.inherit_mask_display),
                exposure_scale: settings.exposure.exp2(),
                ..Params::from(region)
            },
            &[(1, input), (2, processed), (3, weights), (6, output)],
        );
    }

    /// Blend resident RGBA buffers with the OpenCL Lab, display RGB or Scene RGB selectors.
    /// Lab is available for oracle comparison while its absolute-error gate is open.
    pub fn color_blend(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        region: ColorMaskRegion,
        space: ColorSpace,
        settings: lx_blend::scene::Settings,
        input: &wgpu::Buffer,
        processed: &wgpu::Buffer,
        weights: &wgpu::Buffer,
        output: &wgpu::Buffer,
    ) {
        if matches!(space, ColorSpace::SceneRgb) {
            self.scene_blend(
                device, encoder, region, settings, input, processed, weights, output,
            );
            return;
        }
        dispatch(
            device,
            encoder,
            &self.lab_display_blend,
            Params {
                flags: settings.mode.bits(),
                active: u32::from(settings.inherit_mask_display),
                polarities: u32::from(matches!(space, ColorSpace::Lab)),
                ..Params::from(region)
            },
            &[(1, input), (2, processed), (3, weights), (6, output)],
        );
    }

    /// Rasterize a registered gradient from a natively transformed coordinate grid.
    /// The exact linear or erf ramp is uploaded with the points, and per-pixel
    /// interpolation writes directly to the resident coverage plane.
    pub fn gradient(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        gradient: lx_blend::drawn::gradient::Gradient,
        image_size: [u32; 2],
        roi: lx_blend::Roi,
        transform: &impl lx_blend::drawn::PointTransform,
        output: &wgpu::Buffer,
    ) -> Result<(), super::GpuError> {
        let grid = gradient
            .prepare_roi(image_size, roi, transform)
            .map_err(|error| {
                super::GpuError::Message(format!("gradient mask geometry: {error:?}"))
            })?;
        let ramp = grid.ramp;
        let [offset_x, offset_y] = ramp.offset;
        let mut coefficients = Vec::with_capacity(8 + ramp.lut.len());
        coefficients.extend_from_slice(&[
            ramp.sin,
            ramp.cos,
            offset_x,
            offset_y,
            ramp.inverse_diagonal,
            ramp.diagonal,
            ramp.curvature,
            ramp.cutoff,
        ]);
        coefficients.extend_from_slice(&ramp.lut);
        let points_bytes = bytemuck::cast_slice(&grid.points);
        let ramp_bytes = bytemuck::cast_slice(&coefficients);
        let limit = device.limits().max_storage_buffer_binding_size as usize;
        if points_bytes.len() > limit
            || ramp_bytes.len() > limit
            || output.size() < (roi.width as u64 * roi.height as u64 * 4)
        {
            return Err(super::GpuError::Message(
                "invalid gradient mask buffer size".into(),
            ));
        }
        let upload = |label, contents| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: wgpu::BufferUsages::STORAGE,
            })
        };
        let points = upload("gradient mask points", points_bytes);
        let coefficients = upload("gradient mask ramp", ramp_bytes);
        dispatch(
            device,
            encoder,
            &self.gradient,
            Params {
                extent: [roi.width as u32, roi.height as u32],
                input_stride: grid.columns as u32,
                active: ramp.lut_zero as u32,
                circle_step: grid.step as u32,
                ..Params::default()
            },
            &[(4, output), (5, &coefficients), (7, &points)],
        );
        Ok(())
    }

    /// Produce a tight Scharr plane from the registered RGBA input. Reuse the
    /// luminance scratch for later detail responses once this pass has finished.
    pub fn detail_source(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        region: ColorMaskRegion,
        temperature: Option<[f32; 3]>,
        input: &wgpu::Buffer,
        luminance: &wgpu::Buffer,
        scharr: &wgpu::Buffer,
    ) -> Result<(), super::GpuError> {
        if region.extent.iter().any(|&side| side < 3) {
            return Err(super::GpuError::Message(
                "detail source requires an image at least 3 × 3".into(),
            ));
        }
        let [r, g, b] = temperature.map_or([1.0; 3], |gains| gains.map(f32::recip));
        dispatch(
            device,
            encoder,
            &self.detail_luminance,
            Params {
                opacity: r,
                contrast_gain: g,
                brightness: b,
                ..Params::from(region)
            },
            &[(1, input), (4, luminance)],
        );
        dispatch(
            device,
            encoder,
            &self.detail_scharr,
            Params::from(region),
            &[(3, luminance), (4, scharr)],
        );
        Ok(())
    }

    /// Compute one consumer's detail response and sigma-two blur at the source
    /// registration. Returns false when the details control bypasses both passes.
    pub fn detail_mask(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        extent: [u32; 2],
        level: f32,
        scharr: &wgpu::Buffer,
        scratch: &wgpu::Buffer,
        output: &wgpu::Buffer,
    ) -> bool {
        let Some((threshold, positive)) = lx_blend::refinement::detail_threshold(level) else {
            return false;
        };
        dispatch(
            device,
            encoder,
            &self.detail_response,
            Params {
                extent,
                contrast_gain: threshold,
                flags: u32::from(positive),
                ..Params::default()
            },
            &[(3, scharr), (4, scratch)],
        );
        dispatch(
            device,
            encoder,
            &self.detail_blur,
            Params {
                extent,
                ..Params::default()
            },
            &[(3, scratch), (4, output), (5, &self.detail_coefficients)],
        );
        true
    }

    /// Multiply form coverage by a tight detail plane at the same registration.
    pub fn apply_detail(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        extent: [u32; 2],
        detail: &wgpu::Buffer,
        weights: &wgpu::Buffer,
    ) {
        dispatch(
            device,
            encoder,
            &self.apply_detail,
            Params {
                extent,
                ..Params::default()
            },
            &[(3, detail), (4, weights)],
        );
    }

    /// Process and blend one exposure instance in place using shared layer coverage.
    pub(super) fn masked_exposure(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        region: ColorMaskRegion,
        image: &wgpu::Buffer,
        coverage: &wgpu::Buffer,
        exposure: lx_op_exposure::Data,
        opacity_percent: f32,
    ) {
        let (black, scale) = lx_op_exposure::black_scale(&exposure);
        dispatch(
            device,
            encoder,
            &self.exposure,
            Params {
                opacity: (opacity_percent * 0.01).clamp(0.0, 1.0),
                exposure_black: black,
                exposure_scale: scale,
                ..Params::from(region)
            },
            &[(3, coverage), (6, image)],
        );
    }

    /// Rasterize a circle with the identity point transform to a tightly packed ROI plane.
    pub fn circle(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        circle: lx_blend::drawn::circle::Circle,
        image_size: [u32; 2],
        roi: lx_blend::Roi,
        weights: &wgpu::Buffer,
    ) -> Result<(), lx_blend::drawn::RasterError> {
        use lx_blend::drawn::RasterError;
        let min_dimension = image_size[0].min(image_size[1]) as f32;
        let [width, height] = image_size.map(|v| v as f32);
        let inner = circle.radius * min_dimension;
        let outer = (circle.radius + circle.feather) * min_dimension;
        let outer_squared = outer * outer;
        if min_dimension <= 0.0
            || !outer_squared.is_finite()
            || !circle.center.into_iter().all(f32::is_finite)
            || circle.radius < 0.0
            || circle.feather < 0.0
            || !roi.scale.is_finite()
            || roi.scale <= 0.0
            || roi.width > i32::MAX as usize - 4
            || roi.height > i32::MAX as usize - 4
            || i64::from(roi.x) + roi.width as i64 + 4 > i64::from(i32::MAX)
            || i64::from(roi.y) + roi.height as i64 + 4 > i64::from(i32::MAX)
            || u64::from(roi.width as u32) * u64::from(roi.height as u32) * 4 > weights.size()
        {
            return Err(RasterError::InvalidGeometry);
        }
        let empty_outline = std::f32::consts::TAU * outer_squared < 1.0;
        let circle_step = (((10.0 * roi.scale + 2.0) * (1.0 / 3.0)) as u32).clamp(1, 4);
        dispatch(
            device,
            encoder,
            &self.circle,
            Params {
                extent: [roi.width as u32, roi.height as u32],
                flags: u32::from(empty_outline),
                circle_origin: [roi.x, roi.y],
                circle_step,
                inverse_scale: 1.0 / roi.scale,
                circle_center: [circle.center[0] * width, circle.center[1] * height],
                outer_squared,
                inverse_feather: 1.0 / (outer_squared - inner * inner),
                ..Default::default()
            },
            &[(4, weights)],
        );
        Ok(())
    }

    /// Refine an opacity-weighted mask in place.
    pub fn tone(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        extent: [u32; 2],
        contrast: f32,
        brightness: f32,
        opacity_percent: f32,
        weights: &wgpu::Buffer,
    ) {
        let opacity = (opacity_percent * 0.01).clamp(0.0, 1.0);
        if opacity <= 1e-4 || (contrast.abs() < 0.01 && brightness.abs() < 0.01) {
            return;
        }
        dispatch(
            device,
            encoder,
            &self.tone,
            Params {
                extent,
                opacity,
                contrast_gain: (3.0 * contrast).exp(),
                brightness,
                ..Default::default()
            },
            &[(4, weights)],
        );
    }

    /// Apply the order-zero Gaussian to a resident, tightly packed mask.
    pub fn blur(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        extent: [u32; 2],
        sigma: f32,
        weights: &wgpu::Buffer,
        scratch: &wgpu::Buffer,
    ) -> Result<(), lx_blend::BlendError> {
        let bytes = u64::from(extent[0])
            .checked_mul(u64::from(extent[1]))
            .and_then(|size| size.checked_mul(4))
            .ok_or(lx_blend::BlendError::BufferSize)?;
        if bytes == 0 {
            return Ok(());
        }
        if weights == scratch || bytes > weights.size() || bytes > scratch.size() {
            return Err(lx_blend::BlendError::BufferSize);
        }
        if !sigma.is_finite() || sigma <= 0.0 {
            return Err(lx_blend::BlendError::IncompatibleRoi);
        }
        let coefficients = super::native_lut::gauss_coeffs(sigma);
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mask Gaussian coefficients"),
            contents: bytemuck::bytes_of(&coefficients),
            usage: wgpu::BufferUsages::STORAGE,
        });
        for (axis, src, dst) in [(0, weights, scratch), (1, scratch, weights)] {
            dispatch_groups(
                device,
                encoder,
                &self.blur,
                Params {
                    extent,
                    flags: axis as u32,
                    ..Default::default()
                },
                &[(3, src), (4, dst), (5, &buffer)],
                [extent[axis].div_ceil(16), 1],
            );
        }
        Ok(())
    }
}

impl From<ColorMaskRegion> for Params {
    fn from(region: ColorMaskRegion) -> Self {
        Self {
            extent: region.extent,
            offset: region.input_offset,
            input_stride: region.input_stride,
            output_stride: region.output_stride,
            ..Default::default()
        }
    }
}

fn detail_coefficients() -> [f32; 25] {
    let coefficient = |x: i32, y: i32| {
        let squared = x * x + y * y;
        if squared <= 20 {
            (squared as f32 / -8.0).exp()
        } else {
            0.0
        }
    };
    let mut sum = 0.0;
    for y in -4..=4 {
        for x in -4..=4 {
            sum += coefficient(x, y);
        }
    }
    std::array::from_fn(|i| coefficient((i % 5) as i32, (i / 5) as i32) / sum)
}

fn dispatch(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    params: Params,
    buffers: &[(u32, &wgpu::Buffer)],
) {
    if params.extent.contains(&0) {
        return;
    }
    let [width, height] = params.extent;
    dispatch_groups(
        device,
        encoder,
        pipeline,
        params,
        buffers,
        [width.div_ceil(16), height.div_ceil(8)],
    );
}

fn dispatch_groups(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    params: Params,
    buffers: &[(u32, &wgpu::Buffer)],
    [x, y]: [u32; 2],
) {
    let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("color and mask parameters"),
        contents: bytemuck::bytes_of(&params),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let mut entries = Vec::with_capacity(buffers.len() + 1);
    entries.push(wgpu::BindGroupEntry {
        binding: 0,
        resource: uniform.as_entire_binding(),
    });
    entries.extend(
        buffers
            .iter()
            .map(|&(binding, buffer)| wgpu::BindGroupEntry {
                binding,
                resource: buffer.as_entire_binding(),
            }),
    );
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("color and mask buffers"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    let mut pass = encoder.begin_compute_pass(&Default::default());
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bindings, &[]);
    pass.dispatch_workgroups(x, y, 1);
}
