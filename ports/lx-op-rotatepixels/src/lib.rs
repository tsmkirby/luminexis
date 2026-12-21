//! Diagonal sensor geometry from darktable 5.6.2's rotatepixels module.
#![forbid(unsafe_code)]

pub use lx_op_finalscale::{Interpolator, Roi};
use lx_par::par_bands_mut;
use std::sync::OnceLock;

pub const MODULE_VERSION: i32 = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub rx: u32,
    pub ry: u32,
    pub angle: f32,
}

impl Params {
    pub const BYTES: usize = 12;

    pub fn from_bytes(bytes: [u8; Self::BYTES]) -> Self {
        let [rx, ry, angle] = std::array::from_fn(|i| {
            u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
        });
        Self {
            rx,
            ry,
            angle: f32::from_bits(angle),
        }
    }

    pub fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut bytes = [0; Self::BYTES];
        for (chunk, word) in bytes
            .chunks_exact_mut(4)
            .zip([self.rx, self.ry, self.angle.to_bits()])
        {
            chunk.copy_from_slice(&word.to_le_bytes());
        }
        bytes
    }
}

/// Pixel aspect ratio belongs to darktable's separate scalepixels module.
pub fn reload_defaults(fuji_rotation_pos: u32) -> (Params, bool) {
    (
        Params {
            rx: 0,
            ry: fuji_rotation_pos,
            angle: -45.0,
        },
        fuji_rotation_pos != 0,
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Committed {
    pub origin: [u32; 2],
    /// Row-major forward rotation matrix.
    pub matrix: [f32; 4],
    pub enabled: bool,
}

pub fn commit_params(params: Params, enabled: bool) -> Committed {
    // GCC folds the two degree conversion constants into one f32 factor.
    let radians = params.angle * f32::from_bits(0x3c8e_fa36);
    let (s, c) = radians.sin_cos();
    Committed {
        origin: [params.rx, params.ry],
        matrix: [c, s, -s, c],
        enabled: enabled && (params.rx != 0 || params.ry != 0),
    }
}

impl Committed {
    fn scaled_origin(self, scale: f32) -> [f32; 2] {
        self.origin.map(|coordinate| coordinate as f32 * scale)
    }

    pub fn modify_roi_out(self, input: Roi, iscale: f32, filter: Interpolator) -> Roi {
        let scale = input.scale / iscale;
        let t = self.origin[1] as f32 * scale;
        let remaining = input.width as f32 - t;
        let radius = filter.half_width() as f32 * scale;
        let extent = |d: f32| ((((d * d) * 2.0f32).sqrt() - radius) as i32) & !1;
        Roi {
            width: extent(t).max(0),
            height: extent(remaining).max(0),
            ..input
        }
    }

    pub fn modify_roi_in(
        self,
        output: Roi,
        full_input: Roi,
        iscale: f32,
        filter: Interpolator,
    ) -> Roi {
        let scale = output.scale / iscale;
        let origin = self.scaled_origin(scale);
        let mut low = [f32::MAX; 2];
        let mut high = [-f32::MAX; 2];
        let x = [output.x, output.x + output.width];
        let y = [output.y, output.y + output.height];
        for py in y {
            for px in x {
                let p = self.inverse([px as f32, py as f32], origin);
                for axis in 0..2 {
                    low[axis] = low[axis].min(p[axis]);
                    high[axis] = high[axis].max(p[axis]);
                }
            }
        }
        let radius = filter.half_width() as f32 * scale;
        let axis = |low: f32, high: f32, size: i32| {
            let bound = size as f32 * output.scale;
            let start = (low - radius).max(0.0) as i32;
            let span = (high + (radius - start as f32)).min(bound - start as f32) as i32;
            let start = start.min(bound.floor() as i32);
            let maximum = bound.ceil() as i32 - start;
            // The shipped integer clamp tests the upper bound first.
            let span = if span > maximum { maximum } else { span.max(1) };
            (start, span)
        };
        let (x, width) = axis(low[0], high[0], full_input.width);
        let (y, height) = axis(low[1], high[1], full_input.height);
        Roi::new(x, y, width, height, output.scale)
    }

    pub fn distort_transform(self, points: &mut [[f32; 2]], buf_scale: f32, iscale: f32) -> bool {
        let [rx, ry] = self.scaled_origin(buf_scale / iscale);
        let [m0, m1, m2, m3] = self.matrix;
        par_bands_mut(points, 1, 100, |_, points| {
            for point in points {
                let x = point[0] - rx;
                let y = point[1] - ry;
                *point = [x * m0 + y * m1, x * m2 + y * m3];
            }
        });
        true
    }

    pub fn distort_backtransform(
        self,
        points: &mut [[f32; 2]],
        buf_scale: f32,
        iscale: f32,
    ) -> bool {
        let origin = self.scaled_origin(buf_scale / iscale);
        par_bands_mut(points, 1, 100, |_, points| {
            for point in points {
                *point = self.inverse(*point, origin);
            }
        });
        true
    }

    fn inverse(self, [x, y]: [f32; 2], [rx, ry]: [f32; 2]) -> [f32; 2] {
        let [m0, m1, m2, m3] = self.matrix;
        // The shipped point and ROI callbacks add the origin before the
        // remaining cross term. The raster callback uses a different order.
        [(x * m0 + rx) - y * m1, (ry - x * m2) + y * m3]
    }

    /// Scaled rotation center relative to the supplied input ROI. The shipped
    /// raster loop subtracts its input origin before adding the matrix result.
    pub fn raster_offset(self, input: Roi, iscale: f32) -> [f32; 2] {
        let [rx, ry] = self.scaled_origin(input.scale / iscale);
        [rx - input.x as f32, ry - input.y as f32]
    }

    /// Rotate tightly packed float RGBA between the supplied ROIs.
    pub fn process(
        self,
        input: &[f32],
        output: &mut [f32],
        roi_in: Roi,
        roi_out: Roi,
        iscale: f32,
        filter: Interpolator,
    ) -> Result<(), BufferError> {
        let src = lane_count(roi_in, 4)?;
        let dst = lane_count(roi_out, 4)?;
        let input = input.get(..src).ok_or(BufferError)?.as_chunks::<4>().0;
        let output = output.get_mut(..dst).ok_or(BufferError)?;
        if output.is_empty() {
            return Ok(());
        }
        let sample = match filter.half_width() {
            1 => sample::<2>,
            2 => sample::<4>,
            _ => sample::<6>,
        };
        let table = phase_table(filter);
        let [dx, dy] = self.raster_offset(roi_in, iscale);
        let [m0, m1, m2, m3] = self.matrix;
        let width = roi_out.width as usize;
        par_bands_mut(output, width * 4, 8, |start, band| {
            for (row, row_pixels) in band.chunks_exact_mut(width * 4).enumerate() {
                let y = (roi_out.y + (start + row) as i32) as f32;
                let ym1 = y * m1;
                let ym3 = y * m3;
                for (col, pixel) in row_pixels.chunks_exact_mut(4).enumerate() {
                    let x = (roi_out.x + col as i32) as f32;
                    let xin = (x * m0 - ym1) + dx;
                    let yin = dy + (ym3 - x * m2);
                    pixel.copy_from_slice(&sample(input, roi_in, filter, table, xin, yin));
                }
            }
        });
        Ok(())
    }
}

/// The pinned module implements mask distortion as an unconditional zero fill.
pub fn distort_mask(output: &mut [f32], roi_out: Roi) -> Result<(), BufferError> {
    let n = lane_count(roi_out, 1)?;
    output.get_mut(..n).ok_or(BufferError)?.fill(0.0);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferError;

impl std::fmt::Display for BufferError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("invalid rotatepixels ROI or buffer extent")
    }
}

impl std::error::Error for BufferError {}

fn lane_count(roi: Roi, channels: usize) -> Result<usize, BufferError> {
    let w = usize::try_from(roi.width).map_err(|_| BufferError)?;
    let h = usize::try_from(roi.height).map_err(|_| BufferError)?;
    w.checked_mul(h)
        .and_then(|n| n.checked_mul(channels))
        .ok_or(BufferError)
}

type Kernel = ([f32; 8], f32);
const PHASES: usize = 8192;

fn phase_table(filter: Interpolator) -> Option<&'static [Kernel]> {
    static LANCZOS2: OnceLock<Vec<Kernel>> = OnceLock::new();
    static LANCZOS3: OnceLock<Vec<Kernel>> = OnceLock::new();
    let cache = match filter {
        Interpolator::Lanczos2 => &LANCZOS2,
        Interpolator::Lanczos3 => &LANCZOS3,
        _ => return None,
    };
    let half = filter.half_width();
    Some(cache.get_or_init(|| {
        (0..=PHASES)
            .map(|i| {
                let phase = (half - 1) as f32 + i as f32 / PHASES as f32;
                generate_kernel(filter, half, phase)
            })
            .collect()
    }))
}

fn generate_kernel(filter: Interpolator, half: i32, phase: f32) -> Kernel {
    let mut taps = [0.0; 8];
    let norm = filter.make_taps(&mut taps, 2 * half as usize, half as f32, phase, -1.0);
    (taps, norm)
}

fn kernel<const N: usize>(
    filter: Interpolator,
    table: Option<&[Kernel]>,
    point: f32,
    base: i32,
) -> Kernel {
    let half = N as i32 / 2;
    // A validated coordinate can only truncate differently from floor in (-1, 0).
    let floor = if point < 0.0 { -1 } else { base };
    let first = floor - half + 1;
    let phase = point - first as f32;
    if let Some(table) = table {
        // Reuse only the exact f32 phase. Phases between entries still use
        // the shipped tap arithmetic without any quantization.
        let offset = (phase - (half - 1) as f32) * PHASES as f32;
        let index = offset as usize;
        if offset == index as f32 {
            return table[index];
        }
    }
    generate_kernel(filter, half, phase)
}

fn mirror(i: i32, max: i32) -> usize {
    let index = if i < 0 {
        -i
    } else if i > max {
        max - (i - max)
    } else {
        i
    };
    // The C callback assumes the supplied ROI is large enough for one reflection.
    index.clamp(0, max) as usize
}

fn sample<const N: usize>(
    input: &[[f32; 4]],
    roi: Roi,
    filter: Interpolator,
    table: Option<&[Kernel]>,
    x: f32,
    y: f32,
) -> [f32; 4] {
    let ix = x as i32;
    let iy = y as i32;
    if !x.is_finite() || !y.is_finite() || ix < 0 || iy < 0 || ix >= roi.width || iy >= roi.height {
        return [0.0; 4];
    }
    let (kx, nx) = kernel::<N>(filter, table, x, ix);
    let (ky, ny) = kernel::<N>(filter, table, y, iy);
    let inv_norm = 1.0 / (nx * ny);
    let extent = N as i32 / 2 - 1;
    let left = ix - extent;
    let top = iy - extent;
    let stride = roi.width as usize;
    let mut pixel = [0.0; 4];
    if left >= 0 && top >= 0 && left + N as i32 <= roi.width && top + N as i32 <= roi.height {
        let start = top as usize * stride + left as usize;
        for (i, &weight_y) in ky[..N].iter().enumerate() {
            let row = start + i * stride;
            let mut horizontal = [0.0; 4];
            for (source, &weight_x) in input[row..row + N].iter().zip(&kx) {
                add_weighted(&mut horizontal, *source, weight_x);
            }
            add_weighted(&mut pixel, horizontal, weight_y);
        }
    } else {
        let cols: [usize; N] = std::array::from_fn(|j| mirror(left + j as i32, roi.width - 1));
        for (i, &weight_y) in ky[..N].iter().enumerate() {
            let row = mirror(top + i as i32, roi.height - 1) * stride;
            let mut horizontal = [0.0; 4];
            for (&col, &weight_x) in cols.iter().zip(&kx) {
                add_weighted(&mut horizontal, input[row + col], weight_x);
            }
            add_weighted(&mut pixel, horizontal, weight_y);
        }
    }
    pixel.map(|value| value * inv_norm)
}

#[inline]
fn add_weighted(sum: &mut [f32; 4], sample: [f32; 4], weight: f32) {
    for c in 0..4 {
        sum[c] += weight * sample[c];
    }
}
