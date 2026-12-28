//! Lens defaults and versioned module parameters for the native RAW graph.
use super::{GpuError, GpuPipe, IMAGE, Stage, native::NativeInput};
use lx_lensfun::Database;
use lx_op_lens::{
    DEFAULT_WARP_INTERPOLATOR, ImageMetadata, LensCorrection, LensParams, MODULE_VERSION, Method,
    Pipe, Roi, VignetteDisplay,
    embedded::{EmbeddedCorrection, ExifPass, extract_embedded},
    legacy_params,
};
use std::{path::Path, sync::Arc, time::Duration};

pub(super) struct NativeLens {
    database: Arc<Database>,
    profile: Option<lx_op_lens::lcp::Calibration>,
    defaults: LensParams,
    params: LensParams,
    metadata: Option<EmbeddedCorrection>,
    committed: LensCorrection,
    monochrome: bool,
    pub(super) enabled: bool,
}

impl NativeLens {
    pub(super) fn input_roi(&self, dimensions: [i32; 2], output: Roi) -> Roi {
        self.committed.modify_roi_in(self.pipe(dimensions), output)
    }

    fn pipe(&self, dimensions: [i32; 2]) -> Pipe {
        Pipe {
            dimensions,
            interpolation: DEFAULT_WARP_INTERPOLATOR,
            monochrome: self.monochrome,
            mask_display: 0,
        }
    }

    pub(super) fn mask_geometry(&self, dimensions: [i32; 2]) -> crate::masks::MaskGeometry<'_> {
        crate::masks::MaskGeometry::Lens {
            data: &self.committed,
            pipe: self.pipe(dimensions),
        }
    }

    pub(super) fn recommit(&mut self, dimensions: [i32; 2]) {
        if let Some(profile) = self.profile {
            self.committed.lcp = Some(profile.prepare(dimensions));
            return;
        }
        let mut defaults = self.defaults.clone();
        self.committed.commit(
            &self.database,
            &self.params,
            &mut defaults,
            self.metadata.as_ref(),
            dimensions,
            self.monochrome,
        );
    }
}

impl GpuPipe {
    /// Configure the lens module for the current native mosaic using RAW tags
    /// and the same camera/lens matching used by the CPU port.
    pub fn set_native_lens_source(
        &mut self,
        database: Arc<Database>,
        image: ImageMetadata<'_>,
        raw: &Path,
    ) -> Result<Method, GpuError> {
        let metadata = extract_embedded(raw, ExifPass::Additional)
            .map_err(|error| GpuError::Message(format!("read lens metadata: {error}")))?;
        self.set_native_lens_metadata(database, image, metadata)
    }

    /// Use metadata already decoded by the caller. The mosaic fixes the
    /// calibration dimensions before flip and crop.
    pub fn set_native_lens_metadata(
        &mut self,
        database: Arc<Database>,
        mut image: ImageMetadata<'_>,
        metadata: Option<EmbeddedCorrection>,
    ) -> Result<Method, GpuError> {
        let native = self
            .native
            .as_mut()
            .ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        let dimensions = native.pre_lens_dimensions();
        image.processed_size = dimensions;
        let mut defaults = LensParams::default();
        defaults.reload_defaults(&database, image, metadata.as_ref());
        let mut state = NativeLens {
            database,
            profile: None,
            params: defaults.clone(),
            defaults,
            metadata,
            committed: LensCorrection::default(),
            monochrome: image.monochrome,
            enabled: true,
        };
        state.recommit(dimensions);
        let method = state.committed.method();
        native.lens = Some(state);
        self.plan.touch(Stage::Lens);
        Ok(method)
    }

    pub(crate) fn set_native_lcp(&mut self, profile: lx_op_lens::lcp::Calibration, monochrome: bool) -> Result<(), GpuError> {
        let native = self.native.as_mut()
            .ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        let mut state = NativeLens {
            database: Arc::default(),
            profile: Some(profile),
            params: LensParams::default(),
            defaults: LensParams::default(),
            metadata: None,
            committed: LensCorrection::default(),
            monochrome,
            enabled: true,
        };
        state.recommit(native.pre_lens_dimensions());
        native.lens = Some(state);
        self.plan.touch(Stage::Lens);
        Ok(())
    }

    /// Apply a lens history module blob. An absent blob restores image defaults.
    /// Disabled history rows are retained so re-enabling restores their settings.
    pub fn set_native_lens_module(
        &mut self,
        params: Option<(i32, &[u8])>,
        enabled: bool,
    ) -> Result<(), GpuError> {
        let native = self
            .native
            .as_mut()
            .ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        let dimensions = native.pre_lens_dimensions();
        let lens = native
            .lens
            .as_mut()
            .ok_or_else(|| GpuError::Message("load native lens image metadata first".into()))?;
        let next = match params {
            None => Some(lens.defaults.clone()),
            Some((MODULE_VERSION, bytes)) => LensParams::from_bytes(bytes),
            Some((version, bytes)) => legacy_params(version, bytes).ok().and_then(|migration| {
                if migration.status == -1 {
                    Some(lens.defaults.clone())
                } else {
                    LensParams::from_bytes(&migration.bytes)
                }
            }),
        }
        .ok_or_else(|| GpuError::Message("invalid native lens module parameters".into()))?;
        if lens.enabled != enabled || lens.params != next {
            lens.enabled = enabled;
            lens.params = next;
            lens.recommit(dimensions);
            self.plan.touch(Stage::Lens);
        }
        Ok(())
    }

    pub(super) fn run_native_lens(
        &mut self,
        rgba: wgpu::Buffer,
        native: &NativeInput,
        input: Roi,
        output: Roi,
        times: &mut Vec<(Stage, Duration)>,
    ) -> Result<wgpu::Buffer, GpuError> {
        let Some(lens) = native.lens.as_ref().filter(|lens| lens.enabled) else {
            return Ok(rgba);
        };
        let pipe = lens.pipe(native.pre_lens_dimensions());
        let out = self.lens_buffer(
            &rgba,
            &lens.committed,
            pipe,
            VignetteDisplay::default(),
            input,
            output,
            input.width as u32,
        );
        let bytes = rgba.size();
        self.pool.recycle(rgba, bytes, IMAGE);
        times.push((Stage::Lens, self.last_twin_time));
        let out = out?;
        self.trace_native_stage("lens", &out, [output.width as u32, output.height as u32, output.width as u32, 4])?;
        Ok(out)
    }
}
