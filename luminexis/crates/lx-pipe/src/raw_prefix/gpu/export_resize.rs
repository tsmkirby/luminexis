//! Export finalscale uses global tap coordinates and the valid rows of each sensor window.

use std::ops::Range;

use lx_op_finalscale::{AxisPlan, Interpolator, Roi, prepare_plan};

use super::{
    BAYER_BAND_GRID, BAYER_BAND_HALO, NativeGpuDisplay, NativeGpuSourceCache,
    XTRANS_BAND_GRID, XTRANS_BAND_HALO, band_rows, export_sensor_bands, exports_in_bands, resize_export_lab,
    sensor_bands, xtrans_sensor_bands,
};
use crate::gpu::GpuPipe;
use crate::raw_prefix::{RawSource, commit_rawprepare, stock, supports_detail_window, supports_xtrans_sensor_bands};
use lx_core::ImageF32;
use lx_history::{History, Instance};

type Chunk = (Range<usize>, Range<u32>);

struct Band {
    y: u32,
    height: u32,
    chunks: Vec<Chunk>,
}

impl NativeGpuSourceCache {
    /// `None` leaves the existing full-size Lab readback and CPU finalscale in charge.
    pub fn try_render_resized_lab(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        output_roi: impl Fn(u32, u32) -> Result<Roi, String>,
    ) -> Result<Option<ImageF32>, String> {
        let xtrans = source.input.filters == 9;
        let windowed = if xtrans {
            supports_xtrans_sensor_bands(source, history)
        } else {
            supports_detail_window(source, history)
        };
        if pipe.tracing_native_stages() || !windowed || !history.active_forms().is_empty()
            || !history.order().entries().iter().all(|id| history.render_effective(id).is_ok_and(|state| {
                !state.enabled || state.blend.is_empty() || state.blend.get(..4) == Some(&[0; 4])
            }))
        {
            return Ok(None);
        }
        let preparation = history.effective(&Instance::base("rawprepare")).map_err(|e| e.to_string())?;
        let (raw, call) = commit_rawprepare(source, &preparation)?;
        if raw.crop != source.input.crop { return Ok(None); }
        let [w,h] = crate::raw_prefix::detail_extent(source,history,[call.width as u32,call.height as u32])?;
        let output = output_roi(w, h)?;
        self.resize_in_bands(pipe, source, history, [w, h], &output, false, NativeGpuDisplay::default(), false)
    }

    /// Render sensor bands and resize each on the GPU. `linear` publishes the
    /// linear Rec.2020 finalscale output of the sharpened route, otherwise Lab.
    /// `None` means that nothing was rendered.
    ///
    /// The band halo already covers capture sharpening, so its trusted rows are
    /// sharpened as in the whole picture. The taps have to stay inside them.
    pub(super) fn resize_in_bands(
        &mut self, pipe: &mut GpuPipe, source: &RawSource, history: &History,
        [w, h]: [u32; 2], output: &Roi, gpu_masks: bool, display: NativeGpuDisplay, linear: bool,
    ) -> Result<Option<ImageF32>, String> {
        let xtrans = source.input.filters == 9;
        let Some(plan) = plan_axes(pipe, output, [w, h], linear)? else { return Ok(None) };
        let ExportPlan { input, axes: [horizontal, vertical], taps, binding, dispatch } = plan;
        let ow = output.width as u32;
        // Low bands hold less memory. A strong reduction needs more overlap than
        // they have room for, and then uses the taller ones.
        let (grid, halo, heights) = if u64::from(w) * u64::from(h) <= 16_000_000 {
            (1, 0, vec![h])
        } else if xtrans {
            (XTRANS_BAND_GRID, XTRANS_BAND_HALO, vec![xtrans_sensor_bands(h).next().unwrap().1])
        } else {
            let heights = [export_sensor_bands(h).next().unwrap().1, sensor_bands(h).next().unwrap().1];
            (BAYER_BAND_GRID, BAYER_BAND_HALO, heights.to_vec())
        };
        let bands = heights.into_iter().find_map(|max_height| {
            if max_height.div_ceil(16) > dispatch || plane_bytes(w, max_height) > binding {
                return None;
            }
            let windows = |extra_halo| band_rows(h, grid, halo + extra_halo, max_height);
            assign_rows(windows(0), &vertical, [w, h, ow, halo, max_height])
                .or_else(|| assign_rows(windows(taps.div_ceil(2)), &vertical, [w, h, ow, halo, max_height]))
        });
        let Some(bands) = bands else { return Ok(None) };
        let mut data = Vec::new();
        for band in bands {
            crate::cancel::check()?;
            self.prepare_window(pipe, source, history, [0, band.y, w, band.height], display, gpu_masks)?;
            pipe.run_sensor_band(true).map_err(|e| e.to_string())?;
            self.camera_renders = pipe.native_camera_renders();
            if pipe.native_frame_size().map_err(|e| e.to_string())? != (w, band.height) {
                return Err("unexpected native resize band extent".into());
            }
            if data.is_empty() {
                // Keep the host output out of the first band's sensor scratch peak.
                data = host_output(output)?;
            }
            pipe.read_resized_export_band(band.y, input.width as u32, [&horizontal, &vertical], &band.chunks, linear, &mut data)
                .map_err(|e| e.to_string())?;
            pipe.memory_trace("resized export band", data.len() * 4);
        }
        self.gpu_resizes += 1;
        ImageF32::new(ow, output.height as u32, 4, data).map(Some).map_err(|e| e.to_string())
    }

    /// Resize a picture that is not exported in sensor bands: cropped, flipped or
    /// rotated, or edited by a module that reads across pixels. The finished frame
    /// stays on the GPU, so only the output is read back.
    ///
    /// The flag is false if the plan needed the CPU finalscale, on the same
    /// render. `None` means that nothing was rendered.
    pub fn try_render_whole_resized_lab(
        &mut self,
        pipe: &mut GpuPipe,
        source: &RawSource,
        history: &History,
        output_roi: impl Fn(u32, u32) -> Result<Roi, String>,
    ) -> Result<Option<(ImageF32, bool)>, String> {
        if pipe.tracing_native_stages() || exports_in_bands(source, history) {
            return Ok(None);
        }
        self.run_whole_lab(pipe, source, history)?;
        let (w, h) = pipe.native_frame_size().map_err(|e| e.to_string())?;
        let output = output_roi(w, h)?;
        if let Some(lab) = self.resize_whole(pipe, &output, false)? {
            return Ok(Some((lab, true)));
        }
        let lab = pipe.read_native_lab().map_err(|e| e.to_string())?;
        Ok(Some((resize_export_lab(lab, |_, _| Ok(output))?, false)))
    }

    /// Resize the finished whole frame on the GPU. `None` leaves that frame in
    /// place for a full-size readback.
    pub(super) fn resize_whole(
        &mut self, pipe: &mut GpuPipe, output: &Roi, linear: bool,
    ) -> Result<Option<ImageF32>, String> {
        let (w, h) = pipe.native_frame_size().map_err(|e| e.to_string())?;
        let ow = output.width as u32;
        if let Some(plan) = plan_axes(pipe, output, [w, h], linear)?
            && h.div_ceil(16) <= plan.dispatch && plane_bytes(w, h) <= plan.binding
            && let Some(bands) = assign_rows(std::iter::once((0, h, 0, h)), &plan.axes[1], [w, h, ow, 0, h])
            && let [band] = bands.as_slice()
        {
            let [horizontal, vertical] = &plan.axes;
            let mut data = host_output(output)?;
            pipe.read_resized_export_band(0, plan.input.width as u32, [horizontal, vertical], &band.chunks, linear, &mut data)
                .map_err(|e| e.to_string())?;
            pipe.memory_trace("resized whole export", data.len() * 4);
            self.gpu_resizes += 1;
            return ImageF32::new(ow, output.height as u32, 4, data).map(Some).map_err(|e| e.to_string());
        }
        Ok(None)
    }
}

struct ExportPlan {
    input: Roi,
    axes: [AxisPlan; 2],
    taps: u32,
    binding: u64,
    dispatch: u32,
}

/// `None` if the GPU pass does not cover this output: no reduction, too many
/// taps for one dispatch, or a device limit. The Lab export graph negotiates its
/// input extent. The linear route has always sampled the whole picture.
fn plan_axes(pipe: &GpuPipe, output: &Roi, [w, h]: [u32; 2], linear: bool) -> Result<Option<ExportPlan>, String> {
    if !(0.0..1.0).contains(&output.scale) || output.scale == 0.0
        || output.x != 0 || output.y != 0 || output.width <= 0 || output.height <= 0
        || output.width as u32 > w || output.height as u32 > h
    {
        return Ok(None);
    }
    let kernel = Interpolator::FRESH_CONFIG;
    let taps = ((2 * kernel.half_width()) as f32 / output.scale).ceil() as u32;
    if taps > 256 { return Ok(None); }
    let (ow, oh) = (output.width as u32, output.height as u32);
    let limits = pipe.core().device.limits();
    let binding = u64::from(limits.max_storage_buffer_binding_size).min(limits.max_buffer_size);
    let dispatch = limits.max_compute_workgroups_per_dimension;
    if w.max(ow).div_ceil(16) > dispatch
        || u64::from(ow.max(oh)) * 8 * (u64::from(taps) + 1) > binding
    {
        return Ok(None);
    }
    let input = if linear {
        Roi::new(0, 0, w as i32, h as i32, 1.0)
    } else {
        stock::export_input(output, [w, h])
    };
    let make_axis = |before, after| {
        prepare_plan(kernel, before, after, 0, output.scale).map_err(|e| e.to_string())?
            .ok_or_else(|| "missing filtered export plan".to_string())
    };
    let axes = [make_axis(input.width, output.width)?, make_axis(input.height, output.height)?];
    Ok(Some(ExportPlan { input, axes, taps, binding, dispatch }))
}

fn host_output(output: &Roi) -> Result<Vec<f32>, String> {
    let len = (output.width as usize).checked_mul(output.height as usize).and_then(|n| n.checked_mul(4))
        .ok_or("resized export extent overflow")?;
    let mut data = Vec::new();
    data.try_reserve_exact(len).map_err(|e| e.to_string())?;
    data.resize(len, 0.0);
    Ok(data)
}

fn plane_bytes(width: u32, rows: u32) -> u64 {
    (u64::from(width) * u64::from(rows)).saturating_mul(16)
}

fn assign_rows(
    windows: impl Iterator<Item = (u32, u32, u32, u32)>,
    vertical: &AxisPlan,
    [width, height, out_width, halo, max_height]: [u32; 5],
) -> Option<Vec<Band>> {
    let mut bands = Vec::new();
    let mut next = 0;
    for (y, rows, _, _) in windows {
        if rows > max_height { return None; }
        let lower = if y == 0 { 0 } else { y + halo };
        let upper = if y + rows == height { height } else { y + rows - halo };
        // The horizontal intermediate plus output must fit the space the
        // old readback used for its converted Lab band.
        let budget = plane_bytes(width, rows);
        let mut chunks = Vec::new();
        while next < vertical.meta.len() {
            let begin = next;
            let mut source = u32::MAX..0;
            while let Some(&[length, _, index]) = vertical.meta.get(next) {
                let taps = &vertical.index[index as usize..][..vertical.lengths[length as usize] as usize];
                // prepare_plan emits consecutive taps with monotonic edge replication.
                let (first, end) = (*taps.first()? as u32, *taps.last()? as u32 + 1);
                if first < lower { return None; }
                let span = source.start.min(first)..source.end.max(end);
                let needed = plane_bytes(out_width, span.end - span.start)
                    + plane_bytes(out_width, (next - begin + 1) as u32);
                if end > upper || needed > budget || next - begin == rows as usize { break; }
                source = span;
                next += 1;
            }
            if next == begin { break; }
            chunks.push((begin..next, source));
        }
        if !chunks.is_empty() { bands.push(Band { y, height: rows, chunks }); }
    }
    (next == vertical.meta.len()).then_some(bands)
}

#[test]
fn export_band_planner_covers_global_taps_at_every_seam() {
    for (height, grid, halo, max_height) in [
        (4033, BAYER_BAND_GRID, BAYER_BAND_HALO, sensor_bands(4033).next().unwrap().1),
        (5153, XTRANS_BAND_GRID, XTRANS_BAND_HALO, xtrans_sensor_bands(5153).next().unwrap().1),
    ] {
        for scale in [0.5_f32, 0.31, 0.83] {
            let width = 6033;
            let out_width = (width as f32 * scale) as u32 | 1;
            let out_height = (height as f32 * scale) as i32 | 1;
            let kernel = Interpolator::FRESH_CONFIG;
            let plan = prepare_plan(kernel, height as i32 - 2, out_height, 0, scale).unwrap().unwrap();
            let extra = ((kernel.half_width() as f32 / scale).ceil()) as u32;
            let bounds = [width, height, out_width, halo, max_height];
            let bands = assign_rows(band_rows(height, grid, halo, max_height), &plan, bounds)
                .or_else(|| assign_rows(band_rows(height, grid, halo + extra, max_height), &plan, bounds))
                .unwrap();
            assert!(bands.len() > 1);
            let mut next = 0;
            for band in bands {
                assert_eq!(band.y % grid, 0);
                assert!(band.height <= max_height);
                for (rows, src) in band.chunks {
                    assert_eq!(rows.start, next);
                    next = rows.end;
                    assert!(src.start >= if band.y == 0 { 0 } else { band.y + halo });
                    let end = band.y + band.height;
                    assert!(src.end <= if end == height { height } else { end - halo });
                    assert!(plane_bytes(out_width, src.end - src.start) + plane_bytes(out_width, rows.len() as u32)
                        <= plane_bytes(width, band.height));
                    for &[length, _, index] in &plan.meta[rows] {
                        let taps = &plan.index[index as usize..][..plan.lengths[length as usize] as usize];
                        assert!(taps.iter().all(|&tap| src.contains(&(tap as u32))));
                    }
                }
            }
            assert_eq!(next, out_height as usize);
        }
    }
}
