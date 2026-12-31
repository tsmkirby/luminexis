//! Display-only instruments derived from the active full-fit frame.
use crate::photo::{HueAxis, luma, tone_position};
use crate::worker::PhotoFrame;
use lx_chroma::colour::{linear_srgb_to_xyz, srgb_decode};
#[cfg(test)]
use lx_chroma::colour::{xyz_to_oklab, y_to_lstar};
use lx_chroma::harmony::{HarmonyAnalysis, Wheel, analysis_from_arrays, measure_skin, normalized_wheel};
use lx_semantic::mixer::{has_colour, sample_ucs};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// The dial is 244 units across. Three pixels per unit keep the enlarged one
/// sharp at 150 %.
const WHEEL_SCALE: u32 = 3;
const WHEEL: u32 = 244 * WHEEL_SCALE;
const RADIUS: f32 = 100.0;
// ChromaScope's harmony-wheel probe uses 0.25 OKLab chroma as full scale.
// Keep its normalized chroma term for the scatter, without the probe-marker inset.
const CLOUD_CHROMA_FULL_SCALE: f32 = 0.25;
const BINS: usize = 1024;
const BAND_PIXELS: usize = 32_768;
pub(crate) type PlotSizes = [(u32, u32); 2];
const PRESENTATION_HEAD_START: Duration = Duration::from_millis(24);

pub struct Input {
    pub frame: Arc<PhotoFrame>,
    pub pixels: Option<SharedPixelBuffer<Rgba8Pixel>>,
    pub hue_shift: f32,
    pub clipping: bool,
    pub sizes: PlotSizes,
}

#[derive(Clone)]
pub struct HarmonyMeasurement {
    pub report: Arc<HarmonyAnalysis>,
    pub raw: Wheel,
    pub cloud: Arc<[lx_chroma::analysis::CloudPoint]>,
    pub chroma_p90: f64,
    pub hue_channels: [lx_chroma::analysis::ChannelStats; 8],
}

pub(crate) fn sampled_pixels(pixels: &SharedPixelBuffer<Rgba8Pixel>) -> impl Iterator<Item = Rgba8Pixel> + '_ {
    let data = pixels.as_slice();
    data.iter().copied().step_by((data.len() / 8192).max(1))
}

pub(crate) fn encoded_rgb(p: Rgba8Pixel) -> [f64; 3] {
    [p.r, p.g, p.b].map(|c| f64::from(c) / 255.0)
}

pub(crate) fn display_xyz(p: Rgba8Pixel) -> [f32; 3] {
    linear_srgb_to_xyz([p.r, p.g, p.b].map(|c| srgb_decode(f32::from(c) / 255.0)))
}

#[cfg(test)]
pub(crate) fn wheel_context(pixels: &SharedPixelBuffer<Rgba8Pixel>) -> lx_semantic::wheel_map::Context {
    lx_semantic::wheel_map::Context::from_samples(sampled_pixels(pixels).map(|p| {
        let xyz = display_xyz(p);
        let [_, a, b] = xyz_to_oklab(xyz);
        (y_to_lstar(xyz[1]), [a, b])
    }))
}

pub(crate) fn measure_harmony(
    pixels: &SharedPixelBuffer<Rgba8Pixel>,
) -> Option<HarmonyMeasurement> {
    let analysis = lx_chroma::analysis::analyse_xyz(sampled_pixels(pixels).map(display_xyz)).ok()?;
    let raw = std::array::from_fn(|i| f64::from(analysis.wheel_hist[i]));
    let counts = std::array::from_fn(|i| analysis.wheel_hist_count[i] as f64);
    let skin = measure_skin(sampled_pixels(pixels).map(encoded_rgb));
    let report = analysis_from_arrays(&normalized_wheel(&raw), &raw, Some(&counts),
                                      analysis.chromatic_fraction, Some(&skin));
    Some(HarmonyMeasurement {
        report: Arc::new(report),
        raw,
        cloud: analysis.cloud.into(),
        chroma_p90: analysis.chroma_p90,
        hue_channels: analysis.hue_channels,
    })
}

pub(crate) fn wheel_image(
    pixels: &SharedPixelBuffer<Rgba8Pixel>,
    cloud: &[lx_chroma::analysis::CloudPoint],
) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut wheel = wheel_grid();
    let samples: Vec<_> = sampled_pixels(pixels).collect();
    for point in cloud {
        let angle = (point.wheel_hue as f32).to_radians() - FRAC_PI_2;
        let radius = (point.chroma / CLOUD_CHROMA_FULL_SCALE).min(1.0) * RADIUS;
        let colour = samples[point.pixel_index];
        // A dot of one unit. The dial's rim lies well inside the picture.
        let scale = WHEEL_SCALE as f32;
        let [x, y] = [angle.cos(), angle.sin()].map(|v| (122.0 + v * radius) * scale - 0.5);
        let pixels = wheel.make_mut_slice();
        for row in (y - scale).ceil() as usize..=(y + scale) as usize {
            let half = (scale * scale - (row as f32 - y).powi(2)).max(0.0).sqrt();
            for p in &mut pixels[row * WHEEL as usize..][(x - half).ceil() as usize..=(x + half) as usize] {
                p.r = mix(p.r, colour.r);
                p.g = mix(p.g, colour.g);
                p.b = mix(p.b, colour.b);
                p.a = 225;
            }
        }
    }
    wheel
}

pub struct Instruments {
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    pub harmony: Option<HarmonyMeasurement>,
    pub tone: SharedPixelBuffer<Rgba8Pixel>,
    pub hue: SharedPixelBuffer<Rgba8Pixel>,
    pub wheel: SharedPixelBuffer<Rgba8Pixel>,
    pub clipping: Option<SharedPixelBuffer<Rgba8Pixel>>,
    pub frame: Arc<PhotoFrame>,
    pub hue_shift: f32,
    pub sizes: PlotSizes,
    pub measure_ms: f64,
    pub plot_ms: f64,
    measurement: Arc<Measurement>,
}

#[derive(Default)]
pub struct AnalysisQueue {
    active: Option<Receiver<Instruments>>,
    pending: Option<(Instant, Input)>,
    cached: Option<Arc<Measurement>>,
}

impl AnalysisQueue {
    pub fn expedite(&mut self) {
        if let Some((ready, _)) = &mut self.pending {
            *ready = Instant::now();
        }
        if self.active.is_none() {
            self.start();
        }
    }

    pub fn submit(&mut self, input: Input, immediate: bool) {
        // Keep the first pending deadline when newer edits replace it, so
        // rapid GPU frames cannot perpetually postpone measurement.
        let ready = if immediate {
            Instant::now()
        } else {
            self.pending.as_ref().map_or_else(
                || Instant::now() + PRESENTATION_HEAD_START,
                |(ready, _)| *ready,
            )
        };
        self.pending = Some((ready, input));
    }

    pub fn poll(&mut self) -> Option<Instruments> {
        let mut result = None;
        if let Some(active) = &self.active {
            match active.try_recv() {
                Ok(done) => {
                    self.cached = Some(done.measurement.clone());
                    result = Some(done);
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {}
            }
            self.active = None;
        }
        self.start();
        result
    }

    fn start(&mut self) {
        if self.pending.as_ref().is_none_or(|(ready, _)| Instant::now() < *ready) {
            return;
        }
        let Some((_, input)) = self.pending.take() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.active = Some(rx);
        let cached = self.cached.clone();
        std::thread::spawn(move || {
            let _ = tx.send(analyse(input, cached));
        });
    }
}

struct Measurement {
    frame: std::sync::Weak<PhotoFrame>,
    hue_shift: f32,
    pixels: SharedPixelBuffer<Rgba8Pixel>,
    harmony: Option<HarmonyMeasurement>,
    wheel: SharedPixelBuffer<Rgba8Pixel>,
    tone: Histogram,
    hue: Histogram,
}

fn analyse(input: Input, cached: Option<Arc<Measurement>>) -> Instruments {
    let frame = &input.frame;
    let start = Instant::now();
    let measurement = cached.filter(|m| {
        m.frame.ptr_eq(&Arc::downgrade(frame)) && m.hue_shift == input.hue_shift
    }).unwrap_or_else(|| {
        let pixels = input.pixels.unwrap_or_else(|| {
            let mut pixels = SharedPixelBuffer::new(frame.w, frame.h);
            crate::display::encode_rgba8(&frame.linear(), &crate::display::EncodeLut::new(), pixels.make_mut_bytes());
            pixels
        });
        let (tone, hue) = measure(&frame.linear(), input.hue_shift);
        let harmony = measure_harmony(&pixels);
        let wheel = harmony.as_ref().map_or_else(wheel_grid, |harmony| wheel_image(&pixels, &harmony.cloud));
        Arc::new(Measurement {
            frame: Arc::downgrade(frame),
            hue_shift: input.hue_shift,
            pixels,
            harmony,
            wheel,
            tone,
            hue,
        })
    });
    let measure_ms = start.elapsed().as_secs_f64() * 1e3;
    let start = Instant::now();
    let tone = plot(&measurement.tone, true, input.sizes[0]);
    let hue = plot(&measurement.hue, false, input.sizes[1]);
    let plot_ms = start.elapsed().as_secs_f64() * 1e3;

    // Plot resizing and clipping refreshes reuse the measurement for this
    // immutable photo frame, including the wheel cloud and all fitted scores.
    let pixels = measurement.pixels.clone();
    let harmony = measurement.harmony.clone();
    let wheel = measurement.wheel.clone();

    let clipping = input.clipping.then(|| {
        let mut mask = SharedPixelBuffer::new(frame.w, frame.h);
        for (out, src) in mask
            .make_mut_slice()
            .iter_mut()
            .zip(pixels.as_slice())
        {
            *out = if src.r.max(src.g).max(src.b) >= 254 {
                rgba(255, 106, 92, 215)
            } else if u16::from(src.r) + u16::from(src.g) + u16::from(src.b) < 6 {
                rgba(79, 140, 255, 215)
            } else {
                rgba(0, 0, 0, 0)
            };
        }
        mask
    });
    Instruments {
        pixels,
        harmony,
        tone,
        hue,
        wheel,
        clipping,
        frame: input.frame,
        hue_shift: input.hue_shift,
        sizes: input.sizes,
        measure_ms,
        plot_ms,
        measurement,
    }
}

type Histogram = [f64; BINS];

fn tone_bin(rgb: &[f32]) -> usize {
    ((tone_position(luma(rgb)) * BINS as f32) as usize).min(BINS - 1)
}

fn hue_bin(axis: &HueAxis, hue: f32, shift: f32) -> usize {
    (axis.position(hue, shift) * BINS as f32) as usize % BINS
}

/// Fixed contiguous bands and ordered reduction keep the sum independent of
/// worker scheduling and LX_THREADS, even for chroma-weighted bins.
pub(crate) fn measure(frame: &lx_core::ImageF32, shift: f32) -> (Histogram, Histogram) {
    let axis = HueAxis::new(shift);
    let channels = frame.channels as usize;
    let band = BAND_PIXELS * channels;
    let parts = lx_par::par_map_index(frame.data.len().div_ceil(band), 1, |i| {
        let mut tone = [0.0; BINS];
        let mut hue = [0.0; BINS];
        for rgb in frame.data[i * band..((i + 1) * band).min(frame.data.len())].chunks_exact(channels) {
            tone[tone_bin(rgb)] += 1.0;
            if has_colour(rgb) {
                let sample = sample_ucs(rgb);
                hue[hue_bin(&axis, sample.hue, shift)] += f64::from(sample.chroma);
            }
        }
        (tone, hue)
    });
    let mut tone = [0.0; BINS];
    let mut hue = [0.0; BINS];
    for (t, h) in parts {
        for i in 0..BINS {
            tone[i] += t[i];
            hue[i] += h[i];
        }
    }
    (tone, hue)
}

/// A five-tap Gaussian (sigma one bin). The two tone clipping bins are
/// isolated from the filter so their magnitude and narrow width survive.
fn smooth(bins: &Histogram, tone: bool) -> Histogram {
    const WEIGHTS: [f64; 5] = [0.05449, 0.24420, 0.40262, 0.24420, 0.05449];
    std::array::from_fn(|i| {
        if tone && (i == 0 || i == BINS - 1) {
            return bins[i];
        }
        let mut sum = 0.0;
        let mut weight = 0.0;
        for (j, w) in WEIGHTS.iter().enumerate() {
            let k = i as isize + j as isize - 2;
            if tone && !(1..BINS as isize - 1).contains(&k) {
                continue;
            }
            sum += bins[k.rem_euclid(BINS as isize) as usize] * w;
            weight += w;
        }
        sum / weight
    })
}

pub(crate) fn plot(bins: &Histogram, tone: bool, (width, height): (u32, u32)) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut image = SharedPixelBuffer::new(width, height);
    if width == 0 || height == 0 {
        return image;
    }
    let bins = smooth(bins, tone);
    let peak = bins.iter().copied().fold(1.0_f64, f64::max);
    let heights = bins.map(|v| (v / peak).sqrt() * f64::from(height));
    let pixels = image.make_mut_slice();
    for x in 0..width as usize {
        let grey = 44 + (160 * x / (width as usize - 1).max(1)) as u8;
        let fill = if tone { rgba(grey, grey, grey, 210) } else { rgba(166, 166, 166, 92) };
        // Interpolate adjacent bin centres at four subpixel positions, then
        // integrate the vertical coverage of each device pixel.
        let mut samples = [0.0; 4];
        for (j, sample) in samples.iter_mut().enumerate() {
            let pos = (x as f64 + (j as f64 + 0.5) / 4.0) * BINS as f64 / f64::from(width) - 0.5;
            let left = pos.floor() as isize;
            let t = pos - pos.floor();
            let index = |i: isize| {
                if tone { i.clamp(0, BINS as isize - 1) as usize }
                else { i.rem_euclid(BINS as isize) as usize }
            };
            *sample = heights[index(left)] * (1.0 - t) + heights[index(left + 1)] * t;
        }
        // Downsampling must not hide clipping in the first or last column.
        if tone && x == 0 { samples = [heights[0]; 4]; }
        if tone && x + 1 == width as usize { samples = [heights[BINS - 1]; 4]; }
        let top = samples.iter().copied().fold(0.0_f64, f64::max).ceil() as usize;
        for row in 0..top.min(height as usize) {
            let coverage = samples.iter().map(|h| (h - row as f64).clamp(0.0, 1.0)).sum::<f64>() / 4.0;
            let y = height as usize - 1 - row;
            pixels[y * width as usize + x] = rgba(fill.r, fill.g, fill.b, (f64::from(fill.a) * coverage).round() as u8);
        }
    }
    image
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Rgba8Pixel {
    Rgba8Pixel { r, g, b, a }
}

fn mix(a: u8, b: u8) -> u8 {
    ((u16::from(a) + 2 * u16::from(b)) / 3) as u8
}

fn wheel_grid() -> SharedPixelBuffer<Rgba8Pixel> {
    static GRID: std::sync::OnceLock<Vec<Rgba8Pixel>> = std::sync::OnceLock::new();
    let grid = GRID.get_or_init(|| {
        let at = |i: u32| (i as f32 + 0.5) / WHEEL_SCALE as f32 - 122.0;
        // Share of a pixel inside a line `half` units to each side.
        let cover = |distance: f32, half: f32| ((half - distance.abs()) * WHEEL_SCALE as f32 + 0.5).clamp(0.0, 1.0);
        (0..WHEEL * WHEEL).map(|i| {
            let (x, y) = (at(i % WHEEL), at(i / WHEEL));
            let r = x.hypot(y);
            let ring = cover(r - 108.5, 2.5);
            if ring > 0.0 {
                let hue = (y.atan2(x) + FRAC_PI_2).rem_euclid(TAU) / TAU;
                let channel = |offset: f32| {
                    let wave = ((hue + offset).rem_euclid(1.0) * 6.0 - 3.0).abs();
                    (55.0 + 121.0 * (wave - 1.0).clamp(0.0, 1.0)) as u8
                };
                return rgba(channel(0.0), channel(2.0 / 3.0), channel(1.0 / 3.0), (255.0 * ring) as u8);
            }
            let mut line = [RADIUS, RADIUS * 2.0 / 3.0, RADIUS / 3.0].map(|v| cover(r - v, 0.6)).into_iter().fold(0.0, f32::max);
            if r < RADIUS { line = line.max(cover(x, 0.5)).max(cover(y, 0.5)); }
            if line == 0.0 { return rgba(0, 0, 0, 0); }
            rgba(51, 51, 51, (255.0 * line) as u8)
        }).collect()
    });
    let mut wheel = SharedPixelBuffer::new(WHEEL, WHEEL);
    wheel.make_mut_slice().copy_from_slice(grid);
    wheel
}
#[cfg(test)]
mod strip_tests {
    use super::*;

    #[test]
    fn bins_follow_the_shared_axes() {
        for y in [0.0, 0.001, 0.022097087, 0.125, 0.18, 0.21213204, 0.35355338, 2.0, 10.0] {
            let rgb = [y; 3];
            let p = tone_position(luma(&rgb));
            assert_eq!(tone_bin(&rgb), ((p * BINS as f32).floor() as usize).min(BINS - 1));
        }
        assert_eq!(tone_bin(&[0.0; 3]), 0);
        assert_eq!(tone_bin(&[10.0; 3]), BINS - 1);
        for shift in [-20.0, 0.0, 37.0] {
            let axis = HueAxis::new(shift);
            for band in 0..8 {
                let hue = lx_semantic::mixer::node_hue(band, shift);
                let expected = (band * BINS / 8 + BINS / 16) as isize;
                assert!((hue_bin(&axis, hue, shift) as isize - expected).abs() <= 1);
            }
        }
    }

    #[test]
    fn every_pixel_is_counted_and_reduction_is_repeatable() {
        let data = (0..70_001).flat_map(|i| {
            let t = (i % 1000) as f32 / 1000.0;
            [t, 0.3, 1.0 - t, 1.0]
        }).collect();
        let frame = lx_core::ImageF32 { w: 70_001, h: 1, channels: 4, data };
        let (tone, hue) = measure(&frame, 17.0);
        assert_eq!(tone.iter().sum::<f64>(), 70_001.0);
        assert!(hue.iter().sum::<f64>() > 0.0);
        assert_eq!((tone, hue), measure(&frame, 17.0));
    }

    #[test]
    fn plot_matches_device_size_and_keeps_clipping_and_fractional_edges() {
        let mut bins = [4.0; BINS];
        bins[0] = 100.0;
        bins[BINS - 1] = 81.0;
        let filtered = smooth(&bins, true);
        assert_eq!(filtered[0], 100.0);
        assert_eq!(filtered[BINS - 1], 81.0);
        for (width, height) in [(731, 36), (1462, 72), (219, 58)] {
            let image = plot(&bins, true, (width, height));
            assert_eq!((image.width(), image.height()), (width, height));
            let data = image.as_slice();
            assert_eq!(data[0].a, 210);
            assert_eq!(data[(height as usize - 1) * width as usize + width as usize - 1].a, 210);
            assert!(data.iter().any(|p| p.a > 0 && p.a < 210));
            assert_eq!(image.as_bytes(), plot(&bins, true, (width, height)).as_bytes());
        }
    }
}
