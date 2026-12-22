//! Deterministic bilateral grid shared by Shadows and highlights and Local
//! contrast. Gather splats in the CPU reference's within-slice raster order.

use super::stages::run::bind_at;
use super::{
    GpuError, GpuPipe, IMAGE, StagePipe, build_stage_dx12_unpinned, build_stage_with_rounding,
    dx12_precise, param_buffer,
};
use lx_op_shadhi::{BILATERAL, Data, UNBOUND_BILATERAL};
use std::time::Duration;

const SOURCE: &str = include_str!("../bilateral_grid.wgsl");
const LOCAL_SOURCE: &str = include_str!("../bilateral_grid_local.wgsl");
const SPLAT_WINDOW: u32 = 4096;
const SAMPLES_PER_DISPATCH: u32 = 8_000_000;

#[derive(Default)]
pub(super) struct Pipelines {
    splat: Option<StagePipe>,
    splat_sliced: Option<StagePipe>,
    merge: Option<StagePipe>,
    blur: Option<StagePipe>,
    blur_local: Option<StagePipe>,
    slice: Option<StagePipe>,
    slice_local: Option<StagePipe>,
}

struct GridRequest {
    spatial: f32,
    range: f32,
    detail: f32,
    local_contrast: bool,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    image: [u32; 4],
    grid: [u32; 4],
    factors: [f32; 4],
    band: [u32; 4],
}

fn bounds(count: u32, grid_count: u32, inv_spatial: f32) -> Vec<[u32; 2]> {
    let bases: Vec<_> = (0..count)
        .map(|i| {
            let coordinate = (i as f32 * inv_spatial).min((grid_count - 1) as f32);
            (coordinate as u32).min(grid_count - 2)
        })
        .collect();
    (0..grid_count)
        .map(|i| {
            [
                bases.partition_point(|&x| x + 1 < i) as u32,
                bases.partition_point(|&x| x <= i) as u32,
            ]
        })
        .collect()
}

impl GpuPipe {
    pub(super) fn shadhi_bilateral_buffer(
        &mut self,
        src: &wgpu::Buffer,
        [width, height, stride]: [u32; 3],
        data: &Data,
        sigma: f32,
        bytes: u64,
    ) -> Result<wgpu::Buffer, GpuError> {
        let extent = [width, height, stride];
        let filtered = self.bilateral_grid(
            src,
            extent,
            GridRequest {
                spatial: sigma,
                range: 100.0,
                detail: -1.0,
                local_contrast: false,
            },
        )?;
        let unbound = data.shadhi_algo == BILATERAL && data.flags & UNBOUND_BILATERAL != 0;
        let dst = self.shadhi_mix_buffer(src, &filtered, extent, data, unbound, bytes);
        let size = filtered.size();
        self.pool.recycle(filtered, size, IMAGE);
        Ok(dst)
    }

    pub(super) fn local_bilateral_buffer(
        &mut self,
        src: &wgpu::Buffer,
        extent: [u32; 3],
        params: &lx_op_bilat::Params,
        input_scale: f32,
        roi_scale: f32,
    ) -> Result<wgpu::Buffer, GpuError> {
        let scale = (input_scale / roi_scale).max(1.0);
        self.bilateral_grid(
            src,
            extent,
            GridRequest {
                spatial: params.sigma_s / scale,
                range: params.sigma_r,
                detail: params.detail,
                local_contrast: true,
            },
        )
    }

    fn bilateral_grid(
        &mut self,
        src: &wgpu::Buffer,
        [width, height, stride]: [u32; 3],
        request: GridRequest,
    ) -> Result<wgpu::Buffer, GpuError> {
        if !request.spatial.is_finite() || !request.range.is_finite() {
            return Err(GpuError::Message("nonfinite bilateral grid sigma".into()));
        }
        let sigma = request.spatial.max(0.5);
        let cell_count = |n: u32| (n as f32 / sigma).round().clamp(4.0, 3000.0);
        let spatial = (width as f32 / cell_count(width)).max(height as f32 / cell_count(height));
        let inv_spatial = 1.0 / spatial;
        let gx = (width as f32 * inv_spatial).ceil() as u32 + 1;
        let gy = (height as f32 * inv_spatial).ceil() as u32 + 1;
        let intervals = if request.range == 0.0 {
            4.0
        } else {
            (100.0 / request.range).round().clamp(4.0, 50.0)
        };
        let range = 100.0 / intervals;
        let inv_range = 1.0 / range;
        let gz = (100.0f32 * inv_range).ceil() as u32 + 1;
        let cells = gx * gy * gz;
        let grid_bytes = u64::from(cells) * 4;
        let rows_per_slice = gy.div_ceil(6) + 2;
        let (storage_rows, groups_z) = if request.local_contrast {
            (rows_per_slice * 6, gz.div_ceil(4))
        } else {
            (gy, 1)
        };
        let splat_bytes = u64::from(gx) * u64::from(storage_rows) * u64::from(gz) * 4;
        if splat_bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
            return Err(GpuError::Message(
                "bilateral grid exceeds storage binding limit".into(),
            ));
        }
        let mut ranges = bounds(width, gx, inv_spatial);
        let yranges = bounds(height, gy, inv_spatial);
        let x_window = ranges.iter().map(|r| r[1] - r[0]).max().unwrap().max(1);
        let y_window = yranges.iter().map(|r| r[1] - r[0]).max().unwrap();
        ranges.extend(yranges);

        let device = &self.core.device;
        let (splat, merge, slice, dst_binding) = if request.local_contrast {
            let splat = self
                .bilateral_grid
                .splat_sliced
                .get_or_insert_with(|| {
                    build_stage_with_rounding(
                        device,
                        "bilateral sliced splat",
                        LOCAL_SOURCE,
                        "splat_sliced",
                        &[(0, true), (1, true), (2, false), (5, true)],
                        true,
                    )
                })
                .clone();
            let merge = self
                .bilateral_grid
                .merge
                .get_or_insert_with(|| {
                    build_stage_with_rounding(
                        device,
                        "bilateral merge",
                        LOCAL_SOURCE,
                        "merge_slices",
                        &[(2, false), (5, true)],
                        true,
                    )
                })
                .clone();
            let slice = self
                .bilateral_grid
                .slice_local
                .get_or_insert_with(|| {
                    build_stage_with_rounding(
                        device,
                        "bilateral Local contrast slice",
                        LOCAL_SOURCE,
                        "slice_local",
                        &[(0, true), (3, true), (5, true), (6, false)],
                        true,
                    )
                })
                .clone();
            (splat, Some(merge), slice, 6)
        } else {
            let splat = self
                .bilateral_grid
                .splat
                .get_or_insert_with(|| {
                    if dx12_precise::hlsl_available(device) {
                        build_stage_dx12_unpinned(
                            device,
                            "bilateral splat",
                            SOURCE,
                            "splat",
                            &[(0, true), (1, true), (2, false), (5, true)],
                        )
                    } else {
                        build_stage_with_rounding(
                            device,
                            "bilateral splat",
                            SOURCE,
                            "splat",
                            &[(0, true), (1, true), (2, false), (5, true)],
                            true,
                        )
                    }
                })
                .clone();
            let slice = self
                .bilateral_grid
                .slice
                .get_or_insert_with(|| {
                    if dx12_precise::hlsl_available(device) {
                        build_stage_dx12_unpinned(
                            device,
                            "bilateral Shadows and highlights slice",
                            SOURCE,
                            "slice",
                            &[(0, true), (3, true), (4, false), (5, true)],
                        )
                    } else {
                        build_stage_with_rounding(
                            device,
                            "bilateral Shadows and highlights slice",
                            SOURCE,
                            "slice",
                            &[(0, true), (3, true), (4, false), (5, true)],
                            true,
                        )
                    }
                })
                .clone();
            (splat, None, slice, 4)
        };
        let blur = if request.local_contrast {
            self.bilateral_grid
                .blur_local
                .get_or_insert_with(|| {
                    build_stage_with_rounding(
                        device,
                        "bilateral Local contrast blur",
                        LOCAL_SOURCE,
                        "blur",
                        &[(2, false), (3, true), (5, true)],
                        true,
                    )
                })
                .clone()
        } else {
            self.bilateral_grid
                .blur
                .get_or_insert_with(|| {
                    if dx12_precise::hlsl_available(device) {
                        build_stage_dx12_unpinned(
                            device,
                            "bilateral blur",
                            SOURCE,
                            "blur",
                            &[(2, false), (3, true), (5, true)],
                        )
                    } else {
                        build_stage_with_rounding(
                            device,
                            "bilateral blur",
                            SOURCE,
                            "blur",
                            &[(2, false), (3, true), (5, true)],
                            true,
                        )
                    }
                })
                .clone()
        };
        let bounds_buf = param_buffer(device, "bilateral splat bounds", ranges.len() as u64 * 8);
        self.core
            .queue
            .write_buffer(&bounds_buf, 0, bytemuck::cast_slice(&ranges));
        let params_buf = param_buffer(device, "bilateral parameters", 64);
        let a = self.pooled("bilateral grid A", splat_bytes);
        let b = self.pooled("bilateral grid B", grid_bytes);
        let filtered_bytes = if request.local_contrast {
            u64::from(stride) * u64::from(height) * 16
        } else {
            u64::from(width) * u64::from(height) * 8
        };
        let filtered = self.pooled("bilateral output", filtered_bytes);
        let mut params = Params {
            image: [width, height, stride, rows_per_slice],
            grid: [gx, gy, gz, cells],
            factors: [
                inv_spatial,
                inv_range,
                1.0 / (spatial * spatial),
                range * (request.detail * -0.04),
            ],
            band: [0; 4],
        };
        self.last_twin_time = Duration::ZERO;
        let device = self.core.device.clone();
        let mut jobs: Vec<(StagePipe, wgpu::BindGroup, u32, u32)> = Vec::new();
        let rows = (SPLAT_WINDOW / x_window).max(1).min(y_window.max(1));
        let spatial_cells = gx * storage_rows * groups_z;
        let cells_per_dispatch = (SAMPLES_PER_DISPATCH / (rows * x_window) / 32).max(1) * 32;
        for start in (0..spatial_cells).step_by(cells_per_dispatch as usize) {
            let count = cells_per_dispatch.min(spatial_cells - start);
            for row in (0..y_window).step_by(rows as usize) {
                params.band = [start, count, row, rows];
                let buf = param_buffer(device.as_ref(), "bilateral splat params", 64);
                self.core.queue.write_buffer(&buf, 0, bytemuck::bytes_of(&params));
                let group = bind_at(
                    device.as_ref(),
                    &splat.layout,
                    &[(0, src), (1, &bounds_buf), (2, &a), (5, &buf)],
                );
                jobs.push((splat.clone(), group, count.div_ceil(32), 1));
            }
        }
        if let Some(merge) = merge {
            let line = gx * gz;
            let columns = (SAMPLES_PER_DISPATCH / (rows_per_slice * 5) / 64).max(1) * 64;
            for start in (0..line).step_by(columns as usize) {
                let count = columns.min(line - start);
                params.band = [start, count, 0, 0];
                let buf = param_buffer(device.as_ref(), "bilateral merge params", 64);
                self.core.queue.write_buffer(&buf, 0, bytemuck::bytes_of(&params));
                let group = bind_at(device.as_ref(), &merge.layout, &[(2, &a), (5, &buf)]);
                jobs.push((merge.clone(), group, count.div_ceil(64), 1));
            }
        }
        for (axis, from, to) in [(0, &a, &b), (1, &b, &a), (2, &a, &b)] {
            const CELLS_PER_BLUR: u32 = 1_048_576;
            for start in (0..cells).step_by(CELLS_PER_BLUR as usize) {
                let count = CELLS_PER_BLUR.min(cells - start);
                params.band = [start, count, axis, 0];
                let buf = param_buffer(device.as_ref(), "bilateral blur params", 64);
                self.core.queue.write_buffer(&buf, 0, bytemuck::bytes_of(&params));
                let group = bind_at(device.as_ref(), &blur.layout, &[(2, to), (3, from), (5, &buf)]);
                jobs.push((blur.clone(), group, count.div_ceil(64), 1));
            }
        }
        let rows_per_slice = (SAMPLES_PER_DISPATCH / width / 16).max(1) * 16;
        for start in (0..height).step_by(rows_per_slice as usize) {
            let count = rows_per_slice.min(height - start);
            params.band = [start, count, 0, 0];
            let buf = param_buffer(device.as_ref(), "bilateral slice params", 64);
            self.core.queue.write_buffer(&buf, 0, bytemuck::bytes_of(&params));
            let group = bind_at(
                device.as_ref(),
                &slice.layout,
                &[
                    (0, src),
                    (3, &b),
                    (dst_binding, &filtered),
                    (5, &buf),
                ],
            );
            jobs.push((
                slice.clone(),
                group,
                width.div_ceil(16),
                count.div_ceil(16),
            ));
        }
        let elapsed = self.time_encoder(|this, encoder| {
            let last = jobs.len().saturating_sub(1);
            for (i, (stage, group, x, y)) in jobs.iter().enumerate() {
                let begin = if i == 0 { Some(0) } else { None };
                let end = if i == last { Some(1) } else { None };
                this.record(encoder, &stage.pipeline, group, *x, *y, begin, end);
            }
        });
        self.last_twin_time = elapsed;
        let _ = params_buf;
        self.pool.recycle(a, splat_bytes, IMAGE);
        self.pool.recycle(b, grid_bytes, IMAGE);
        Ok(filtered)
    }

    fn bilateral_dispatch(
        &mut self,
        stage: &StagePipe,
        group: &wgpu::BindGroup,
        params_buf: &wgpu::Buffer,
        params: &Params,
        x: u32,
        y: u32,
    ) {
        self.core
            .queue
            .write_buffer(params_buf, 0, bytemuck::bytes_of(params));
        let elapsed = self.time_encoder(|this, encoder| {
            this.record(encoder, &stage.pipeline, group, x, y, Some(0), Some(1));
        });
        self.last_twin_time += elapsed;
    }
}
