//! Bayer preview resampling from darktable's develop/imageop_math.c.
use crate::{fc, Error, Roi};

/// Resample one-channel Bayer input into camera RGBA at the output ROI's
/// scale. Both CPU passthrough modes use the monochrome sampler.
pub fn clip_and_zoom(
    output: &mut [f32],
    input: &[f32],
    roi_in: &Roi,
    roi_out: &Roi,
    filters: u32,
    monochrome: bool,
) -> Result<(), Error> {
    let min_extent = if monochrome { 3 } else { 6 };
    let [width, height, ow, oh] = [roi_in.width, roi_in.height, roi_out.width, roi_out.height];
    let footprint = 1.0 / roi_out.scale;
    if width < min_extent
        || height < min_extent
        || ow < 0
        || oh < 0
        || !footprint.is_finite()
        || footprint <= 0.0
        || footprint * ow.max(oh).max(1) as f32 >= i32::MAX as f32
    {
        return Err(Error::NotPorted("invalid Bayer preview geometry"));
    }
    let (width, height, ow, oh) = (width as usize, height as usize, ow as usize, oh as usize);
    let src_len = width.checked_mul(height).ok_or(Error::BufferTooSmall)?;
    let dst_len = ow
        .checked_mul(oh)
        .and_then(|n| n.checked_mul(4))
        .ok_or(Error::BufferTooSmall)?;
    if input.len() < src_len || output.len() < dst_len {
        return Err(Error::BufferTooSmall);
    }
    let output = &mut output[..dst_len];
    if monochrome {
        resample::<1>(output, input, [width, height], ow, footprint, [0, 0]);
    } else {
        let mut x = usize::from(fc(filters, 0, 1) != 1);
        let y = usize::from(fc(filters, 0, x as i64) != 0);
        x ^= y;
        resample::<2>(output, input, [width, height], ow, footprint, [x, y]);
    }
    Ok(())
}

struct Axis {
    start: usize,
    last: usize,
    fraction: f32,
    complete: bool,
}

impl Axis {
    fn new<const STEP: usize>(
        index: usize,
        extent: usize,
        phase: usize,
        footprint: f32,
        samples: usize,
    ) -> Self {
        let position = index as f32 * footprint;
        let aligned = (position as usize) & !(STEP - 1);
        let fraction = (position - aligned as f32) * (1.0 / STEP as f32);
        let start = aligned.min((extent - STEP * 3) & !(STEP - 1)) + phase;
        let end = start + STEP * samples;
        let last = end.min(((extent - (STEP * 3 - 1)) & !(STEP - 1)) + phase);
        Self {
            start,
            last,
            fraction,
            complete: last == end,
        }
    }

    fn divisor(&self, samples: usize) -> f32 {
        if self.complete {
            (samples + 1) as f32
        } else {
            ((self.last - self.start) / 2 + 1) as f32 - self.fraction
        }
    }
}

// GCC lowers these loops to independent two- or four-lane accumulators.
// Reduce the complete vectors before adding the scalar tail to the running sum.
fn accumulate(
    sum: &mut [f32; 3],
    count: usize,
    (lanes, scalar_tail): (usize, usize),
    weight: f32,
    sample: impl Fn(usize) -> [f32; 3],
    tail: impl Fn(&mut [f32; 3], usize),
) {
    let end = if count >= 4 {
        count.saturating_sub(scalar_tail) / lanes * lanes
    } else {
        0
    };
    if end != 0 {
        let mut partial = [[0.0; 3]; 4];
        for first in (0..end).step_by(lanes) {
            for (lane, acc) in partial[..lanes].iter_mut().enumerate() {
                let pixel = sample(first + lane);
                for c in 0..3 {
                    acc[c] += weight * pixel[c];
                }
            }
        }
        for c in 0..3 {
            sum[c] += if lanes == 2 {
                partial[0][c] + partial[1][c]
            } else {
                (partial[0][c] + partial[2][c]) + (partial[1][c] + partial[3][c])
            };
        }
    }
    for i in end..count {
        tail(sum, i);
    }
}

fn add(sum: &mut [f32; 3], value: [f32; 3], weight: f32) {
    for c in 0..3 {
        sum[c] += weight * value[c];
    }
}

fn resample<const STEP: usize>(
    output: &mut [f32],
    input: &[f32],
    [width, height]: [usize; 2],
    output_width: usize,
    footprint: f32,
    [phase_x, phase_y]: [usize; 2],
) {
    let samples = (footprint / STEP as f32).round() as usize;
    let sample = |x, y| {
        let i: usize = y * width + x;
        if STEP == 1 {
            [input[i], 0.0, 0.0]
        } else {
            [
                input[i],
                input[i + 1] + input[i + width],
                input[i + width + 1],
            ]
        }
    };
    let columns: Vec<_> = (0..output_width)
        .map(|x| Axis::new::<STEP>(x, width, phase_x, footprint, samples))
        .collect();
    lx_par::par_bands_mut(output, output_width * 4, 8, |start, band| {
        for (offset, row) in band.chunks_exact_mut(output_width * 4).enumerate() {
            let y = Axis::new::<STEP>(start + offset, height, phase_y, footprint, samples);
            let top = 1.0 - y.fraction;
            for (x, pixel) in columns.iter().zip(row.chunks_exact_mut(4)) {
                let left = 1.0 - x.fraction;
                let mut sum = sample(x.start, y.start).map(|c| c * (left * top));
                let nx = (x.last - x.start) / STEP;
                let ny = (y.last - y.start) / STEP;
                let row_samples = |yy, n| sample(x.start + STEP * (n + 1), yy);
                let col_samples = |xx, n| sample(xx, y.start + STEP * (n + 1));
                let vertical_lanes = if STEP == 1 { 4 } else { 2 };
                accumulate(
                    &mut sum,
                    ny,
                    (vertical_lanes, 0),
                    left,
                    |i| col_samples(x.start, i),
                    |s, i| add(s, col_samples(x.start, i), left),
                );
                accumulate(
                    &mut sum,
                    nx,
                    (4, usize::from(STEP == 2)),
                    top,
                    |i| row_samples(y.start, i),
                    |s, i| add(s, row_samples(y.start, i), top),
                );
                for yy in (y.start + STEP..=y.last).step_by(STEP) {
                    accumulate(
                        &mut sum,
                        nx,
                        (4, 0),
                        1.0,
                        |i| row_samples(yy, i),
                        |s, i| {
                            let xx = x.start + STEP * (i + 1);
                            let value = sample(xx, yy);
                            s[0] += value[0];
                            s[2] += value[2];
                            if STEP == 2 {
                                // The scalar middle-loop tail adds the green sites separately.
                                s[1] += input[(yy + 1) * width + xx];
                                s[1] += input[yy * width + xx + 1];
                            }
                        },
                    );
                }
                let right = x.last + STEP;
                let bottom = y.last + STEP;
                if x.complete {
                    accumulate(
                        &mut sum,
                        ny,
                        (vertical_lanes, 0),
                        x.fraction,
                        |i| col_samples(right, i),
                        |s, i| add(s, col_samples(right, i), x.fraction),
                    );
                    add(&mut sum, sample(right, y.start), x.fraction * top);
                }
                if y.complete {
                    accumulate(
                        &mut sum,
                        nx,
                        (4, 0),
                        y.fraction,
                        |i| row_samples(bottom, i),
                        |s, i| add(s, row_samples(bottom, i), y.fraction),
                    );
                    let low_left = sample(x.start, bottom);
                    if x.complete {
                        let low_right = sample(right, bottom);
                        for c in 0..3 {
                            sum[c] += if STEP == 1 {
                                (low_left[c] * left + low_right[c] * x.fraction) * y.fraction
                            } else {
                                low_left[c] * (left * y.fraction)
                                    + low_right[c] * (x.fraction * y.fraction)
                            };
                        }
                    } else {
                        add(&mut sum, low_left, left * y.fraction);
                    }
                }

                let divisor = x.divisor(samples) * y.divisor(samples);
                if STEP == 1 {
                    let value = if divisor != 0.0 {
                        sum[0].max(0.0) / divisor
                    } else {
                        0.0
                    };
                    pixel.copy_from_slice(&[value, value, value, 0.0]);
                } else {
                    pixel.copy_from_slice(&[
                        sum[0].max(0.0) / divisor,
                        (sum[1].max(0.0) * 0.5) / divisor,
                        sum[2].max(0.0) * (1.0 / divisor),
                        0.0,
                    ]);
                }
            }
        }
    });
}
