//! Seven Gaussian pyramids for Local Laplacian contrast. Layer zero holds
//! original lightness and the other six layers hold the remapped pyramids.
//! Large pictures build the six remapped pyramids one after the other instead.

use super::stages::run::bind_at;
use super::{
    GpuError, GpuPipe, IMAGE, StagePipe, build_stage_with_rounding, f32_from_bytes, param_buffer,
    read_bytes,
};
use lx_op_bilat::{Mode, Params};
use std::time::Duration;

const SOURCE: &str = include_str!("../local_laplacian.wgsl");
const LAYERS: u32 = 7;
const BAND_POINTS: u32 = 4_000_000;
/// Above this side length only one remapped pyramid is held at a time.
const LARGE_SIDE: u32 = 8192;

#[derive(Default)]
pub(super) struct Pipelines {
    kernels: Option<Kernels>,
    planar: Option<PlanarKernels>,
}

#[derive(Clone)]
struct Kernels {
    remap: StagePipe,
    prepare: StagePipe,
    vertical: StagePipe,
    horizontal: StagePipe,
    collapse: StagePipe,
    output: StagePipe,
}

#[derive(Clone)]
struct PlanarKernels {
    terms: StagePipe,
    sum: StagePipe,
    output: StagePipe,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuParams {
    image: [u32; 4],
    shape: [u32; 4],
    band: [u32; 4],
    curve: [f32; 4],
    gains: [f32; 4],
    rect: [u32; 4],
}

impl GpuParams {
    fn new(image: [u32; 4], params: &Params) -> Self {
        Self {
            image,
            shape: [0; 4],
            rect: [0; 4],
            band: [0; 4],
            curve: [params.sigma_r, params.sigma_s, params.detail, params.midtone],
            gains: [
                (1.0 / params.midtone) * 0.5,
                (1.0 / (params.midtone * params.midtone)) * 17101950.0,
                0.0, // Layer of the one-layer route.
                0.0,
            ],
        }
    }
}

fn plane_bytes(w: u32, h: u32, layers: u32) -> u64 {
    u64::from(w) * u64::from(h) * u64::from(layers) * 4
}

/// One submission for a whole preview, timed from its first to its last dispatch.
struct Batch {
    encoder: wgpu::CommandEncoder,
    begin: Option<u32>,
    end: Option<u32>,
}

impl GpuPipe {
    /// Evaluate Local contrast on Labx, initializing its preserved
    /// fourth channel from the source.
    pub fn eval_local_contrast(
        &mut self,
        input: &[f32],
        w: u32,
        h: u32,
        params: &Params,
        input_scale: f32,
        roi_scale: f32,
    ) -> Result<Vec<f32>, GpuError> {
        let (src, bytes) = self.upload_laplacian_input(input, w, h)?;
        let dst = self.local_contrast_buffer(&src, [w, h, w], params, input_scale, roi_scale);
        let result = dst.and_then(|dst| {
            let result = read_bytes(&self.core, &dst, bytes).map(|v| f32_from_bytes(&v));
            if dst != src {
                self.pool.recycle(dst, bytes, IMAGE);
            }
            result
        });
        self.pool.recycle(src, bytes, IMAGE);
        result
    }

    /// Time resident Local contrast compute after a single upload.
    pub fn bench_local_contrast(
        &mut self,
        input: &[f32],
        w: u32,
        h: u32,
        params: &Params,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        let (src, bytes) = self.upload_laplacian_input(input, w, h)?;
        self.core.queue.submit([]);
        self.core.wait();
        let result = (0..repeats)
            .map(|_| {
                let dst = self.local_contrast_buffer(&src, [w, h, w], params, 1.0, 1.0)?;
                if dst != src {
                    self.pool.recycle(dst, bytes, IMAGE);
                }
                Ok(self.last_twin_time)
            })
            .collect();
        self.pool.recycle(src, bytes, IMAGE);
        result
    }

    fn upload_laplacian_input(
        &mut self,
        input: &[f32],
        w: u32,
        h: u32,
    ) -> Result<(wgpu::Buffer, u64), GpuError> {
        let bytes = plane_bytes(w, h, 4);
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if bytes == 0 || bytes > limit || input.len() as u64 * 4 != bytes {
            return Err(GpuError::Message("invalid Local Laplacian image".into()));
        }
        let src = self.pooled("Local Laplacian input", bytes);
        self.core
            .queue
            .write_buffer(&src, 0, bytemuck::cast_slice(input));
        Ok((src, bytes))
    }

    pub(super) fn local_contrast_buffer(
        &mut self,
        src: &wgpu::Buffer,
        [width, height, stride]: [u32; 3],
        params: &Params,
        input_scale: f32,
        roi_scale: f32,
    ) -> Result<wgpu::Buffer, GpuError> {
        self.local_contrast_input(
            src,
            [width, height, stride],
            params,
            input_scale,
            roi_scale,
            false,
        )
    }

    pub(super) fn local_contrast_preview(
        &mut self,
        src: &wgpu::Buffer,
        extent: [u32; 3],
        params: &Params,
        roi_scale: f32,
    ) -> Result<wgpu::Buffer, GpuError> {
        self.local_contrast_input(src, extent, params, 1.0, roi_scale, true)
    }

    fn local_contrast_input(
        &mut self,
        src: &wgpu::Buffer,
        [width, height, stride]: [u32; 3],
        params: &Params,
        input_scale: f32,
        roi_scale: f32,
        batch: bool,
    ) -> Result<wgpu::Buffer, GpuError> {
        let bytes = plane_bytes(stride, height, 4);
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if width == 0
            || height == 0
            || width.max(height).div_ceil(16)
                > self.core.device.limits().max_compute_workgroups_per_dimension
            || stride < width
            || bytes > limit
            || src.size() < bytes
        {
            return Err(GpuError::Message(
                "unsupported Local contrast GPU extent".into(),
            ));
        }
        if params.mode == Mode::Bilateral {
            return self.local_bilateral_buffer(
                src,
                [width, height, stride],
                params,
                input_scale,
                roi_scale,
            );
        }
        self.local_laplacian_buffer(src, [width, height, stride], params, bytes, limit, batch)
    }

    fn local_laplacian_buffer(
        &mut self,
        src: &wgpu::Buffer,
        [width, height, stride]: [u32; 3],
        params: &Params,
        bytes: u64,
        limit: u64,
        batch: bool,
    ) -> Result<wgpu::Buffer, GpuError> {
        self.last_twin_time = Duration::ZERO;
        if width.min(height) < 4 {
            return Ok(src.clone());
        }

        let levels = width.min(height).ilog2();
        let pad = 1 << (levels - 1);
        let mut dimensions = vec![(width, height)];
        let (mut w, mut h) = (width + 2 * pad, height + 2 * pad);
        for _ in 1..levels {
            (w, h) = (w.div_ceil(2), h.div_ceil(2));
            dimensions.push((w, h));
        }
        if width.max(height) > LARGE_SIDE || (self.native_running && bytes > 256 * 1024 * 1024) {
            return self.local_laplacian_planar(
                src, [width, height, stride, pad], &dimensions, params, bytes, limit,
            );
        }
        if plane_bytes(width, height, LAYERS) > limit
            || dimensions.windows(2).any(|d| {
                plane_bytes(d[0].0 + 1, d[1].1, LAYERS) > limit
                    || plane_bytes(d[1].0, d[1].1, LAYERS) > limit
            })
        {
            return Err(GpuError::Message(
                "Local Laplacian pyramid exceeds GPU storage limit".into(),
            ));
        }

        let kernels = self.laplacian_kernels();
        // Preview reductions index by shape, never by capacity. Fit can
        // borrow the larger levels left idle by the detail reconstruction.
        let seed = self.pooled_at_least(
            "Local Laplacian original and remaps",
            plane_bytes(width, height, LAYERS),
        );
        let param_buf = param_buffer(&self.core.device, "Local Laplacian parameters", size_of::<GpuParams>() as u64);
        let mut encoder = batch.then(|| Batch {
            encoder: self.core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Develop Clarity"),
            }),
            begin: Some(0),
            end: None,
        });
        let mut gpu = GpuParams::new([width, height, stride, pad], params);
        self.laplacian_dispatch(
            "prepare", &kernels.prepare,
            &[(0, src), (4, &seed)],
            &param_buf,
            &mut gpu,
            encoder.as_mut(),
            [width, height, LAYERS, 0],
        );
        let mut pyramid = vec![seed];
        for (level, pair) in dimensions.windows(2).enumerate() {
            let (fw, fh) = pair[0];
            let (ow, oh) = pair[1];
            let temporary_size = plane_bytes(fw + 1, oh, LAYERS);
            let vertical = self.pooled_at_least("Local Laplacian vertical scratch", temporary_size);
            let temporary_size = vertical.size();
            let reduced = self.pooled_at_least(
                "Local Laplacian Gaussian level",
                plane_bytes(ow, oh, LAYERS),
            );
            let halo = if level == 0 { pad } else { 0 };
            gpu.shape = [fw, fh, ow, oh];
            self.laplacian_dispatch(
                "vertical", &kernels.vertical,
                &[(1, pyramid.last().unwrap()), (4, &vertical)],
                &param_buf,
                &mut gpu,
                encoder.as_mut(),
                [fw + 1, oh, LAYERS, halo],
            );
            self.laplacian_dispatch(
                "horizontal", &kernels.horizontal,
                &[(1, &vertical), (4, &reduced)],
                &param_buf,
                &mut gpu,
                encoder.as_mut(),
                [ow, oh, LAYERS, halo],
            );
            self.pool.recycle(vertical, temporary_size, IMAGE);
            pyramid.push(reduced);
        }

        let mut reconstruction = None;
        for level in (1..pyramid.len() - 1).rev() {
            let (fw, fh) = dimensions[level];
            let (cw, ch) = dimensions[level + 1];
            let fine = &pyramid[level];
            let coarse = &pyramid[level + 1];
            let out = self.pooled(
                "Local Laplacian reconstructed level",
                plane_bytes(fw, fh, 1),
            );
            gpu.shape = [fw, fh, cw, ch];
            self.laplacian_dispatch(
                "collapse", &kernels.collapse,
                &[
                    (1, fine),
                    (2, coarse),
                    (3, reconstruction.as_ref().unwrap_or(coarse)),
                    (4, &out),
                ],
                &param_buf,
                &mut gpu,
                encoder.as_mut(),
                [fw, fh, 1, 0],
            );
            if let Some(previous) = reconstruction.replace(out) {
                let size = previous.size();
                self.pool.recycle(previous, size, IMAGE);
            }
        }
        if let Some(batch) = &mut encoder { batch.end = Some(1); }
        let out = self.pooled("Local Laplacian output Labx", bytes);
        let (cw, ch) = dimensions[1];
        gpu.shape = [width, height, cw, ch];
        self.laplacian_dispatch(
            "output", &kernels.output,
            &[
                (0, src),
                (1, &pyramid[0]),
                (2, &pyramid[1]),
                (3, reconstruction.as_ref().unwrap_or(&pyramid[1])),
                (5, &out),
            ],
            &param_buf,
            &mut gpu,
            encoder.as_mut(),
            [width, height, 1, pad],
        );
        if let Some(Batch { mut encoder, .. }) = encoder {
            if let Some(ts) = self.timestamps.as_ref() {
                encoder.resolve_query_set(&ts.set, 0..2, &ts.resolve, 0);
                encoder.copy_buffer_to_buffer(&ts.resolve, 0, &ts.staging, 0, 16);
            }
            self.core.queue.submit([encoder.finish()]);
            self.last_twin_time = self.read_span().unwrap_or_default();
        }
        for buffer in pyramid.into_iter().chain(reconstruction) {
            let size = buffer.size();
            self.pool.recycle(buffer, size, IMAGE);
        }
        Ok(out)
    }

    pub(super) fn clarity_pipelines(&mut self) -> [super::LazyPipeline; 9] {
        let k = self.laplacian_kernels();
        let p = self.laplacian_planar_kernels();
        [k.prepare, k.remap, k.vertical, k.horizontal, k.collapse, k.output, p.terms, p.sum, p.output]
            .map(|stage| stage.pipeline)
    }

    fn laplacian_kernels(&mut self) -> Kernels {
        self.local_laplacian
            .kernels
            .get_or_insert_with(|| {
                let device = &self.core.device;
                let make = |label, entry, bindings: &[(u32, bool)]| {
                    build_stage_with_rounding(device, label, SOURCE, entry, bindings, true)
                };
                let reduce = &[(1, true), (4, false), (6, true)];
                Kernels {
                    prepare: make(
                        "Local Laplacian remap",
                        "prepare",
                        &[(0, true), (4, false), (6, true)],
                    ),
                    remap: make("Clarity planar remap", "remap_lightness", reduce),
                    vertical: make("Local Laplacian vertical reduction", "vertical", reduce),
                    horizontal: make("Local Laplacian horizontal reduction", "horizontal", reduce),
                    collapse: make(
                        "Local Laplacian collapse",
                        "collapse_plane",
                        &[(1, true), (2, true), (3, true), (4, false), (6, true)],
                    ),
                    output: make(
                        "Local Laplacian output",
                        "collapse_lab",
                        &[
                            (0, true),
                            (1, true),
                            (2, true),
                            (3, true),
                            (5, false),
                            (6, true),
                        ],
                    ),
                }
            })
            .clone()
    }

    fn laplacian_planar_kernels(&mut self) -> PlanarKernels {
        self.local_laplacian
            .planar
            .get_or_insert_with(|| {
                let device = &self.core.device;
                let make = |label, entry, bindings: &[(u32, bool)]| {
                    build_stage_with_rounding(device, label, SOURCE, entry, bindings, true)
                };
                PlanarKernels {
                    terms: make(
                        "Local Laplacian remap terms",
                        "remap_terms",
                        &[(1, true), (2, true), (3, true), (4, false), (6, true)],
                    ),
                    sum: make(
                        "Local Laplacian term sum",
                        "sum_plane",
                        &[(2, true), (3, true), (4, false), (6, true)],
                    ),
                    output: make(
                        "Local Laplacian term output",
                        "sum_lab",
                        &[(0, true), (2, true), (3, true), (5, false), (6, true)],
                    ),
                }
            })
            .clone()
    }

    // A small pyramid tail can share a submission without increasing
    // the per-submit point limit. Keep the individual spans for profiling.
    fn laplacian_batch(&self) -> Option<Batch> {
        (!self.profile_native_submission()).then(|| Batch {
            encoder: self.core.device.create_command_encoder(&Default::default()),
            begin: None,
            end: None,
        })
    }

    /// Fill one single-layer pyramid: the original for `layer` 0, otherwise the
    /// remap around centre `layer - 1`.
    fn laplacian_plane_pyramid(
        &mut self,
        kernels: &Kernels,
        src: &wgpu::Buffer,
        pyramid: &[wgpu::Buffer],
        dimensions: &[(u32, u32)],
        scratch: &wgpu::Buffer,
        param_buf: &wgpu::Buffer,
        gpu: &mut GpuParams,
        layer: u32,
    ) {
        let [width, height, _, pad] = gpu.image;
        gpu.gains[2] = layer as f32;
        // The original pyramid already stores L * 0.01 with the same rounding.
        // Use that contiguous channel for the six window remaps.
        let (stage, binding) = if layer != 0 && self.clarity_window.is_some() {
            (&kernels.remap, 1)
        } else {
            (&kernels.prepare, 0)
        };
        self.laplacian_dispatch(
            "prepare", stage, &[(binding, src), (4, &pyramid[0])], param_buf, gpu, None,
            [width, height, 1, 0],
        );
        let mut remaining: u64 = dimensions.windows(2).map(|d|
            u64::from(d[0].0 + 1 + d[1].0) * u64::from(d[1].1)).sum();
        let mut batch = None;
        for (level, pair) in dimensions.windows(2).enumerate() {
            if remaining <= u64::from(BAND_POINTS) && batch.is_none() {
                batch = self.laplacian_batch();
            }
            let ((fw, fh), (ow, oh)) = (pair[0], pair[1]);
            let halo = if level == 0 { pad } else { 0 };
            gpu.shape = [fw, fh, ow, oh];
            self.laplacian_dispatch(
                "vertical", &kernels.vertical, &[(1, &pyramid[level]), (4, scratch)], param_buf, gpu, batch.as_mut(),
                [fw + 1, oh, 1, halo],
            );
            self.laplacian_dispatch(
                "horizontal", &kernels.horizontal, &[(1, scratch), (4, &pyramid[level + 1])], param_buf, gpu, batch.as_mut(),
                [ow, oh, 1, halo],
            );
            remaining -= u64::from(fw + 1 + ow) * u64::from(oh);
        }
        if let Some(batch) = batch { self.core.queue.submit([batch.encoder.finish()]); }
    }

    /// The seven-layer route with one remapped pyramid in memory at a time. A
    /// pixel uses two of the six, and their products are kept until the end, so
    /// the arithmetic and its order are those of `collapse` in the shader.
    fn local_laplacian_planar(
        &mut self,
        src: &wgpu::Buffer,
        image: [u32; 4],
        dimensions: &[(u32, u32)],
        params: &Params,
        bytes: u64,
        limit: u64,
    ) -> Result<wgpu::Buffer, GpuError> {
        let pad = image[3];
        let levels = dimensions.len();
        let scratch_bytes = dimensions.windows(2)
            .map(|pair| plane_bytes(pair[0].0 + 1, pair[1].1, 1))
            .max().unwrap_or(0);
        if scratch_bytes > limit || dimensions.iter().any(|&(w, h)| plane_bytes(w, h, 2) > limit) {
            return Err(GpuError::Message(
                "Local Laplacian pyramid exceeds GPU storage limit".into(),
            ));
        }
        let kernels = self.laplacian_kernels();
        let planar = self.laplacian_planar_kernels();
        // The native Mixer has retired its RGBA workspace by now. Borrow
        // those capacities for the two finest scalar planes and scratch.
        // All indices use the pyramid shape, never the binding length.
        let borrow = self.clarity_window.is_some() && self.twins.live[super::stages::LIVE_CE];
        let mut planes = |label: &str, layers: u32, count: usize| -> Vec<wgpu::Buffer> {
            dimensions[..count].iter()
                .enumerate().map(|(level, &(w, h))| {
                    let size = plane_bytes(w, h, layers);
                    if borrow && level == 0 { self.pooled_at_least(label, size) }
                    else { self.pooled(label, size) }
                })
                .collect()
        };
        let mut original = planes("Local Laplacian original", 1, levels);
        let remapped = planes("Local Laplacian one remap", 1, levels);
        // expand() reads the parent and its immediate neighbours. Level
        // zero alone has implicit padding. Carry global coordinates through
        // the collapse so the parity of every expansion stays unchanged.
        let mut rects = Vec::with_capacity(levels);
        let mut rect = self.clarity_window.unwrap_or([0, 0, image[0], image[1]]);
        for (level, &(w, h)) in dimensions.iter().enumerate() {
            if level != 0 {
                let offset = if level == 1 { pad } else { 0 };
                let parent = |start: u32, size: u32, limit: u32| {
                    let lo = ((start + offset) / 2).saturating_sub(2);
                    let hi = ((start + size + offset).div_ceil(2) + 2).min(limit);
                    (lo, hi - lo)
                };
                let (x, width) = parent(rect[0], rect[2], w);
                let (y, height) = parent(rect[1], rect[3], h);
                rect = [x, y, width, height];
            }
            rects.push(if self.clarity_window.is_some() { rect } else { [0, 0, w, h] });
        }
        let mut terms: Vec<_> = rects[..levels - 1].iter().map(|&[_, _, w, h]|
            self.pooled("Local Laplacian remap terms", plane_bytes(w, h, 2))).collect();
        let scratch = if borrow {
            self.pooled_at_least("Local Laplacian vertical scratch", scratch_bytes)
        } else {
            self.pooled("Local Laplacian vertical scratch", scratch_bytes)
        };
        let param_buf = param_buffer(&self.core.device, "Local Laplacian parameters", size_of::<GpuParams>() as u64);
        let mut gpu = GpuParams::new(image, params);
        self.laplacian_plane_pyramid(
            &kernels, src, &original, dimensions, &scratch, &param_buf, &mut gpu, 0,
        );
        let term_points: u64 = rects[..levels - 1].iter()
            .map(|r| u64::from(r[2]) * u64::from(r[3])).sum();
        for layer in 1..LAYERS {
            self.laplacian_plane_pyramid(
                &kernels, if self.clarity_window.is_some() { &original[0] } else { src }, &remapped, dimensions, &scratch, &param_buf, &mut gpu, layer,
            );
            let mut batch = if term_points <= u64::from(BAND_POINTS) {
                self.laplacian_batch()
            } else { None };
            for level in 0..levels - 1 {
                let ((fw, fh), (cw, ch)) = (dimensions[level], dimensions[level + 1]);
                gpu.shape = [fw, fh, cw, ch];
                gpu.rect = rects[level];
                self.laplacian_dispatch(
                    "terms", &planar.terms,
                    &[
                        (1, &original[level]),
                        (2, &remapped[level]),
                        (3, &remapped[level + 1]),
                        (4, &terms[level]),
                    ],
                    &param_buf,
                    &mut gpu,
                    batch.as_mut(),
                    [rects[level][2], rects[level][3], 1, if level == 0 { pad } else { 0 }],
                );
            }
            if let Some(batch) = batch { self.core.queue.submit([batch.encoder.finish()]); }
        }
        // The finer original levels are finished and have the size the
        // reconstruction needs, so it is written over them.
        // Window sums form a small dependent chain. Keep the dispatch
        // boundaries, but submit the chain once under the usual point cap.
        let sum_points = term_points - u64::from(rects[0][2]) * u64::from(rects[0][3]);
        let mut sums = if self.clarity_window.is_some() && sum_points <= u64::from(BAND_POINTS) {
            self.laplacian_batch()
        } else { None };
        for level in (1..levels - 1).rev() {
            let ((fw, fh), (cw, ch)) = (dimensions[level], dimensions[level + 1]);
            gpu.shape = [fw, fh, cw, ch];
            gpu.rect = rects[level];
            self.laplacian_dispatch(
                "sum", &planar.sum,
                &[(2, &terms[level]), (3, &original[level + 1]), (4, &original[level])],
                &param_buf,
                &mut gpu,
                sums.as_mut(),
                [rects[level][2], rects[level][3], 1, 0],
            );
        }
        if let Some(batch) = sums { self.core.queue.submit([batch.encoder.finish()]); }
        // Only the level-one reconstruction and the two level-zero terms
        // are still read. Retire everything else before allocating output.
        let reconstructed = original.swap_remove(1);
        let terms0 = terms.swap_remove(0);
        for buffer in original.into_iter().chain(remapped).chain(terms).chain([scratch]) {
            self.retire_laplacian_plane(buffer);
        }
        gpu.rect = rects[0];
        gpu.gains[3] = self.clarity_window.map_or(image[2], |r| r[2]) as f32;
        let output_bytes = self.clarity_window.map_or(bytes, |[_, _, w, h]| plane_bytes(w, h, 4));
        let out = self.pooled("Local Laplacian output Labx", output_bytes);
        let ((fw, fh), (cw, ch)) = (dimensions[0], dimensions[1]);
        gpu.shape = [fw, fh, cw, ch];
        self.laplacian_dispatch(
            "output", &planar.output,
            &[(0, src), (2, &terms0), (3, &reconstructed), (5, &out)],
            &param_buf,
            &mut gpu,
            None,
            [rects[0][2], rects[0][3], 1, pad],
        );
        self.retire_laplacian_plane(reconstructed);
        self.retire_laplacian_plane(terms0);
        Ok(out)
    }

    fn retire_laplacian_plane(&mut self, buffer: wgpu::Buffer) {
        let size = buffer.size();
        if self.native_running && !self.transient_frame {
            self.pool.recycle(buffer, size, IMAGE);
        } else {
            drop(buffer);
            self.pool.destroy(size);
        }
    }

    fn laplacian_dispatch(
        &mut self,
        label: &str,
        stage: &StagePipe,
        buffers: &[(u32, &wgpu::Buffer)],
        param_buf: &wgpu::Buffer,
        params: &mut GpuParams,
        mut encoder: Option<&mut Batch>,
        [w, h, layers, pad]: [u32; 4],
    ) {
        let profile = self.timestamps.is_some()
            && std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some();
        let started = profile.then(std::time::Instant::now);
        let before = self.last_twin_time;
        let group = encoder.is_none().then(|| {
            let mut bindings = buffers.to_vec();
            bindings.push((6, param_buf));
            bind_at(&self.core.device, &stage.layout, &bindings)
        });
        let columns = w.div_ceil(16);
        let row_step = (BAND_POINTS / (w * layers) / 16).max(1) * 16;
        for start in (0..h).step_by(row_step as usize) {
            let count = row_step.min(h - start);
            let groups = [columns * layers, count.div_ceil(16)];
            params.band = [start, count, columns * 16, pad];
            if let Some(batch) = encoder.as_deref_mut() {
                let end = batch.end.filter(|_| start + count == h);
                // Each pending dispatch needs its own parameters until submit.
                let uniform = param_buffer(
                    &self.core.device,
                    "Clarity band",
                    size_of::<GpuParams>() as u64,
                );
                self.core
                    .queue
                    .write_buffer(&uniform, 0, bytemuck::bytes_of(params));
                let mut bindings = buffers.to_vec();
                bindings.push((6, &uniform));
                let band = bind_at(&self.core.device, &stage.layout, &bindings);
                self.record(
                    &mut batch.encoder,
                    &stage.pipeline,
                    &band,
                    groups[0],
                    groups[1],
                    batch.begin.take(),
                    end,
                );
            } else {
                self.core
                    .queue
                    .write_buffer(param_buf, 0, bytemuck::bytes_of(params));
                let elapsed = self.submit_prefix(|this, encoder| {
                    this.record(
                        encoder,
                        &stage.pipeline,
                        group.as_ref().expect("unbatched Clarity"),
                        groups[0],
                        groups[1],
                        Some(0),
                        Some(1),
                    );
                });
                self.last_twin_time += elapsed;
            }
        }
        if let Some(start) = started.filter(|_| encoder.is_none()) {
            eprintln!("clarity pass={label} layer={} size={w}x{h} bands={} gpu_ms={:.4} wall_ms={:.4}",
                params.gains[2] as u32, h.div_ceil(row_step),
                (self.last_twin_time - before).as_secs_f64() * 1e3, start.elapsed().as_secs_f64() * 1e3);
        }
    }
}
