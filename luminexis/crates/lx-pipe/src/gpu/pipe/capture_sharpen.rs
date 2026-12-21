use wgpu::util::DeviceExt;

use super::stages::run::bind_at;
use super::{GpuError, GpuPipe, Stage, StagePipe, build_stage_with_rounding, rgba_bytes};
use crate::sharpening::{Output, Sharpening};

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Settings {
    controls: Sharpening,
    scale: f32,
    output: Output,
}

#[derive(Default)]
pub(super) struct Pipelines {
    prepare: std::sync::OnceLock<StagePipe>,
    capture: std::sync::OnceLock<StagePipe>,
    local_mask: std::sync::OnceLock<StagePipe>,
    registered_mask: std::sync::OnceLock<StagePipe>,
    compose: std::sync::OnceLock<StagePipe>,
}

pub(super) struct Frame<'a> {
    pub(super) src: &'a wgpu::Buffer,
    pub(super) dst: &'a wgpu::Buffer,
    pub(super) extent: [u32; 3],
    pub(super) scharr: Option<&'a wgpu::Buffer>,
}

impl GpuPipe {
    /// Select four-control sharpening in the resident graph. RGBA graph
    /// input must be Lab. The native RAW graph converts at its Lab boundary.
    /// The selected Alt output can feed later GPU stages just like Image.
    /// Pass None to return ownership of this slot to the legacy USM setter.
    pub fn set_sharpening(
        &mut self,
        controls: Option<Sharpening>,
        scale: f32,
        output: Output,
    ) -> Result<(), GpuError> {
        let settings = controls.map(|controls| Settings {
            controls,
            scale,
            output,
        });
        if let Some(settings) = settings {
            settings.validate()?;
        }
        if settings != self.sharpening {
            self.sharpening = settings;
            self.plan.touch(Stage::Sharpen);
        }
        Ok(())
    }

    /// Isolated input upload and final output readback for offscreen callers.
    /// All stages between those endpoints use the resident implementation.
    pub fn eval_sharpening(
        &mut self,
        lab: &[f32],
        width: u32,
        height: u32,
        controls: Sharpening,
        scale: f32,
        output: Output,
        scharr: Option<&[f32]>,
    ) -> Result<Vec<f32>, GpuError> {
        rgba_bytes(lab, width, height)?;
        let settings = Settings {
            controls,
            scale,
            output,
        };
        settings.validate()?;
        if scharr.is_some_and(|g| g.len() != lab.len() / 4) {
            return Err(GpuError::Message(
                "Scharr dimensions differ from Lab".into(),
            ));
        }
        let stride = super::super::layout::row_stride(width);
        let bytes = u64::from(stride) * u64::from(height) * 16;
        if bytes > self.core.device.limits().max_storage_buffer_binding_size {
            return Err(GpuError::Message(
                "sharpening frame exceeds the device storage-buffer limit".into(),
            ));
        }
        let (src, dst, bytes, stride) = self.eval_pair(lab, width, height, false)?;
        let scharr = scharr.map(|g| {
            let padded = if stride == width {
                std::borrow::Cow::Borrowed(g)
            } else {
                let mut padded = vec![0.0; stride as usize * height as usize];
                for (from, to) in g
                    .chunks_exact(width as usize)
                    .zip(padded.chunks_exact_mut(stride as usize))
                {
                    to[..width as usize].copy_from_slice(from);
                }
                std::borrow::Cow::Owned(padded)
            };
            initialized(
                &self.core.device,
                "registered sharpening Scharr",
                bytemuck::cast_slice(&padded),
            )
        });
        let frame = Frame {
            src: &src,
            dst: &dst,
            extent: [width, height, stride],
            scharr: scharr.as_ref(),
        };
        self.last_twin_time = self.time_encoder(|this, encoder| {
            this.encode_sharpening(encoder, settings, frame, Some(0), Some(1));
        });
        self.take_scratch(src, dst, bytes, width, height, stride)
    }

    pub(super) fn encode_sharpening(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        settings: Settings,
        frame: Frame<'_>,
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        let Frame {
            src,
            dst,
            extent: [width, height, stride],
            scharr,
        } = frame;
        let params = settings.controls.commit(settings.scale);
        let device = &self.core.device;
        let [nx, ny] = [width.div_ceil(16), height.div_ceil(16)];
        let bytes = u64::from(stride) * u64::from(height) * 4;
        let storage = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            })
        };
        let mut first = begin;
        let usm = params.needs_usm(settings.output);
        let capture = params.needs_capture(settings.output);
        let mask = params.masking > 0.0
            && (params.usm.amount != 0.0 || settings.output == Output::Masking);
        let usm_result = storage("sharpening USM output", if usm { bytes * 4 } else { 16 });
        if usm {
            let temp = storage("sharpening USM vertical", bytes);
            let (sharp, kernel) =
                super::stages::sharpen_gpu_params(&params.usm, settings.scale, 1.0);
            let sharp = initialized(
                device,
                "sharpening USM parameters",
                bytemuck::bytes_of(&sharp.for_extent([width, height, stride])),
            );
            let kernel = initialized(
                device,
                "sharpening USM kernel",
                bytemuck::cast_slice(&kernel),
            );
            let vertical = &self.twins.sharp_v;
            let horizontal = &self.twins.sharp_h;
            let gv = bind_at(
                device,
                &vertical.layout,
                &[(0, src), (1, &temp), (3, &kernel), (4, &sharp)],
            );
            let gh = bind_at(
                device,
                &horizontal.layout,
                &[
                    (0, src),
                    (1, &temp),
                    (2, &usm_result),
                    (3, &kernel),
                    (4, &sharp),
                ],
            );
            self.record(encoder, &vertical.pipeline, &gv, nx, ny, first.take(), None);
            self.record(encoder, &horizontal.pipeline, &gh, nx, ny, None, None);
        }
        let pipelines = &self.capture_sharpen;
        let mut packed = [0u32; 42];
        packed[..11].copy_from_slice(&[
            width,
            height,
            stride,
            settings.output as u32,
            (params.usm.amount * params.detail).to_bits(),
            (4.0 * params.masking).min(1.0).to_bits(),
            params.mask_inverse().to_bits(),
            params.capture.pedestal().to_bits(),
            u32::from(usm),
            u32::from(capture),
            u32::from(mask),
        ]);
        if capture {
            for (bits, tap) in packed[11..14].iter_mut().zip(params.capture.kernel(None)) {
                *bits = tap.to_bits();
            }
        }
        if mask {
            packed[14..39].copy_from_slice(
                &lx_op_demosaic_xtrans::dual_gaussian_coefficients().map(f32::to_bits),
            );
        }
        // Leave the bounded tile loops dynamic for FXC instead of expanding
        // every deconvolution sample into straight-line shader code.
        packed[39] = params.capture.iterations as u32;
        packed[40] = 42 * 42;
        let config = initialized(device, "sharpening controls", bytemuck::cast_slice(&packed));
        let gain = storage("sharpening capture gain", if capture { bytes } else { 4 });
        if capture {
            let prepare = pipelines.prepare.get_or_init(|| {
                stage(
                    device,
                    "prepare_capture",
                    &[(0, true), (1, true), (2, false)],
                )
            });
            let global_scratch = self.core.info.backend == wgpu::Backend::Dx12;
            let deconvolve = pipelines.capture.get_or_init(|| {
                let source = include_str!("../capture_sharpen.wgsl");
                let global_source;
                let source = if global_scratch {
                    global_source = source.replacen(
                        "const global_scratch = false;",
                        "const global_scratch = true;",
                        1,
                    );
                    &global_source
                } else {
                    source
                };
                build_stage_with_rounding(
                    device,
                    "capture sharpening",
                    source,
                    "capture_sharpen",
                    &[(1, true), (2, false), (3, false), (8, false)],
                    true,
                )
            });
            let y = storage("sharpening luminance", bytes);
            let group = bind_at(device, &prepare.layout, &[(0, src), (1, &config), (2, &y)]);
            self.record(
                encoder,
                &prepare.pipeline,
                &group,
                nx,
                ny,
                first.take(),
                None,
            );
            let columns = width.div_ceil(32);
            let rows = height.div_ceil(32);
            let tile_bytes = u64::from(packed[40]) * 3 * 4;
            let total = columns * rows;
            // A separate storage pool keeps FXC tile indexing simple and
            // caps scratch size regardless of frame dimensions.
            let batch = if global_scratch {
                (((32 << 20) / tile_bytes) as u32)
                    .min(total)
                    .min(device.limits().max_compute_workgroups_per_dimension)
            } else {
                total
            };
            let planes = storage(
                "capture tile scratch",
                if global_scratch {
                    tile_bytes * u64::from(batch)
                } else {
                    4
                },
            );
            for tile in (0..total).step_by(batch as usize) {
                packed[41] = tile;
                let batch_config = if tile == 0 {
                    config.clone()
                } else {
                    initialized(
                        device,
                        "sharpening capture batch",
                        bytemuck::cast_slice(&packed),
                    )
                };
                let group = bind_at(
                    device,
                    &deconvolve.layout,
                    &[(1, &batch_config), (2, &y), (3, &gain), (8, &planes)],
                );
                let (nx, ny) = if global_scratch {
                    (batch.min(total - tile), 1)
                } else {
                    (columns, rows)
                };
                self.record(encoder, &deconvolve.pipeline, &group, nx, ny, None, None);
            }
        }
        let response = storage("sharpening sigmoid response", if mask { bytes } else { 4 });
        if mask {
            let (mask, source, binding) = if let Some(scharr) = scharr {
                (
                    pipelines.registered_mask.get_or_init(|| {
                        stage(
                            device,
                            "registered_mask",
                            &[(1, true), (4, true), (5, false)],
                        )
                    }),
                    scharr,
                    4,
                )
            } else {
                (
                    pipelines.local_mask.get_or_init(|| {
                        stage(device, "local_mask", &[(0, true), (1, true), (5, false)])
                    }),
                    src,
                    0,
                )
            };
            let group = bind_at(
                device,
                &mask.layout,
                &[(binding, source), (1, &config), (5, &response)],
            );
            self.record(encoder, &mask.pipeline, &group, nx, ny, first.take(), None);
        }
        let compose = pipelines.compose.get_or_init(|| {
            stage(
                device,
                "compose",
                &[
                    (0, true),
                    (1, true),
                    (3, false),
                    (5, false),
                    (6, true),
                    (7, false),
                ],
            )
        });
        let group = bind_at(
            device,
            &compose.layout,
            &[
                (0, src),
                (1, &config),
                (3, &gain),
                (5, &response),
                (6, &usm_result),
                (7, dst),
            ],
        );
        self.record(encoder, &compose.pipeline, &group, nx, ny, first, end);
    }
}

impl Settings {
    pub(super) fn is_preview(self) -> bool {
        self.output != Output::Image
    }

    pub(super) fn active(self) -> bool {
        self.is_preview() || self.controls.commit(self.scale).usm.amount != 0.0
    }

    fn validate(self) -> Result<(), GpuError> {
        if !self.scale.is_finite() || self.scale <= 0.0 {
            return Err(GpuError::Message(
                "expected a positive sharpening scale".into(),
            ));
        }
        Ok(())
    }
}

fn initialized(device: &wgpu::Device, label: &str, contents: &[u8]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents,
        usage: wgpu::BufferUsages::STORAGE,
    })
}

fn stage(device: &wgpu::Device, entry: &str, bindings: &[(u32, bool)]) -> StagePipe {
    build_stage_with_rounding(
        device,
        entry,
        include_str!("../capture_sharpen.wgsl"),
        entry,
        bindings,
        true,
    )
}
