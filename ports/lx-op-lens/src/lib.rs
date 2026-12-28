//! Lensfun CPU path of darktable 5.6.2 lens correction.
//! SPDX-License-Identifier: GPL-3.0-or-later

#![forbid(unsafe_code)]

pub mod embedded;
pub mod gpu;
pub mod lcp;
mod module;
mod params;
mod vignette;
pub use module::{LensCorrection, VignetteDisplay};
pub use params::{
    legacy_params, LensParams, Method, Migration, MigrationError, MODULE_VERSION, PARAM_BYTES,
};
pub use vignette::VignetteParams;
mod sample;

pub use lx_lensfun::LensType;
use lx_lensfun::{
    Camera, ComponentRole, ComponentRoles, Database, Lens, Modifier, ModifierSettings, ModifyFlags,
    PixelFormat, PixelsMut, SearchFlags, SubpixelCoord, TcaCalibration, TcaModel,
};
pub use lx_op_finalscale::{Interpolator, Roi};
pub use lx_par::threads as kernel_threads;
use lx_par::{par_bands_mut, par_bands_mut_count};

const WARP: u32 = ModifyFlags::TCA.bits()
    | ModifyFlags::DISTORTION.bits()
    | ModifyFlags::GEOMETRY.bits()
    | ModifyFlags::SCALE.bits();
const GEOMETRY_ONLY: u32 = WARP & !ModifyFlags::TCA.bits();
const NO_TCA: u32 = !ModifyFlags::TCA.bits();
const SEARCH: SearchFlags = SearchFlags::from_bits(0);
pub const DEFAULT_WARP_INTERPOLATOR: Interpolator = Interpolator::Bicubic;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corrections(u32);

impl Corrections {
    pub const TCA: Self = Self(1);
    pub const VIGNETTING: Self = Self(2);
    pub const DISTORTION: Self = Self(4);
    pub const ALL: Self = Self(7);

    pub const fn from_bits(bits: u32) -> Self {
        Self(bits & Self::ALL.0)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    fn to_lensfun(self) -> u32 {
        (self.0 & 3)
            | ((self.0 & 4) << 1)
            | ModifyFlags::GEOMETRY.bits()
            | ModifyFlags::SCALE.bits()
    }

    fn from_lensfun(flags: ModifyFlags) -> Self {
        Self((flags.bits() & 3) | ((flags.bits() & ModifyFlags::DISTORTION.bits()) >> 1))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Correct,
    Distort,
}

/// The Lensfun fields of the version 10 parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct LensfunParams {
    pub corrections: Corrections,
    pub mode: Mode,
    pub scale: f32,
    pub crop: f32,
    pub focal: f32,
    pub aperture: f32,
    pub distance: f32,
    pub target: LensType,
    pub camera: String,
    pub lens: String,
    /// Red and blue linear calibration terms.
    pub tca_override: Option<[f32; 2]>,
}

impl Default for LensfunParams {
    fn default() -> Self {
        Self {
            corrections: Corrections::ALL,
            mode: Mode::Correct,
            scale: 1.0,
            crop: 0.0,
            focal: 0.0,
            aperture: 0.0,
            distance: 0.0,
            target: LensType::Rectilinear,
            camera: String::new(),
            lens: String::new(),
            tca_override: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ImageMetadata<'a> {
    pub maker: &'a str,
    pub model: &'a str,
    pub lens: &'a str,
    pub crop: f32,
    pub focal: f32,
    pub aperture: f32,
    pub focus_distance: f32,
    pub monochrome: bool,
    /// Processed dimensions used by `reload_defaults` to obtain an auto scale.
    pub processed_size: [i32; 2],
}

impl LensfunParams {
    pub fn reload_defaults(&mut self, db: &Database, image: ImageMetadata<'_>) {
        let delimiter = [image.lens.find(" or "), image.lens.find(" (")]
            .into_iter()
            .flatten()
            .min()
            .filter(|&pos| pos > 0);
        self.lens = fixed_string(&image.lens[..delimiter.unwrap_or(image.lens.len())]);
        self.camera = fixed_string(image.model);
        self.crop = image.crop;
        self.aperture = image.aperture;
        self.focal = image.focal;
        self.scale = 1.0;
        self.corrections = Corrections::from_bits(if image.monochrome { 6 } else { 7 });
        self.distance = if image.focus_distance == 0.0 {
            1000.0
        } else {
            image.focus_distance
        };
        self.target = LensType::Rectilinear;

        if image.maker.is_empty() && image.model.is_empty() {
            return;
        }
        let cameras = db.find_cameras_ext(Some(image.maker), Some(image.model), SEARCH);
        let Some(camera) = cameras.first().map(|entry| entry.item) else {
            return;
        };
        let fixed = camera
            .mount
            .as_deref()
            .and_then(|mount| mount.as_bytes().first())
            .is_some_and(u8::is_ascii_lowercase);
        let mut matches = db.find_lenses_for_camera(Some(camera), None, Some(&self.lens), SEARCH);
        if matches.is_empty() && fixed {
            self.lens.clear();
            matches = db.find_lenses_for_camera(Some(camera), None, Some(""), SEARCH);
        }
        let lens = if fixed && self.lens.is_empty() {
            let lens = matches
                .iter()
                .min_by_key(|entry| entry.item.model.default_text().map_or(0, str::len));
            if let Some(lens) = lens {
                self.lens = fixed_string(lens.item.model.default_text().unwrap_or(""));
            }
            lens
        } else {
            matches.first()
        };
        if let Some(lens) = lens {
            self.target = lens.item.lens_type;
        }
        self.crop = camera.crop_factor;
        self.scale = self.auto_scale_for_camera(db, Some(camera), image.processed_size);
    }

    pub fn auto_scale(&self, db: &Database, dimensions: [i32; 2]) -> f32 {
        let camera = self.find_camera(db);
        self.auto_scale_for_camera(db, camera, dimensions)
    }

    pub fn auto_scale_for_camera(
        &self,
        db: &Database,
        camera: Option<&Camera>,
        dimensions: [i32; 2],
    ) -> f32 {
        if self.lens.is_empty() {
            return 1.0;
        }
        let matches = db.find_lenses_for_camera(camera, None, Some(&self.lens), SEARCH);
        let Some(lens) = matches.first().map(|entry| entry.item) else {
            return 1.0;
        };
        let (modifier, _) = self.modifier(lens, dimensions, u32::MAX, false, 1.0);
        modifier.auto_scale(self.mode == Mode::Distort)
    }

    fn find_camera<'a>(&self, db: &'a Database) -> Option<&'a Camera> {
        if self.camera.is_empty() {
            return None;
        }
        db.find_cameras_ext(None, Some(&self.camera), SEARCH)
            .first()
            .map(|entry| entry.item)
    }

    fn modifier(
        &self,
        lens: &Lens,
        [width, height]: [i32; 2],
        filter: u32,
        opposite: bool,
        scale: f32,
    ) -> (Modifier, ModifyFlags) {
        let mut modifier = Modifier::new(Some(lens), self.crop, width, height);
        let flags = modifier.initialize(
            lens,
            ModifierSettings {
                format: PixelFormat::F32,
                focal: self.focal,
                aperture: self.aperture,
                distance: self.distance,
                scale,
                target: self.target,
                flags: ModifyFlags::from_bits(self.corrections.to_lensfun() & filter),
                reverse: (self.mode == Mode::Distort) ^ opposite,
            },
        );
        (modifier, flags)
    }
}

fn fixed_string(text: &str) -> String {
    let mut end = text.len().min(127);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

#[derive(Clone, Copy, Debug)]
pub struct Pipe {
    pub dimensions: [i32; 2],
    pub interpolation: Interpolator,
    pub monochrome: bool,
    /// darktable pixelpipe mask display bits. Bit 0 samples alpha, 128 alone is passthrough.
    pub mask_display: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tiling {
    pub factor: f32,
    pub max_buffer: f32,
    pub overhead: usize,
    pub overlap: i32,
    pub alignment: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessError {
    InvalidRoi,
    InvalidChannels,
    BufferTooShort,
    LensfunColor,
}

/// Per-pipeline Lensfun state. Reusing it preserves crop across commits with no camera match.
#[derive(Default)]
pub struct Lensfun {
    params: LensfunParams,
    lens: Option<Lens>,
}

impl Lensfun {
    pub fn commit(&mut self, db: &Database, params: &LensfunParams, monochrome: bool) {
        let camera = params.find_camera(db);
        let crop = camera.map_or(self.params.crop, |item| item.crop_factor);
        self.params = LensfunParams {
            crop,
            ..params.clone()
        };
        if monochrome {
            self.params.corrections = Corrections::from_bits(self.params.corrections.bits() & !1);
        }
        self.lens = if params.lens.is_empty() {
            None
        } else {
            db.find_lenses_for_camera(camera, None, Some(&params.lens), SEARCH)
                .first()
                .map(|entry| entry.item.clone())
        };
        if let (Some(lens), Some([red, blue])) = (&mut self.lens, params.tca_override) {
            lens.tca.clear();
            lens.add_tca(TcaCalibration {
                model: TcaModel::Linear,
                focal: 0.0,
                terms: [red, blue, 0.0, 0.0, 0.0, 0.0],
            });
        }
    }

    pub fn matched_lens(&self) -> Option<&Lens> {
        self.lens.as_ref()
    }

    pub fn committed_crop(&self) -> f32 {
        self.params.crop
    }

    pub fn available_corrections(&self, dimensions: [i32; 2], monochrome: bool) -> Corrections {
        let empty = Lens::default();
        let lens = self.lens.as_ref().unwrap_or(&empty);
        let (_, flags) = self.params.modifier(
            lens,
            dimensions,
            if monochrome { NO_TCA } else { u32::MAX },
            false,
            self.params.scale,
        );
        Corrections::from_lensfun(flags)
    }

    pub fn tiling(vignette_strength: f32) -> Tiling {
        Tiling {
            factor: if vignette_strength == 0.0 { 4.5 } else { 5.5 },
            max_buffer: 1.5,
            overhead: 0,
            overlap: 4,
            alignment: 1,
        }
    }

    pub fn modify_roi_out(input: Roi) -> Roi {
        input
    }

    fn modifier(
        &self,
        dimensions: [i32; 2],
        filter: u32,
        opposite: bool,
    ) -> Option<(Modifier, ModifyFlags)> {
        let lens = self.lens.as_ref()?;
        lens.maker.default_text()?;
        if self.params.crop <= 0.0 {
            return None;
        }
        Some(
            self.params
                .modifier(lens, dimensions, filter, opposite, self.params.scale),
        )
    }

    fn check_nonfinite(&self) -> bool {
        self.params.target != LensType::Rectilinear
            && self
                .lens
                .as_ref()
                .is_some_and(|lens| self.params.target != lens.lens_type)
    }

    pub fn distort_transform(&self, pipe: Pipe, points: &mut [[f32; 2]]) -> bool {
        self.transform(pipe, points, true)
    }

    pub fn distort_backtransform(&self, pipe: Pipe, points: &mut [[f32; 2]]) -> bool {
        self.transform(pipe, points, false)
    }

    fn transform(&self, pipe: Pipe, points: &mut [[f32; 2]], opposite: bool) -> bool {
        let filter = if pipe.monochrome { NO_TCA } else { u32::MAX };
        let Some((modifier, flags)) = self.modifier(pipe.dimensions, filter, opposite) else {
            return false;
        };
        if flags.bits() & WARP != 0 {
            par_bands_mut(points, 1, 100, |_, band| {
                for point in band {
                    let coords = map_point(&modifier, *point);
                    *point = [coords[0][0], coords[1][1]];
                }
            });
        }
        true
    }

    pub fn modify_roi_in(&self, pipe: Pipe, mut roi: Roi) -> Roi {
        let size = scaled_size(pipe, roi.scale);
        let Some((modifier, flags)) = self.modifier(size.map(|n| n as i32), u32::MAX, false) else {
            return roi;
        };
        if flags.bits() & WARP == 0 {
            return roi;
        }
        let mut low = [f32::MAX; 2];
        let mut high = [-f32::MAX; 2];
        let mut visit = |x: i32, y: i32| {
            for coords in map_point(&modifier, [x as f32, y as f32]) {
                for axis in 0..2 {
                    low[axis] = low[axis].min(coords[axis]);
                    high[axis] = high[axis].max(coords[axis]);
                }
            }
        };
        for x in 0..roi.width.abs() {
            let x = roi.x + x * roi.width.signum();
            visit(x, roi.y);
            visit(x, roi.y + roi.height - 1);
        }
        for y in 0..roi.height.abs() {
            let y = roi.y + y * roi.height.signum();
            visit(roi.x, y);
            visit(roi.x + roi.width - 1, y);
        }
        let kernel = pipe.interpolation.half_width() as f32;
        let bounds = |n: f32, mut lo: f32, mut hi: f32| {
            if !(0.0 <= lo && lo < n) {
                lo = 0.0;
            }
            if !(1.0 <= hi && hi < n) {
                hi = n;
            }
            let origin = (lo - kernel).max(0.0) as i32;
            let extent = (n - origin as f32).min(hi - origin as f32 + kernel) as i32;
            let origin = origin.max(0).min((n - 2.0).floor() as i32);
            let extent = extent.max(1).min(n.ceil() as i32 - origin);
            (origin, extent)
        };
        (roi.x, roi.width) = bounds(size[0], low[0], high[0]);
        (roi.y, roi.height) = bounds(size[1], low[1], high[1]);
        roi
    }

    pub fn process(
        &self,
        pipe: Pipe,
        channels: usize,
        input: &[f32],
        roi_in: Roi,
        output: &mut [f32],
        roi_out: Roi,
    ) -> Result<(), ProcessError> {
        if !matches!(channels, 3 | 4) || (channels == 3 && pipe.mask_display & 1 != 0) {
            return Err(ProcessError::InvalidChannels);
        }
        let input = input
            .get(..sample_count(roi_in, channels)?)
            .ok_or(ProcessError::BufferTooShort)?;
        let out_count = sample_count(roi_out, channels)?;
        if output.len() < out_count {
            return Err(ProcessError::BufferTooShort);
        }
        let passthrough = pipe.mask_display == 128;
        let filter = if pipe.monochrome || passthrough {
            NO_TCA
        } else {
            u32::MAX
        };
        let size = scaled_size(pipe, roi_in.scale).map(|n| n as i32);
        let Some((modifier, flags)) = self.modifier(size, filter, false) else {
            return copy_words(input, output, out_count);
        };
        let color = !passthrough && flags.contains(ModifyFlags::VIGNETTING);
        let warp = flags.bits() & WARP != 0;
        let out = &mut output[..out_count];
        if self.params.mode == Mode::Distort {
            if warp {
                self.warp(
                    &modifier, pipe, channels, input, roi_in, out, roi_out, false,
                );
            } else {
                copy_words(input, out, out_count)?;
            }
            if color {
                vignette(&modifier, channels, out, roi_out)?;
            }
        } else {
            let mut corrected;
            let source = if color {
                corrected = input.to_vec();
                vignette(&modifier, channels, &mut corrected, roi_in)?;
                &corrected
            } else {
                input
            };
            if warp {
                self.warp(
                    &modifier, pipe, channels, source, roi_in, out, roi_out, false,
                );
            } else {
                copy_words(source, output, source.len())?;
            }
        }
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
        let out_count = sample_count(roi_out, 1)?;
        let output = output
            .get_mut(..out_count)
            .ok_or(ProcessError::BufferTooShort)?;
        let size = scaled_size(pipe, roi_in.scale).map(|n| n as i32);
        if let Some((modifier, flags)) = self.modifier(size, GEOMETRY_ONLY, false) {
            if flags.bits() & WARP != 0 {
                self.warp(&modifier, pipe, 1, input, roi_in, output, roi_out, true);
                return Ok(());
            }
        }
        copy_words(input, output, out_count)
    }

    #[allow(clippy::too_many_arguments)]
    fn warp(
        &self,
        modifier: &Modifier,
        pipe: Pipe,
        channels: usize,
        input: &[f32],
        roi_in: Roi,
        output: &mut [f32],
        roi_out: Roi,
        mask: bool,
    ) {
        let check = self.check_nonfinite();
        let samples = if mask {
            1
        } else if pipe.mask_display & 1 != 0 {
            4
        } else {
            3
        };
        let sampler = sample::Sampler::new(pipe.interpolation, input, channels, roi_in);
        let stride = roi_out.width as usize * channels;
        par_bands_mut(output, stride, 16, |first, band| {
            let mut coords = vec![[[0.0; 2]; 3]; roi_out.width as usize + 3];
            let aligned_start = (0..4)
                .find(|&i| (coords[i..].as_ptr() as usize).is_multiple_of(16))
                .expect("Lensfun coordinates need a 16-byte aligned row");
            let row_coords = &mut coords[aligned_start..aligned_start + roi_out.width as usize];
            for (row_index, row) in band.chunks_exact_mut(stride).enumerate() {
                let y = first + row_index;
                let origin = [roi_out.x as f32, (roi_out.y + y as i32) as f32];
                modifier
                    .apply_subpixel_geometry_distortion(origin, row_coords.len(), 1, row_coords)
                    .expect("coordinate row sized to the output");
                for (pixel, coords) in row.chunks_exact_mut(channels).zip(row_coords.iter()) {
                    if samples == 4 {
                        let local = |[x, y]: [f32; 2]| {
                            if check && !(x.is_finite() && y.is_finite()) {
                                return [f32::NAN; 2];
                            }
                            [
                                (x - roi_in.x as f32).min(roi_in.width as f32 - 1.0).max(0.0),
                                (y - roi_in.y as f32).min(roi_in.height as f32 - 1.0).max(0.0),
                            ]
                        };
                        let [red, green, blue] = coords.map(local);
                        pixel.copy_from_slice(&sampler.rgba([red, green, blue, green]));
                        continue;
                    }
                    for (channel, out) in pixel[..samples].iter_mut().enumerate() {
                        let [x, y] = coords[if mask || channel == 3 { 1 } else { channel }];
                        if check && !(x.is_finite() && y.is_finite()) {
                            *out = 0.0;
                            continue;
                        }
                        let x = x - roi_in.x as f32;
                        let y = y - roi_in.y as f32;
                        *out = if mask {
                            lx_op_finalscale::clip01(sampler.at(x, y, channel))
                        } else {
                            sampler.at(
                                x.min(roi_in.width as f32 - 1.0).max(0.0),
                                y.min(roi_in.height as f32 - 1.0).max(0.0),
                                channel,
                            )
                        };
                    }
                }
            }
        });
    }
}

fn map_point(modifier: &Modifier, point: [f32; 2]) -> SubpixelCoord {
    #[repr(align(16))]
    struct Aligned([SubpixelCoord; 1]);
    let mut coords = Aligned([[[0.0; 2]; 3]; 1]);
    modifier
        .apply_subpixel_geometry_distortion(point, 1, 1, &mut coords.0)
        .expect("coordinate buffer has one pixel");
    coords.0[0]
}

fn scaled_size(pipe: Pipe, scale: f32) -> [f32; 2] {
    pipe.dimensions.map(|n| scale * n as f32)
}

fn sample_count(roi: Roi, channels: usize) -> Result<usize, ProcessError> {
    if roi.width <= 0 || roi.height <= 0 {
        return Err(ProcessError::InvalidRoi);
    }
    (roi.width as usize)
        .checked_mul(roi.height as usize)
        .and_then(|pixels| pixels.checked_mul(channels))
        .ok_or(ProcessError::InvalidRoi)
}

fn copy_words(input: &[f32], output: &mut [f32], count: usize) -> Result<(), ProcessError> {
    let input = input.get(..count).ok_or(ProcessError::BufferTooShort)?;
    let output = output
        .get_mut(..count)
        .ok_or(ProcessError::BufferTooShort)?;
    output.copy_from_slice(input);
    Ok(())
}

fn vignette(
    modifier: &Modifier,
    channels: usize,
    pixels: &mut [f32],
    roi: Roi,
) -> Result<(), ProcessError> {
    use ComponentRole::{Blue, Green, Red, Unknown};
    let roles = if channels == 3 {
        ComponentRoles::new([Red, Green, Blue])
    } else {
        ComponentRoles::new([Red, Green, Blue, Unknown])
    };
    let stride = roi.width as usize * channels;
    let errors = par_bands_mut_count(pixels, stride, 16, |first, band| {
        band.chunks_exact_mut(stride)
            .enumerate()
            .filter_map(|(row_index, row)| {
                modifier
                    .apply_color_modification(
                        [roi.x as f32, (roi.y + (first + row_index) as i32) as f32],
                        roi.width as usize,
                        1,
                        roles,
                        stride,
                        PixelsMut::F32(row),
                    )
                    .err()
            })
            .count()
    });
    if errors == 0 {
        Ok(())
    } else {
        Err(ProcessError::LensfunColor)
    }
}
