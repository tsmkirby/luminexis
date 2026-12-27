
use crate::gpu::allocation::CheckedBuffer as _;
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
    horizontal_l: std::sync::OnceLock<StagePipe>,
    // Same-queue scratch only. No frame or readback can observe these.
    scratch: std::sync::Mutex<[Option<wgpu::Buffer>; 3]>,
    prepare: std::sync::OnceLock<StagePipe>,
    capture: std::sync::OnceLock<StagePipe>,
    local_mask: std::sync::OnceLock<StagePipe>,
    registered_mask: std::sync::OnceLock<StagePipe>,
    compose: std::sync::OnceLock<StagePipe>,
}

impl Pipelines {
    pub(super) fn release(&mut self) {
        *self.scratch.get_mut().unwrap() = Default::default();
    }
}

pub(super) struct Frame<'a> {
    pub(super) src: &'a wgpu::Buffer,
    pub(super) dst: &'a wgpu::Buffer,
    pub(super) extent: [u32; 3],
    pub(super) scharr: Option<&'a wgpu::Buffer>,
}

impl GpuPipe {
    pub(super) fn stock_sharpen_pipelines(&self) -> [super::LazyPipeline; 6] {
        [&self.twins.sharp_v, self.horizontal_l_pipeline(), self.prepare_pipeline(),
            self.capture_pipeline(), self.local_mask_pipeline(), self.compose_pipeline()]
            .map(|stage| stage.pipeline.clone())
    }

    fn horizontal_l_pipeline(&self) -> &StagePipe {
        let device = &self.core.device;
        self.capture_sharpen.horizontal_l.get_or_init(|| {
            let source = include_str!("../sharpen.wgsl")
                .replace("dst: array<vec4<f32>>", "dst: array<f32>")
                .replace("dst[i] = p;", "dst[i] = p.x;")
                .replace("vec4<f32>(add(p.x, mul(detail, params.amount)), p.y, p.z, 0.0)",
                         "add(p.x, mul(detail, params.amount))");
            build_stage_with_rounding(device, "capture USM lightness", &source, "horizontal",
                &[(0, true), (1, false), (2, false), (3, true), (4, true)], true)
        })
    }

    fn prepare_pipeline(&self) -> &StagePipe {
        let device = &self.core.device;
        self.capture_sharpen.prepare.get_or_init(|| {
            stage(
                device,
                "prepare_capture",
                &[(0, true), (1, true), (2, false)],
            )
        })
    }

    fn capture_pipeline(&self) -> &StagePipe {
        let device = &self.core.device;
        let global_scratch = self.core.info.backend == wgpu::Backend::Dx12;
        self.capture_sharpen.capture.get_or_init(|| {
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
        })
    }

    fn local_mask_pipeline(&self) -> &StagePipe {
        let device = &self.core.device;
        self.capture_sharpen.local_mask.get_or_init(|| {
            stage(device, "local_mask", &[(0, true), (1, true), (5, false)])
        })
    }

    fn compose_pipeline(&self) -> &StagePipe {
        let device = &self.core.device;
        self.capture_sharpen.compose.get_or_init(|| {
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
        })
    }

    /// Replay capture sharpening on the resident mapped Rec.2020 checkpoint
    /// seeded by upload_mapped_image. The result stays on the device.
    pub fn run_mapped_sharpening(
        &mut self,
        controls: Sharpening,
        scale: f32,
        output: Output,
    ) -> Result<super::RunReport, GpuError> {
        let settings = Settings {
            controls,
            scale,
            output,
        };
        settings.validate()?;
        let started = std::time::Instant::now();
        self.alloc_tail()?;
        self.ensure_bound()?;
        let images = self.images.as_ref().expect("mapped frame");
        let source = images.sigmoid.as_ref().unwrap().clone();
        let working = images.ping.as_ref().unwrap().clone();
        let extent = [self.width, self.height, self.stride];
        let bytes = working.size();
        let lab = self.pooled("mapped sharpening Lab", bytes);
        let result = self.pooled("mapped sharpening result", bytes);
        let mut sharpen_time = self.native_lab_convert(&source, &lab, extent, false, false);
        sharpen_time += self.time_encoder(|this, encoder| {
            let frame = Frame {
                src: &lab,
                dst: &result,
                extent,
                scharr: None,
            };
            this.encode_sharpening(encoder, settings, frame, Some(0), Some(1));
        });
        sharpen_time += self.lab_convert(
            &result,
            &working,
            extent,
            if settings.is_preview() { 2 } else { 1 },
            false,
        );
        self.pool.recycle(lab, bytes, super::IMAGE);
        self.pool.recycle(result, bytes, super::IMAGE);
        let stages = if settings.is_preview() {
            vec![Stage::Display]
        } else {
            vec![Stage::Grade, Stage::Display]
        };
        let (_, mut stage_gpu) = self.submit(&stages, &stages)?;
        if self.timestamps.is_some() {
            stage_gpu.insert(0, (Stage::Sharpen, sharpen_time));
        }
        // A subsequent ordinary mapped render must restore the colour input.
        self.plan.touch(Stage::Agx);
        Ok(super::RunReport {
            stages: std::iter::once(Stage::Sharpen).chain(stages).collect(),
            wall: started.elapsed(),
            gpu_total: (!stage_gpu.is_empty()).then(|| stage_gpu.iter().map(|(_, t)| *t).sum()),
            stage_gpu,
        })
    }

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
            if settings.is_none_or(|s| !s.active()) { self.capture_sharpen.release(); }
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
            device.checked_buffer(&wgpu::BufferDescriptor {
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
        // Vertical USM ends before gain starts. Capture finishes reading
        // luminance before mask response writes. Three scalar planes suffice.
        let mut slots = self.capture_sharpen.scratch.lock().unwrap();
        let mut plane = |index: usize, label, needed| {
            let size = if needed { bytes } else { 4 };
            let slot = &mut slots[index];
            if slot.as_ref().is_some_and(|buf| buf.size() != size) { *slot = None; }
            slot.get_or_insert_with(|| storage(label, size)).clone()
        };
        let usm_result = plane(0, "sharpening USM lightness", usm);
        let gain = plane(1, "sharpening vertical / gain", usm || capture);
        let response = plane(2, "sharpening luminance / response", capture || mask);
        drop(slots);
        if usm {
            let temp = gain.clone();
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
            let horizontal = self.horizontal_l_pipeline();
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
        if capture {
            let prepare = self.prepare_pipeline();
            let global_scratch = self.core.info.backend == wgpu::Backend::Dx12;
            let deconvolve = self.capture_pipeline();
            let y = response.clone();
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
                    self.local_mask_pipeline(),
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
        let compose = self.compose_pipeline();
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
    device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapped_sharpening_matches_rec2020_cpu_export_stage() {
        // Odd width exercises row padding on the same mapped checkpoint as Develop.
        let (w, h) = (101, 73);
        let image = lx_core::ImageF32 {
            w,
            h,
            channels: 4,
            data: (0..w * h)
                .flat_map(|i| {
                    let x = i % w;
                    let y = i / w;
                    let base = if x < 50 { 0.12 } else { 0.56 };
                    let grain = ((17 * x + 11 * y + x * y) % 127) as f32 / 1600.0;
                    [base + grain, base * 0.8 + grain, base * 0.6 + grain, 1.0]
                })
                .collect(),
        };
        let mut pipe = GpuPipe::new().expect("offscreen GPU");
        pipe.upload_mapped_image(&image).unwrap();
        let controls = Sharpening {
            amount: 80.0,
            radius: 1.7,
            detail: 50.0,
            masking: 65.0,
        };
        let mut worst = 0.0f32;
        for scale in [0.2, 1.0] {
            for output in [
                Output::Image,
                Output::Amount,
                Output::Radius,
                Output::Detail,
                Output::Masking,
            ] {
                let cpu = controls.render_rec2020(&image, scale, output);
                pipe.run_mapped_sharpening(controls, scale, output).unwrap();
                let gpu = pipe
                    .read_optional(|images| images.ping.as_ref(), "mapped sharpening")
                    .unwrap();
                assert_eq!(gpu.len(), cpu.data.len());
                let max = gpu
                    .iter()
                    .zip(&cpu.data)
                    .map(|(gpu, cpu)| (gpu - cpu).abs())
                    .fold(0.0f32, f32::max);
                worst = worst.max(max);
                assert!(max <= 1.0e-5, "{output:?} at {scale}: {max:e}");
            }
        }
        assert_eq!(pipe.uploads(), 1);
        eprintln!("mapped sharpening: 10 comparisons, maximum error {worst:e}");
    }
}
