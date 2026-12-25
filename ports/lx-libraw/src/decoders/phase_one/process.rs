// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's medium-format metadata, Phase One processing and curves.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::Iiq;
use crate::lifecycle::Progress;
use crate::processing::{
    adobe_camera_coefficients, BayerCfa, BayerProcess, ProcessMode, RgbHistogram,
};
use crate::raw2image::{copy_bayer, BayerGeometry, Image};
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};
use std::borrow::Cow;

mod defects;
mod output_calibration;

struct Calibration {
    geometry: BayerGeometry,
    split_row: usize,
    split_col: usize,
}

/// The file's own sensor correction: black, bias rows and columns, and the
/// calibration directory. It needs no camera table.
struct SensorCorrection<'a> {
    calibration: Calibration,
    black: i32,
    columns: Option<Vec<[i16; 2]>>,
    rows: Option<Vec<[i16; 2]>>,
    correction: Option<Cow<'a, [u8]>>,
    temperature: f32,
    correction_index: i32,
}

pub(crate) struct IiqProcessing<'a> {
    sensor: SensorCorrection<'a>,
    bayer: BayerProcess<'static>,
    compressed: bool,
}

impl Iiq<'_> {
    /// Process a decoded IIQ mosaic through its camera calibration.
    pub fn process(
        &self,
        mosaic: Vec<u16>,
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        self.processing()?
            .run(mosaic, mode, workers, &mut Progress::default())
    }

    /// Apply the file's sensor correction to a decoded mosaic, as LibRaw's
    /// `phase_one_subtract_black` and `phase_one_correct` do. The result keeps
    /// the uncropped layout and has its black at zero.
    pub fn correct_sensor(&self, mosaic: &mut [u16], workers: usize) -> Result<(), Error> {
        self.sensor_correction()?.correct(mosaic, workers)
    }

    /// Black level in the 16-bit scale of the unpacked mosaic (tag 0x21d).
    pub fn black(&self) -> u32 {
        self.value(0x21d) as u32
    }

    /// As-shot red, green and blue multipliers (tag 0x107).
    pub fn white_balance(&self) -> Option<[f32; 3]> {
        self.entry(0x107)?;
        let bytes = self.file.get(self.value(0x107)..)?.get(..12)?;
        let words = bytes.as_chunks::<4>().0;
        Some(std::array::from_fn(|i| {
            f32::from_bits(self.order.u32(&words[i]))
        }))
    }

    fn entry(&self, tag: u32) -> Option<&[u8; 16]> {
        self.entries
            .iter()
            .rev()
            .find(|entry| self.order.u32(*entry) == tag)
    }

    fn value(&self, tag: u32) -> usize {
        self.entry(tag)
            .map_or(0, |entry| self.order.u32(&entry[12..]) as usize)
    }

    pub(crate) fn processing(&self) -> Result<IiqProcessing<'_>, Error> {
        let model = if self.entry(0x301).is_some() {
            self.file
                .get(self.value(0x301)..)
                .ok_or(InvalidRawImage)?
        } else {
            match self.height {
                4128 => b"H20",
                5488 => b"H25",
                _ => return Err(UnsupportedFormat),
            }
        };
        let coefficients = if model.starts_with(b"IQ180") {
            [6294, 686, -712, -5435, 13417, 2211, -1006, 2435, 5042]
        } else if model.starts_with(b"P40")
            || model.starts_with(b"P65")
            || model.starts_with(b"Credo 40")
        {
            [8035, 435, -962, -6001, 13872, 2320, -1159, 3065, 5434]
        } else if model.starts_with(b"P45") {
            [5053, -24, -117, -5685, 14077, 1703, -2619, 4491, 5850]
        } else if model.starts_with(b"H20") || model.starts_with(b"H 20") {
            [3906, 1422, -467, -9953, 18472, 1365, -3307, 4496, 6406]
        } else if model.starts_with(b"P21") {
            [6516, -2050, -507, -8217, 16703, 1479, -3492, 4741, 8489]
        } else if model.starts_with(b"P2")
            || model.starts_with(b"H25")
            || model.starts_with(b"H 25")
        {
            [2905, 732, -237, -8134, 16626, 1476, -3038, 4253, 7517]
        } else {
            return Err(UnsupportedFormat);
        };
        let sensor = self.sensor_correction()?;
        let white = match self.format {
            6 if model.starts_with(b"Credo 40") => 16383,
            0..=2 => 65535,
            6 => 65535,
            _ => 65532u32
                .checked_sub(sensor.black as u32)
                .ok_or(InvalidRawImage)?,
        };
        let (pre_mul, rgb_cam) = adobe_camera_coefficients(coefficients);
        let bayer = BayerProcess {
            geometry: sensor.calibration.geometry,
            pre_mul,
            rgb_cam,
            white,
            black: [0; 4],
            common: 0,
            repeat: None,
            raw_color: false,
            zero_is_bad: false,
        };
        Ok(IiqProcessing {
            sensor,
            bayer,
            compressed: self.format >= 3,
        })
    }

    fn sensor_correction(&self) -> Result<SensorCorrection<'_>, Error> {
        let value = |tag| self.value(tag);
        let left = value(0x10a);
        let top = value(0x10b);
        let width = value(0x10c);
        let height = value(0x10d);
        if !(22..=self.width).contains(&width)
            || !(22..=self.height).contains(&height)
            || left + width > self.width
            || top + height > self.height
        {
            return Err(InvalidRawImage);
        }
        let phase = (top % 2) * 4 + (left % 2) * 2;
        let base_cfa = BayerCfa {
            colors: 3,
            filters: 0xb4b4b4b4,
        };
        let filters = (0..16).fold(0, |mask, i| {
            let row = i / 2 + phase / 4;
            let col = i % 2 + (phase / 2) % 2;
            mask | (base_cfa.channel(row, col) as u32) << (i * 2)
        });
        let geometry = BayerGeometry {
            raw_width: self.width as u16,
            raw_height: self.height as u16,
            pitch_bytes: self.width as u32 * 2,
            width: (width - left % 2) as u16,
            height: (height - top % 2) as u16,
            top_margin: (top + top % 2) as u16,
            left_margin: (left + left % 2) as u16,
            filters,
        };
        let calibration = Calibration {
            geometry,
            split_row: value(0x224),
            split_col: value(0x222),
        };
        let black = i32::from(u16::try_from(value(0x21d)).map_err(|_| InvalidRawImage)?);
        let columns = self.bias_table(value(0x225), self.width)?;
        let rows = self.bias_table(value(0x223), self.height)?;
        let mut correction = None;
        if let Some(record) = self.entry(0x110) {
            let offset = value(0x110);
            let size = self.order.u32(&record[8..]) as usize;
            if size != 0 {
                correction = Some(Cow::Borrowed(
                    self.file
                        .get(offset..offset + size)
                        .ok_or(InvalidRawImage)?,
                ));
            }
        }
        Ok(SensorCorrection {
            calibration,
            black,
            columns,
            rows,
            correction,
            temperature: self.sensor_temperature().unwrap_or(0.0),
            correction_index: value(0x21a) as i32,
        })
    }

    fn bias_table(&self, offset: usize, count: usize) -> Result<Option<Vec<[i16; 2]>>, Error> {
        if offset == 0 || self.format == 6 {
            return Ok(None);
        }
        let source = self
            .file
            .get(offset..offset + count * 4)
            .ok_or(InvalidRawImage)?;
        Ok(Some(
            source
                .as_chunks::<4>()
                .0
                .iter()
                .map(|word| {
                    [
                        self.order.u16(word) as i16,
                        self.order.u16(&word[2..]) as i16,
                    ]
                })
                .collect(),
        ))
    }
}

impl IiqProcessing<'_> {
    pub(crate) fn into_owned(self) -> IiqProcessing<'static> {
        let sensor = self.sensor;
        IiqProcessing {
            sensor: SensorCorrection {
                calibration: sensor.calibration,
                black: sensor.black,
                columns: sensor.columns,
                rows: sensor.rows,
                correction: sensor
                    .correction
                    .map(|data| Cow::Owned(data.into_owned())),
                temperature: sensor.temperature,
                correction_index: sensor.correction_index,
            },
            bayer: self.bayer,
            compressed: self.compressed,
        }
    }

    pub(crate) fn run(
        &self,
        mut mosaic: Vec<u16>,
        mode: ProcessMode,
        workers: usize,
        progress: &mut Progress<'_>,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        self.sensor.correct(&mut mosaic, workers)?;
        self.bayer
            .run_with_progress::<3>(&mosaic, mode, workers, progress)
    }

    pub(crate) fn raw2image(
        &self,
        mosaic: &[u16],
        half_size: bool,
        workers: usize,
    ) -> Result<Image, Error> {
        let geometry = self.sensor.calibration.geometry;
        if self.compressed {
            let mut corrected = mosaic.to_vec();
            self.sensor.correct(&mut corrected, workers)?;
            copy_bayer(&corrected, geometry, half_size, workers)
        } else {
            copy_bayer(mosaic, geometry, half_size, workers)
        }
    }
}

impl SensorCorrection<'_> {
    fn correct(&self, mosaic: &mut [u16], workers: usize) -> Result<(), Error> {
        let width = usize::from(self.calibration.geometry.raw_width);
        if mosaic.len() != width * usize::from(self.calibration.geometry.raw_height) {
            return Err(InvalidRawImage);
        }
        for_rows(mosaic, width, workers, |row, line| {
            let lane = usize::from(row >= self.calibration.split_row);
            for (col, sample) in line.iter_mut().enumerate() {
                let col_bias = self.columns.as_ref().map_or(0, |table| table[col][lane]);
                let row_bias = self.rows.as_ref().map_or(0, |table| {
                    table[row][usize::from(col >= self.calibration.split_col)]
                });
                *sample =
                    (i32::from(*sample) - self.black + i32::from(col_bias) + i32::from(row_bias))
                        .max(0) as u16;
            }
        });
        if let Some(data) = &self.correction {
            self.calibration.correct(
                mosaic,
                data,
                self.temperature,
                self.correction_index,
                workers,
            )?;
        }
        Ok(())
    }
}

impl Calibration {
    fn correct(
        &self,
        pixels: &mut [u16],
        data: &[u8],
        temperature: f32,
        correction_index: i32,
        workers: usize,
    ) -> Result<(), Error> {
        let order = match data.get(..2) {
            Some(b"II") => Order::Little,
            Some(b"MM") => Order::Big,
            _ => return Err(InvalidRawImage),
        };
        let offset = long(order, data, 2)? as usize;
        let count = long(order, data.get(offset..).ok_or(InvalidRawImage)?, 0)? as usize;
        if count > 8192 {
            return Err(InvalidRawImage);
        }
        let entries = data
            .get(offset + 8..offset + 8 + count * 12)
            .ok_or(InvalidRawImage)?;
        let width = usize::from(self.geometry.raw_width);
        let height = usize::from(self.geometry.raw_height);
        let has_quadrants =
            (1..width).contains(&self.split_col) && (1..height).contains(&self.split_row);
        let mut bad_cols = Vec::new();
        let (mut gain_applied, mut linearized) = (false, false);
        let mut nearest = None;
        for entry in entries.as_chunks::<12>().0 {
            let tag = order.u32(entry);
            let size = order.u32(&entry[4..]) as usize;
            let offset = order.u32(&entry[8..]) as usize;
            let payload = || data.get(offset..offset + size).ok_or(InvalidRawImage);
            match tag {
                0x400 => self.defect_records(pixels, payload()?, order, &mut bad_cols),
                0x401 | 0x416 | 0x410 | 0x40b => {
                    self.flat_field(pixels, payload()?, order, tag, workers)?
                }
                0x419 => self.output_polynomial(pixels, payload()?, order, temperature)?,
                0x412 => {
                    let bytes = payload()?;
                    let index = order.u16(bytes.get(36..38).ok_or(InvalidRawImage)?);
                    let distance = i32::from(index).abs_diff(correction_index);
                    if distance < nearest.map_or(i32::MAX as u32, |(distance, _)| distance) {
                        nearest = Some((distance, bytes));
                    }
                }
                0x41a => {
                    let bytes = payload()?;
                    let mut polynomial = [0.0; 4];
                    for (index, value) in polynomial.iter_mut().enumerate() {
                        *value = f32::from_bits(long(order, bytes, index)?);
                    }
                    let curve: Vec<_> = (0..65536)
                        .map(|value| {
                            let x = value as f32;
                            let [p0, p1, p2, p3] = polynomial;
                            ((p0 + x) + ((x * p3 + p2) * x + p1) * x) as u16
                        })
                        .collect();
                    for sample in pixels.iter_mut() {
                        *sample = curve[usize::from(*sample)];
                    }
                }
                0x41e if !gain_applied => {
                    let bytes = payload()?;
                    let mut gain = [0.0; 4];
                    for (value, index) in gain.iter_mut().zip([4, 10, 14, 18]) {
                        *value = 1.0 + f32::from_bits(long(order, bytes, index)?);
                    }
                    for (row, line) in pixels.chunks_exact_mut(width).enumerate() {
                        for (col, sample) in line.iter_mut().enumerate() {
                            *sample = (f32::from(*sample) * gain[self.quadrant(row, col)]) as u16;
                        }
                    }
                    gain_applied = true;
                }
                0x41f if !linearized && has_quadrants => {
                    let bytes = payload()?;
                    let mut levels = [[0u32; 16]; 4];
                    for (index, value) in levels.iter_mut().flatten().enumerate() {
                        *value = u32::from(long(order, bytes, index)? as u16);
                    }
                    if levels.iter().all(|level| level[15] != 0) {
                        let reference: [u32; 16] = std::array::from_fn(|i| {
                            (levels.iter().map(|q| q[i]).sum::<u32>() + 2) >> 2
                        });
                        let curves = levels.map(|level| {
                            let upper = reference[15] * 65535 / level[15];
                            spline(
                                &with_endpoints(level, [upper, 65535]),
                                &with_endpoints(reference, [upper, 65535]),
                            )
                        });
                        self.apply_quadrants(pixels, &curves, workers);
                        linearized = true;
                    }
                }
                0x431 if !gain_applied && has_quadrants => {
                    let bytes = payload()?;
                    let mut reference = [0; 7];
                    for (index, value) in reference.iter_mut().enumerate() {
                        *value = u32::from(long(order, bytes, index)? as u16);
                    }
                    let mut curves = Vec::with_capacity(4);
                    for quadrant in 0..4 {
                        let mut output = [0; 7];
                        for (index, value) in output.iter_mut().enumerate() {
                            let gain =
                                u32::from(long(order, bytes, 7 + 7 * quadrant + index)? as u16);
                            *value = reference[index] * gain / 10000;
                        }
                        curves.push(spline(
                            &with_endpoints(reference, [65535]),
                            &with_endpoints(output, [65535]),
                        ));
                    }
                    self.apply_quadrants(pixels, &curves, workers);
                    gain_applied = true;
                    linearized = true;
                }
                _ => {}
            }
        }
        self.fix_columns(pixels, &mut bad_cols);
        if let Some((_, bytes)) = nearest {
            self.column_calibration(pixels, bytes, order)?;
        }
        Ok(())
    }

    fn quadrant(&self, row: usize, col: usize) -> usize {
        usize::from(row >= self.split_row) * 2 + usize::from(col >= self.split_col)
    }

    fn apply_quadrants(&self, pixels: &mut [u16], curves: &[Vec<u16>], workers: usize) {
        let width = usize::from(self.geometry.raw_width);
        for_rows(pixels, width, workers, |row, line| {
            for (col, sample) in line.iter_mut().enumerate() {
                *sample = curves[self.quadrant(row, col)][usize::from(*sample)];
            }
        });
    }

    fn channel(&self, row: usize, col: usize) -> usize {
        BayerCfa {
            colors: 3,
            filters: self.geometry.filters,
        }
        .channel(
            row.wrapping_sub(usize::from(self.geometry.top_margin)),
            col.wrapping_sub(usize::from(self.geometry.left_margin)),
        )
    }

    fn flat_field(
        &self,
        pixels: &mut [u16],
        bytes: &[u8],
        order: Order,
        tag: u32,
        workers: usize,
    ) -> Result<(), Error> {
        let header = bytes.first_chunk::<16>().ok_or(InvalidRawImage)?;
        let [left, top, width, height, step_x, step_y, _, _] =
            std::array::from_fn(|i| usize::from(order.u16(&header[i * 2..])));
        if width < step_x || height < step_y || step_x == 0 || step_y == 0 {
            return Ok(());
        }
        let grid_width = width.div_ceil(step_x);
        let grid_height = height.div_ceil(step_y);
        let chroma = tag == 0x40b;
        let channels = if chroma { 2 } else { 1 };
        let stride = if tag == 0x401 { 4 } else { 2 };
        let count = grid_width * grid_height * channels;
        let grid = bytes
            .get(16..16 + count * stride)
            .ok_or(InvalidRawImage)?
            .chunks_exact(stride);
        let mut grid = grid.map(|value| {
            if stride == 4 {
                f32::from_bits(order.u32(value))
            } else {
                f32::from(order.u16(value)) / 32768.0
            }
        });
        let mut previous: Vec<_> = grid.by_ref().take(grid_width * channels).collect();
        let raw_width = usize::from(self.geometry.raw_width);
        let raw_height = usize::from(self.geometry.raw_height);
        let apply = |first: usize, gains: &[f32], pixels: &mut [u16]| {
            let stride = grid_width * channels;
            let count = gains.len() / stride;
            let pixels = &mut pixels[first * raw_width..(first + count) * raw_width];
            for_rows(pixels, raw_width, workers, |index, line| {
                let row = first + index;
                let gains = &gains[index * stride..(index + 1) * stride];
                for x in 1..grid_width {
                    let start = left + (x - 1) * step_x;
                    let end = (start + step_x).min(raw_width).min(left + width - step_x);
                    let index = (x - 1) * channels;
                    let mut gain = [0.0; 2];
                    let mut delta = [0.0; 2];
                    for c in 0..channels {
                        gain[c] = gains[index + c];
                        delta[c] = (gains[index + channels + c] - gain[c]) / step_x as f32;
                    }
                    for col in start..end {
                        let c = if chroma { self.channel(row, col) } else { 0 };
                        if c % 2 == 0 {
                            let sample = &mut line[col];
                            *sample = (f32::from(*sample) * gain[c / 2]) as u16;
                        }
                        for i in 0..channels {
                            gain[i] += delta[i];
                        }
                    }
                }
            });
        };
        // Rows are contiguous from `top`. Their gains are accumulated in order,
        // as LibRaw does, and the rows are then corrected in parallel. A batch
        // bounds the memory of a corrupt grid.
        const BATCH: usize = 1 << 22;
        let mut gains: Vec<f32> = Vec::new();
        let mut first = top;
        for y in 1..grid_height {
            let row_start = top + (y - 1) * step_y;
            let vertical: Vec<_> = grid
                .by_ref()
                .take(previous.len())
                .zip(&previous)
                .map(|(next, &prior)| (next - prior) / step_y as f32)
                .collect();
            let row_end = (row_start + step_y)
                .min(raw_height)
                .min(top + height - step_y);
            for row in row_start..row_end {
                if gains.len() >= BATCH {
                    apply(first, &gains, pixels);
                    gains.clear();
                }
                if gains.is_empty() {
                    first = row;
                }
                gains.extend_from_slice(&previous);
                for (prior, &delta) in previous.iter_mut().zip(&vertical) {
                    *prior += delta;
                }
            }
        }
        if !gains.is_empty() {
            apply(first, &gains, pixels);
        }
        Ok(())
    }
}

/// Run `edit` on every full row, on up to `workers` threads.
fn for_rows(
    pixels: &mut [u16],
    width: usize,
    workers: usize,
    edit: impl Fn(usize, &mut [u16]) + Sync,
) {
    let rows = pixels.len() / width;
    if rows == 0 {
        return;
    }
    let band = rows.div_ceil(workers.clamp(1, rows));
    if band == rows {
        for (row, line) in pixels.chunks_exact_mut(width).enumerate() {
            edit(row, line);
        }
        return;
    }
    let edit = &edit;
    std::thread::scope(|scope| {
        for (index, lines) in pixels.chunks_mut(band * width).enumerate() {
            scope.spawn(move || {
                for (row, line) in lines.chunks_exact_mut(width).enumerate() {
                    edit(index * band + row, line);
                }
            });
        }
    });
}

fn long(order: Order, data: &[u8], index: usize) -> Result<u32, Error> {
    data.get(index * 4..index * 4 + 4)
        .map(|bytes| order.u32(bytes))
        .ok_or(InvalidRawImage)
}

fn with_endpoints(
    points: impl IntoIterator<Item = u32>,
    end: impl IntoIterator<Item = u32>,
) -> Vec<u32> {
    std::iter::once(0).chain(points).chain(end).collect()
}

fn spline(x: &[u32], y: &[u32]) -> Vec<u16> {
    let n = x.len();
    let unit = 1.0f32 / 65535.0;
    let x: Vec<_> = x.iter().map(|&value| value as f32 * unit).collect();
    let y: Vec<_> = y.iter().map(|&value| value as f32 * unit).collect();
    let mut slope = vec![0.0; n];
    let mut gap = vec![0.0; n];
    for i in 1..n {
        let d = x[i] - x[i - 1];
        gap[i - 1] = if d.abs() < 1e-15 { 1.0 } else { d };
        slope[i] = (y[i] - y[i - 1]) / gap[i - 1];
    }
    let mut system = vec![vec![0.0; n]; n];
    for i in 1..n - 1 {
        system[i][i] = 2.0 * (gap[i - 1] + gap[i]);
        if i > 1 {
            system[i][i - 1] = gap[i - 1];
            system[i - 1][i] = gap[i - 1];
        }
        system[i][n - 1] = 6.0 * (slope[i + 1] - slope[i]);
    }
    for i in 1..n - 2 {
        let v = system[i + 1][i] / system[i][i];
        let (prior, next) = system.split_at_mut(i + 1);
        for (next, &prior) in next[0][1..].iter_mut().zip(&prior[i][1..]) {
            *next -= v * prior;
        }
    }
    let mut curvature = vec![0.0; n];
    for i in (1..n - 1).rev() {
        let acc: f32 = system[i][i..n - 1]
            .iter()
            .zip(&curvature[i..n - 1])
            .map(|(a, c)| a * c)
            .sum();
        curvature[i] = (system[i][n - 1] - acc) / system[i][i];
    }
    (0..65536)
        .map(|value| {
            let point = value as f32 * unit;
            let mut target = 0.0f32;
            for i in 0..n - 1 {
                if x[i] <= point && point <= x[i + 1] {
                    let v = point - x[i];
                    let c = curvature[i];
                    let next = curvature[i + 1];
                    let d = gap[i];
                    // Preserve GCC's Horner grouping and reciprocal multiplication.
                    let sixth = 1.0f32 / 6.0;
                    let linear = (y[i + 1] - y[i]) / d - (next + c * 2.0) * (d * sixth);
                    let cubic = (next - c) * sixth / d;
                    target = y[i] + ((cubic * v + c * 0.5) * v + linear) * v;
                }
            }
            (target * 65535.0 + 0.5) as u16
        })
        .collect()
}
