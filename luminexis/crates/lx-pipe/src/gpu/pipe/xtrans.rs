//! GPU X-Trans demosaicing. The supplied CFA is phased to the mosaic origin.
use super::{
    GpuError, GpuPipe, IMAGE, StagePipe, bind_n, build_stage_with_rounding, f32_from_bytes,
    param_buffer, read_bytes, with_readback,
};
use std::collections::HashMap;
use std::time::Duration;

pub use lx_op_demosaic_xtrans::XTrans;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum XTransMode {
    Vng = 1024,
    #[default]
    Markesteijn1 = 1025,
    Markesteijn3 = 1026,
}

impl XTransMode {
    pub const ALL: [Self; 3] = [Self::Markesteijn1, Self::Markesteijn3, Self::Vng];

    pub fn from_method(value: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|&mode| mode as i32 == value)
    }

    fn geometry(self) -> (u32, u32) {
        match self {
            Self::Markesteijn1 => (12, 4),
            Self::Markesteijn3 => (17, 8),
            Self::Vng => (0, 0),
        }
    }
}

#[derive(Default)]
pub(super) struct Pipelines {
    border: Option<StagePipe>,
    markesteijn: Option<StagePipe>,
    vng: Option<StagePipe>,
}

const COMMON: &str = include_str!("../xtrans.wgsl");
const MARK: &str = include_str!("../xtrans_markesteijn.wgsl");
const VNG: &str = include_str!("../xtrans_vng.wgsl");
const TILE: u32 = 122;
const TILE_BATCH: u32 = 96;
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

fn vng_lookup(cfa: &XTrans) -> Vec<i32> {
    let mut result = vec![0; 72];
    for y in 0..6 {
        for x in 0..6 {
            let index = ((y * 6 + x) * 2) as usize;
            result[index] = result.len() as i32;
            for [y1, x1, y2, x2, weight, directions] in TERMS {
                let color = fc(cfa, y + y1, x + x1);
                let diag = if fc(cfa, y, x + 1) == color && fc(cfa, y + 1, x) == color {
                    2
                } else {
                    1
                };
                if fc(cfa, y + y2, x + x2) == color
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
    pub fn eval_xtrans(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        cfa: &XTrans,
        mode: XTransMode,
    ) -> Result<Vec<f32>, GpuError> {
        let (buffer, bytes) = self.upload_and_demosaic_xtrans(input, width, height, cfa, mode)?;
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
        if !output.len().is_multiple_of(4)
            || output.len() as u64 / 4 != u64::from(width) * u64::from(height)
        {
            return Err(GpuError::Message("invalid X-Trans output length".into()));
        }
        let (buffer, bytes) = self.upload_and_demosaic_xtrans(input, width, height, cfa, mode)?;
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
    ) -> Result<(wgpu::Buffer, u64), GpuError> {
        let src = self.upload_xtrans_mosaic(input, width, height, cfa)?;
        let result = self.xtrans_buffer(&src, width, height, cfa, mode);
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
        let bytes = self.xtrans_extent(width, height, cfa)?;
        if src.size() < bytes / 4 {
            return Err(GpuError::Message("short X-Trans device mosaic".into()));
        }
        let dst = self.pooled("X-Trans RGBA", bytes);
        let result = self.dispatch_xtrans(src, &dst, width, height, cfa, mode);
        match result {
            Ok(elapsed) => {
                self.last_twin_time = elapsed;
                Ok(dst)
            }
            Err(err) => {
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
    ) -> Result<Duration, GpuError> {
        let (pad, dirs) = mode.geometry();
        let mut params = [0; 44];
        params[0] = width as i32;
        params[1] = height as i32;
        params[3] = pad as i32;
        params[4] = dirs as i32;
        for (dest, &value) in params[8..].iter_mut().zip(cfa.iter().flatten()) {
            *dest = i32::from(value);
        }
        let uniform = param_buffer(&self.core.device, "X-Trans parameters", 176);
        let mut elapsed = Duration::ZERO;
        if mode == XTransMode::Vng {
            let stage = self
                .xtrans
                .vng
                .get_or_insert_with(|| {
                    build_stage_with_rounding(
                        &self.core.device,
                        "X-Trans VNG",
                        &format!("{COMMON}\n{VNG}"),
                        "vng",
                        &[(0, true), (1, false), (2, true), (3, false), (4, true)],
                        true,
                    )
                })
                .clone();
            let table = vng_lookup(cfa);
            let lookup = param_buffer(
                &self.core.device,
                "X-Trans VNG phases",
                (table.len() * 4) as u64,
            );
            self.core
                .queue
                .write_buffer(&lookup, 0, bytemuck::cast_slice(&table));
            let dummy = param_buffer(&self.core.device, "unused X-Trans VNG scratch", 4);
            let group = bind_n(
                &self.core.device,
                &stage.layout,
                &[src, dst, &uniform, &dummy, &lookup],
            );
            for row in (0..height).step_by(VNG_ROWS as usize) {
                params[2] = row as i32;
                self.core
                    .queue
                    .write_buffer(&uniform, 0, bytemuck::cast_slice(&params));
                elapsed += self.xtrans_batch(
                    &stage,
                    &group,
                    width.div_ceil(16),
                    (height - row).min(VNG_ROWS).div_ceil(16),
                )?;
            }
            return Ok(elapsed);
        }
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
        Ok(elapsed)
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
