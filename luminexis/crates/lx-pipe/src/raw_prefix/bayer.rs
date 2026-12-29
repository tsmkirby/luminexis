use std::sync::Arc;

use lx_history::{History, Instance};
use lx_op_demosaic_rcd as demosaic;
use lx_op_highlights::opposed::OpposedCache;
use lx_op_finalscale::{self as scale, Interpolator, Sampling};

use crate::raw_input::RawSource;

use super::RawPrefix;

#[derive(Clone)]
pub struct CameraRgb {
    pub roi: demosaic::Roi,
    /// Shared so a camera-cache hit does not copy the Fit frame before exposure.
    pub pixels: Arc<Vec<f32>>,
    pub(super) processed_maximum: [f32; 4],
    /// The lens stage is already in these pixels. Caches keep it that way.
    pub(super) lens_done: bool,
}

impl CameraRgb {
    pub(super) fn replace_pixels(&mut self, pixels: Vec<f32>) {
        self.pixels = Arc::new(pixels);
    }
}

/// Camera-RGB checkpoint for origin-aligned mosaics in the export-type
/// Develop pipe. `None` requests full and `Some` supplies the Fit bounds before
/// any downstream geometry.
pub fn camera_rgb(
    source: &RawSource,
    history: &History,
    input: RawPrefix,
    fit: Option<[u32; 2]>,
    interpolation: Interpolator,
    observe_highlights: impl FnMut(&RawPrefix),
) -> Result<CameraRgb, String> {
    camera_rgb_stages(
        source,
        history,
        input,
        fit,
        interpolation,
        observe_highlights,
        |_, _| {},
    )
}

/// Also expose the demosaiced output at sensor scale before the Fit resampler.
pub fn camera_rgb_stages(
    source: &RawSource,
    history: &History,
    input: RawPrefix,
    fit: Option<[u32; 2]>,
    interpolation: Interpolator,
    observe_highlights: impl FnMut(&RawPrefix),
    observe_unscaled: impl FnOnce(&demosaic::Roi, &[f32]),
) -> Result<CameraRgb, String> {
    let output = fit_roi([input.width, input.height], fit)?;
    camera_rgb_roi(
        source,
        history,
        input,
        output,
        false,
        1,
        &mut OpposedCache::cold(),
        interpolation,
        observe_highlights,
        |roi, pixels| observe_unscaled(roi, pixels),
    )
}

pub(super) fn fit_roi(
    [width, height]: [u32; 2],
    fit: Option<[u32; 2]>,
) -> Result<demosaic::Roi, String> {
    let mut output = demosaic::Roi::new(0, 0, width.into(), height.into());
    if let Some([limit_width, limit_height]) = fit {
        // dtbridge.c evaluates the ratios and floors in double.
        let scale = (f64::from(limit_width) / f64::from(width))
            .min(f64::from(limit_height) / f64::from(height))
            .min(1.0);
        // An extreme aspect ratio must still leave one pixel on the short side.
        output.width = ((scale * f64::from(width)).floor() as i64).max(1);
        output.height = ((scale * f64::from(height)).floor() as i64).max(1);
        output.scale = scale as f32;
    }
    if output.width == 0 || output.height == 0 {
        return Err("Fit bounds leave no pixels".into());
    }
    Ok(output)
}

pub(super) fn camera_rgb_roi(
    source: &RawSource,
    history: &History,
    mut input: RawPrefix,
    roi_out: demosaic::Roi,
    detail_window: bool,
    reference_workers: usize,
    opposed: &mut OpposedCache,
    interpolation: Interpolator,
    mut observe_highlights: impl FnMut(&RawPrefix),
    observe_unscaled: impl FnOnce(&demosaic::Roi, &Arc<Vec<f32>>),
) -> Result<CameraRgb, String> {
    if input.channels == 4 && input.filters == 0 {
        if source.metadata.ldr && !source.metadata.raw_prepare {
            if roi_out.scale == 1.0 && roi_out.x == 0 && roi_out.y == 0
                && roi_out.width == i64::from(input.width) && roi_out.height == i64::from(input.height)
            {
                return Ok(CameraRgb {
                    roi: roi_out, pixels: input.pixels, processed_maximum: input.processed_maximum, lens_done: false,
                });
            }
            let ri = lx_op_finalscale::Roi::new(0, 0, input.width as i32, input.height as i32, 1.0);
            let ro = lx_op_finalscale::Roi::new(
                roi_out.x as i32, roi_out.y as i32, roi_out.width as i32, roi_out.height as i32, roi_out.scale,
            );
            let mut pixels = vec![0.0; roi_out.samples() * 4];
            lx_op_finalscale::process(Interpolator::Lanczos3, lx_op_finalscale::Sampling::Plain,
                &mut pixels, &ro, &input.pixels, &ri).map_err(|error| format!("raster Fit: {error:?}"))?;
            return Ok(CameraRgb { roi: roi_out, pixels: Arc::new(pixels), processed_maximum: input.processed_maximum, lens_done: false });
        }
        return linear_camera_rgb(source, history, input, roi_out, reference_workers, interpolation, observe_highlights);
    }
    if input.channels != 1 || input.filters == 0 {
        return Err("camera RGB checkpoint requires a Bayer or X-Trans mosaic".into());
    }
    let mut ca = None;
    let mut hot = false;
    for instance in history
        .order()
        .entries()
        .iter()
        .skip_while(|instance| instance.operation != "highlights")
        .skip(1)
        .take_while(|instance| instance.operation != "demosaic")
    {
        let stage = history.effective(instance).map_err(|error| error.to_string())?;
        if stage.enabled {
            if instance.operation == "hotpixels" && instance.priority == 0 { hot = true; continue; }
            if instance.operation == "cacorrect" && instance.priority == 0 {
                if let Some(phase) = super::cacorrect::phase(source, input.filters) {
                    if stage.params.as_slice() != [0,0,0,0,2,0,0,0] {
                        return Err("unsupported non-default Bayer CA parameters".into());
                    }
                    super::require_unblended(&stage, instance)?;
                    ca = Some(phase);
                }
                continue;
            }
            return Err(format!(
                "unsupported pre-demosaic stage {}",
                instance.operation
            ));
        }
    }
    let state = history
        .effective(&Instance::base("demosaic"))
        .map_err(|error| error.to_string())?;
    let params =
        demosaic::Params::from_bytes(&state.params).ok_or("invalid demosaic v6 parameter size")?;
    if let Some(ai) = &history.ai_camera {
        return ai_camera(ai, roi_out, interpolation);
    }
    let requested = fit_sensor_roi(roi_out, [input.width,input.height],
        roi_out.scale < 1. && input.filters != 9 && history.effective(&Instance::base("ashift")).is_ok_and(|m| m.enabled));
    let mut roi_in = requested;
    // Match the tile phase of the complete crop and clamp the last tile to
    // its border.
    let mut base = [0i64; 2];
    let mut limit = [input.width, input.height];
    if detail_window && requested.scale == 1.
        && let Some(sensor) = super::lens::cropped_mosaic(source, history, limit)?
    {
        base = [sensor.x.into(), sensor.y.into()];
        limit = [(sensor.x + sensor.width) as u32, (sensor.y + sensor.height) as u32];
    }
    // The CPU Markesteijn tile step differs from the GPU band grid. Preserve
    // the full-frame tile phase and scalar tail on both axes. The CFA is phased
    // to this origin below, so any whole tile step will do. The caller's halo
    // hides the mirrored border that starts here.
    if detail_window && input.filters == 9 && requested.scale == 1.0 && requested == roi_out {
        let step = match params.demosaicing_method {
            demosaic::method::MARKESTEIJN => Some((98, 12)),
            demosaic::method::MARKESTEIJN_3 => Some((88, 17)),
            _ => None,
        };
        if let Some((stride, border)) = step {
            let align = |start: i64, size: i64, bound: u32, origin: i64| {
                let start = start - origin;
                let first = start.div_euclid(stride) * stride;
                let last = ((start + size + stride - 1) / stride * stride + border).min(i64::from(bound) - origin);
                (origin + first, last - first)
            };
            (roi_in.x, roi_in.width) = align(requested.x, requested.width, limit[0], base[0]);
            (roi_in.y, roi_in.height) = align(requested.y, requested.height, limit[1], base[1]);
        }
    }
    // A CPU Mixer window starts on the sharpening grid. Expand only the
    // cold demosaic to RCD's tile phase, then trim with the X-Trans path.
    if detail_window && input.filters != 9 && requested.scale == 1.0 && requested == roi_out
        && params.demosaicing_method == demosaic::method::RCD
    {
        let dx = (requested.x - base[0]).rem_euclid(92);
        let dy = (requested.y - base[1]).rem_euclid(92);
        roi_in.x -= dx;
        roi_in.y -= dy;
        roi_in.width += dx;
        roi_in.height += dy;
        // A look can publish a bare region without a sharpening halo. Include
        // the complete 112-wide RCD tiles covering the requested interior.
        if history.look.is_some() || ca.is_some() || hot {
            let cover = super::rcd_cover;
            let axis = |x: i64, n: i64, i: usize| {
                let (first, n) = cover(x - base[i], n, (i64::from(limit[i]) - base[i]) as u32);
                (base[i] + first, n)
            };
            (roi_in.x,roi_in.width)=axis(requested.x,requested.width,0);
            (roi_in.y,roi_in.height)=axis(requested.y,requested.height,1);
        }
    }
    let size_in = [roi_in.width as u32, roi_in.height as u32];
    let timing = (ca.is_some() && std::env::var_os("LX_PIPE_STAGE_MS").is_some())
        .then(std::time::Instant::now);
    if let Some(phase) = ca {
        super::cacorrect::apply(source, history, &mut input, phase, &roi_in, reference_workers, opposed, observe_highlights)?;
    } else if input.recover_mosaic_highlights(source, history, &roi_in, reference_workers, opposed)? {
        observe_highlights(&input);
    } else if size_in != [input.width, input.height] || roi_in.x != 0 || roi_in.y != 0 {
        return Err("cropped demosaic ROI requires the mosaic highlights stage".into());
    }
    if hot {
        super::repair_hot_pixels(history,&mut input.pixels,input.width,input.xtrans,[roi_in.x as usize,roi_in.y as usize])?;
    }
    let recovered = timing.map(|t| t.elapsed());
    // pixelpipe_hb.c phases each RAW piece's CFA at its negotiated input origin.
    // Highlights uses the full mosaic's phase before supplying this ROI.
    let (left, top) = (roi_in.x as usize, roi_in.y as usize);
    let filters = lx_op_rawprepare::shifted_filters(input.filters, left, top);
    let four_color = source.metadata.four_bayer;
    let mut commit = demosaic::CommitCtx::bayer(filters);
    commit.is_4bayer = four_color;
    let (mut data, enabled) = demosaic::commit_params(&params, &commit);
    if !enabled || !state.enabled {
        return Err("camera RGB checkpoint requires an enabled demosaic stage".into());
    }
    let mut context = demosaic::Ctx::full(filters);
    context.full_pipe = false;
    context.processed_maximum = input.processed_maximum;
    context.exif_iso = source.metadata.iso as i32;
    if four_color && data.demosaicing_method == demosaic::method::VNG4 {
        data.cam_to_rgb = source.metadata.standard_camera_matrix
            .and_then(lx_camdata::four_color_camera_to_rgb)
            .ok_or("missing four-color Bayer camera calibration")?;
        demosaic::cygm_to_rgb(&mut input.processed_maximum, &data.cam_to_rgb);
    }
    // RCD leaves lane 4 unwritten on the outer three-pixel ring. Initialize it
    // before direct processing and Fit resampling. In this camera-matrix path,
    // exposure and toneequal keep that lane separate and colorin discards it.
    let mut pixels = vec![0.0; roi_in.samples() * 4];
    // The export-type Develop pipe demosaics at sensor scale and resamples
    // the resulting camera RGB, including for X-Trans Fit frames.
    if input.filters == 9 {
        use lx_op_demosaic_xtrans::{self as xtrans, DemosaicMode};
        if input.width < 24 || input.height < 24
            || data.color_smoothing != demosaic::smooth::OFF || data.cs_enabled
        {
            return Err("unsupported X-Trans ROI or demosaic postprocessing".into());
        }
        let mode = match data.demosaicing_method {
            demosaic::method::VNG => DemosaicMode::Vng,
            demosaic::method::MARKESTEIJN => DemosaicMode::Markesteijn1Pass,
            demosaic::method::MARKESTEIJN_3 => DemosaicMode::Markesteijn3Pass,
            demosaic::method::PASSTHROUGH_MONOCHROME => DemosaicMode::Monochrome,
            demosaic::method::PASSTHROUGH_COLOR => DemosaicMode::PhotositeColor,
            method => return Err(format!("unsupported X-Trans demosaic method {method}")),
        };
        let mut cfa = input.xtrans.ok_or("missing X-Trans CFA for demosaic")?;
        let phased = lx_op_rawprepare::shifted_xtrans(cfa.as_flattened().try_into().unwrap(), left, top);
        cfa.as_flattened_mut().copy_from_slice(&phased);
        xtrans::demosaic(&mut pixels, &input.pixels, input.width as usize, input.height as usize, &cfa, mode);
    } else {
        demosaic::process(
            &data,
            &context,
            &demosaic::ImgFacts { is_4bayer: four_color, ..Default::default() },
            &roi_in,
            &input.pixels,
            &roi_in,
            &mut pixels,
        )
        .map_err(|error| error.to_string())?;
    }
    if requested != roi_in {
        let width = requested.width as usize * 4;
        let x = (requested.x - roi_in.x) as usize;
        let y = (requested.y - roi_in.y) as usize;
        for row in 0..requested.height as usize {
            let start = 4 * ((row + y) * roi_in.width as usize + x);
            pixels.copy_within(start..start + width, row * width);
        }
        pixels.truncate(requested.samples() * 4);
        roi_in = requested;
    }
    let pixels = Arc::new(pixels);
    observe_unscaled(&roi_in, &pixels);
    let demosaiced = timing.map(|t| t.elapsed());
    let result = resize_camera_rgb(pixels, roi_in, roi_out, interpolation, input.processed_maximum);
    if let (Some(start), Some(prefix), Some(rgb)) = (timing, recovered, demosaiced) {
        eprintln!("CA camera {}x{} highlights+CA+crop {:?} demosaic {:?} resize {:?}",
            roi_in.width, roi_in.height, prefix, rgb - prefix, start.elapsed() - rgb);
    }
    result
}

pub(crate) fn ai_planes(
    ai: &lx_history::AiCamera,
    output: demosaic::Roi,
    interpolation: Interpolator,
) -> Result<[Arc<Vec<f32>>; 2], String> {
    let roi = demosaic::modify_roi_in(&output);
    let pair = &ai.pair;
    let [w, h] = pair.size;
    if roi.x < 0
        || roi.y < 0
        || roi.width <= 0
        || roi.height <= 0
        || roi.x + roi.width > i64::from(w)
        || roi.y + roi.height > i64::from(h)
        || pair.plain.len() != w as usize * h as usize * 3
        || pair.network.len() != w as usize * h as usize * 3
    {
        return Err("Invalid AI camera region".into());
    }
    // Both the RGB resize and GreyCard's blend are linear. Keep the two
    // reduced halves across amount edits, never a second sensor-size pair.
    if output.scale < 1. {
        let key = [
            output.x as u32,
            output.y as u32,
            output.width as u32,
            output.height as u32,
            output.scale.to_bits(),
            interpolation as u32,
        ];
        let mut fit = pair.fit.lock().unwrap_or_else(|e| e.into_inner());
        if fit.as_ref().is_none_or(|f| f.key != key) {
            *fit = None;
            let started = std::time::Instant::now();
            let reduce = |model: bool| -> Result<Arc<Vec<f32>>, String> {
                let mut region = vec![0.; roi.samples() * 4];
                let stride = roi.width as usize * 4;
                lx_par::par_bands_mut(&mut region, stride, 1, |first, band| {
                    for (row, line) in band.chunks_exact_mut(stride).enumerate() {
                        let start = (roi.y as usize + first + row) * w as usize + roi.x as usize;
                        let src = if model { &pair.network } else { pair.plain.as_ref() };
                        for (out, rgb) in line.chunks_exact_mut(4).zip(src[3 * start..].chunks_exact(3)) {
                            out[..3].copy_from_slice(rgb);
                        }
                    }
                });
                Ok(
                    resize_camera_rgb(Arc::new(region), roi, output, interpolation, pair.maximum)?
                        .pixels,
                )
            };
            *fit = Some(lx_history::DenoiseFit {
                key,
                plain: reduce(false)?,
                network: reduce(true)?,
            });
            if std::env::var_os("LX_NOISE_PROFILE").is_some() { eprintln!("AI reduction {:?}", started.elapsed()); }
        }
        let f = fit.as_ref().unwrap();
        return Ok([f.plain.clone(), f.network.clone()]);
    }
    if output.scale != 1. || roi.samples() != output.samples() {
        return Err("Unsupported AI input scale".into());
    }
    let stride = roi.width as usize * 4;
    Ok([pair.plain.as_slice(), pair.network.as_slice()].map(|src| {
        let mut plane = vec![0.; roi.samples()*4];
        lx_par::par_bands_mut(&mut plane, stride, 1, |first, band| {
            for (row, line) in band.chunks_exact_mut(stride).enumerate() {
                let start = ((roi.y as usize + first + row) * w as usize + roi.x as usize)*3;
                for (out,rgb) in line.chunks_exact_mut(4).zip(src[start..].chunks_exact(3)) {
                    out[..3].copy_from_slice(rgb);
                }
            }
        });
        Arc::new(plane)
    }))
}

pub(crate) fn ai_camera(
    ai: &lx_history::AiCamera,
    output: demosaic::Roi,
    interpolation: Interpolator,
) -> Result<CameraRgb, String> {
    let roi = demosaic::modify_roi_in(&output);
    let pair = &ai.pair;
    let [w, h] = pair.size;
    if roi.x < 0
        || roi.y < 0
        || roi.width <= 0
        || roi.height <= 0
        || roi.x + roi.width > i64::from(w)
        || roi.y + roi.height > i64::from(h)
        || pair.plain.len() != w as usize * h as usize * 3
        || pair.network.len() != w as usize * h as usize * 3
    {
        return Err("Invalid AI camera region".into());
    }
    if output.scale < 1. && output.samples() <= 6_000_000 {
        let [plain, network] = ai_planes(ai, output, interpolation)?;
        let pixels = blend_pair::<4>(
            pair,
            &plain,
            &network,
            output.width as usize,
            0,
            0,
            output.width as usize,
            output.height as usize,
            ai.amounts,
        );
        return Ok(CameraRgb {
            pixels,
            roi: output,
            processed_maximum: pair.maximum,
            lens_done: false,
        });
    }
    let pixels = blend_pair::<3>(
        pair,
        &pair.plain,
        &pair.network,
        w as usize,
        roi.x as usize,
        roi.y as usize,
        roi.width as usize,
        roi.height as usize,
        ai.amounts,
    );
    resize_camera_rgb(pixels, roi, output, interpolation, pair.maximum)
}

fn blend_pair<const C: usize>(
    pair: &lx_history::DenoisePair,
    plain: &[f32],
    model: &[f32],
    w: usize,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    amounts: [u16; 2],
) -> Arc<Vec<f32>> {
    let [s, c] = amounts.map(|v| f32::from(v.min(10000)) / 10000.);
    let reuse = &pair.blends[usize::from(C==3)];
    let mut pixels = reuse.lock().unwrap_or_else(|e| e.into_inner()).take()
        .and_then(Arc::into_inner).unwrap_or_default();
    pixels.resize(width * height * 4, 0.);
    let stride = width * 4;
    lx_par::par_bands_mut(&mut pixels, stride, 1, |first, band| {
        for (row, line) in band.chunks_exact_mut(stride).enumerate() {
            let offset = (y + first + row) * w + x;
            #[cfg(target_arch="x86_64")]
            let done = if lx_vmath::available() {
                // SAFETY: available checks AVX2 and FMA.
                unsafe { blend_lanes::<C>(&plain[C*offset..], &model[C*offset..], line, s, c) }
            } else { 0 };
            #[cfg(not(target_arch="x86_64"))]
            let done = 0;
            for (i, out) in line.chunks_exact_mut(4).enumerate().skip(done) {
                let p = &plain[C * (offset + i)..][..C];
                let m = &model[C * (offset + i)..][..3];
                let d = [m[0] - p[0], m[1] - p[1], m[2] - p[2]];
                let y = (s - c) * (0.2627 * d[0] + 0.6780 * d[1] + 0.0593 * d[2]);
                for j in 0..3 {
                    out[j] = if s == c && s == 1. {
                        m[j]
                    } else {
                        p[j] + (c * d[j] + y)
                    };
                }
                out[3] = if C==4 {p[3]} else {0.};
            }
        }
    });
    Arc::new(pixels)
}

#[cfg(target_arch="x86_64")]
#[target_feature(enable="avx2,fma")]
fn blend_lanes<const C: usize>(plain: &[f32], model: &[f32], dst: &mut [f32], s:f32,c:f32) -> usize {
    use lx_vmath::lanes::{F,each3,f,load,store};
    #[inline(always)]
    fn unpack<const N: usize>(src:&[f32]) -> [F;4] {
        if N==4 { return load(src[..32].try_into().unwrap()); }
        let a = &src[..24];
        let [r,g,b] = each3!(j => F(unsafe { std::arch::x86_64::_mm256_setr_ps(
            a[j],a[j+3],a[j+6],a[j+9],a[j+12],a[j+15],a[j+18],a[j+21]) }));
        [r,g,b,f(0.)]
    }
    let (groups,_) = dst.as_chunks_mut::<32>();
    for (i,out) in groups.iter_mut().enumerate() {
        let p = unpack::<C>(&plain[i*8*C..]);
        let m = unpack::<C>(&model[i*8*C..]);
        let d = each3!(j => m[j]-p[j]);
        let y = (s-c)*(0.2627*d[0]+0.6780*d[1]+0.0593*d[2]);
        let [r,g,b] = each3!(j => if s==1. && c==1. {m[j]} else { p[j]+(c*d[j]+y) });
        store([r,g,b,p[3]],out);
    }
    groups.len()*8
}

/// A full scaled footprint needs the last demosaic tile even when the
/// scaled width rounds down. Keep that boundary stable across angle drags.
pub(crate) fn fit_sensor_roi(out:demosaic::Roi, full:[u32;2], warped:bool) -> demosaic::Roi {
    if warped && out.scale < 1. && out.x == 0 && out.y == 0
        && [out.width,out.height] == full.map(|n|(n as f32*out.scale) as i64) {
        demosaic::Roi::new(0,0,full[0].into(),full[1].into())
    } else {
        demosaic::modify_roi_in(&out)
    }
}

pub(super) fn resize_camera_rgb(
    mut pixels: Arc<Vec<f32>>,
    roi_in: demosaic::Roi,
    roi_out: demosaic::Roi,
    interpolation: Interpolator,
    processed_maximum: [f32; 4],
) -> Result<CameraRgb, String> {
    if roi_in != roi_out {
        let mut resized = vec![0.0; roi_out.samples() * 4];
        let input_roi = scale::Roi::new(
            roi_in.x as i32,
            roi_in.y as i32,
            roi_in.width as i32,
            roi_in.height as i32,
            1.0,
        );
        let output_roi = scale::Roi::new(
            roi_out.x as i32,
            roi_out.y as i32,
            roi_out.width as i32,
            roi_out.height as i32,
            roi_out.scale,
        );
        scale::process(
            interpolation,
            Sampling::Export,
            &mut resized,
            &output_roi,
            &pixels,
            &input_roi,
        )
        .map_err(|error| error.to_string())?;
        pixels = Arc::new(resized);
    }
    Ok(CameraRgb {
        roi: roi_out,
        pixels,
        processed_maximum,
        lens_done: false,
    })
}

fn linear_camera_rgb(
    source: &RawSource,
    history: &History,
    mut input: RawPrefix,
    output: demosaic::Roi,
    reference_workers: usize,
    interpolation: Interpolator,
    mut observe: impl FnMut(&RawPrefix),
) -> Result<CameraRgb, String> {
    use lx_op_highlights as highlights;
    let sensor = demosaic::Roi::new(
        0, 0,
        (output.width as f32 / output.scale) as i64,
        (output.height as f32 / output.scale) as i64,
    );
    if output.x != 0 || output.y != 0 || sensor.width <= 0 || sensor.height <= 0
        || sensor.width > i64::from(input.width) || sensor.height > i64::from(input.height)
    {
        return Err("linear RAW requires an origin-aligned camera RGB ROI inside the sensor".into());
    }
    for instance in history.order().entries().iter()
        .skip_while(|id| id.operation != "highlights")
        .skip(1)
        .take_while(|id| id.operation != "demosaic")
        // A copied edit may carry these. Without a mosaic they switch themselves off.
        .filter(|id| !matches!(id.operation.as_str(), "cacorrect" | "hotpixels"))
    {
        if history.effective(instance).map_err(|error| error.to_string())?.enabled {
            return Err(format!("unsupported linear RAW prefix stage {}", instance.operation));
        }
    }
    if history.effective(&Instance::base("demosaic")).map_err(|error| error.to_string())?.enabled {
        return Err("linear RAW camera RGB requires disabled demosaic".into());
    }
    if sensor.width != i64::from(input.width) || sensor.height != i64::from(input.height) {
        let stride = input.width as usize * 4;
        let width = sensor.width as usize * 4;
        // Fit and Finalscale can request smaller input when the target's
        // shorter edge rounds down. Opposed uses that exact rectangle.
        input.pixels = Arc::new(input.pixels.chunks_exact(stride).take(sensor.height as usize)
            .flat_map(|row| row[..width].iter().copied()).collect());
        input.width = sensor.width as u32;
        input.height = sensor.height as u32;
    }
    let state = history.effective(&Instance::base("highlights")).map_err(|error| error.to_string())?;
    if state.enabled {
        let params = highlights::Params::from_bytes(&state.params)
            .ok_or("invalid highlights v4 parameter size")?;
        let (data, _) = highlights::commit_params(&params, &highlights::CommitCtx {
            rawprepare_supported: source.metadata.raw_prepare,
            is_4bayer: false,
            linear: true,
            full_pipe: false,
            clipped_mask_display: false,
        });
        if output.scale != 1.0 && data.mode() != highlights::mode::OPPOSED {
            return Err("scaled linear RAW requires opposed highlights".into());
        }
        let mut ctx = highlights::Ctx::mosaic(0);
        ctx.full_pipe = false;
        ctx.processed_maximum = input.processed_maximum;
        ctx.temperature_enabled = input.temperature.is_some();
        if let Some(temperature) = input.temperature {
            ctx.temperature_coeffs = temperature.coeffs;
            ctx.late_correction = temperature.preset == lx_op_temperature::TEMP_PRESET_D65_LATE;
            if ctx.late_correction {
                (ctx.d65, ctx.as_shot) = super::late_white_balance(source)?;
            }
        }
        let roi = highlights::Roi::new(0, 0, sensor.width, sensor.height);
        let mut pixels = vec![0.0; input.pixels.len()];
        if data.mode() == highlights::mode::OPPOSED {
            highlights::opposed::process_linear_opposed_reference(
                &ctx, &roi, &input.pixels, &mut pixels,
                data.clip() * highlights::CLIP_MAGICS[highlights::mode::OPPOSED as usize],
                reference_workers, super::highlight_cube_root,
            )
        } else {
            highlights::process(
                &data, &ctx, &mut highlights::opposed::OpposedCache::cold(),
                &roi, &input.pixels, &roi, &mut pixels,
            ).map(|_| ())
        }.map_err(|error| error.to_string())?;
        input.pixels = Arc::new(pixels);
        observe(&input);
    } else if output.scale != 1.0 {
        return Err("scaled linear RAW requires opposed highlights".into());
    }
    resize_camera_rgb(
        input.pixels,
        sensor,
        output,
        interpolation,
        input.processed_maximum,
    )
}

#[test]
fn ai_fit_pair_matches_full_blend_before_reduction() {
    let [w, h] = [517usize, 347];
    let plane = |n: usize| {
        (0..n)
            .map(|i| ((i * 179) % 1531) as f32 / 1024. - 0.1)
            .collect::<Vec<_>>()
    };
    let pair = Arc::new(lx_history::DenoisePair {
        key: [0; 32],
        size: [w as u32, h as u32],
        plain: Arc::new(plane(w * h * 4).chunks_exact(4).flat_map(|p| p[..3].iter().copied()).collect()),
        network: plane(w * h * 3),
        maximum: [1.; 4],
        fit: Default::default(),
        blends: Default::default(),
    });
    let output = fit_roi([w as u32, h as u32], Some([241, 157])).unwrap();
    let roi = demosaic::modify_roi_in(&output);
    for amounts in [
        [0, 0],
        [10000, 10000],
        [6750, 10000],
        [10000, 0],
        [0, 10000],
    ] {
        let ai = lx_history::AiCamera {
            pair: pair.clone(),
            amounts,
        };
        let it = Interpolator::FRESH_CONFIG;
        let fit = ai_camera(&ai, output, it).unwrap();
        let full = blend_pair::<3>(
            &pair,
            &pair.plain,
            &pair.network,
            w,
            0,
            0,
            roi.width as usize,
            roi.height as usize,
            amounts,
        );
        let expected = resize_camera_rgb(full, roi, output, it, pair.maximum).unwrap();
        let err = fit
            .pixels
            .iter()
            .zip(expected.pixels.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        eprintln!("AI Fit {amounts:?} max {err:e}");
        assert!(err <= 1e-5);
    }
}

#[cfg(target_arch="x86_64")]
#[test]
fn ai_blend_lanes_match_scalar() {
    if !lx_vmath::available() { return; }
    fn check<const C:usize>() {
        let mut p = [0f32;32];
        let mut m = [0f32;32];
        for i in 0..32 {
            p[i] = i as f32 / 17. - 0.4;
            m[i] = (31-i) as f32 / 21.;
        }
        p[0] = -0.;
        m[0] = -0.;
        m[C+2] = f32::NAN;
        for (s,c) in [(0.,1.),(1.,1.),(0.67,0.44),(1.,0.)] {
            let mut out = [0.;32];
            assert_eq!(unsafe { blend_lanes::<C>(&p,&m,&mut out,s,c) },8);
            for i in 0..8 {
                let k = i*C;
                let d = [m[k]-p[k],m[k+1]-p[k+1],m[k+2]-p[k+2]];
                let y = (s-c)*(0.2627*d[0]+0.6780*d[1]+0.0593*d[2]);
                for j in 0..3 {
                    let expected = if s==1. && c==1. {m[k+j]} else {p[k+j]+(c*d[j]+y)};
                    let got = out[4*i+j];
                    assert!(expected.to_bits()==got.to_bits() || (expected.is_nan() && got.is_nan()));
                }
                assert_eq!(out[4*i+3],if C==4 {p[k+3]} else {0.});
            }
        }
    }
    check::<3>();
    check::<4>();
}
