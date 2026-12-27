// SPDX-License-Identifier: GPL-3.0-or-later
//! Resident color and mask kernels operating on registered GPU buffers.

use crate::gpu::allocation::CheckedBuffer as _;
use bytemuck::{Pod, Zeroable};
use lx_blend::{ColorSpace, lab::MaskSettings, ranges::Parameters};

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
    blend_mode: u32,
    blend_flags: u32,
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
    color_mask_blend: wgpu::ComputePipeline,
    display_normal_form: wgpu::ComputePipeline,
    tone: wgpu::ComputePipeline,
    exposure: wgpu::ComputePipeline,
    group: wgpu::ComputePipeline,
    circle: wgpu::ComputePipeline,
    gradient: wgpu::ComputePipeline,
    transformed_shape: wgpu::ComputePipeline,
    brush: wgpu::ComputePipeline,
    path_crossings: wgpu::ComputePipeline,
    path_scan: wgpu::ComputePipeline,
    path_fill: wgpu::ComputePipeline,
    path_radials: wgpu::ComputePipeline,
    guided_moments: wgpu::ComputePipeline,
    guided_box_mean: wgpu::ComputePipeline,
    guided_solve: wgpu::ComputePipeline,
    guided_project: wgpu::ComputePipeline,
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
            "\n",
            include_str!("drawn_strokes.wgsl"),
            "\n",
            include_str!("guided_mask.wgsl"),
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
            source: wgpu::ShaderSource::Wgsl(shader_source.as_str().into()),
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
        let precise_pipeline = |label, bindings: &[(u32, bool)]| {
            if !device
                .features()
                .contains(wgpu::Features::SHADER_F64 | wgpu::Features::PASSTHROUGH_SHADERS)
            {
                return pipeline(label);
            }
            let entries: Vec<_> = bindings
                .iter()
                .map(|&(binding, read_only)| wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: if binding == 0 {
                            wgpu::BufferBindingType::Uniform
                        } else {
                            wgpu::BufferBindingType::Storage { read_only }
                        },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                })
                .collect();
            let group = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &entries,
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(&group)],
                immediate_size: 0,
            });
            let module =
                super::pipe::filmic::precise_shader(device, label, &shader_source, label, bindings);
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                module: &module,
                entry_point: Some(label),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self {
            lab_mask: pipeline("lab_mask"),
            rgb_mask: pipeline("rgb_mask"),
            normal: pipeline("scene_normal"),
            scene_blend: pipeline("scene_blend"),
            lab_display_blend: precise_pipeline(
                "lab_display_blend",
                &[(0, true), (1, true), (2, true), (3, true), (6, false)],
            ),
            color_mask_blend: precise_pipeline(
                "color_mask_blend",
                &[
                    (0, true),
                    (1, true),
                    (2, true),
                    (3, true),
                    (5, true),
                    (6, false),
                    (7, true),
                ],
            ),
            display_normal_form: precise_pipeline(
                "display_normal_form",
                &[(0, true), (1, true), (2, true), (3, true), (6, false)],
            ),
            tone: pipeline("mask_tone"),
            exposure: pipeline("masked_exposure"),
            group: pipeline("combine_drawn_group"),
            circle: pipeline("circle_roi"),
            gradient: pipeline("gradient_roi"),
            transformed_shape: precise_pipeline(
                "transformed_shape_roi",
                &[(0, true), (4, false), (5, true), (7, true)],
            ),
            brush: pipeline("brush_roi"),
            path_crossings: pipeline("path_crossings"),
            path_scan: pipeline("path_scan_rows"),
            path_fill: pipeline("path_fill"),
            path_radials: pipeline("path_radials"),
            guided_moments: precise_pipeline(
                "guided_moments",
                &[(0, true), (1, true), (3, true), (10, false)],
            ),
            guided_box_mean: precise_pipeline(
                "guided_box_mean",
                &[(0, true), (9, true), (10, false)],
            ),
            guided_solve: precise_pipeline("guided_solve", &[(0, true), (9, true), (10, false)]),
            guided_project: precise_pipeline(
                "guided_project",
                &[(0, true), (1, true), (4, false), (9, true)],
            ),
            blur: pipeline("mask_blur"),
            detail_luminance: pipeline("detail_luminance"),
            detail_scharr: pipeline("detail_scharr"),
            detail_response: pipeline("detail_response"),
            detail_blur: pipeline("detail_blur"),
            apply_detail: pipeline("apply_detail"),
            detail_coefficients: device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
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
        device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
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
        let space = if scene_referred {
            ColorSpace::SceneRgb
        } else {
            ColorSpace::DisplayRgb
        };
        let (params, range_buffer) = prepare_mask(device, region, ranges, settings, space)?;
        dispatch(
            device,
            encoder,
            &self.rgb_mask,
            params,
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
        let (params, range_buffer) =
            prepare_mask(device, region, ranges, settings, ColorSpace::Lab).unwrap();
        dispatch(
            device,
            encoder,
            &self.lab_mask,
            params,
            &[
                (1, input),
                (2, processed),
                (3, form),
                (4, weights),
                (5, &range_buffer),
            ],
        );
    }

    /// Combine the resident form and per-pixel parametric channels and blend
    /// immediately. Use this when no refinement or raster consumer needs the
    /// intermediate coverage plane. The profile buffer can be prepared once.
    pub fn color_mask_blend(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        region: ColorMaskRegion,
        space: ColorSpace,
        ranges: &Parameters,
        mask: MaskSettings,
        blend: lx_blend::scene::Settings,
        profile: &wgpu::Buffer,
        input: &wgpu::Buffer,
        processed: &wgpu::Buffer,
        form: &wgpu::Buffer,
        output: &wgpu::Buffer,
    ) -> Result<(), super::GpuError> {
        if region.extent.contains(&0) {
            return Ok(());
        }
        if matches!(space, ColorSpace::DisplayRgb)
            && blend.mode.bits() & 0xff == 0x18
            && !mask.conditional
        {
            self.bind_display_normal(device, region, mask, blend, input, processed, form, output)(
                encoder,
            );
            return Ok(());
        }
        let (mut params, range_buffer) = prepare_mask(device, region, ranges, mask, space)?;
        params.blend_mode = blend.mode.bits();
        params.blend_flags = u32::from(blend.inherit_mask_display)
            | (u32::from(matches!(space, ColorSpace::Lab)) << 1);
        params.exposure_scale = blend.exposure.exp2();
        dispatch(
            device,
            encoder,
            &self.color_mask_blend,
            params,
            &[
                (1, input),
                (2, processed),
                (3, form),
                (5, &range_buffer),
                (6, output),
                (7, profile),
            ],
        );
        Ok(())
    }

    /// Prepare bindings for repeated unconditional display RGB Normal blends.
    /// The returned dispatch uses the same resident buffers and settings each time.
    pub fn bind_display_normal(
        &self,
        device: &wgpu::Device,
        region: ColorMaskRegion,
        mask: MaskSettings,
        blend: lx_blend::scene::Settings,
        input: &wgpu::Buffer,
        processed: &wgpu::Buffer,
        form: &wgpu::Buffer,
        output: &wgpu::Buffer,
    ) -> impl Fn(&mut wgpu::CommandEncoder) + use<'_> {
        assert!(!mask.conditional && blend.mode.bits() & 0xff == 0x18);
        let [width, height] = region.extent;
        let opacity = (mask.opacity_percent * 0.01).clamp(0.0, 1.0);
        let pipeline = &self.display_normal_form;
        let bindings = bind(
            device,
            pipeline,
            Params {
                flags: u32::from(mask.invert) << 2,
                opacity,
                blend_mode: blend.mode.bits(),
                blend_flags: u32::from(blend.inherit_mask_display),
                ..Params::from(region)
            },
            &[(1, input), (2, processed), (3, form), (6, output)],
        );
        move |encoder| {
            if region.extent.contains(&0) {
                return;
            }
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(width.div_ceil(32), height.div_ceil(4), 1);
        }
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
            device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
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
        invert: bool,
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
                flags: u32::from(invert),
                ..Params::from(region)
            },
            &[(3, coverage), (6, image)],
        );
    }

    pub(super) fn combine_drawn_group(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        extent: [u32; 2],
        child: &wgpu::Buffer,
        group: &wgpu::Buffer,
        state: u32,
        opacity: f32,
    ) {
        dispatch(
            device, encoder, &self.group,
            Params { extent, flags: state, opacity, ..Params::default() },
            &[(3, child), (4, group)],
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

    /// Rasterize a circle using the pipeline's forward and inverse point transforms.
    pub fn transformed_circle(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        circle: lx_blend::drawn::circle::Circle,
        image: [u32; 2],
        roi: lx_blend::Roi,
        transform: &impl lx_blend::drawn::PointTransform,
        output: &wgpu::Buffer,
    ) -> Result<(), lx_blend::drawn::RasterError> {
        let (grid, coefficients) = circle.prepare_roi(image, roi, transform)?;
        self.transformed_shape(device, encoder, roi, grid, &coefficients, false, output)
    }

    /// Rasterize a registered ellipse, preserving the destination outside its clipped grid.
    pub fn ellipse(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        ellipse: lx_blend::drawn::ellipse::Ellipse,
        image: [u32; 2],
        roi: lx_blend::Roi,
        transform: &impl lx_blend::drawn::PointTransform,
        output: &wgpu::Buffer,
    ) -> Result<(), lx_blend::drawn::RasterError> {
        let (grid, coefficients) = ellipse.prepare_roi(image, roi, transform)?;
        self.transformed_shape(device, encoder, roi, grid, &coefficients, true, output)
    }

    fn transformed_shape(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        roi: lx_blend::Roi,
        grid: Option<lx_blend::drawn::ShapeGrid>,
        coefficients: &[f32],
        ellipse: bool,
        output: &wgpu::Buffer,
    ) -> Result<(), lx_blend::drawn::RasterError> {
        use lx_blend::drawn::RasterError;
        let area = roi.width as u64 * roi.height as u64;
        let limit = u64::from(device.limits().max_storage_buffer_binding_size);
        if area > output.size() / 4 || area > limit / 4 {
            return Err(RasterError::InvalidGeometry);
        }
        if area == 0 || (ellipse && grid.is_none()) {
            return Ok(());
        }
        let (points, origin, size, step) = grid
            .as_ref()
            .map_or((&[[0.0; 2]][..], [0; 2], [0; 2], 1), |grid| {
                (grid.points.as_slice(), grid.origin, grid.size, grid.step)
            });
        let points = bytemuck::cast_slice(points);
        if points.len() as u64 > limit {
            return Err(RasterError::InvalidGeometry);
        }
        let upload = |label, contents| {
            device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: wgpu::BufferUsages::STORAGE,
            })
        };
        let points = upload("transformed shape grid", points);
        let coefficients = upload(
            "shape coverage coefficients",
            bytemuck::cast_slice(coefficients),
        );
        dispatch(
            device,
            encoder,
            &self.transformed_shape,
            Params {
                extent: [roi.width as u32, roi.height as u32],
                flags: u32::from(ellipse),
                circle_origin: origin.map(|v| v as i32),
                input_stride: size[0] as u32,
                output_stride: size[1] as u32,
                circle_step: step as u32,
                inverse_scale: 1.0 / (step * step) as f32,
                ..Default::default()
            },
            &[(4, output), (5, &coefficients), (7, &points)],
        );
        Ok(())
    }

    /// Merge sampled brush coverage into a resident ROI containing finite nonnegative weights and positive zeros.
    /// Initialize the plane to zero for a new mask.
    pub fn brush(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        samples: &[lx_blend::drawn::brush::Sample],
        roi: lx_blend::Roi,
        output: &wgpu::Buffer,
    ) -> Result<(), lx_blend::drawn::RasterError> {
        use lx_blend::drawn::{RasterError, brush::visit_roi_segments};
        let mut segments = Vec::new();
        visit_roi_segments(samples, roi, |segment| {
            segments.push([
                segment.center[0] as u32,
                segment.center[1] as u32,
                segment.step[0].to_bits(),
                segment.step[1].to_bits(),
                segment.length as u32,
                segment.solid as u32,
                segment.density.to_bits(),
                segment.decrement.to_bits(),
            ]);
        })?;
        let area = roi.width as u64 * roi.height as u64;
        let limit = u64::from(device.limits().max_storage_buffer_binding_size);
        let bytes = bytemuck::cast_slice(&segments);
        let groups = segments.len().div_ceil(64);
        if area > output.size() / 4
            || area > limit / 4
            || bytes.len() as u64 > limit
            || groups > device.limits().max_compute_workgroups_per_dimension as usize
        {
            return Err(RasterError::InvalidGeometry);
        }
        if segments.is_empty() || area == 0 {
            return Ok(());
        }
        let segments_buffer = device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("brush ROI segments"),
            contents: bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });
        dispatch_groups(
            device,
            encoder,
            &self.brush,
            Params {
                extent: [roi.width as u32, roi.height as u32],
                active: segments.len() as u32,
                ..Default::default()
            },
            &[(5, &segments_buffer), (8, output)],
            [groups as u32, 1],
        );
        Ok(())
    }

    /// Rasterize a clipped closed path and its radial feather into a zero-initialized ROI.
    pub fn path(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        outline: &lx_blend::drawn::path::Outline<'_>,
        roi: lx_blend::Roi,
        output: &wgpu::Buffer,
    ) -> Result<(), lx_blend::drawn::RasterError> {
        use lx_blend::drawn::RasterError;
        let prepared = outline.prepare_roi(roi)?;
        let area = roi.width as u64 * roi.height as u64;
        let limit = u64::from(device.limits().max_storage_buffer_binding_size);
        if area > output.size() / 4 || area > limit / 4 {
            return Err(RasterError::InvalidGeometry);
        }
        let extent = [roi.width as u32, roi.height as u32];
        let params = Params {
            extent,
            ..Default::default()
        };
        if prepared.fill {
            dispatch(device, encoder, &self.path_fill, params, &[(8, output)]);
            return Ok(());
        }
        let upload = |label, contents: &[u8], count: usize| {
            let groups = count.div_ceil(64);
            if contents.len() as u64 > limit
                || groups > device.limits().max_compute_workgroups_per_dimension as usize
            {
                return Err(RasterError::InvalidGeometry);
            }
            let buffer = device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: wgpu::BufferUsages::STORAGE,
            });
            Ok((buffer, [groups as u32, 1]))
        };
        let segments = prepared
            .radials
            .iter()
            .map(|&(a, b)| [a[0], a[1], b[0], b[1]])
            .collect::<Vec<_>>();
        let radials = if segments.is_empty() {
            None
        } else {
            Some(upload(
                "path radial segments",
                bytemuck::cast_slice(&segments),
                segments.len(),
            )?)
        };
        if let Some((points, (min, max))) = prepared.polygon {
            let [x_start, y_start] =
                std::array::from_fn(|i| (min[i].max(0.0) as u32).min(extent[i]));
            let [x_end, y_end] =
                std::array::from_fn(|i| ((max[i] as i64 + 1).max(0) as u32).min(extent[i]));
            let rows = y_end.saturating_sub(y_start);
            let scan_groups = rows.div_ceil(64);
            if scan_groups > device.limits().max_compute_workgroups_per_dimension {
                return Err(RasterError::InvalidGeometry);
            }
            let (vertices, groups) = upload(
                "clipped path vertices",
                bytemuck::cast_slice(&points),
                points.len(),
            )?;
            dispatch_groups(
                device,
                encoder,
                &self.path_crossings,
                Params {
                    active: points.len() as u32,
                    ..params
                },
                &[(5, &vertices), (8, output)],
                groups,
            );
            if x_start < x_end && rows != 0 {
                dispatch_groups(
                    device,
                    encoder,
                    &self.path_scan,
                    Params {
                        circle_origin: [x_start as i32, y_start as i32],
                        input_stride: x_end,
                        output_stride: rows,
                        ..params
                    },
                    &[(8, output)],
                    [scan_groups, 1],
                );
            }
        }
        if let Some((buffer, groups)) = radials {
            dispatch_groups(
                device,
                encoder,
                &self.path_radials,
                Params {
                    active: segments.len() as u32,
                    ..params
                },
                &[(5, &buffer), (8, output)],
                groups,
            );
        }
        Ok(())
    }

    /// Required size of each of the two reusable guided-feather scratch buffers.
    pub fn guided_scratch_size(extent: [u32; 2]) -> Option<u64> {
        (u64::from(extent[0]) * u64::from(extent[1])).checked_mul(64)
    }

    /// Refine a tightly packed resident mask in place using a registered RGBA guide.
    /// Each scratch buffer holds the working statistics for one ROI.
    pub fn guided_feather(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        region: ColorMaskRegion,
        radius: u32,
        guide_weight: f32,
        sqrt_epsilon: f32,
        guide: &wgpu::Buffer,
        mask: &wgpu::Buffer,
        scratch: [&wgpu::Buffer; 2],
    ) -> Result<(), lx_blend::BlendError> {
        use lx_blend::BlendError;
        let [width, height] = region.extent;
        if width == 0 || height == 0 {
            return Ok(());
        }
        let max_groups = device.limits().max_compute_workgroups_per_dimension;
        if radius == 0
            || radius > i32::MAX as u32 / 3
            || width.div_ceil(4) > max_groups
            || height.div_ceil(4) > max_groups
            || !guide_weight.is_finite()
            || !sqrt_epsilon.is_finite()
        {
            return Err(BlendError::IncompatibleRoi);
        }
        let bytes = Self::guided_scratch_size(region.extent).ok_or(BlendError::BufferSize)?;
        let limit = u64::from(device.limits().max_storage_buffer_binding_size);
        let right = u64::from(region.input_offset[0]) + u64::from(width);
        let last_row = u64::from(region.input_offset[1]) + u64::from(height) - 1;
        let guide_pixels = last_row
            .checked_mul(u64::from(region.input_stride))
            .and_then(|start| start.checked_add(right))
            .ok_or(BlendError::BufferSize)?;
        if bytes > limit
            || mask.size() < bytes / 16
            || scratch.iter().any(|buffer| buffer.size() < bytes)
            || right > u64::from(region.input_stride)
            || guide_pixels > guide.size() / 16
        {
            return Err(BlendError::BufferSize);
        }
        let [a, b] = scratch;
        let params = Params {
            active: radius,
            opacity: guide_weight,
            contrast_gain: sqrt_epsilon * sqrt_epsilon,
            ..Params::from(region)
        };
        dispatch(
            device,
            encoder,
            &self.guided_moments,
            params,
            &[(1, guide), (3, mask), (10, a)],
        );
        let box_mean = |encoder: &mut wgpu::CommandEncoder, packs: u32, first, second| {
            for (flags, src, dst, lines) in [(0, first, second, height), (1, second, first, width)]
            {
                dispatch_groups(
                    device,
                    encoder,
                    &self.guided_box_mean,
                    Params {
                        flags,
                        polarities: packs,
                        ..params
                    },
                    &[(9, src), (10, dst)],
                    [(lines * packs).div_ceil(16), 1],
                );
            }
        };
        box_mean(encoder, 4, a, b);
        dispatch(
            device,
            encoder,
            &self.guided_solve,
            params,
            &[(9, a), (10, b)],
        );
        box_mean(encoder, 1, b, a);
        dispatch(
            device,
            encoder,
            &self.guided_project,
            params,
            &[(1, guide), (4, mask), (9, b)],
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
        let buffer = device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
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

fn prepare_mask(
    device: &wgpu::Device,
    region: ColorMaskRegion,
    ranges: &Parameters,
    settings: MaskSettings,
    space: ColorSpace,
) -> Result<(Params, wgpu::Buffer), super::GpuError> {
    let scene = matches!(space, ColorSpace::SceneRgb);
    let channels = match space {
        ColorSpace::Lab => 0x3377,
        ColorSpace::DisplayRgb | ColorSpace::SceneRgb => 0x77ff,
    };
    if scene
        && settings.conditional
        && ranges.flags & 0x7700 != 0
        && !device.features().contains(wgpu::Features::SHADER_F64)
    {
        return Err(super::GpuError::Message(
            "scene perceptual mask channels require GPU f64 rounding".into(),
        ));
    }
    let coefficients = ranges.prepare(space).map(|range| range.coefficients());
    let buffer = device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("color blend ranges"),
        contents: bytemuck::bytes_of(&coefficients),
        usage: wgpu::BufferUsages::STORAGE,
    });
    Ok((
        Params {
            active: ranges.flags & channels,
            polarities: ((ranges.flags >> 16) ^ if settings.inclusive { channels } else { 0 })
                & channels,
            flags: u32::from(settings.conditional)
                | (u32::from(settings.inclusive) << 1)
                | (u32::from(settings.invert) << 2)
                | (u32::from(scene) << 3),
            opacity: (settings.opacity_percent * 0.01).clamp(0.0, 1.0),
            ..Params::from(region)
        },
        buffer,
    ))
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
    let bindings = bind(device, pipeline, params, buffers);
    let mut pass = encoder.begin_compute_pass(&Default::default());
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bindings, &[]);
    pass.dispatch_workgroups(x, y, 1);
}

fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::ComputePipeline,
    params: Params,
    buffers: &[(u32, &wgpu::Buffer)],
) -> wgpu::BindGroup {
    let uniform = device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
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
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("color and mask buffers"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}
