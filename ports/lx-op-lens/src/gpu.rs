//! Host setup for device lens sampling. Lensfun callback ordering and radial
//! coordinates use the same committed model as the CPU module.
//! SPDX-License-Identifier: GPL-3.0-or-later

use crate::embedded::{spline, Geometry, MetadataCoefficients};
use crate::vignette::VignetteSpline;
use crate::{
    sample_count, scaled_size, LensCorrection, Method, Mode, Modifier, ModifyFlags, Pipe,
    ProcessError, Roi, SubpixelCoord, VignetteDisplay, NO_TCA, WARP,
};
use lx_par::par_bands_mut;

enum Model<'a> {
    Copy,
    Lensfun {
        modifier: Modifier,
        warp: bool,
        color: bool,
        reverse: bool,
        finite: bool,
    },
    Metadata {
        coefficients: MetadataCoefficients<'a>,
        geometry: Geometry,
        color: bool,
    },
}

pub struct LensMap<'a> {
    pub lcp: Option<crate::lcp::Lcp>,
    model: Model<'a>,
    input: Roi,
    output: Roi,
    manual: Option<(VignetteSpline, [f32; 2], f32, f32)>,
    show_mask: bool,
    mask_display: u32,
    lensfun_copy: bool,
}

/// Radial constants shared across device submissions. The host-coordinate
/// path remains available for devices without suitable double precision.
pub struct RadialMetadata<'a> {
    pub coefficients: &'a MetadataCoefficients<'a>,
    pub center: [f32; 2],
    pub normalizer: f32,
    pub inverse_scale: f32,
    pub use_green: bool,
    pub vignette: bool,
}

pub struct RadialVignette<'a> {
    pub lut: &'a [f32],
    pub center: [f32; 2],
    pub normalizer: f32,
    pub strength: f32,
}

impl<'a> LensMap<'a> {
    pub fn new(
        lens: &'a LensCorrection,
        mut pipe: Pipe,
        display: VignetteDisplay,
        input: Roi,
        output: Roi,
    ) -> Result<Self, ProcessError> {
        let input_count = sample_count(input, 4)?;
        let output_count = sample_count(output, 4)?;
        let passthrough = pipe.mask_display == 128;
        let show_mask = display.mask && display.full_pipe;
        if show_mask {
            pipe.mask_display = 1;
        }
        let manual = (!passthrough && (show_mask || lens.vignette.strength > 0.0)).then(|| {
            let mut spline = VignetteSpline::default();
            spline.update(lens.vignette);
            let center = pipe.dimensions.map(|dim| (0.5 * input.scale) * dim as f32);
            let normalizer = 1.0 / center[0].hypot(center[1]);
            (spline, center, normalizer, 2.0 * lens.vignette.strength)
        });
        let lcp = lens.lcp.map(|m| {
            let mut m = m.scaled(input.scale);
            if passthrough {
                m.ca = None;
                m.vignette = None;
            }
            m
        });
        let model = match lens.method() {
            _ if lcp.is_some() => Model::Copy,
            Method::Lensfun => {
                let filter = if pipe.monochrome || pipe.mask_display == 128 {
                    NO_TCA
                } else {
                    u32::MAX
                };
                let size = scaled_size(pipe, input.scale).map(|n| n as i32);
                lens.lensfun.modifier(size, filter, false).map_or(
                    Model::Copy,
                    |(modifier, flags)| Model::Lensfun {
                        modifier,
                        warp: flags.bits() & WARP != 0,
                        color: pipe.mask_display != 128 && flags.contains(ModifyFlags::VIGNETTING),
                        reverse: lens.lensfun.params.mode == Mode::Distort,
                        finite: lens.lensfun.check_nonfinite(),
                    },
                )
            }
            Method::EmbeddedMetadata if lens.metadata.active() => Model::Metadata {
                coefficients: lens.metadata.coefficients(),
                geometry: lens.metadata.geometry(pipe, input.scale),
                color: pipe.mask_display != 128 && lens.metadata.has_vignette(),
            },
            _ => Model::Copy,
        };
        let map = Self {
            lcp,
            model,
            input,
            output,
            manual,
            show_mask,
            mask_display: pipe.mask_display,
            lensfun_copy: lcp.is_none() && lens.method() == Method::Lensfun,
        };
        if map.lensfun_copy && !map.warps() && output_count > input_count {
            return Err(ProcessError::BufferTooShort);
        }
        Ok(map)
    }

    pub fn warps(&self) -> bool {
        if let Some(m) = self.lcp {
            return m.warps();
        }
        matches!(
            self.model,
            Model::Lensfun { warp: true, .. } | Model::Metadata { .. }
        )
    }

    pub fn samples_alpha(&self) -> bool {
        !matches!(self.model, Model::Lensfun { .. }) || self.mask_display & 1 != 0
    }

    pub fn linear_copy(&self) -> bool {
        self.lensfun_copy
            || (self.input.width, self.input.height) == (self.output.width, self.output.height)
    }

    pub fn has_manual_vignette(&self) -> bool {
        self.manual.is_some()
    }

    pub fn manual_vignette(&self) -> Option<RadialVignette<'_>> {
        self.manual
            .as_ref()
            .map(|(spline, center, normalizer, strength)| RadialVignette {
                lut: spline.values(),
                center: *center,
                normalizer: *normalizer,
                strength: *strength,
            })
    }

    pub fn radial_metadata(&self) -> Option<RadialMetadata<'_>> {
        match &self.model {
            Model::Metadata {
                coefficients,
                geometry,
                color,
            } => Some(RadialMetadata {
                coefficients,
                center: geometry.center,
                normalizer: geometry.normalizing_radius,
                inverse_scale: geometry.inverse_scale,
                use_green: self.mask_display == 128,
                vignette: *color,
            }),
            _ => None,
        }
    }

    pub fn shows_vignette_mask(&self) -> bool {
        self.show_mask
    }

    /// Pre-warp optical gain. Lensfun's forward F32 path also clips negatives.
    pub fn pre_color(&self) -> bool {
        if let Some(m) = self.lcp {
            return m.vignette.is_some();
        }
        matches!(
            self.model,
            Model::Lensfun {
                color: true,
                reverse: false,
                ..
            } | Model::Metadata { color: true, .. }
        )
    }

    pub fn clips_pre_color(&self) -> bool {
        matches!(
            self.model,
            Model::Lensfun {
                color: true,
                reverse: false,
                ..
            }
        )
    }

    pub fn post_color(&self) -> bool {
        matches!(
            self.model,
            Model::Lensfun {
                color: true,
                reverse: true,
                ..
            }
        )
    }

    /// Local RGB sample coordinates. The band uses full-output row numbering,
    /// so changing device submission size never changes the Lensfun row setup.
    pub fn coordinates(&self, first: usize, output: &mut [SubpixelCoord]) {
        let width = self.output.width as usize;
        let limit = [
            (self.input.width - 1) as f32,
            (self.input.height - 1) as f32,
        ];
        if let Some(m) = self.lcp {
            par_bands_mut(output, width, 4, |start, band| {
                for (dy, row) in band.chunks_exact_mut(width).enumerate() {
                    let y = self.output.y + (first + start + dy) as i32;
                    for (x, dst) in row.iter_mut().enumerate() {
                        *dst = m
                            .map([(self.output.x + x as i32) as f32, y as f32])
                            .map(|[u, v]| {
                                [
                                    (u - self.input.x as f32).clamp(0., limit[0]),
                                    (v - self.input.y as f32).clamp(0., limit[1]),
                                ]
                            });
                    }
                }
            });
            return;
        }
        par_bands_mut(output, width, 4, |start, band| match &self.model {
            Model::Lensfun {
                modifier, finite, ..
            } => {
                let mut scratch = vec![[[0.0; 2]; 3]; width + 3];
                let aligned = (0..4)
                    .find(|&i| scratch[i..].as_ptr().addr().is_multiple_of(16))
                    .expect("aligned Lensfun coordinate row");
                let scratch = &mut scratch[aligned..aligned + width];
                for (y, row) in band.chunks_exact_mut(width).enumerate() {
                    let y = self.output.y + (first + start + y) as i32;
                    modifier
                        .apply_subpixel_geometry_distortion(
                            [self.output.x as f32, y as f32],
                            width,
                            1,
                            scratch,
                        )
                        .expect("coordinate row-sized scratch");
                    for (dst, src) in row.iter_mut().zip(scratch.iter()) {
                        *dst = src.map(|[x, y]| {
                            if *finite && !(x.is_finite() && y.is_finite()) {
                                return [-1.0; 2];
                            }
                            [
                                (x - self.input.x as f32).min(limit[0]).max(0.0),
                                (y - self.input.y as f32).min(limit[1]).max(0.0),
                            ]
                        });
                    }
                }
            }
            Model::Metadata {
                coefficients,
                geometry,
                ..
            } => {
                let offset = [
                    geometry.center[0] - self.input.x as f32,
                    geometry.center[1] - self.input.y as f32,
                ];
                for (y, row) in band.chunks_exact_mut(width).enumerate() {
                    let y = self.output.y + (first + start + y) as i32;
                    let dy = (y as f32 - geometry.center[1]) * geometry.inverse_scale;
                    for (x, pixel) in row.iter_mut().enumerate() {
                        let x = self.output.x + x as i32;
                        let dx = (x as f32 - geometry.center[0]) * geometry.inverse_scale;
                        let radius = geometry.normalizing_radius * dx.hypot(dy);
                        *pixel = std::array::from_fn(|c| {
                            let plane = if self.mask_display == 128 { 1 } else { c };
                            let f = spline(
                                coefficients.distortion_knots,
                                coefficients.rgb[plane],
                                radius,
                            );
                            [
                                (dx * f + offset[0]).clamp(0.0, limit[0]),
                                (dy * f + offset[1]).clamp(0.0, limit[1]),
                            ]
                        });
                    }
                }
            }
            Model::Copy => unreachable!("coordinate map requested for a copy"),
        });
    }

    /// Each element carries the optical multiplier.
    /// Forward Lensfun converts its native per-sample division to a gain map,
    /// as darktable's OpenCL path does. Embedded gains round the f64 reciprocal
    /// to f32 before upload.
    pub fn gains(&self, post: bool, first: usize, output: &mut [f32]) {
        let roi = if post { self.output } else { self.input };
        let width = roi.width as usize;
        par_bands_mut(output, width, 4, |start, band| {
            let mut scratch = if matches!(self.model, Model::Lensfun { color: true, .. }) {
                vec![1.0f32; width * 4 + 3]
            } else {
                Vec::new()
            };
            let aligned = (0..4)
                .find(|&i| {
                    scratch
                        .get(i..)
                        .is_some_and(|p| p.as_ptr().addr().is_multiple_of(16))
                })
                .unwrap_or(0);
            for (dy, row) in band.chunks_exact_mut(width).enumerate() {
                let y = roi.y + (first + start + dy) as i32;
                let optical = match &self.model {
                    Model::Lensfun {
                        modifier,
                        color: true,
                        reverse,
                        ..
                    } if post == *reverse => {
                        let scratch = &mut scratch[aligned..aligned + width * 4];
                        scratch.fill(1.0);
                        crate::vignette(
                            modifier,
                            4,
                            scratch,
                            Roi::new(roi.x, y, roi.width, 1, roi.scale),
                        )
                        .expect("RGBA float vignette row");
                        Some(&*scratch)
                    }
                    _ => None,
                };
                for (x, dst) in row.iter_mut().enumerate() {
                    let px = (roi.x + x as i32) as f32;
                    if let Some(m) = self.lcp {
                        *dst = if post { 1. } else { m.gain([px, y as f32]) };
                        continue;
                    }
                    let gain = match &self.model {
                        Model::Metadata {
                            coefficients,
                            geometry,
                            color: true,
                        } => {
                            let [cx, cy] = geometry.center;
                            let radius =
                                geometry.normalizing_radius * (px - cx).hypot(y as f32 - cy);
                            let f =
                                spline(coefficients.vignette_knots, coefficients.vignette, radius);
                            (1.0 / f64::from(f).max(1e-4)) as f32
                        }
                        _ => optical.map_or(1.0, |values| values[4 * x]),
                    };
                    *dst = gain;
                }
            }
        });
    }
}
