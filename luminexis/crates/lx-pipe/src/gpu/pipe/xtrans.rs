//! GPU X-Trans demosaicing. The supplied CFA is phased to the mosaic origin.
use super::{
    GpuError, GpuPipe, IMAGE, StagePipe, bind_n, build_stage_with_rounding, f32_from_bytes,
    param_buffer, read_bytes, with_readback,
};
use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::time::Duration;

use lx_op_demosaic_xtrans::DualOptions;
pub use lx_op_demosaic_xtrans::XTrans;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum XTransMode {
    Vng = 1024,
    #[default]
    Markesteijn1 = 1025,
    Markesteijn3 = 1026,
    FdcHybrid = 1028,
    // Darktable encodes both variants with 1028 and selects pure by ISO.
    FdcPure = -1,
    Dual = 3074,
}

impl XTransMode {
    pub const ALL: [Self; 6] = [
        Self::Markesteijn1,
        Self::Markesteijn3,
        Self::Vng,
        Self::Dual,
        Self::FdcHybrid,
        Self::FdcPure,
    ];

    pub fn from_method(value: i32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|&mode| mode != Self::FdcPure && mode as i32 == value)
    }

    pub fn method(self) -> i32 {
        if self == Self::FdcPure {
            Self::FdcHybrid as i32
        } else {
            self as i32
        }
    }

    fn is_fdc(self) -> bool {
        matches!(self, Self::FdcHybrid | Self::FdcPure)
    }

    fn geometry(self) -> (u32, u32) {
        match self {
            Self::Markesteijn1 => (12, 4),
            Self::Markesteijn3 | Self::Dual => (17, 8),
            Self::Vng | Self::FdcHybrid | Self::FdcPure => (0, 0),
        }
    }
}

#[derive(Default)]
pub(super) struct Pipelines {
    border: Option<StagePipe>,
    markesteijn: Option<StagePipe>,
    vng: Option<StagePipe>,
    dual: Option<[StagePipe; 4]>,
    fdc: Option<[StagePipe; 2]>,
    fdc_tables: Option<wgpu::Buffer>,
}

const COMMON: &str = include_str!("../xtrans.wgsl");
const MARK: &str = include_str!("../xtrans_markesteijn.wgsl");
const VNG: &str = include_str!("../xtrans_vng.wgsl");
const DUAL: &str = include_str!("../xtrans_dual.wgsl");
const FDC: &str = include_str!("../xtrans_fdc.wgsl");
const TILE: u32 = 122;
const TILE_BATCH: u32 = 384;
const VNG_ROWS: u32 = 128;

fn fc(cfa: &XTrans, y: i32, x: i32) -> i32 {
    i32::from(cfa[y.rem_euclid(6) as usize][x.rem_euclid(6) as usize])
}

/// Validate X-Trans topology, including translated phases and swapped red/blue.
pub(super) fn valid_cfa(cfa: &XTrans) -> bool {
    const REFERENCE: &[u8; 36] = b"102120211011011211120102011211211011";
    (0..6).any(|dy| {
        (0..6).any(|dx| {
            [false, true].into_iter().any(|swap| {
                (0..6).all(|y| {
                    (0..6).all(|x| {
                        let c = REFERENCE[((y + dy) % 6) * 6 + (x + dx) % 6] - b'0';
                        cfa[y][x] == if swap { 2 - c } else { c }
                    })
                })
            })
        })
    })
}

fn hex_lookup(cfa: &XTrans) -> Vec<i32> {
    const ORTH: [i32; 12] = [1, 0, 0, 1, -1, 0, 0, -1, 1, 0, 0, 1];
    const PATTERN: [[i32; 16]; 2] = [
        [0, 1, 0, -1, 2, 0, -1, 0, 1, 1, 1, -1, 0, 0, 0, 0],
        [0, 1, 0, -2, 1, 0, -2, 0, 1, 1, -2, -2, 1, -1, -1, 1],
    ];
    let mut result = vec![0; 74];
    for row in 0..3 {
        for col in 0..3 {
            let green = usize::from(fc(cfa, row, col) == 1);
            let mut run = 0;
            for d in (0..10).step_by(2) {
                if fc(cfa, row + ORTH[d], col + ORTH[d + 2]) == 1 {
                    run = 0;
                } else {
                    run += 1;
                }
                if run == 4 {
                    result[72] = row;
                    result[73] = col;
                }
                if run == green + 1 {
                    for (i, pair) in PATTERN[green].chunks_exact(2).enumerate() {
                        let y = ORTH[d] * pair[0] + ORTH[d + 1] * pair[1];
                        let x = ORTH[d + 2] * pair[0] + ORTH[d + 3] * pair[1];
                        let index = (row * 3 + col) as usize * 8 + (i ^ (green * 2 & d));
                        result[index] = y * TILE as i32 + x;
                    }
                }
            }
        }
    }
    result
}

/// The paired green-bound scan's traversal depends on the CFA and tile
/// geometry. Record each site's preceding partner once per tile shape/phase.
fn bound_partners(cfa: &XTrans, top: i32, left: i32, rows: i32, cols: i32, sgrow: i32) -> Vec<i32> {
    let tile = TILE as i32;
    let mut result = vec![-1; (tile * tile) as usize];
    let mut y = 3;
    while y < rows - 3 {
        let mut previous = None;
        let mut x = 3;
        while x < cols - 3 {
            let row = top + y;
            if fc(cfa, row, left + x) == 1 {
                previous = None;
            } else {
                let p = y * tile + x;
                result[p as usize] = previous.unwrap_or(p);
                previous = Some(p);
                match (row - sgrow) % 3 {
                    1 if y < rows - 4 => {
                        y += 1;
                        x -= 1;
                    }
                    2 => {
                        previous = None;
                        x += 2;
                        if x < cols - 4 && y > 3 {
                            y -= 1;
                        }
                    }
                    _ => {}
                }
            }
            x += 1;
        }
        y += 1;
    }
    result
}

fn markesteijn_lookup(
    cfa: &XTrans,
    width: u32,
    height: u32,
    pad: u32,
    nx: u32,
    tiles: u32,
) -> Vec<i32> {
    let mut lookup = hex_lookup(cfa);
    lookup.resize(74 + tiles as usize, 0);
    let mut maps = HashMap::new();
    let stride = TILE - 2 * pad;
    for id in 0..tiles {
        let top = (id / nx * stride) as i32 - pad as i32;
        let left = (id % nx * stride) as i32 - pad as i32;
        let rows = (TILE as i32).min((height + pad) as i32 - top);
        let cols = (TILE as i32).min((width + pad) as i32 - left);
        // Keep the actual negative top for the first row. The CPU scan
        // branches on signed remainder across the sensor's top edge.
        let phase_y = if top < 0 { top } else { top % 6 };
        let phase_x = left.rem_euclid(6);
        let offset = *maps
            .entry((phase_y, phase_x, rows, cols))
            .or_insert_with(|| {
                let offset = lookup.len() as i32;
                lookup.extend(bound_partners(
                    cfa, phase_y, phase_x, rows, cols, lookup[72],
                ));
                offset
            });
        lookup[74 + id as usize] = offset;
    }
    lookup
}

fn vng_lookup(rows: i32, cols: i32, color_at: impl Fn(i32, i32) -> i32) -> Vec<i32> {
    let mut result = vec![0; (rows * cols * 2) as usize];
    for y in 0..rows {
        for x in 0..cols {
            let index = ((y * cols + x) * 2) as usize;
            result[index] = result.len() as i32;
            for [y1, x1, y2, x2, weight, directions] in TERMS {
                let color = color_at(y + y1, x + x1);
                let diag = if color_at(y, x + 1) == color && color_at(y + 1, x) == color {
                    2
                } else {
                    1
                };
                if color_at(y + y2, x + x2) == color
                    && ((y1 - y2).abs() != diag || (x1 - x2).abs() != diag)
                {
                    result.extend([y1 * 20 + x1, y2 * 20 + x2, weight * 4 + color, directions]);
                }
            }
            result[index + 1] = result.len() as i32;
        }
    }
    result
}

impl GpuPipe {
    pub(super) fn bayer_vng_buffer(
        &mut self, src: &wgpu::Buffer, width: u32, height: u32, filters: u32,
    ) -> Result<wgpu::Buffer, GpuError> {
        let filters4 = filters | if filters & 3 == 1 { 0x03030303 } else { 0x0c0c0c0c };
        let table = vng_lookup(8, 2, |y, x| {
            ((filters4 >> ((((y * 2) & 14) + (x & 1)) * 2)) & 3) as i32
        });
        let mut params = [0; 44];
        params[0] = width as i32;
        params[1] = height as i32;
        params[5] = 1;
        params[6] = filters4 as i32;
        let bytes = u64::from(width) * u64::from(height) * 16;
        let dst = self.pooled("Bayer VNG RGBA", bytes);
        match self.dispatch_vng(src, &dst, params, &table) {
            Ok(time) => {
                self.last_twin_time = time;
                Ok(dst)
            }
            Err(error) => {
                self.pool.recycle(dst, bytes, IMAGE);
                Err(error)
            }
        }
    }

    fn dispatch_vng(
        &mut self, src: &wgpu::Buffer, dst: &wgpu::Buffer, mut params: [i32; 44], table: &[i32],
    ) -> Result<Duration, GpuError> {
        let (width, height) = (params[0] as u32, params[1] as u32);
        let stage = self.xtrans.vng.get_or_insert_with(|| {
            build_stage_with_rounding(
                &self.core.device, "VNG demosaic", &format!("{COMMON}\n{VNG}"), "vng",
                &[(0, true), (1, false), (2, true), (3, false), (4, true)], true,
            )
        }).clone();
        let uniform = param_buffer(&self.core.device, "VNG parameters", 176);
        let lookup = param_buffer(&self.core.device, "VNG phases", (table.len() * 4) as u64);
        self.core.queue.write_buffer(&lookup, 0, bytemuck::cast_slice(table));
        let dummy = param_buffer(&self.core.device, "unused VNG scratch", 4);
        let group = bind_n(&self.core.device, &stage.layout, &[src, dst, &uniform, &dummy, &lookup]);
        let mut elapsed = Duration::ZERO;
        for row in (0..height).step_by(VNG_ROWS as usize) {
            params[2] = row as i32;
            self.core.queue.write_buffer(&uniform, 0, bytemuck::cast_slice(&params));
            elapsed += self.xtrans_batch(&stage, &group, width.div_ceil(16), (height - row).min(VNG_ROWS).div_ceil(16))?;
        }
        Ok(elapsed)
    }

    pub fn supports_fdc_hybrid_gpu(&self) -> bool {
        self.core
            .device
            .features()
            .contains(wgpu::Features::SHADER_F64 | wgpu::Features::PASSTHROUGH_SHADERS)
    }

    pub fn eval_xtrans(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        cfa: &XTrans,
        mode: XTransMode,
    ) -> Result<Vec<f32>, GpuError> {
        let (buffer, bytes) =
            self.upload_and_demosaic_xtrans(input, width, height, cfa, mode, DualOptions::DEFAULT)?;
        let result = read_bytes(&self.core, &buffer, bytes).map(|b| f32_from_bytes(&b));
        self.pool.recycle(buffer, bytes, IMAGE);
        result
    }

    pub fn eval_xtrans_into(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        cfa: &XTrans,
        mode: XTransMode,
        output: &mut [f32],
    ) -> Result<(), GpuError> {
        self.eval_xtrans_into_configured(
            input,
            width,
            height,
            cfa,
            mode,
            DualOptions::DEFAULT,
            output,
        )
    }

    pub fn eval_xtrans_into_configured(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        cfa: &XTrans,
        mode: XTransMode,
        dual: DualOptions,
        output: &mut [f32],
    ) -> Result<(), GpuError> {
        if !output.len().is_multiple_of(4)
            || output.len() as u64 / 4 != u64::from(width) * u64::from(height)
        {
            return Err(GpuError::Message("invalid X-Trans output length".into()));
        }
        let (buffer, bytes) =
            self.upload_and_demosaic_xtrans(input, width, height, cfa, mode, dual)?;
        let result = with_readback(&self.core, &buffer, bytes, |view| {
            bytemuck::cast_slice_mut(output).copy_from_slice(view);
        });
        self.pool.recycle(buffer, bytes, IMAGE);
        result
    }

    pub fn bench_xtrans(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        cfa: &XTrans,
        mode: XTransMode,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        if !self.core.timestamps {
            return Err(GpuError::Message(
                "X-Trans GPU timestamps unavailable".into(),
            ));
        }
        if mode == XTransMode::FdcHybrid && !self.supports_fdc_hybrid_gpu() {
            return Err(GpuError::Message(
                "hybrid FDC GPU timing requires precise shaders".into(),
            ));
        }
        if mode.is_fdc() {
            return (0..repeats)
                .map(|_| {
                    let (dst, bytes) = self.upload_and_demosaic_xtrans(
                        input,
                        width,
                        height,
                        cfa,
                        mode,
                        DualOptions::DEFAULT,
                    )?;
                    self.pool.recycle(dst, bytes, IMAGE);
                    Ok(self.last_twin_time)
                })
                .collect();
        }
        let src = self.upload_xtrans_mosaic(input, width, height, cfa)?;
        let result = (0..repeats)
            .map(|_| {
                let dst = self.xtrans_buffer(&src, width, height, cfa, mode)?;
                let bytes = dst.size();
                self.pool.recycle(dst, bytes, IMAGE);
                Ok(self.last_twin_time)
            })
            .collect();
        let bytes = src.size();
        self.pool.recycle(src, bytes, IMAGE);
        result
    }

    fn upload_and_demosaic_xtrans(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        cfa: &XTrans,
        mode: XTransMode,
        dual: DualOptions,
    ) -> Result<(wgpu::Buffer, u64), GpuError> {
        if mode.is_fdc() {
            let bytes = self.xtrans_extent(width, height, cfa)?;
            if width < 24 || height < 24 || input.len() as u64 != bytes / 16 {
                return Err(GpuError::Message("invalid X-Trans FDC mosaic".into()));
            }
            let dst = self.pooled("X-Trans RGBA", bytes);
            if mode == XTransMode::FdcHybrid && !self.supports_fdc_hybrid_gpu() {
                // WGSL rounding can change the hard choice between directional
                // and frequency chroma. Keep the exact CPU result on devices
                // that cannot enforce NoContraction.
                let mut pixels = vec![0.0; input.len() * 4];
                lx_op_demosaic_xtrans::fdc_hybrid(
                    &mut pixels,
                    input,
                    width as usize,
                    height as usize,
                    cfa,
                );
                self.core
                    .queue
                    .write_buffer(&dst, 0, bytemuck::cast_slice(&pixels));
                self.last_twin_time = Duration::ZERO;
                return Ok((dst, bytes));
            }
            match self.dispatch_xtrans_fdc(
                input,
                &dst,
                width,
                height,
                cfa,
                mode == XTransMode::FdcPure,
            ) {
                Ok(elapsed) => {
                    self.last_twin_time = elapsed;
                    return Ok((dst, bytes));
                }
                Err(error) => {
                    self.pool.recycle(dst, bytes, IMAGE);
                    return Err(error);
                }
            }
        }
        let src = self.upload_xtrans_mosaic(input, width, height, cfa)?;
        let result = self.xtrans_buffer_configured(&src, width, height, cfa, mode, dual);
        let bytes = src.size();
        self.pool.recycle(src, bytes, IMAGE);
        Ok((result?, u64::from(width) * u64::from(height) * 16))
    }

    pub(super) fn upload_xtrans_mosaic(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        cfa: &XTrans,
    ) -> Result<wgpu::Buffer, GpuError> {
        let bytes = self.xtrans_extent(width, height, cfa)?;
        if input.len() as u64 != bytes / 16 {
            return Err(GpuError::Message("invalid X-Trans mosaic length".into()));
        }
        let src = self.pooled("X-Trans mosaic", bytes / 4);
        self.core
            .queue
            .write_buffer(&src, 0, bytemuck::cast_slice(input));
        Ok(src)
    }

    fn xtrans_extent(&self, width: u32, height: u32, cfa: &XTrans) -> Result<u64, GpuError> {
        let bytes = u64::from(width)
            .checked_mul(u64::from(height) * 16)
            .unwrap_or(u64::MAX);
        if width == 0
            || height == 0
            || !valid_cfa(cfa)
            || bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size)
            || width.div_ceil(16)
                > self
                    .core
                    .device
                    .limits()
                    .max_compute_workgroups_per_dimension
        {
            return Err(GpuError::Message("invalid X-Trans extent or CFA".into()));
        }
        Ok(bytes)
    }

    pub(super) fn xtrans_buffer(
        &mut self,
        src: &wgpu::Buffer,
        width: u32,
        height: u32,
        cfa: &XTrans,
        mode: XTransMode,
    ) -> Result<wgpu::Buffer, GpuError> {
        self.xtrans_buffer_configured(src, width, height, cfa, mode, DualOptions::DEFAULT)
    }

    fn xtrans_buffer_configured(
        &mut self,
        src: &wgpu::Buffer,
        width: u32,
        height: u32,
        cfa: &XTrans,
        mode: XTransMode,
        dual: DualOptions,
    ) -> Result<wgpu::Buffer, GpuError> {
        let bytes = self.xtrans_extent(width, height, cfa)?;
        if src.size() < bytes / 4 {
            return Err(GpuError::Message("short X-Trans device mosaic".into()));
        }
        if mode.is_fdc() {
            let samples = read_bytes(&self.core, src, bytes / 4)?;
            return self
                .upload_and_demosaic_xtrans(
                    &f32_from_bytes(&samples),
                    width,
                    height,
                    cfa,
                    mode,
                    dual,
                )
                .map(|(buffer, _)| buffer);
        }
        let dst = self.pooled_demosaic("X-Trans RGBA", bytes);
        let result = self.dispatch_xtrans(src, &dst, width, height, cfa, mode, dual);
        match result {
            Ok(elapsed) => {
                self.last_twin_time = elapsed;
                Ok(dst)
            }
            Err(err) => {
                let bytes = dst.size();
                self.pool.recycle(dst, bytes, IMAGE);
                Err(err)
            }
        }
    }

    fn dispatch_xtrans(
        &mut self,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        width: u32,
        height: u32,
        cfa: &XTrans,
        mode: XTransMode,
        dual: DualOptions,
    ) -> Result<Duration, GpuError> {
        if mode == XTransMode::Dual && (width < 24 || height < 24) {
            return Err(GpuError::Message("invalid X-Trans dual extent".into()));
        }
        let (pad, dirs) = mode.geometry();
        let mut params = [0; 44];
        params[0] = width as i32;
        params[1] = height as i32;
        params[3] = pad as i32;
        params[4] = dirs as i32;
        for (dest, &value) in params[8..].iter_mut().zip(cfa.iter().flatten()) {
            *dest = i32::from(value);
        }
        if mode == XTransMode::Vng {
            let table = vng_lookup(6, 6, |y, x| fc(cfa, y, x));
            return self.dispatch_vng(src, dst, params, &table);
        }
        let uniform = param_buffer(&self.core.device, "X-Trans parameters", 176);
        let mut elapsed = Duration::ZERO;
        if width > 2 * pad && height > 2 * pad {
            let stage = self
                .xtrans
                .markesteijn
                .get_or_insert_with(|| {
                    build_stage_with_rounding(
                        &self.core.device,
                        "X-Trans Markesteijn",
                        &format!("{COMMON}\n{MARK}"),
                        "markesteijn",
                        &[(0, true), (1, false), (2, true), (3, false), (4, true)],
                        true,
                    )
                })
                .clone();
            let stride = TILE - 2 * pad;
            let nx = width.div_ceil(stride);
            let tiles = nx * height.div_ceil(stride);
            let table = markesteijn_lookup(cfa, width, height, pad, nx, tiles);
            let lookup = param_buffer(
                &self.core.device,
                "X-Trans hex offsets and green pairs",
                (table.len() * 4) as u64,
            );
            self.core
                .queue
                .write_buffer(&lookup, 0, bytemuck::cast_slice(&table));
            let bytes_per_tile =
                u64::from((TILE * TILE * (5 * dirs + 2) + TILE * 4 * 3 * dirs) * 4);
            let tile_limit =
                self.core.device.limits().max_storage_buffer_binding_size / bytes_per_tile;
            let batch = u64::from(tiles.min(TILE_BATCH)).min(tile_limit) as u32;
            if batch == 0 {
                return Err(GpuError::Message(
                    "X-Trans tile exceeds storage binding limit".into(),
                ));
            }
            let bytes = u64::from(batch) * bytes_per_tile;
            let scratch = self.pooled("X-Trans tile scratch", bytes);
            let group = bind_n(
                &self.core.device,
                &stage.layout,
                &[src, dst, &uniform, &scratch, &lookup],
            );
            params[5] = nx as i32;
            let result: Result<(), GpuError> =
                (0..tiles).step_by(batch as usize).try_for_each(|first| {
                    params[2] = first as i32;
                    self.core
                        .queue
                        .write_buffer(&uniform, 0, bytemuck::cast_slice(&params));
                    elapsed += self.xtrans_batch(&stage, &group, (tiles - first).min(batch), 1)?;
                    Ok(())
                });
            self.pool.recycle(scratch, bytes, IMAGE);
            result?;
        }
        let border = self
            .xtrans
            .border
            .get_or_insert_with(|| {
                build_stage_with_rounding(
                    &self.core.device,
                    "X-Trans linear border",
                    COMMON,
                    "border",
                    &[(0, true), (1, false), (2, true)],
                    true,
                )
            })
            .clone();
        let group = bind_n(&self.core.device, &border.layout, &[src, dst, &uniform]);
        for row in (0..height).step_by(VNG_ROWS as usize) {
            params[2] = row as i32;
            self.core
                .queue
                .write_buffer(&uniform, 0, bytemuck::cast_slice(&params));
            elapsed += self.xtrans_batch(
                &border,
                &group,
                width.div_ceil(16),
                (height - row).min(VNG_ROWS).div_ceil(16),
            )?;
        }
        if mode == XTransMode::Dual && (dual.threshold > 0.0 || dual.show_mask) {
            elapsed += self.dispatch_dual(src, dst, width, height, &mut params, dual)?;
        }
        Ok(elapsed)
    }

    pub(super) fn dispatch_dual(
        &mut self,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        width: u32,
        height: u32,
        params: &mut [i32; 44],
        dual: DualOptions,
    ) -> Result<Duration, GpuError> {
        const HALO: u32 = 4;
        let bayer = params[7] != 0;
        let rows = if bayer { 256 } else { 64 };
        let stages = self
            .xtrans
            .dual
            .get_or_insert_with(|| {
                let source = format!("{COMMON}\n{DUAL}");
                let build = |entry, bindings: &[(u32, bool)]| {
                    build_stage_with_rounding(
                        &self.core.device,
                        "X-Trans dual",
                        &source,
                        entry,
                        bindings,
                        true,
                    )
                };
                [
                    build("dual_linear", &[(0, true), (2, true), (3, false)]),
                    build("dual_smooth", &[(2, true), (3, false), (4, true)]),
                    build(
                        "dual_scharr",
                        &[(1, false), (2, true), (5, false), (6, true)],
                    ),
                    build(
                        "dual_blend",
                        &[(1, false), (2, true), (4, true), (5, false), (6, true)],
                    ),
                ]
            })
            .clone();
        let uniform = param_buffer(&self.core.device, "X-Trans dual parameters", 176);
        let constants = param_buffer(&self.core.device, "X-Trans dual constants", 29 * 4);
        let mut values = [1.0; 29];
        let threshold = 0.005f32 * dual.threshold.powf(1.1);
        values[0] = (16.0 / f64::from(threshold).max(1e-7)) as f32;
        if let Some(wb) = dual.white_balance {
            values[1..4].copy_from_slice(&wb.map(f32::recip));
        }
        values[4..].copy_from_slice(&lx_op_demosaic_xtrans::dual_gaussian_coefficients());
        params[6] = i32::from(dual.show_mask);
        self.core
            .queue
            .write_buffer(&constants, 0, bytemuck::cast_slice(&values));
        let bytes = u64::from(width) * u64::from(height.min(rows + 2 * HALO)) * 4;
        let linear = self.pooled("X-Trans dual linear", 4 * bytes);
        let smooth = self.pooled("X-Trans dual smooth", 4 * bytes);
        let mask_bytes = u64::from(width) * u64::from(height) * 4;
        let mask = self.pooled("X-Trans dual mask", mask_bytes);
        let bind = |stage: usize, buffers: &[(u32, &wgpu::Buffer)]| {
            let entries: Vec<_> = buffers
                .iter()
                .map(|&(binding, buffer)| wgpu::BindGroupEntry {
                    binding,
                    resource: buffer.as_entire_binding(),
                })
                .collect();
            self.core
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("X-Trans dual"),
                    layout: &stages[stage].layout,
                    entries: &entries,
                })
        };
        let groups = [
            bind(0, &[(0, src), (2, &uniform), (3, &linear)]),
            bind(1, &[(2, &uniform), (3, &smooth), (4, &linear)]),
            bind(2, &[(1, dst), (2, &uniform), (5, &mask), (6, &constants)]),
            bind(
                3,
                &[
                    (1, dst),
                    (2, &uniform),
                    (4, &smooth),
                    (5, &mask),
                    (6, &constants),
                ],
            ),
        ];
        let mut elapsed = Duration::ZERO;
        let result = (|| {
            // Scharr must see the unblended high-detail frame, including pixels
            // on the earlier side of every band boundary.
            let scharr_rows = if bayer { height } else { rows };
            for row in (0..height).step_by(scharr_rows as usize) {
                params[2] = row as i32;
                params[5] = height.min(row + scharr_rows) as i32;
                self.core
                    .queue
                    .write_buffer(&uniform, 0, bytemuck::cast_slice(params));
                elapsed += self.xtrans_batch(
                    &stages[2],
                    &groups[2],
                    width.div_ceil(16),
                    (params[5] as u32 - row).div_ceil(16),
                )?;
            }
            for row in (0..height).step_by(rows as usize) {
                let end = height.min(row + rows);
                let start = row.saturating_sub(HALO);
                let band_rows = height.min(end + HALO) - start;
                params[2] = row as i32;
                params[3] = start as i32;
                params[4] = band_rows as i32;
                params[5] = end as i32;
                self.core
                    .queue
                    .write_buffer(&uniform, 0, bytemuck::cast_slice(params));
                if bayer && !dual.show_mask {
                    let x = width.div_ceil(16);
                    let time = self.time_encoder(|this, encoder| {
                        this.record(encoder, &stages[0].pipeline, &groups[0], x, band_rows.div_ceil(16), Some(0), None);
                        this.record(encoder, &stages[1].pipeline, &groups[1], x, band_rows.div_ceil(16), None, None);
                        this.record(encoder, &stages[3].pipeline, &groups[3], x, (end - row).div_ceil(16), None, Some(1));
                    });
                    if time >= Duration::from_millis(100) {
                        return Err(GpuError::Message("Bayer dual GPU batch exceeded 100 ms".into()));
                    }
                    elapsed += time;
                    continue;
                }
                for index in [0, 1, 3] {
                    if dual.show_mask && index != 3 {
                        continue;
                    }
                    let rows = if index == 3 { end - row } else { band_rows };
                    elapsed += self.xtrans_batch(
                        &stages[index],
                        &groups[index],
                        width.div_ceil(16),
                        rows.div_ceil(16),
                    )?;
                }
            }
            Ok(elapsed)
        })();
        self.pool.recycle(linear, 4 * bytes, IMAGE);
        self.pool.recycle(smooth, 4 * bytes, IMAGE);
        self.pool.recycle(mask, mask_bytes, IMAGE);
        result
    }

    fn dispatch_xtrans_fdc(
        &mut self,
        input: &[f32],
        dst: &wgpu::Buffer,
        width: u32,
        height: u32,
        cfa: &XTrans,
        pure: bool,
    ) -> Result<Duration, GpuError> {
        use lx_op_demosaic_xtrans::{FDC_KERNELS, FDC_MODULATION, prepare_fdc_tiles};
        const BATCH: usize = 8;
        const PIXELS: usize = TILE as usize * TILE as usize;
        const TILE_BYTES: usize = (2 + 5 * PIXELS) * 4;
        let stages = self
            .xtrans
            .fdc
            .get_or_insert_with(|| {
                let bindings = &[(0, true), (1, false), (2, true), (3, false), (4, true)];
                ["fdc_convolve", "fdc_finish"].map(|entry| {
                    build_stage_with_rounding(
                        &self.core.device,
                        "X-Trans FDC",
                        FDC,
                        entry,
                        bindings,
                        true,
                    )
                })
            })
            .clone();
        let tables = self
            .xtrans
            .fdc_tables
            .get_or_insert_with(|| {
                let mut packed = Vec::with_capacity(13 * 13 * 8 + 6 * 6 * 16);
                for row in (0..13).rev() {
                    for col in (0..13).rev() {
                        for kernel in FDC_KERNELS.iter() {
                            packed.extend(kernel[row][col]);
                        }
                    }
                }
                packed.extend(FDC_MODULATION.iter().flatten().flatten().flatten().copied());
                let buffer = param_buffer(
                    &self.core.device,
                    "X-Trans FDC tables",
                    packed.len() as u64 * 4,
                );
                self.core
                    .queue
                    .write_buffer(&buffer, 0, bytemuck::cast_slice(&packed));
                buffer
            })
            .clone();
        let params = param_buffer(&self.core.device, "X-Trans FDC parameters", 28);
        let tile_buf = param_buffer(
            &self.core.device,
            "X-Trans FDC prepared tiles",
            (BATCH * TILE_BYTES) as u64,
        );
        let bytes = (BATCH * PIXELS * 8) as u64;
        let chroma = self.pooled("X-Trans FDC chroma", bytes);
        let groups = stages.each_ref().map(|stage| {
            bind_n(
                &self.core.device,
                &stage.layout,
                &[&tile_buf, dst, &params, &chroma, &tables],
            )
        });
        let mut packed = Vec::with_capacity(BATCH * TILE_BYTES);
        let mut elapsed = Duration::ZERO;
        let result = prepare_fdc_tiles(
            input,
            width as usize,
            height as usize,
            cfa,
            NonZeroUsize::new(BATCH).unwrap(),
            |top, left, tiles, (phase_y, phase_x)| {
                packed.clear();
                for tile in tiles.iter() {
                    let (cols, rows) = tile.dimensions();
                    packed.extend_from_slice(bytemuck::cast_slice(&[cols, rows]));
                    packed.extend_from_slice(bytemuck::cast_slice(tile.mosaic()));
                    packed.extend_from_slice(tile.homogeneity());
                    packed.extend_from_slice(bytemuck::cast_slice(tile.directional_yuv()));
                }
                self.core.queue.write_buffer(&tile_buf, 0, &packed);
                self.core.queue.write_buffer(
                    &params,
                    0,
                    bytemuck::cast_slice(&[
                        width as i32,
                        top,
                        left,
                        tiles.len() as i32,
                        phase_y,
                        phase_x,
                        i32::from(pure),
                    ]),
                );
                for (stage, group) in stages.iter().zip(&groups) {
                    elapsed += self.xtrans_batch(stage, group, 8, tiles.len() as u32 * 8)?;
                }
                Ok::<(), GpuError>(())
            },
        );
        self.pool.recycle(chroma, bytes, IMAGE);
        result.map(|()| elapsed)
    }

    fn xtrans_batch(
        &mut self,
        stage: &StagePipe,
        group: &wgpu::BindGroup,
        x: u32,
        y: u32,
    ) -> Result<Duration, GpuError> {
        let time = self.time_encoder(|this, encoder| {
            this.record(encoder, &stage.pipeline, group, x, y, Some(0), Some(1));
        });
        if time >= Duration::from_millis(100) {
            return Err(GpuError::Message(
                "X-Trans GPU batch exceeded 100 ms".into(),
            ));
        }
        Ok(time)
    }
}

// Ordered gradient terms from darktable vng.c (GPL-3.0-or-later).
const TERMS: [[i32; 6]; 64] = [
    [-2, -2, 0, -1, 1, 0x01],
    [-2, -2, 0, 0, 2, 0x01],
    [-2, -1, -1, 0, 1, 0x01],
    [-2, -1, 0, -1, 1, 0x02],
    [-2, -1, 0, 0, 1, 0x03],
    [-2, -1, 0, 1, 2, 0x01],
    [-2, 0, 0, -1, 1, 0x06],
    [-2, 0, 0, 0, 2, 0x02],
    [-2, 0, 0, 1, 1, 0x03],
    [-2, 1, -1, 0, 1, 0x04],
    [-2, 1, 0, -1, 2, 0x04],
    [-2, 1, 0, 0, 1, 0x06],
    [-2, 1, 0, 1, 1, 0x02],
    [-2, 2, 0, 0, 2, 0x04],
    [-2, 2, 0, 1, 1, 0x04],
    [-1, -2, -1, 0, 1, 0x80],
    [-1, -2, 0, -1, 1, 0x01],
    [-1, -2, 1, -1, 1, 0x01],
    [-1, -2, 1, 0, 2, 0x01],
    [-1, -1, -1, 1, 1, 0x88],
    [-1, -1, 1, -2, 1, 0x40],
    [-1, -1, 1, -1, 1, 0x22],
    [-1, -1, 1, 0, 1, 0x33],
    [-1, -1, 1, 1, 2, 0x11],
    [-1, 0, -1, 2, 1, 0x08],
    [-1, 0, 0, -1, 1, 0x44],
    [-1, 0, 0, 1, 1, 0x11],
    [-1, 0, 1, -2, 2, 0x40],
    [-1, 0, 1, -1, 1, 0x66],
    [-1, 0, 1, 0, 2, 0x22],
    [-1, 0, 1, 1, 1, 0x33],
    [-1, 0, 1, 2, 2, 0x10],
    [-1, 1, 1, -1, 2, 0x44],
    [-1, 1, 1, 0, 1, 0x66],
    [-1, 1, 1, 1, 1, 0x22],
    [-1, 1, 1, 2, 1, 0x10],
    [-1, 2, 0, 1, 1, 0x04],
    [-1, 2, 1, 0, 2, 0x04],
    [-1, 2, 1, 1, 1, 0x04],
    [0, -2, 0, 0, 2, 0x80],
    [0, -1, 0, 1, 2, 0x88],
    [0, -1, 1, -2, 1, 0x40],
    [0, -1, 1, 0, 1, 0x11],
    [0, -1, 2, -2, 1, 0x40],
    [0, -1, 2, -1, 1, 0x20],
    [0, -1, 2, 0, 1, 0x30],
    [0, -1, 2, 1, 2, 0x10],
    [0, 0, 0, 2, 2, 0x08],
    [0, 0, 2, -2, 2, 0x40],
    [0, 0, 2, -1, 1, 0x60],
    [0, 0, 2, 0, 2, 0x20],
    [0, 0, 2, 1, 1, 0x30],
    [0, 0, 2, 2, 2, 0x10],
    [0, 1, 1, 0, 1, 0x44],
    [0, 1, 1, 2, 1, 0x10],
    [0, 1, 2, -1, 2, 0x40],
    [0, 1, 2, 0, 1, 0x60],
    [0, 1, 2, 1, 1, 0x20],
    [0, 1, 2, 2, 1, 0x10],
    [1, -2, 1, 0, 1, 0x80],
    [1, -1, 1, 1, 1, 0x88],
    [1, 0, 1, 2, 1, 0x08],
    [1, 0, 2, -1, 1, 0x40],
    [1, 0, 2, 1, 1, 0x10],
];
