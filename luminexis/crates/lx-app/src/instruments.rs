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

const WHEEL: u32 = 244;
const RADIUS: f32 = 100.0;
const BINS: usize = 96;
const PLOT_HEIGHT: u32 = 64;
const PRESENTATION_HEAD_START: Duration = Duration::from_millis(24);

pub struct Input {
    pub frame: Arc<PhotoFrame>,
    pub pixels: Option<SharedPixelBuffer<Rgba8Pixel>>,
    pub hue_shift: f32,
    pub clipping: bool,
}

#[derive(Clone)]
pub struct HarmonyMeasurement {
    pub report: Arc<HarmonyAnalysis>,
    pub raw: Wheel,
    pub cloud: Arc<[lx_chroma::analysis::CloudPoint]>,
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
    Some(HarmonyMeasurement { report: Arc::new(report), raw, cloud: analysis.cloud.into() })
}

pub(crate) fn wheel_image(
    pixels: &SharedPixelBuffer<Rgba8Pixel>,
    cloud: &[lx_chroma::analysis::CloudPoint],
) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut wheel = wheel_grid();
    let samples: Vec<_> = sampled_pixels(pixels).collect();
    for point in cloud {
        let angle = (point.wheel_hue as f32).to_radians() - FRAC_PI_2;
        let radius = point.chroma * RADIUS;
        let x = (122.0 + angle.cos() * radius).round() as usize;
        let y = (122.0 + angle.sin() * radius).round() as usize;
        let colour = samples[point.pixel_index];
        let pixels = wheel.make_mut_slice();
        for (x, y) in [(x, y), (x + 1, y), (x, y + 1)] {
            let p = &mut pixels[y * WHEEL as usize + x];
            p.r = mix(p.r, colour.r);
            p.g = mix(p.g, colour.g);
            p.b = mix(p.b, colour.b);
            p.a = 225;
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
}

#[derive(Default)]
pub struct AnalysisQueue {
    active: Option<Receiver<Instruments>>,
    pending: Option<(Instant, Input)>,
}

impl AnalysisQueue {
    pub fn submit(&mut self, input: Input) {
        self.pending = Some((Instant::now() + PRESENTATION_HEAD_START, input));
    }

    pub fn poll(&mut self) -> Option<Instruments> {
        let mut result = None;
        if let Some(active) = &self.active {
            match active.try_recv() {
                Ok(done) => result = Some(done),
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
        std::thread::spawn(move || {
            let _ = tx.send(analyse(input));
        });
    }
}

fn analyse(input: Input) -> Instruments {
    let frame = &input.frame;
    let pixels = input.pixels.unwrap_or_else(|| {
        let mut pixels = SharedPixelBuffer::new(frame.w, frame.h);
        crate::display::encode_rgba8(&frame.linear(), &crate::display::EncodeLut::new(), pixels.make_mut_bytes());
        pixels
    });
    let count = (frame.w as usize) * (frame.h as usize);
    let stride = (count / 8192).max(1);
    let mut tone = [0.0_f32; BINS];
    let mut hue = [0.0_f32; BINS];
    let axis = HueAxis::new(input.hue_shift);
    for i in (0..count).step_by(stride) {
        let rgb = frame.rgb(((i % frame.w as usize) as u32, (i / frame.w as usize) as u32));
        let bin = ((tone_position(luma(&rgb)) * BINS as f32) as usize).min(BINS - 1);
        tone[bin] += 1.0;
        if has_colour(&rgb) {
            let sample = sample_ucs(&rgb);
            let turn = axis.position(sample.hue, input.hue_shift);
            hue[(turn * BINS as f32) as usize % BINS] += sample.chroma;
        }
    }

    let (harmony, wheel) = match measure_harmony(&pixels) {
        Some(measurement) => {
            let wheel = wheel_image(&pixels, &measurement.cloud);
            (Some(measurement), wheel)
        }
        None => (None, wheel_grid()),
    };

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
        tone: plot(&tone, true),
        hue: plot(&hue, false),
        wheel,
        clipping,
        frame: input.frame,
        hue_shift: input.hue_shift,
    }
}

fn plot(bins: &[f32; BINS], tone: bool) -> SharedPixelBuffer<Rgba8Pixel> {
    let peak = bins.iter().copied().fold(1.0_f32, f32::max);
    let mut image = SharedPixelBuffer::new(BINS as u32, PLOT_HEIGHT);
    let pixels = image.make_mut_slice();
    for (x, bin) in bins.iter().enumerate() {
        let height = ((bin / peak).sqrt() * PLOT_HEIGHT as f32).round() as usize;
        let grey = 44 + (160 * x / (BINS - 1)) as u8;
        let fill = if tone { rgba(grey, grey, grey, 210) } else { rgba(166, 166, 166, 92) };
        for y in PLOT_HEIGHT as usize - height..PLOT_HEIGHT as usize {
            pixels[y * BINS + x] = fill;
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
    let mut wheel = SharedPixelBuffer::new(WHEEL, WHEEL);
    for (i, pixel) in wheel.make_mut_slice().iter_mut().enumerate() {
        let x = i as f32 % WHEEL as f32 - 122.0;
        let y = (i / WHEEL as usize) as f32 - 122.0;
        let r = x.hypot(y);
        if (106.0..=111.0).contains(&r) {
            let hue = (y.atan2(x) + FRAC_PI_2).rem_euclid(TAU) / TAU;
            let channel = |offset: f32| {
                let wave = ((hue + offset).rem_euclid(1.0) * 6.0 - 3.0).abs();
                (55.0 + 121.0 * (wave - 1.0).clamp(0.0, 1.0)) as u8
            };
            *pixel = rgba(channel(0.0), channel(2.0 / 3.0), channel(1.0 / 3.0), 255);
        } else if [RADIUS, RADIUS * 2.0 / 3.0, RADIUS / 3.0]
            .iter()
            .any(|v| (r - v).abs() < 0.6)
            || (r < RADIUS && (x == 0.0 || y == 0.0))
        {
            *pixel = rgba(51, 51, 51, 255);
        }
    }
    wheel
}
