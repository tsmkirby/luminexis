// SPDX-License-Identifier: GPL-3.0-or-later

use lx_lensfun::Database;

use crate::embedded::{EmbeddedCorrection, MetadataLens};
use crate::vignette::{copy_roi, VignetteSpline};
use crate::{
    Corrections, ImageMetadata, LensParams, Lensfun, Method, Pipe, ProcessError, Roi, Tiling,
    VignetteParams,
};

impl LensParams {
    pub fn reload_defaults(
        &mut self,
        database: &Database,
        image: ImageMetadata<'_>,
        metadata: Option<&EmbeddedCorrection>,
    ) {
        let mut lensfun = self.lensfun();
        lensfun.reload_defaults(database, image);
        self.set_camera(&lensfun.camera);
        self.set_lens(&lensfun.lens);
        self.crop = lensfun.crop;
        self.aperture = lensfun.aperture;
        self.focal = lensfun.focal;
        self.scale = lensfun.scale;
        self.modify_flags = lensfun.corrections.bits() as i32;
        self.distance = lensfun.distance;
        self.target_geometry = lensfun.target as i32;
        self.method = Method::Lensfun as i32;
        if metadata.is_some() {
            self.method = Method::EmbeddedMetadata as i32;
            self.metadata_version = 1;
            self.metadata_scale = 1.0;
        }
    }
}

/// The preview request to visualize the manual vignette as a pixelpipe alpha mask.
#[derive(Clone, Copy, Debug, Default)]
pub struct VignetteDisplay {
    pub mask: bool,
    pub full_pipe: bool,
}

pub struct LensCorrection {
    pub lcp: Option<crate::lcp::Lcp>,
    scratch: Vec<f32>,
    method: Method,
    pub(crate) lensfun: Lensfun,
    pub(crate) metadata: MetadataLens,
    pub(crate) vignette: VignetteParams,
    spline: VignetteSpline,
}

impl Default for LensCorrection {
    fn default() -> Self {
        Self {
            lcp: None,
            scratch: Vec::new(),
            method: Method::Lensfun,
            lensfun: Lensfun::default(),
            metadata: MetadataLens::default(),
            vignette: VignetteParams::default(),
            spline: VignetteSpline::default(),
        }
    }
}

impl LensCorrection {
    pub fn commit(
        &mut self,
        database: &Database,
        params: &LensParams,
        defaults: &mut LensParams,
        metadata: Option<&EmbeddedCorrection>,
        processed_dimensions: [i32; 2],
        monochrome: bool,
    ) {
        let active = if params.has_been_set == 0 {
            defaults.method = if params.method == 0 && metadata.is_none() {
                Method::Lensfun as i32
            } else {
                params.method
            };
            defaults
        } else {
            params
        };
        self.lcp = None;
        self.method = active.selected_method();
        self.vignette = active.vignette;
        match self.method {
            Method::Lensfun => self.lensfun.commit(database, &active.lensfun(), monochrome),
            Method::EmbeddedMetadata => self.metadata.commit(
                metadata,
                active.metadata(),
                processed_dimensions,
                monochrome,
            ),
            Method::OnlyVignette => {}
        }
    }

    pub fn method(&self) -> Method {
        self.method
    }

    pub fn available_corrections(&self, dimensions: [i32; 2], monochrome: bool) -> Corrections {
        if let Some(m) = self.lcp {
            return Corrections::from_bits(
                u32::from(m.ca.is_some() && !monochrome)
                    | (u32::from(m.vignette.is_some()) << 1)
                    | (u32::from(m.base.is_some()) << 2),
            );
        }
        match self.method {
            Method::Lensfun => self.lensfun.available_corrections(dimensions, monochrome),
            Method::EmbeddedMetadata => self.metadata.available_corrections(),
            Method::OnlyVignette => Corrections::from_bits(0),
        }
    }

    pub fn tiling(&self) -> Tiling {
        match self.method {
            Method::Lensfun => Lensfun::tiling(self.vignette.strength),
            Method::EmbeddedMetadata => MetadataLens::tiling(),
            Method::OnlyVignette => Tiling {
                factor: 2.0,
                max_buffer: 1.0,
                overhead: 0,
                overlap: 4,
                alignment: 1,
            },
        }
    }

    pub fn modify_roi_in(&self, pipe: Pipe, output: Roi) -> Roi {
        if let Some(m) = self.lcp {
            return m.roi(pipe, output);
        }
        match self.method {
            Method::Lensfun => self.lensfun.modify_roi_in(pipe, output),
            Method::EmbeddedMetadata => self.metadata.modify_roi_in(pipe, output),
            Method::OnlyVignette => output,
        }
    }

    pub fn modify_roi_out(&self, input: Roi) -> Roi {
        input
    }

    pub fn distort_transform(&self, pipe: Pipe, points: &mut [[f32; 2]]) -> bool {
        if let Some(m) = self.lcp {
            return m.transform(points, true);
        }
        match self.method {
            Method::Lensfun => self.lensfun.distort_transform(pipe, points),
            Method::EmbeddedMetadata => self.metadata.distort_transform(pipe, points),
            Method::OnlyVignette => false,
        }
    }

    pub fn distort_backtransform(&self, pipe: Pipe, points: &mut [[f32; 2]]) -> bool {
        if let Some(m) = self.lcp {
            return m.transform(points, false);
        }
        match self.method {
            Method::Lensfun => self.lensfun.distort_backtransform(pipe, points),
            Method::EmbeddedMetadata => self.metadata.distort_backtransform(pipe, points),
            Method::OnlyVignette => false,
        }
    }

    pub fn distort_mask(
        &self,
        pipe: Pipe,
        input: &[f32],
        roi_in: Roi,
        output: &mut [f32],
        roi_out: Roi,
    ) -> Result<(), ProcessError> {
        if let Some(m) = self.lcp {
            return m.process(pipe, input, roi_in, output, roi_out, 1, &mut Vec::new());
        }
        match self.method {
            Method::Lensfun => self
                .lensfun
                .distort_mask(pipe, input, roi_in, output, roi_out),
            Method::EmbeddedMetadata => self
                .metadata
                .distort_mask(pipe, input, roi_in, output, roi_out),
            Method::OnlyVignette => copy_roi(input, roi_in, output, roi_out, 1),
        }
    }

    /// Process a tile and return the pixelpipe mask display bits after the module ran.
    #[allow(clippy::too_many_arguments)]
    pub fn process(
        &mut self,
        mut pipe: Pipe,
        display: VignetteDisplay,
        channels: usize,
        input: &[f32],
        roi_in: Roi,
        output: &mut [f32],
        roi_out: Roi,
    ) -> Result<u32, ProcessError> {
        let passthrough = pipe.mask_display == 128;
        let mask = display.mask && display.full_pipe;
        if mask {
            pipe.mask_display = 1;
        }
        let vignette = (!passthrough) && (mask || self.vignette.strength > 0.0);
        if channels != 4 && (vignette || self.method != Method::Lensfun) {
            return Err(ProcessError::InvalidChannels);
        }
        let prepared;
        let source = if vignette {
            self.spline.update(self.vignette);
            prepared = self
                .spline
                .apply(self.vignette, pipe.dimensions, roi_in, input, mask)?;
            &prepared
        } else {
            input
        };

        if let Some(m) = self.lcp {
            m.process(
                pipe,
                source,
                roi_in,
                output,
                roi_out,
                channels,
                &mut self.scratch,
            )?;
            return Ok(pipe.mask_display);
        }
        match self.method {
            Method::Lensfun => self
                .lensfun
                .process(pipe, channels, source, roi_in, output, roi_out),
            Method::EmbeddedMetadata => {
                self.metadata.process(pipe, source, roi_in, output, roi_out)
            }
            Method::OnlyVignette => copy_roi(source, roi_in, output, roi_out, channels),
        }?;
        Ok(pipe.mask_display)
    }
}
