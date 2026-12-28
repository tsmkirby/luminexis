//! Device-resident warp and vignette, with bounded uploads of host correction maps.
use super::{
    GpuError, GpuPipe, IMAGE, StagePipe, bind_n, build_stage_with_rounding, f32_from_bytes,
    param_buffer, read_bytes,
};
use lx_op_lens::{Interpolator, LensCorrection, Pipe, Roi, VignetteDisplay, gpu::LensMap};
use std::time::{Duration, Instant};

const SOURCE_F64: &str = concat!(
    include_str!("../lens.wgsl"),
    "\n",
    include_str!("../lens_f64.wgsl")
);
const SOURCE_F32: &str = concat!(
    include_str!("../lens.wgsl"),
    "\n",
    include_str!("../lens_f32.wgsl")
);
const BINDINGS: [(u32, bool); 4] = [(0, true), (1, false), (2, true), (3, true)];
const LUT_WORDS: usize = 512;
const SPLINE_WORDS: usize = 16;
// At most 18 MiB of coordinates per dispatch, even on full-resolution images.
const BAND_PIXELS: u32 = 768 * 1024;

#[derive(Default)]
pub(super) struct Pipelines {
    color: Option<StagePipe>,
    warp: Option<StagePipe>,
    color_constants: Option<StaticMap>,
    warp_constants: Option<StaticMap>,
}

struct StaticMap {
    words: Vec<u32>,
    buffer: wgpu::Buffer,
}

impl StaticMap {
    fn upload(
        slot: &mut Option<Self>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        coefficients: &[f32],
    ) -> wgpu::Buffer {
        if let Some(map) = slot.as_ref().filter(|map| {
            map.words
                .iter()
                .copied()
                .eq(coefficients.iter().map(|v| v.to_bits()))
        }) {
            return map.buffer.clone();
        }
        let buffer = param_buffer(
            device,
            "lens static coefficients",
            (coefficients.len().max(1) * 4) as u64,
        );
        if !coefficients.is_empty() {
            queue.write_buffer(&buffer, 0, bytemuck::cast_slice(coefficients));
        }
        *slot = Some(Self {
            words: coefficients.iter().map(|v| v.to_bits()).collect(),
            buffer: buffer.clone(),
        });
        buffer
    }
}

#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Params {
    width: u32,
    height: u32,
    stride: u32,
    out_width: u32,
    out_height: u32,
    out_stride: u32,
    first: u32,
    rows: u32,
    half_width: u32,
    lanczos: u32,
    warp: u32,
    alpha: u32,
    linear_copy: u32,
    dx: i32,
    dy: i32,
    manual: u32,
    mask: u32,
    optical: u32,
    clip_rgb: u32,
    clip_alpha: u32,
    in_x: i32,
    in_y: i32,
    out_x: i32,
    out_y: i32,
    radial_count: u32,
    radial_green: u32,
    center_x: f32,
    center_y: f32,
    normalizer: f32,
    inverse_scale: f32,
    manual_center_x: f32,
    manual_center_y: f32,
    manual_normalizer: f32,
    manual_strength: f32,
}

fn append_spline(data: &mut Vec<f32>, knots: &[f32], values: &[f32]) {
    data.extend_from_slice(values);
    data.resize(data.len() + SPLINE_WORDS - values.len(), 0.0);
    let first = data.len();
    data.extend(
        knots
            .windows(2)
            .zip(values.windows(2))
            .map(|(k, v)| (v[1] - v[0]) / (k[1] - k[0])),
    );
    data.resize(first + SPLINE_WORDS, 0.0);
}

impl GpuPipe {
    fn lens_shader(&self) -> &'static str {
        if self.core.info.backend == wgpu::Backend::Vulkan
            && self
                .core
                .device
                .features()
                .contains(wgpu::Features::SHADER_F64 | wgpu::Features::PASSTHROUGH_SHADERS)
        {
            SOURCE_F64
        } else {
            SOURCE_F32
        }
    }

    pub fn eval_lens(
        &mut self,
        pixels: &[f32],
        lens: &LensCorrection,
        pipe: Pipe,
        display: VignetteDisplay,
        input: Roi,
        output: Roi,
    ) -> Result<Vec<f32>, GpuError> {
        let (src, bytes) = self.upload_lens_input(pixels, input)?;
        let dst = self.lens_buffer(&src, lens, pipe, display, input, output, input.width as u32);
        self.pool.recycle(src, bytes, IMAGE);
        let dst = dst?;
        let bytes = dst.size();
        let result = read_bytes(&self.core, &dst, bytes).map(|b| f32_from_bytes(&b));
        self.pool.recycle(dst, bytes, IMAGE);
        result
    }

    /// Returns device and wall times, including per-run host maps in wall time.
    pub fn bench_lens(
        &mut self,
        pixels: &[f32],
        lens: &LensCorrection,
        pipe: Pipe,
        roi: Roi,
        repeats: usize,
    ) -> Result<Vec<(Duration, Duration)>, GpuError> {
        let (src, bytes) = self.upload_lens_input(pixels, roi)?;
        self.core.queue.submit([]);
        self.core.wait();
        let result = (0..repeats)
            .map(|_| {
                let started = Instant::now();
                let dst = self.lens_buffer(
                    &src,
                    lens,
                    pipe,
                    VignetteDisplay::default(),
                    roi,
                    roi,
                    roi.width as u32,
                )?;
                self.pool.recycle(dst, bytes, IMAGE);
                Ok((self.last_twin_time, started.elapsed()))
            })
            .collect();
        self.pool.recycle(src, bytes, IMAGE);
        result
    }

    fn upload_lens_input(
        &mut self,
        pixels: &[f32],
        roi: Roi,
    ) -> Result<(wgpu::Buffer, u64), GpuError> {
        let bytes = self.lens_extent(roi, roi.width as u32)?;
        if pixels.len() as u64 * 4 != bytes {
            return Err(GpuError::Message("invalid lens RGBA input length".into()));
        }
        let src = self.pooled("lens input", bytes);
        self.core
            .queue
            .write_buffer(&src, 0, bytemuck::cast_slice(pixels));
        Ok((src, bytes))
    }

    fn lens_extent(&self, roi: Roi, stride: u32) -> Result<u64, GpuError> {
        let limit = self.core.device.limits();
        let bytes = u64::from(stride)
            .checked_mul(roi.height as u64)
            .and_then(|size| size.checked_mul(16));
        if roi.width <= 0
            || roi.height <= 0
            || stride < roi.width as u32
            || (roi.width as u32).div_ceil(16) > limit.max_compute_workgroups_per_dimension
            || roi.width as u32 > BAND_PIXELS
            || roi.width as u64 * 24 > limit.max_storage_buffer_binding_size
            || bytes.is_none_or(|n| n > u64::from(limit.max_storage_buffer_binding_size))
        {
            return Err(GpuError::Message("lens ROI exceeds device limits".into()));
        }
        Ok(bytes.unwrap())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn lens_buffer(
        &mut self,
        src: &wgpu::Buffer,
        lens: &LensCorrection,
        pipe: Pipe,
        display: VignetteDisplay,
        input: Roi,
        output: Roi,
        stride: u32,
    ) -> Result<wgpu::Buffer, GpuError> {
        let in_bytes = self.lens_extent(input, stride)?;
        let out_bytes = self.lens_extent(output, output.width as u32)?;
        if src.size() < in_bytes
            || src.size() > u64::from(self.core.device.limits().max_storage_buffer_binding_size)
        {
            return Err(GpuError::Message("invalid device lens input length".into()));
        }
        let map = LensMap::new(lens, pipe, display, input, output)
            .map_err(|err| GpuError::Message(format!("prepare lens correction: {err:?}")))?;
        let mut elapsed = Duration::ZERO;
        let prepared = (map.has_manual_vignette() || map.pre_color()).then(|| {
            let dst = self.pooled("lens pre-vignette", in_bytes);
            elapsed += self.lens_color(src, &dst, &map, input, stride, false);
            dst
        });
        if !map.warps() && !map.post_color() && input == output && stride == output.width as u32 {
            if let Some(prepared) = prepared {
                self.last_twin_time = elapsed;
                return Ok(prepared);
            }
        }
        let warped = self.pooled("lens warped", out_bytes);
        let params = Params {
            width: input.width as u32,
            height: input.height as u32,
            stride,
            out_width: output.width as u32,
            out_height: output.height as u32,
            out_stride: output.width as u32,
            half_width: pipe.interpolation.half_width() as u32,
            lanczos: u32::from(matches!(
                pipe.interpolation,
                Interpolator::Lanczos2 | Interpolator::Lanczos3
            )),
            warp: u32::from(map.warps()),
            alpha: u32::from(map.samples_alpha()),
            linear_copy: u32::from(map.linear_copy()),
            dx: output.x.saturating_sub(input.x),
            dy: output.y.saturating_sub(input.y),
            in_x: input.x,
            in_y: input.y,
            out_x: output.x,
            out_y: output.y,
            ..Default::default()
        };
        elapsed += self.lens_warp(prepared.as_ref().unwrap_or(src), &warped, &map, params);
        if let Some(prepared) = prepared {
            self.pool.recycle(prepared, in_bytes, IMAGE);
        }
        let dst = if map.post_color() {
            let dst = self.pooled("lens post-vignette", out_bytes);
            elapsed += self.lens_color(&warped, &dst, &map, output, output.width as u32, true);
            self.pool.recycle(warped, out_bytes, IMAGE);
            dst
        } else {
            warped
        };
        self.last_twin_time = elapsed;
        Ok(dst)
    }

    fn lens_warp(
        &mut self,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        map: &LensMap<'_>,
        mut params: Params,
    ) -> Duration {
        let source = self.lens_shader();
        let mut coefficients = Vec::new();
        if source == SOURCE_F64 {
            if let Some(radial) = map.radial_metadata() {
                let c = radial.coefficients;
                let knots = c.distortion_knots;
                params.radial_count = knots.len() as u32;
                params.radial_green = u32::from(radial.use_green);
                [params.center_x, params.center_y] = radial.center;
                params.normalizer = radial.normalizer;
                params.inverse_scale = radial.inverse_scale;
                coefficients.extend_from_slice(knots);
                coefficients.resize(SPLINE_WORDS, 0.0);
                for plane in c.rgb {
                    append_spline(&mut coefficients, knots, plane);
                }
            }
        }
        if let Some(m) = map.lcp.filter(|m| m.base.is_some()) {
            params.warp = 2;
            [params.center_x, params.center_y] = m.center;
            params.inverse_scale = m.inverse_scale;
            params.radial_green = u32::from(m.ca.is_none());
            if let Some(base) = m.base { coefficients.extend_from_slice(&base.words()); }
            if let Some(ca) = m.ca {
                for plane in ca { coefficients.extend_from_slice(&plane.words()); }
            }
        }
        let upload_map = map.warps() && coefficients.is_empty();
        let stage = self
            .lens
            .warp
            .get_or_insert_with(|| {
                build_stage_with_rounding(
                    &self.core.device,
                    "lens warp",
                    source,
                    "warp",
                    &BINDINGS,
                    true,
                )
            })
            .clone();
        let rows = self.lens_band_height(params.out_width, 24);
        let mut data = vec![
            [[0.0f32; 2]; 3];
            if upload_map {
                (rows.min(params.out_height) * params.out_width) as usize
            } else {
                0
            }
        ];
        let (maps, recycle) = if upload_map {
            (
                self.pooled("lens coordinate band", (data.len() * 24) as u64),
                true,
            )
        } else {
            (
                StaticMap::upload(
                    &mut self.lens.warp_constants,
                    &self.core.device,
                    &self.core.queue,
                    &coefficients,
                ),
                false,
            )
        };
        let elapsed = self.lens_bands(
            src,
            dst,
            &stage,
            params,
            rows,
            &maps,
            |first, height, buf, queue| {
                if upload_map {
                    let active = &mut data[..(height * params.out_width) as usize];
                    map.coordinates(first as usize, active);
                    queue.write_buffer(buf, 0, bytemuck::cast_slice(active));
                }
            },
        );
        if recycle {
            let size = maps.size();
            self.pool.recycle(maps, size, IMAGE);
        }
        elapsed
    }

    fn lens_color(
        &mut self,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        map: &LensMap<'_>,
        roi: Roi,
        stride: u32,
        post: bool,
    ) -> Duration {
        let source = self.lens_shader();
        let stage = self
            .lens
            .color
            .get_or_insert_with(|| {
                build_stage_with_rounding(
                    &self.core.device,
                    "lens vignette",
                    source,
                    "color",
                    &BINDINGS,
                    true,
                )
            })
            .clone();
        let width = roi.width as u32;
        let height = roi.height as u32;
        let rows = self.lens_band_height(width, 8);
        let mut params = Params {
            width,
            height,
            stride,
            out_width: width,
            out_height: height,
            out_stride: stride,
            in_x: roi.x,
            in_y: roi.y,
            manual: u32::from(!post && map.has_manual_vignette()),
            mask: u32::from(!post && map.shows_vignette_mask()),
            optical: u32::from(if post {
                map.post_color()
            } else {
                map.pre_color()
            }),
            alpha: u32::from(!post),
            clip_rgb: u32::from(post),
            clip_alpha: u32::from(!post && map.clips_pre_color()),
            ..Default::default()
        };
        let mut coefficients = vec![0.0; LUT_WORDS];
        if !post {
            if let Some(manual) = map.manual_vignette() {
                coefficients.copy_from_slice(manual.lut);
                [params.manual_center_x, params.manual_center_y] = manual.center;
                params.manual_normalizer = manual.normalizer;
                params.manual_strength = manual.strength;
            }
            if source == SOURCE_F64 {
                if let Some(radial) = map.radial_metadata().filter(|radial| radial.vignette) {
                    let c = radial.coefficients;
                    let knots = c.vignette_knots;
                    params.radial_count = knots.len() as u32;
                    [params.center_x, params.center_y] = radial.center;
                    params.normalizer = radial.normalizer;
                    coefficients.extend_from_slice(knots);
                    coefficients.resize(LUT_WORDS + SPLINE_WORDS, 0.0);
                    append_spline(&mut coefficients, knots, c.vignette);
                }
            }
        }
        if let Some(v) = map.lcp.and_then(|m| m.vignette) {
            params.optical = 2;
            coefficients.extend_from_slice(&v.words());
        }
        let upload_map = params.optical == 1 && params.radial_count == 0;
        let mut data = vec![
            0.0f32;
            if upload_map {
                (rows.min(height) * width) as usize
            } else {
                0
            }
        ];
        let maps = if upload_map {
            let maps = self.pooled(
                "lens gain band",
                ((coefficients.len() + data.len()) * 4) as u64,
            );
            self.core
                .queue
                .write_buffer(&maps, 0, bytemuck::cast_slice(&coefficients));
            maps
        } else {
            StaticMap::upload(
                &mut self.lens.color_constants,
                &self.core.device,
                &self.core.queue,
                &coefficients,
            )
        };
        let elapsed = self.lens_bands(
            src,
            dst,
            &stage,
            params,
            rows,
            &maps,
            |first, rows, buf, queue| {
                if upload_map {
                    let active = &mut data[..(rows * width) as usize];
                    map.gains(post, first as usize, active);
                    queue.write_buffer(buf, (LUT_WORDS * 4) as u64, bytemuck::cast_slice(active));
                }
            },
        );
        if upload_map {
            let size = maps.size();
            self.pool.recycle(maps, size, IMAGE);
        }
        elapsed
    }

    fn lens_band_height(&self, width: u32, bytes_per_pixel: u32) -> u32 {
        let limits = self.core.device.limits();
        let pixels = u64::from(BAND_PIXELS)
            .min(limits.max_storage_buffer_binding_size / u64::from(bytes_per_pixel))
            as u32;
        (pixels / width).max(1).min(
            limits
                .max_compute_workgroups_per_dimension
                .saturating_mul(8),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn lens_bands(
        &mut self,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        stage: &StagePipe,
        mut params: Params,
        rows: u32,
        maps: &wgpu::Buffer,
        mut upload: impl FnMut(u32, u32, &wgpu::Buffer, &wgpu::Queue),
    ) -> Duration {
        let uniform = param_buffer(
            &self.core.device,
            "lens parameters",
            size_of::<Params>() as u64,
        );
        let group = bind_n(
            &self.core.device,
            &stage.layout,
            &[src, dst, maps, &uniform],
        );
        let mut elapsed = Duration::ZERO;
        for first in (0..params.out_height).step_by(rows as usize) {
            params.first = first;
            params.rows = rows.min(params.out_height - first);
            upload(first, params.rows, maps, &self.core.queue);
            self.core
                .queue
                .write_buffer(&uniform, 0, bytemuck::bytes_of(&params));
            elapsed += self.time_encoder(|this, encoder| {
                this.record(
                    encoder,
                    &stage.pipeline,
                    &group,
                    params.out_width.div_ceil(16),
                    params.rows.div_ceil(8),
                    Some(0),
                    Some(1),
                );
            });
        }
        elapsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_lens_coefficients_reuse_the_upload() {
        let core = crate::gpu::Core::headless().expect("headless wgpu device");
        let mut slot = None;
        let upload = |slot: &mut Option<StaticMap>, words| {
            StaticMap::upload(slot, &core.device, &core.queue, words)
        };
        let first = upload(&mut slot, &[1.0, -0.0]);
        assert_eq!(first, upload(&mut slot, &[1.0, -0.0]));
        assert_ne!(first, upload(&mut slot, &[1.0, 0.0]));
    }
}
