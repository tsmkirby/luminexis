//! Display-only instruments derived from the active full-fit frame.
use crate::photo::{luma, tone_position};
use crate::worker::PhotoFrame;
use lx_semantic::mixer::{has_colour, node_hue, sample_ucs};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

const WHEEL: u32 = 244;
const RADIUS: f32 = 100.0;
const BINS: usize = 96;

pub struct Input {
    pub frame: Arc<PhotoFrame>,
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    pub hue_shift: f32,
    pub clipping: bool,
}

pub struct Instruments {
    pub tone: Vec<f32>,
    pub hue: Vec<f32>,
    pub wheel: SharedPixelBuffer<Rgba8Pixel>,
    pub clipping: Option<SharedPixelBuffer<Rgba8Pixel>>,
    pub frame: Arc<PhotoFrame>,
    pub hue_shift: f32,
}

#[derive(Default)]
pub struct AnalysisQueue {
    active: Option<Receiver<Instruments>>,
    pending: Option<Input>,
}

impl AnalysisQueue {
    pub fn submit(&mut self, input: Input) {
        self.pending = Some(input);
        self.start();
    }

    pub fn poll(&mut self) -> Option<Instruments> {
        let result = self.active.as_ref()?.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return None;
        }
        self.active = None;
        self.start();
        result.ok()
    }

    fn start(&mut self) {
        if self.active.is_some() {
            return;
        }
        let Some(input) = self.pending.take() else {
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
    let count = (frame.w as usize) * (frame.h as usize);
    let stride = (count / 8192).max(1);
    let mut tone = [0.0_f32; BINS];
    let mut hue = [0.0_f32; BINS];
    let mut samples = Vec::with_capacity(count.div_ceil(stride));
    let origin = node_hue(0, input.hue_shift);
    for i in (0..count).step_by(stride) {
        let rgb = frame.rgb(((i % frame.w as usize) as u32, (i / frame.w as usize) as u32));
        let bin = ((tone_position(luma(&rgb)) * BINS as f32) as usize).min(BINS - 1);
        tone[bin] += 1.0;
        if has_colour(&rgb) {
            let sample = sample_ucs(&rgb);
            let turn = ((sample.hue - origin) / TAU + 1.0 / 16.0).rem_euclid(1.0);
            hue[(turn * BINS as f32) as usize % BINS] += sample.chroma;
        }
        samples.push(rgb);
    }

    let mut wheel = wheel_grid();
    if let Ok(analysis) = lx_chroma::analyse_rgb(&samples) {
        for point in analysis.cloud {
            let angle = (point.wheel_hue as f32).to_radians() - FRAC_PI_2;
            let radius = (point.chroma / 0.32).clamp(0.0, 1.0) * RADIUS;
            let x = (122.0 + angle.cos() * radius).round() as usize;
            let y = (122.0 + angle.sin() * radius).round() as usize;
            let colour = input.pixels.as_slice()[point.pixel_index * stride];
            let pixels = wheel.make_mut_slice();
            for (x, y) in [(x, y), (x + 1, y), (x, y + 1)] {
                let p = &mut pixels[y * WHEEL as usize + x];
                p.r = mix(p.r, colour.r);
                p.g = mix(p.g, colour.g);
                p.b = mix(p.b, colour.b);
                p.a = 225;
            }
        }
    }

    let clipping = input.clipping.then(|| {
        let mut mask = SharedPixelBuffer::new(frame.w, frame.h);
        for (out, src) in mask
            .make_mut_slice()
            .iter_mut()
            .zip(input.pixels.as_slice())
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
        tone: normalize(&tone),
        hue: normalize(&hue),
        wheel,
        clipping,
        frame: input.frame,
        hue_shift: input.hue_shift,
    }
}

fn normalize(bins: &[f32]) -> Vec<f32> {
    let peak = bins.iter().copied().fold(1.0_f32, f32::max);
    bins.iter().map(|bin| (bin / peak).sqrt()).collect()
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
