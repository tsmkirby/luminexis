// SPDX-License-Identifier: GPL-3.0-or-later

use super::EmbeddedCorrection;
use crate::{
    copy_words, sample::Sampler, sample_count, scaled_size, Corrections, Pipe, ProcessError, Roi,
    Tiling,
};
use lx_par::par_bands_mut;

const KNOTS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataVersion {
    V1,
    V2,
    Unknown(i32),
}

#[derive(Clone, Copy, Debug)]
pub struct MetadataParams {
    pub corrections: Corrections,
    pub version: MetadataVersion,
    pub distortion: f32,
    pub vignetting: f32,
    pub tca_red: f32,
    pub tca_blue: f32,
    pub legacy_scale: f32,
    pub scale: f32,
}

impl Default for MetadataParams {
    fn default() -> Self {
        Self {
            corrections: Corrections::ALL,
            version: MetadataVersion::V2,
            distortion: 1.0,
            vignetting: 1.0,
            tca_red: 1.0,
            tca_blue: 1.0,
            legacy_scale: 1.0,
            scale: 1.0,
        }
    }
}

pub struct MetadataCoefficients<'a> {
    pub distortion_knots: &'a [f32],
    pub vignette_knots: &'a [f32],
    pub rgb: [&'a [f32]; 3],
    pub vignette: &'a [f32],
}

#[derive(Clone, Debug)]
pub struct MetadataLens {
    count: usize,
    distortion_knots: [f32; KNOTS],
    vignette_knots: [f32; KNOTS],
    rgb: [[f32; KNOTS]; 3],
    vignette: [f32; KNOTS],
    corrections: Corrections,
    scale: f32,
}

impl Default for MetadataLens {
    fn default() -> Self {
        Self {
            count: 0,
            distortion_knots: [0.0; KNOTS],
            vignette_knots: [0.0; KNOTS],
            rgb: [[0.0; KNOTS]; 3],
            vignette: [0.0; KNOTS],
            corrections: Corrections::from_bits(0),
            scale: 1.0,
        }
    }
}

impl MetadataLens {
    pub fn commit(
        &mut self,
        metadata: Option<&EmbeddedCorrection>,
        params: MetadataParams,
        processed_size: [i32; 2],
        monochrome: bool,
    ) {
        self.corrections =
            Corrections::from_bits(params.corrections.bits() & if monochrome { !1 } else { !0 });
        self.count = 0;
        let Some(metadata) = metadata else { return };
        self.scale = if params.scale < 0.1 || params.scale > 2.0 {
            1.0
        } else {
            params.scale
        };
        if matches!(params.version, MetadataVersion::Unknown(_)) {
            return;
        }
        let mut scale = params.legacy_scale;
        let old = params.version == MetadataVersion::V1;
        if old && (scale < 0.9 || scale > 1.1) {
            scale = if matches!(metadata, EmbeddedCorrection::Dng(_)) {
                1.0
            } else {
                self.initialize(metadata, params, 1.0);
                self.autoscale(0.5)
            };
        }
        self.initialize(metadata, params, if old { 1.0 / scale } else { 1.0 });
        if !old && self.count != 0 {
            let [w, h] = processed_size.map(|extent| 0.5 * extent as f32);
            let scale = self.autoscale(w.min(h) / w.hypot(h));
            let inv_scale = 1.0 / scale;
            for i in 0..self.count {
                self.distortion_knots[i] *= scale;
                for plane in &mut self.rgb {
                    plane[i] *= inv_scale;
                }
            }
        }
    }

    pub fn coefficients(&self) -> MetadataCoefficients<'_> {
        let n = self.count;
        MetadataCoefficients {
            distortion_knots: &self.distortion_knots[..n],
            vignette_knots: &self.vignette_knots[..n],
            rgb: self.rgb.each_ref().map(|plane| &plane[..n]),
            vignette: &self.vignette[..n],
        }
    }

    pub fn available_corrections(&self) -> Corrections {
        let mut available = 0;
        for i in 0..self.count {
            if (self.vignette[i] - 1.0).abs() >= 1e-7 {
                available |= 2;
            }
            if self.rgb.iter().any(|plane| (plane[i] - 1.0).abs() >= 1e-7) {
                available |= 4;
            }
            if self.rgb[0][i] != self.rgb[1][i] || self.rgb[0][i] != self.rgb[2][i] {
                available |= 1;
            }
        }
        Corrections::from_bits(available & self.corrections.bits())
    }

    pub fn tiling() -> Tiling {
        Tiling {
            factor: 4.5,
            max_buffer: 1.5,
            overhead: 0,
            overlap: 4,
            alignment: 1,
        }
    }

    pub fn modify_roi_out(input: Roi) -> Roi {
        input
    }

    fn initialize(&mut self, metadata: &EmbeddedCorrection, p: MetadataParams, scale: f32) {
        let version1 = p.version == MetadataVersion::V1;
        let bits = p.corrections.bits();
        let distortion = bits & 4 != 0;
        let vignette = bits & 2 != 0;
        let tca = bits & 1 != 0;
        self.count = match metadata {
            EmbeddedCorrection::Sony(data) => {
                let n = data.count.min(16);
                let inverse_count = 1.0 / (n as f32 - 1.0);
                let red = if version1 { 1.0 } else { p.tca_red };
                let blue = if version1 { 1.0 } else { p.tca_blue };
                for i in 0..n {
                    let knot = (i as f32 + 0.5) * inverse_count;
                    self.distortion_knots[i] = knot;
                    self.vignette_knots[i] = knot;
                    let m = if distortion {
                        (1.0 + (p.distortion * (1.0 / 16384.0)) * f32::from(data.distortion[i]))
                            * scale
                    } else {
                        scale
                    };
                    let mut rgb = [m; 3];
                    if tca {
                        rgb[0] *= 1.0 + (red * (1.0 / 2097152.0)) * f32::from(data.red[i]);
                        rgb[2] *= 1.0 + (blue * (1.0 / 2097152.0)) * f32::from(data.blue[i]);
                    }
                    self.set_rgb(i, rgb);
                    self.vignette[i] = if vignette {
                        let power =
                            ((p.vignetting * (1.0 / 8192.0)) * f32::from(data.vignetting[i]) - 1.0)
                                .exp2();
                        let exponent = 0.5 - power;
                        (exponent * if version1 { 2.0 } else { 1.0 }).exp2()
                    } else {
                        1.0
                    };
                }
                n
            }
            EmbeddedCorrection::Fujifilm(data) => {
                let n = data.count.min(11);
                if n == 0 {
                    return;
                }
                let prepend = !version1 && data.knots[0] > 0.0;
                let start = usize::from(prepend);
                let mut source_knots = [0.0; KNOTS];
                let mut source_distortion = [1.0; KNOTS];
                let mut source_red = [0.0; KNOTS];
                let mut source_blue = [0.0; KNOTS];
                if prepend {
                    self.vignette_knots[0] = 0.0;
                    self.vignette[0] = 1.0;
                }
                for i in 0..n {
                    let j = i + start;
                    let knot = data.crop_factor * data.knots[i];
                    self.vignette_knots[j] = knot;
                    let m = 1.0 + (p.distortion * 0.01) * data.distortion[i];
                    let vig = if vignette {
                        1.0 - p.vignetting * (1.0 - data.vignetting[i] * 0.01)
                    } else {
                        1.0
                    };
                    if version1 {
                        self.distortion_knots[i] = knot;
                        let mut rgb = [if distortion { m * scale } else { scale }; 3];
                        if tca {
                            rgb[0] *= 1.0 + data.red[i];
                            rgb[2] *= 1.0 + data.blue[i];
                        }
                        self.set_rgb(i, rgb);
                        self.vignette[i] = vig * vig;
                    } else {
                        source_knots[j] = knot;
                        source_distortion[j] = m;
                        source_red[j] = p.tca_red * data.red[i];
                        source_blue[j] = p.tca_blue * data.blue[i];
                        self.vignette[j] = vig;
                    }
                }
                if version1 {
                    n
                } else {
                    let k = &source_knots[..n + start];
                    for i in 0..KNOTS {
                        let radius = i as f32 * (1.0 / 15.0);
                        let m = spline(k, &source_distortion, radius);
                        self.distortion_knots[i] = radius / m;
                        let mut rgb = [if distortion { m } else { 1.0 }; 3];
                        if tca {
                            rgb[0] *= 1.0 + spline(k, &source_red, radius);
                            rgb[2] *= 1.0 + spline(k, &source_blue, radius);
                        }
                        self.set_rgb(i, rgb);
                    }
                    KNOTS
                }
            }
            EmbeddedCorrection::Dng(data) => {
                for i in 0..KNOTS {
                    let r = i as f32 * (1.0 / 15.0);
                    self.distortion_knots[i] = r;
                    self.vignette_knots[i] = r;
                    let r2 = r * r;
                    let r3 = r * r2;
                    let r4 = r2 * r2;
                    let r6 = r3 * r3;
                    let mut rgb = [1.0; 3];
                    if data.has_warp && (tca || distortion) {
                        for (plane, out) in rgb.iter_mut().enumerate() {
                            let [c0, c1, c2, c3, ..] =
                                data.warp[if data.planes == 1 { 0 } else { plane }];
                            let delta = (c1 * r2 + c2 * r4) + ((c0 - 1.0) + c3 * r6);
                            *out = (1.0 + p.distortion * delta) * scale;
                        }
                    }
                    self.set_rgb(i, rgb);
                    self.vignette[i] = if data.has_vignette && vignette {
                        let [v0, v1, v2, v3, v4] = data.vignetting;
                        let delta =
                            (v0 * r2 + v1 * r4) + (v2 * r6 + r * (r3 * (v3 * r4 + v4 * r6)));
                        1.0 / (1.0 + p.vignetting * delta)
                    } else {
                        1.0
                    };
                }
                KNOTS
            }
            EmbeddedCorrection::Olympus(data) if !version1 => {
                let [k2, k4, k6, base] = if data.has_distortion {
                    data.distortion
                } else {
                    [0.0, 0.0, 0.0, 1.0]
                };
                let [ar, br, cr, ab, bb, cb] = if data.has_ca { data.ca } else { [0.0; 6] };
                for i in 0..KNOTS {
                    let r = i as f32 * (1.0 / 15.0);
                    self.distortion_knots[i] = r;
                    self.vignette_knots[i] = r;
                    self.vignette[i] = 1.0;
                    let rs = r * base;
                    let rs2 = rs * rs;
                    let mut rgb = [if distortion {
                        1.0 + p.distortion
                            * (base * (1.0 + rs2 * (k2 + rs2 * (k4 + rs2 * k6))) - 1.0)
                    } else {
                        1.0
                    }; 3];
                    if tca && r > 0.0 {
                        let rd = rgb[1] * r;
                        let rd2 = rd * rd;
                        rgb[0] += p.tca_red * rd * (ar + rd2 * (br + rd2 * cr)) / r;
                        rgb[2] += p.tca_blue * rd * (ab + rd2 * (bb + rd2 * cb)) / r;
                    }
                    self.set_rgb(i, rgb);
                }
                KNOTS
            }
            EmbeddedCorrection::Olympus(_) => 0,
        };
    }

    fn set_rgb(&mut self, index: usize, values: [f32; 3]) {
        for (plane, value) in self.rgb.iter_mut().zip(values) {
            plane[index] = value;
        }
    }

    fn autoscale(&self, start: f32) -> f32 {
        let mut scale = 0.0f32;
        for index in 0..200 {
            let radius = start + ((1.0 - start) * (1.0 / 199.0)) * index as f32;
            for channel in 0..3 {
                scale = scale.max(self.distortion(channel, radius));
            }
        }
        scale
    }

    fn distortion(&self, channel: usize, radius: f32) -> f32 {
        spline(
            &self.distortion_knots[..self.count],
            &self.rgb[channel],
            radius,
        )
    }

    pub(crate) fn active(&self) -> bool {
        self.count != 0 && self.corrections.bits() != 0
    }

    pub(crate) fn has_vignette(&self) -> bool {
        self.corrections.bits() & 2 != 0
    }

    pub(crate) fn geometry(&self, pipe: Pipe, roi_scale: f32) -> Geometry {
        let center = scaled_size(pipe, roi_scale).map(|extent| 0.5 * extent);
        Geometry {
            center,
            normalizing_radius: 1.0 / center[0].hypot(center[1]),
            inverse_scale: 1.0 / self.scale,
        }
    }

    pub fn distort_backtransform(&self, pipe: Pipe, points: &mut [[f32; 2]]) -> bool {
        if !self.active() {
            return false;
        }
        let g = self.geometry(pipe, 1.0);
        for point in points {
            let (relative, radius) = g.relative(*point);
            let factor = self.distortion(1, radius);
            *point = add_offset(relative, factor, g.center);
        }
        true
    }

    pub fn distort_transform(&self, pipe: Pipe, points: &mut [[f32; 2]]) -> bool {
        if !self.active() {
            return false;
        }
        let g = self.geometry(pipe, 1.0);
        for point in points {
            let mut guess = *point;
            for _ in 0..10 {
                let (relative, radius) = g.relative(guess);
                let factor = self.distortion(1, radius);
                let error = [
                    (point[0] - g.center[0]) - factor * relative[0],
                    (point[1] - g.center[1]) - factor * relative[1],
                ];
                if error[0].abs() < 0.5 && error[1].abs() < 0.5 {
                    break;
                }
                guess[0] += error[0];
                guess[1] += error[1];
            }
            *point = guess;
        }
        true
    }

    pub fn modify_roi_in(&self, pipe: Pipe, mut roi: Roi) -> Roi {
        if !self.active() {
            return roi;
        }
        let g = self.geometry(pipe, roi.scale);
        let mut low = [f32::MAX; 2];
        let mut high = [-f32::MAX; 2];
        let mut visit = |x: i32, y: i32| {
            let (relative, radius) = g.relative([x as f32, y as f32]);
            for channel in 0..3 {
                let mapped = add_offset(relative, self.distortion(channel, radius), g.center);
                for axis in 0..2 {
                    low[axis] = low[axis].min(mapped[axis]);
                    high[axis] = high[axis].max(mapped[axis]);
                }
            }
        };
        for x in roi.x..roi.x + roi.width {
            visit(x, roi.y);
            visit(x, roi.y + roi.height - 1);
        }
        for y in roi.y..roi.y + roi.height {
            visit(roi.x, y);
            visit(roi.x + roi.width - 1, y);
        }
        let kernel = pipe.interpolation.half_width() as f32;
        let size = scaled_size(pipe, roi.scale);
        let bounds = |axis: usize| {
            let origin = (low[axis] - kernel) as i32;
            let extent = ((high[axis] - low[axis]) + (2.0 * kernel + 1.0)) as i32;
            let origin = origin.max(0).min((size[axis] - 2.0).floor() as i32);
            let extent = extent.max(1).min(size[axis].floor() as i32 - origin);
            (origin, extent)
        };
        (roi.x, roi.width) = bounds(0);
        (roi.y, roi.height) = bounds(1);
        roi
    }

    pub fn process(
        &self,
        pipe: Pipe,
        input: &[f32],
        roi_in: Roi,
        output: &mut [f32],
        roi_out: Roi,
    ) -> Result<(), ProcessError> {
        let input = input
            .get(..sample_count(roi_in, 4)?)
            .ok_or(ProcessError::BufferTooShort)?;
        let output = output
            .get_mut(..sample_count(roi_out, 4)?)
            .ok_or(ProcessError::BufferTooShort)?;
        if !self.active() {
            return crate::vignette::copy_roi(input, roi_in, output, roi_out, 4);
        }
        let g = self.geometry(pipe, roi_in.scale);
        let passthrough = pipe.mask_display == 128;
        let mut corrected;
        let source = if !passthrough && self.corrections.bits() & 2 != 0 {
            let vignette = PreparedSpline::new(&self.vignette_knots[..self.count], &self.vignette);
            corrected = input.to_vec();
            let stride = roi_in.width as usize * 4;
            par_bands_mut(&mut corrected, stride, 16, |first, band| {
                for (row_index, row) in band.chunks_exact_mut(stride).enumerate() {
                    let y = first + row_index;
                    let cy = (roi_in.y + y as i32) as f32 - g.center[1];
                    for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let cx = (roi_in.x + x as i32) as f32 - g.center[0];
                        let radius = g.normalizing_radius * cx.hypot(cy);
                        let value = vignette.sample(spline_position(vignette.knots, radius));
                        let inv = 1.0 / f64::from(value).max(1e-4);
                        for sample in pixel {
                            *sample = (f64::from(*sample) * inv) as f32;
                        }
                    }
                }
            });
            &corrected
        } else {
            input
        };
        self.warp(pipe, g, roi_in, roi_out, source, output, 4, passthrough);
        Ok(())
    }

    pub fn distort_mask(
        &self,
        pipe: Pipe,
        input: &[f32],
        roi_in: Roi,
        output: &mut [f32],
        roi_out: Roi,
    ) -> Result<(), ProcessError> {
        let input = input
            .get(..sample_count(roi_in, 1)?)
            .ok_or(ProcessError::BufferTooShort)?;
        let count = sample_count(roi_out, 1)?;
        let output = output
            .get_mut(..count)
            .ok_or(ProcessError::BufferTooShort)?;
        if !self.active() {
            return copy_words(input, output, count);
        }
        self.warp(
            pipe,
            self.geometry(pipe, roi_in.scale),
            roi_in,
            roi_out,
            input,
            output,
            1,
            true,
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn warp(
        &self,
        pipe: Pipe,
        geometry: Geometry,
        roi_in: Roi,
        roi_out: Roi,
        input: &[f32],
        output: &mut [f32],
        channels: usize,
        use_green: bool,
    ) {
        let sample = Sampler::new(pipe.interpolation, input, channels, roi_in);
        let knots = &self.distortion_knots[..self.count];
        let rgb = self.rgb.each_ref().map(|values| PreparedSpline::new(knots, values));
        let offset = [
            geometry.center[0] - roi_in.x as f32,
            geometry.center[1] - roi_in.y as f32,
        ];
        let [limit_x, limit_y] = [(roi_in.width - 1) as f32, (roi_in.height - 1) as f32];
        let stride = roi_out.width as usize * channels;
        par_bands_mut(output, stride, 16, |first, band| {
            for (row_index, row) in band.chunks_exact_mut(stride).enumerate() {
                let y = first + row_index;
                for (x, pixel) in row.chunks_exact_mut(channels).enumerate() {
                    let (relative, radius) = geometry
                        .relative([(roi_out.x + x as i32) as f32, (roi_out.y + y as i32) as f32]);
                    let position = spline_position(knots, radius);
                    let green = rgb[1].sample(position);
                    if channels == 4 {
                        let coords = |factor| {
                            let [x, y] = add_offset(relative, factor, offset);
                            [x.clamp(0.0, limit_x), y.clamp(0.0, limit_y)]
                        };
                        let green = coords(green);
                        let (red, blue) = if use_green {
                            (green, green)
                        } else {
                            (coords(rgb[0].sample(position)), coords(rgb[2].sample(position)))
                        };
                        pixel.copy_from_slice(&sample.rgba([red, green, blue, green]));
                        continue;
                    }
                    for (channel, out) in pixel.iter_mut().enumerate() {
                        let factor = if use_green || channel == 1 || channel == 3 {
                            green
                        } else {
                            rgb[channel].sample(position)
                        };
                        let [sx, sy] = add_offset(relative, factor, offset);
                        let value =
                            sample.at(sx.clamp(0.0, limit_x), sy.clamp(0.0, limit_y), channel);
                        *out = if channels == 1 {
                            lx_op_finalscale::clip01(value)
                        } else {
                            value
                        };
                    }
                }
            }
        });
    }
}

struct PreparedSpline<'a> {
    knots: &'a [f32],
    values: &'a [f32; KNOTS],
    slopes: [f32; KNOTS - 1],
}

impl<'a> PreparedSpline<'a> {
    fn new(knots: &'a [f32], values: &'a [f32; KNOTS]) -> Self {
        let mut slopes = [0.0; KNOTS - 1];
        for (i, pair) in knots.windows(2).enumerate() {
            slopes[i] = (values[i + 1] - values[i]) / (pair[1] - pair[0]);
        }
        Self { knots, values, slopes }
    }

    #[inline]
    fn sample(&self, position: SplinePosition) -> f32 {
        match position {
            SplinePosition::Knot(i) => self.values[i],
            SplinePosition::Segment(i, offset) => self.values[i] + offset * self.slopes[i],
        }
    }
}

#[derive(Clone, Copy)]
enum SplinePosition {
    Knot(usize),
    Segment(usize, f32),
}

#[inline]
fn spline_position(knots: &[f32], radius: f32) -> SplinePosition {
    if radius < knots[0] {
        return SplinePosition::Knot(0);
    }
    for (i, pair) in knots.windows(2).enumerate() {
        if radius >= pair[0] && radius <= pair[1] {
            return SplinePosition::Segment(i, radius - pair[0]);
        }
    }
    SplinePosition::Knot(knots.len() - 1)
}

pub(crate) struct Geometry {
    pub(crate) center: [f32; 2],
    pub(crate) normalizing_radius: f32,
    pub(crate) inverse_scale: f32,
}

impl Geometry {
    fn relative(&self, point: [f32; 2]) -> ([f32; 2], f32) {
        let x = (point[0] - self.center[0]) * self.inverse_scale;
        let y = (point[1] - self.center[1]) * self.inverse_scale;
        ([x, y], self.normalizing_radius * x.hypot(y))
    }
}

fn add_offset([x, y]: [f32; 2], scale: f32, [dx, dy]: [f32; 2]) -> [f32; 2] {
    [x * scale + dx, y * scale + dy]
}

pub(crate) fn spline(knots: &[f32], values: &[f32], radius: f32) -> f32 {
    if knots.is_empty() {
        return 0.0;
    }
    if radius < knots[0] {
        return values[0];
    }
    for i in 1..knots.len() {
        if radius >= knots[i - 1] && radius <= knots[i] {
            let slope = (values[i] - values[i - 1]) / (knots[i] - knots[i - 1]);
            return values[i - 1] + (radius - knots[i - 1]) * slope;
        }
    }
    values[knots.len() - 1]
}
