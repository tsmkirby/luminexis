// GPL-3.0-or-later. Frequency domain chroma from darktable xtrans.c:518â€“1624.
use crate::fdc_tables::{KERNELS, MODULATION};
use crate::markesteijn::{hexmap, offset, sq, Tile, N};
use crate::{fc, XTrans, TILESIZE as TS};
use std::num::NonZeroUsize;

const PAD: i32 = 13;
const STRIDE: usize = (TS - 2 * PAD) as usize;

/// Use FDC chroma where it passes the directional chroma comparison.
pub fn fdc_hybrid(out: &mut [f32], input: &[f32], width: usize, height: usize, pattern: &XTrans) {
    fdc(out, input, width, height, pattern, [1.0, 0.0]);
}

/// Use FDC chroma throughout, with directional luma.
pub fn fdc_pure(out: &mut [f32], input: &[f32], width: usize, height: usize, pattern: &XTrans) {
    fdc(out, input, width, height, pattern, [0.0, 1.0]);
}

fn fdc(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    pattern: &XTrans,
    blend: [f32; 2],
) {
    assert_eq!(out.len(), width * height * 4);
    let convolution = convolution_kernel();
    prepare_fdc_tiles(input, width, height, pattern,
        NonZeroUsize::new(2 * lx_par::threads()).unwrap(),
        |top, batch_left, batch, phases| {
            lx_par::par_bands_mut(batch, 1, 1, |_, group| {
                for tile in group {
                    tile.finish(phases, blend, convolution);
                }
            });
            for (index, tile) in batch.iter().enumerate() {
                let left = batch_left + (index * STRIDE) as i32;
                for row in PAD..tile.rows - PAD {
                    let start = (width * (row + top) as usize + (left + PAD) as usize) * 4;
                    let len = (tile.cols - 2 * PAD) as usize;
                    let source = (row * TS + PAD) as usize;
                    for (dest, rgb) in out[start..start + len * 4]
                        .chunks_exact_mut(4)
                        .zip(&tile.pixels[source..source + len])
                    {
                        dest[..3].copy_from_slice(rgb);
                    }
                }
            }
            Ok::<(), std::convert::Infallible>(())
        }
    ).unwrap();
}

/// Prepares batches of tile data in the canonical single-worker order. The two
/// scratch planes aliased by homogeneity must carry across tile boundaries,
/// including between batches. Chroma convolution can run independently.
pub fn prepare_fdc_tiles<E>(
    input: &[f32],
    width: usize,
    height: usize,
    pattern: &XTrans,
    batch_size: NonZeroUsize,
    mut consume: impl FnMut(i32, i32, &mut [PreparedFdcTile], (i32, i32)) -> Result<(), E>,
) -> Result<(), E> {
    assert!(width >= 24 && height >= 24);
    assert_eq!(input.len(), width * height);
    let (w, h) = (width as i32, height as i32);
    let hex = hexmap(pattern);
    let (_, sgrow, sgcol) = hex;
    let red_right = if fc(pattern, sgrow, sgcol + 1) == 0 {
        sgcol
    } else {
        sgcol + 3
    };
    let phases = (24 - sgrow, 24 - red_right);
    let mut rgb = vec![vec![[0.0; 3]; N]; 4];
    let mut yuv = [vec![0.0; N], vec![0.0; N], vec![0.0; N]];
    let mut drv = vec![[0.0; 4]; N];
    let mut homo = vec![[0u8; 4]; N];
    let mut sums = vec![0u8; 4 * N];
    let mut tiles: Vec<_> = (0..batch_size.get().min(width.div_ceil(STRIDE)))
        .map(|_| PreparedFdcTile::new())
        .collect();
    // Prepare in the shipped one-worker tile order. Only this stage carries
    // the aliased scratch. Chroma convolution and final output are independent.
    for top in (-PAD..h - PAD).step_by(STRIDE) {
        for batch_left in (-PAD..w - PAD).step_by(STRIDE * tiles.len()) {
            let count = ((w - PAD - batch_left) as usize)
                .div_ceil(STRIDE)
                .min(tiles.len());
            let batch = &mut tiles[..count];
            for (index, prepared) in batch.iter_mut().enumerate() {
                let left = batch_left + (index * STRIDE) as i32;
                let mrow = (top + TS).min(h + PAD);
                let mcol = (left + TS).min(w + PAD);
                let (mr, mc) = (mrow - top, mcol - left);
                prepared.rows = mr;
                prepared.cols = mc;
                let tile = Tile {
                    top,
                    left,
                    mrow,
                    mcol,
                };
                tile.sample(
                    &mut rgb[0],
                    Some(&mut prepared.mosaic),
                    input,
                    w,
                    h,
                    pattern,
                );
                let [gmin, gmax, _] = &mut yuv;
                tile.interpolate::<1, true>(&mut rgb, gmin, gmax, pattern, &hex);
                measure_directions(&rgb, &mut yuv, &mut drv, mr, mc);
                // The homogeneity-sum byte planes overlay the second float plane (Pb).
                for (bytes, &pb) in sums.chunks_exact_mut(4).zip(&yuv[1]) {
                    bytes.copy_from_slice(&pb.to_le_bytes());
                }
                measure_homogeneity(&drv, &mut homo, &mut sums, mr, mc);
                // Preserve both aliased planes for the following tile.
                for (p, bytes) in sums.chunks_exact(4).enumerate() {
                    yuv[1][p] = f32::from_le_bytes(bytes.try_into().unwrap());
                }
                for d in 0..4 {
                    for p in (0..N).step_by(4) {
                        let byte = d * N + p;
                        yuv[0][byte / 4] =
                            f32::from_le_bytes(std::array::from_fn(|i| homo[p + i][d]));
                    }
                }
                prepared.sums.copy_from_slice(&sums);
                for row in PAD..mr - PAD {
                    for col in PAD..mc - PAD {
                        let p = (row * TS + col) as usize;
                        let (mask, count) = accepted(&sums, p);
                        let mut avg = [0.0; 3];
                        for d in 0..4 {
                            if mask[d] {
                                for (sum, value) in avg.iter_mut().zip(rgb[d][p]) {
                                    *sum += value;
                                }
                            }
                        }
                        let factor = 1.0 / count;
                        let red = avg[0] * factor;
                        let blue = avg[2] * factor;
                        // GCC reciptmp.3675_6064 and _1421 in the shipped worker.
                        let y = (0.2627 * red + (0.6780 * avg[1]) * factor) + 0.0593 * blue;
                        let um = (blue - y) * 0.56433;
                        let vm = (red - y) * 0.67815;
                        prepared.pixels[p] = [y, um, vm];
                    }
                }
            }
            consume(top, batch_left, batch, phases)?;
        }
    }
    Ok(())
}

/// One prepared FDC tile, including the aliased homogeneity scores in its halo.
pub struct PreparedFdcTile {
    rows: i32,
    cols: i32,
    mosaic: Vec<f32>,
    sums: Vec<u8>,
    pixels: Vec<[f32; 3]>,
    chroma: Vec<[f32; 2]>,
}

impl PreparedFdcTile {
    pub fn dimensions(&self) -> (i32, i32) { (self.cols, self.rows) }
    pub fn mosaic(&self) -> &[f32] { &self.mosaic }
    pub fn homogeneity(&self) -> &[u8] { &self.sums }
    pub fn directional_yuv(&self) -> &[[f32; 3]] { &self.pixels }

    fn new() -> Self {
        Self {
            rows: 0,
            cols: 0,
            mosaic: vec![0.0; N],
            sums: vec![0; 4 * N],
            pixels: vec![[0.0; 3]; N],
            chroma: vec![[0.0; 2]; N],
        }
    }

    fn finish(&mut self, phases: (i32, i32), blend: [f32; 2], convolution: Convolution) {
        let (mr, mc) = (self.rows, self.cols);
        let chroma = &mut self.chroma;
        // Only the output rectangle and its one-pixel cross halo are read.
        for row in PAD - 1..mr - PAD + 1 {
            let halo = row == PAD - 1 || row == mr - PAD;
            let (first, last) = if halo {
                (PAD, mc - PAD)
            } else {
                (PAD - 1, mc - PAD + 1)
            };
            for col in first..last {
                let p = (row * TS + col) as usize;
                let (mask, count) = accepted(&self.sums, p);
                let w =
                    (f32::from(mask[0]) + 0.5 * (f32::from(mask[2]) + f32::from(mask[3]))) / count;
                let modulation =
                    &MODULATION[((row + phases.0) % 6) as usize][((col + phases.1) % 6) as usize];
                chroma[p] =
                    frequency_chroma(convolution(&self.mosaic, p), self.mosaic[p], modulation, w);
            }
        }
        for row in PAD..mr - PAD {
            for col in PAD..mc - PAD {
                let p = (row * TS + col) as usize;
                let [y, um, vm] = self.pixels[p];
                let uf = median_cross(&chroma, p, 0);
                let vf = median_cross(&chroma, p, 1);
                let limit = 1.02 * vm.abs();
                let u = if uf.abs() < um.abs() && vf.abs() < limit {
                    uf
                } else {
                    um
                };
                let v = if vf.abs() < vm.abs() && uf.abs() < limit {
                    vf
                } else {
                    vm
                };
                let u = u * blend[0] + uf * blend[1];
                let v = v * blend[0] + vf * blend[1];
                self.pixels[p] = [
                    (y + 1.474600014746 * v).max(0.0),
                    (y - 0.15498578286403 * u - 0.571353132557189 * v).max(0.0),
                    (y + 1.77201282937288 * u).max(0.0),
                ];
            }
        }
    }
}

fn measure_directions(
    rgb: &[Vec<[f32; 3]>],
    yuv: &mut [Vec<f32>; 3],
    drv: &mut [[f32; 4]],
    mr: i32,
    mc: i32,
) {
    for (d, delta) in [1, TS, TS + 1, TS - 1].into_iter().enumerate() {
        for row in 8..mr - 8 {
            for col in 8..mc - 8 {
                let p = (row * TS + col) as usize;
                let [r, g, b] = rgb[d][p];
                let y = if col - 8 < (mc - 16) / 2 * 2 {
                    0.0593 * b + 0.6780 * g + 0.2627 * r
                } else {
                    0.2627 * r + 0.6780 * g + 0.0593 * b
                };
                yuv[0][p] = y;
                yuv[1][p] = (b - y) * 0.56433;
                yuv[2][p] = (r - y) * 0.67815;
            }
        }
        let columns = mc - 18;
        for row in 9..mr - 9 {
            for col in 9..mc - 9 {
                let p = (row * TS + col) as usize;
                let a = offset(p, delta);
                let b = offset(p, -delta);
                drv[p][d] = if (columns / 4 * 4..columns / 2 * 2).contains(&(col - 9)) {
                    let diff = |c: usize| sq(2.0 * yuv[c][p] - (yuv[c][a] + yuv[c][b]));
                    diff(0) + diff(1) + diff(2)
                } else {
                    let diff = |c: usize| sq(2.0 * yuv[c][p] - yuv[c][a] - yuv[c][b]);
                    diff(0) + diff(1) + diff(2)
                };
            }
        }
    }
}

fn measure_homogeneity(drv: &[[f32; 4]], homo: &mut [[u8; 4]], sums: &mut [u8], mr: i32, mc: i32) {
    homo.fill([0; 4]);
    for row in 10..mr - 10 {
        for col in 10..mc - 10 {
            let p = (row * TS + col) as usize;
            let limit = drv[p].into_iter().fold(f32::MAX, f32::min) * 8.0;
            for v in -1..=1 {
                for h in -1..=1 {
                    let neighbor = drv[offset(p, v * TS + h)];
                    for (count, value) in homo[p].iter_mut().zip(neighbor) {
                        *count += u8::from(value <= limit);
                    }
                }
            }
        }
    }
    for d in 0..4 {
        for row in PAD..mr - PAD {
            let mut previous = 0;
            let mut columns = [0; 5];
            sums[d * N + (row * TS + PAD - 5) as usize] = 0;
            for col in PAD - 4..mc - PAD {
                let colsum = (-2..=2)
                    .map(|v| homo[((row + v) * TS + col + 2) as usize][d])
                    .sum::<u8>();
                let slot = col as usize % 5;
                previous = previous - columns[slot] + colsum;
                columns[slot] = colsum;
                sums[d * N + (row * TS + col) as usize] = previous;
            }
        }
    }
}

fn accepted(sums: &[u8], p: usize) -> ([bool; 4], f32) {
    let scores = [sums[p], sums[N + p], sums[2 * N + p], sums[3 * N + p]];
    let max = scores.into_iter().max().unwrap();
    let mask = scores.map(|v| v >= max - (max >> 3));
    (mask, mask.into_iter().filter(|&v| v).count() as f32)
}

fn median_cross(chroma: &[[f32; 2]], p: usize, c: usize) -> f32 {
    let mut samples = [
        chroma[p - TS as usize][c],
        chroma[p - 1][c],
        chroma[p][c],
        chroma[p + 1][c],
        chroma[p + TS as usize][c],
    ];
    for (a, b) in [(0, 1), (3, 4), (0, 3), (1, 4), (1, 2), (2, 3), (1, 2)] {
        if samples[a] > samples[b] {
            samples.swap(a, b);
        }
    }
    samples[2]
}

type Convolution = fn(&[f32], usize) -> [[f32; 2]; 4];

fn convolution_kernel() -> Convolution {
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx") {
        return |mosaic, p| {
            // SAFETY: selected only on AVX-capable CPUs. Loads use full rows
            // of the packed coefficient table, and mosaic accesses are checked.
            unsafe { convolve_avx(mosaic, p) }
        };
    }
    |mosaic, p| KERNELS.each_ref().map(|kernel| convolve(mosaic, p, kernel))
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx")]
unsafe fn convolve_avx(mosaic: &[f32], p: usize) -> [[f32; 2]; 4] {
    use std::arch::x86_64::*;
    const PACKED: [[[f32; 8]; 13]; 13] = {
        let mut table = [[[0.0; 8]; 13]; 13];
        let mut index = 0;
        while index < 13 * 13 * 8 {
            let (row, col, lane) = (index / 104, index / 8 % 13, index % 8);
            table[row][col][lane] = KERNELS[lane / 2][12 - row][12 - col][lane % 2];
            index += 1;
        }
        table
    };
    let start = p - 6 * (TS as usize + 1);
    let mut sum = _mm256_setzero_ps();
    for (row, coeff) in PACKED.iter().enumerate() {
        let base = start + row * TS as usize;
        let samples = &mosaic[base..base + 13];
        let product = |i: usize| {
            _mm256_mul_ps(
                _mm256_set1_ps(samples[i]),
                _mm256_loadu_ps(coeff[i].as_ptr()),
            )
        };
        // Eight lanes hold two complex components for each of the four filters.
        // Each lane uses the same column reduction and row accumulation as scalar.
        let add = |a, b| _mm256_add_ps(a, b);
        let a = add(
            add(add(add(product(0), product(1)), product(6)), product(9)),
            product(12),
        );
        let b = add(add(add(product(2), product(3)), product(7)), product(10));
        let c = add(add(add(product(4), product(5)), product(8)), product(11));
        sum = add(sum, add(a, add(b, c)));
    }
    let mut result = [[0.0; 2]; 4];
    _mm256_storeu_ps(result.as_mut_ptr().cast::<f32>(), sum);
    result
}

fn convolve(mosaic: &[f32], p: usize, kernel: &[[[f32; 2]; 13]; 13]) -> [f32; 2] {
    let mut accum = [0.0; 2];
    let start = p - 6 * (TS as usize + 1);
    for (row, coefficients) in kernel.iter().rev().enumerate() {
        let base = start + row * TS as usize;
        let samples = &mosaic[base..base + 13];
        let products: [[f32; 2]; 13] = std::array::from_fn(|i| {
            [
                samples[i] * coefficients[12 - i][0],
                samples[i] * coefficients[12 - i][1],
            ]
        });
        // The shipped GCC loop is unrolled across columns, then accumulated over rows.
        for (c, sum) in accum.iter_mut().enumerate() {
            let [a, b, c, d, e, f, g, h, i, j, k, l, m] = products.map(|p| p[c]);
            *sum += ((((a + b) + g) + j) + m) + ((((c + d) + h) + k) + (((e + f) + i) + l));
        }
    }
    accum
}

fn frequency_chroma(
    [[c2r, c2i], [c5r, c5i], [c7r, c7i], [c10r, c10i]]: [[f32; 2]; 4],
    sample: f32,
    modulation: &[[f32; 2]; 8],
    w: f32,
) -> [f32; 2] {
    let [m0, m1, m2, m3, m4, m5, m6, m7] = *modulation;
    let c10r = w * c10r;
    let c10i = w * c10i;
    let c2r = (1.0 - w) * c2r;
    let c2i = (1.0 - w) * c2i;

    // The real components of q and the inverse matrix product after GCC complex
    // lowering (GIMPLE _3577 through _3738). Conjugate pairs share products.
    let q4r = (c2i * m1[1] - c2r * m1[0]) + (c10r * m0[0] - c10i * m0[1]);
    let q4i_a = c10r * m0[1] + c10i * m0[0];
    let q4i_b = c2i * m1[0] + c2r * m1[1];
    let q4i = q4i_a - q4i_b;
    let q6i = q4i_b - q4i_a;
    let q1r = m6[0] * c5r - m6[1] * c5i;
    let q1i = m6[1] * c5r + m6[0] * c5i;
    let q2r = -0.5 * q1r;
    let q5i = -0.5 * q1i;
    let q7i = -q1i;
    let q3_re_a = c7r * m7[0];
    let q3_re_b = c7i * m7[1];
    let q3r = q3_re_a - q3_re_b;

    let c2_real_a = (m0[0] - m1[0]) * q4r;
    let c2_real_b = (m1[1] - m0[1]) * q4i;
    let c3_real_a = (m2[0] - m3[0]) * q4r;
    let c3_real_b = (m2[1] - m3[1]) * q6i;
    let c6_negative = (m5[1] + m4[1]) * q5i - (m5[0] + m4[0]) * q2r;
    let c18_negative = q7i * m6[1] - m6[0] * q1r;
    let low = ((2.0 * c6_negative + sample) - c2_real_a) + c2_real_b;
    let high = (c18_negative + c3_real_b) - ((2.0 * c7r + c5r) + c3_real_a);
    let luma = low + high;

    let rq1 = q1r * 0.25;
    let iq1 = q1i * -0.4330127;
    let rq2 = q2r * -0.25;
    let iq5 = q5i * 0.4330127;
    let common_rb = ((rq2 - iq1) + luma) + ((rq1 - iq5) + (q3_re_b - q3_re_a));
    let rq4 = q4r * 0.75;
    let iq4 = q4i * -1.299038;
    let iq6 = q6i * 1.299038;
    let rb_pair = (rq1 + rq2) - (q7i * 0.4330127 + iq5);
    let r = ((2.0 * rq4 + rb_pair) + common_rb) - (iq6 + iq4);
    let iq1g = q1i * 0.3464102;
    let green_pair = (q4r * 0.0) + (q1r * -0.2 + q2r * 0.2);
    let g = (luma - 2.0 * iq1g) + ((2.0 * green_pair + q3r * 0.8) - iq1g);
    let b = ((rb_pair + iq4) - rq4) + (common_rb + (iq6 - rq4));
    let y = 0.6780 * g + (0.2627 * r + 0.0593 * b);
    [(b - y) * 0.56433, (r - y) * 0.67815]
}
