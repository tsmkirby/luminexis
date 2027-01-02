//! Feed finished rows to the statistic and the visible rectangle together.
use super::*;
use crate::sharpening::{Output, Scratch};
use lx_gc_defringe::MeanStrip;

const WIDTH: usize = 256;
const HEIGHT: usize = 1024;
const BAND: usize = 128;

// Reuse the point stages committed by the stock walk. Keep the two intermediate
// rows on this worker even when a camera row ends between vector groups.
fn plain_row(
    src: &[f32],
    dst: &mut [f32],
    stages: &[PointStage<'_>],
    temp: &mut [[f32; LANES]; 2],
) -> Result<(), String> {
    if stages.is_empty() {
        dst.copy_from_slice(src);
        return Ok(());
    }
    let n = src.len();
    for (i, stage) in stages.iter().enumerate() {
        let [a, b] = temp;
        let (input, output) = if i % 2 == 0 { (b, a) } else { (a, b) };
        stage(
            if i == 0 { src } else { &input[..n] },
            if i + 1 == stages.len() {
                &mut *dst
            } else {
                &mut output[..n]
            },
        )?;
    }
    Ok(())
}

pub(in crate::raw_prefix::stock) fn walk(
    camera: &[f32],
    extent: [u32; 2],
    stages: &[PointStage<'_>],
    request: &mut LiveFringe,
) -> Result<ImageF32, String> {
    let start = Instant::now();
    let [w, h] = extent.map(|n| n as usize);
    let [px, py, pw, ph] = request.part.map(|n| n as usize);
    if camera.len() != w * h * 4 || px + pw > w || py + ph > h {
        return Err("invalid live Defringe rectangle".into());
    }
    let mut data = vec![0.; pw * ph * 4];
    let mut jobs = Vec::new();
    // Lend disjoint parts of the visible rows to their producing jobs.
    let mut rows = data.chunks_exact_mut(pw * 4);
    for y in (0..h).step_by(HEIGHT) {
        let end = (y + HEIGHT).min(h);
        let mut visible: Vec<_> = rows
            .by_ref()
            .take(end.min(py + ph).saturating_sub(y.max(py)))
            .collect();
        for x in (0..w).step_by(WIDTH) {
            let count = (x + WIDTH).min(px + pw).saturating_sub(x.max(px));
            let mut dest = Vec::new();
            if count > 0 {
                for row in &mut visible {
                    let (part, rest) = std::mem::take(row).split_at_mut(count * 4);
                    dest.push(part);
                    *row = rest;
                }
            }
            jobs.push((x, y, dest, 0f64));
        }
    }
    let radius = (3. * request.sigma).ceil() as usize;
    if radius > 32 {
        return Err("Defringe blur exceeds strip margin".into());
    }
    let halo = if request.sharp.commit(request.scale).usm.radius * 2.5 * request.scale <= 4. {
        8
    } else {
        16
    };
    let cancelled = crate::cancel::strip_cancelled();
    let error = std::sync::OnceLock::new();
    let pool = std::sync::Mutex::new(Vec::new());
    lx_par::par_bands_mut(&mut jobs, 1, 1, |_, batch| {
        lx_par::within_tile(|| {
            let (mut scratch, mut pixels): (Scratch, Vec<f32>) =
                pool.lock().unwrap().pop().unwrap_or_default();
            let mut temp = [[0.; LANES]; 2];
            for (x, y, dest, sum) in batch {
                let (x, y) = (*x, *y);
                let (right, bottom) = ((x + WIDTH).min(w), (y + HEIGHT).min(h));
                // One extra capture block keeps early-stop decisions on the same
                // grid while supplying the blur with up to 15 neighbours.
                let (left, top) = (x.saturating_sub(32), y.saturating_sub(32));
                let (end, stop) = ((right + 32).min(w), (bottom + 32).min(h));
                let mut strip = MeanStrip::new(end - left, request.sigma);
                let mut next = y;
                for by in (top..stop).step_by(BAND) {
                    if cancelled() || error.get().is_some() {
                        return;
                    }
                    let ey = (by + BAND).min(stop);
                    let (sx, sy) = (left.saturating_sub(halo), by.saturating_sub(halo));
                    let (tw, th) = ((end + halo).min(w) - sx, (ey + halo).min(h) - sy);
                    pixels.resize(tw * th * 4, 0.);
                    for (dy, row) in pixels.chunks_exact_mut(tw * 4).enumerate() {
                        let at = ((sy + dy) * w + sx) * 4;
                        if let Err(e) = plain_row(&camera[at..at + tw * 4], row, stages, &mut temp)
                        {
                            let _ = error.set(e);
                            return;
                        }
                    }
                    let tile = if request.sharp.amount == 0. {
                        &pixels
                    } else {
                        scratch.usm = request.sharp.render_strided(
                            &pixels,
                            tw,
                            tw,
                            th,
                            request.scale,
                            Output::Image,
                            [left - sx, by - sy, end - left, ey - by],
                            false,
                            &mut scratch,
                        );
                        &scratch.usm
                    };
                    for row in by..ey {
                        let at = ((row - sy) * tw + left - sx) * 4;
                        let rgb = &tile[at..at + (end - left) * 4];
                        if row >= y.max(py)
                            && let Some(out) = dest.get_mut(row - y.max(py))
                        {
                            let from = (x.max(px) - left) * 4;
                            out.copy_from_slice(&rgb[from..from + out.len()]);
                        }
                        strip.push(rgb);
                        while next < bottom && (next + radius).min(h - 1) == row {
                            *sum += strip.sum(next - top, h - top, x - left..right - left);
                            next += 1;
                        }
                    }
                }
                debug_assert_eq!(next, bottom);
            }
            pool.lock().unwrap().push((scratch, pixels));
        })
    });
    crate::cancel::check()?;
    if let Some(e) = error.into_inner() {
        return Err(e);
    }
    request.mean = Some((jobs.into_iter().map(|job| job.3).sum::<f64>() / (w * h) as f64) as f32);
    if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
        eprintln!("lx-pipe fringe strips {w}x{h} {:?}", start.elapsed());
    }
    Ok(ImageF32 {
        w: pw as u32,
        h: ph as u32,
        channels: 4,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strip_picture_and_mean_follow_capture_blocks() {
        for (w, h) in [(9, 7), (525, 1031), (769, 421)] {
            let src = ImageF32 {
                w,
                h,
                channels: 4,
                data: (0..w * h * 4)
                    .map(|i| (i.wrapping_mul(2654435761) >> 10) as f32 / 4194304.)
                    .collect(),
            };
            for amount in [0., 40.] {
                let sharp = crate::sharpening::Sharpening {
                    amount,
                    ..Default::default()
                };
                let full = sharp.render_rec2020(&src, 1., Output::Image);
                let mut live = LiveFringe {
                    part: [1, 2, w - 1, h - 2],
                    sharp,
                    scale: 1.,
                    sigma: 2.,
                    mean: None,
                };
                let part = walk(&src.data, [w, h], &[], &mut live).unwrap();
                let mean =
                    lx_gc_defringe::mean_deviation::<4>(&full.data, w as usize, h as usize, 2.);
                assert_eq!(live.mean.unwrap().to_bits(), mean.to_bits());
                for (row, expected) in part
                    .data
                    .chunks_exact((w - 1) as usize * 4)
                    .zip(full.data.chunks_exact(w as usize * 4).skip(2))
                {
                    assert!(
                        row.iter()
                            .zip(&expected[4..])
                            .all(|(a, b)| a.to_bits() == b.to_bits())
                    );
                }
            }
        }
    }
}
