//! The common camera-matrix chain has no spatial dependencies. Keep all
//! resumable checkpoints, but consume each strip before leaving the cache.
use super::*;
use lx_op_channelmixerrgb as mixer;

const LANES: usize = 1024 * 4;

pub(super) fn render_default(
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    camera: &CameraRgb,
    cache: &mut super::super::StockCache,
    spare: &mut Vec<Vec<f32>>,
) -> Result<Option<Arc<ImageF32>>, String> {
    let mut enabled = Vec::new();
    for id in history.order().entries().iter().skip_while(|id| id.operation != "colorin") {
        let state = history.effective(id).map_err(|e| e.to_string())?;
        if !state.enabled || id.operation == "finalscale" { continue; }
        enabled.push((id, state));
        if id.operation == "colorout" { break; }
    }
    let [(input, profile), (mix, _), (tone, params), (out, _)] = enabled.as_slice() else {
        return Ok(None);
    };
    if input.operation != "colorin" || mix.operation != "channelmixerrgb"
        || tone.operation != "sigmoid" || out.operation != "colorout"
        || word(&profile.params, 528) != lx_op_colorin::ProfileKind::LinRec2020 as u32
    {
        return Ok(None);
    }
    let started = Instant::now();
    let (colorin, correction) = super::super::color::commit_colorin(source, history)?;
    if !colorin.matrix_valid { return Ok(None); }
    let (settings, context, profiles) =
        super::super::color::commit_channel_context(source, history, mix)?;
    let piece = mixer::commit_params(&settings, &context);
    let sigmoid = sigmoid::commit_params(&sigmoid_params(&params.params)?);
    let colorout = colorout::commit(colorout::ProfileType::LinRec2020, colorout::Intent::RelativeColorimetric)
        .map_err(|e| e.to_string())?;
    let len = camera.pixels.len();
    let mut allocate = || super::super::overwrite_buffer(spare, len);
    // A detail or one-shot full render never resumes an intermediate stage.
    // Keep its three checkpoint planes in worker scratch only.
    let transient = cache.window.is_some();
    let mut checkpoint = || if transient { Vec::new() } else { allocate() };
    let (mut lab, mut mixed, mut mapped) = (checkpoint(), checkpoint(), checkpoint());
    let mut output = allocate();
    if std::env::var_os("LX_PIPE_MEMORY").is_some() {
        eprintln!("lx-memory stock camera={} checkpoints={} output={} transient={transient}",
            camera.pixels.len() * 4, (lab.len() + mixed.len() + mapped.len()) * 4, output.len() * 4);
    }
    // 16 KiB per plane. Each operation receives a complete strip small
    // enough to stay on its current worker in the ported kernels.
    let mut inputs = lab.chunks_mut(LANES).zip(mixed.chunks_mut(LANES)).zip(mapped.chunks_mut(LANES));
    let mut strips: Vec<_> = camera.pixels.chunks(LANES).zip(output.chunks_mut(LANES))
        .map(|(src, dst)| (src, dst, inputs.next())).collect();
    let error = std::sync::OnceLock::new();
    let cancelled = crate::cancel::strip_cancelled();
    lx_par::par_bands_mut(&mut strips, 1, 1, |_, batch| {
        let mut scratch = [0.0; LANES];
        let mut local = if transient { vec![0.0; 3 * LANES] } else { Vec::new() };
        for (src, dst, saved) in batch {
            let (lab, rgb, tone) = if let Some(((lab, rgb), tone)) = saved {
                (&mut **lab, &mut **rgb, &mut **tone)
            } else {
                let (lab, rest) = local.split_at_mut(src.len());
                let (rgb, tone) = rest.split_at_mut(src.len());
                (lab, rgb, &mut tone[..src.len()])
            };
            if cancelled() || error.get().is_some() { return; }
            let temp = &mut scratch[..src.len()];
            if !colorin.process(src, lab, correction) {
                let _ = error.set(String::from("colorin failed to process camera matrix"));
                return;
            }
            lab_to_working_into(lab, temp);
            if let Err(e) = mixer::process(&piece, &context, &profiles, temp, rgb) {
                let _ = error.set(e.to_string());
                return;
            }
            sigmoid::process(&sigmoid, rgb, src.len() / 4, tone);
            lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, tone, temp);
            if let Err(e) = colorout::process(&colorout, temp, dst, 4, src.len() / 4) {
                let _ = error.set(e.to_string());
                return;
            }
        }
    });
    crate::cancel::check()?;
    if let Some(error) = error.into_inner() { return Err(error); }
    let roi = camera.roi;
    let (w, h) = (roi.width as u32, roi.height as u32);
    let image = Arc::new(ImageF32::new(w, h, 4, output).map_err(|e| e.to_string())?);
    if transient { return Ok(Some(image)); }
    let mix_key = super::super::cache::stage_hash(history, fit, mix)?;
    let tone_key = super::super::cache::stage_hash(history, fit, tone)?;
    cache.store_colorin_shared(history, fit, Arc::new(lab), w, h, true, roi)?;
    cache.store_stage_shared(mix_key, Arc::new(mixed), w, h, false, roi);
    cache.store_stage_shared(tone_key, Arc::new(mapped), w, h, false, roi);
    cache.store_stock_shared(history, fit, Arc::clone(&image))?;
    if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
        eprintln!("lx-pipe stage colorin-through-colorout {w}x{h} {:.2} ms",
            started.elapsed().as_secs_f64() * 1e3);
    }
    Ok(Some(image))
}

/// Contrast and saturation edits keep the mixer result. Only fuse the
/// remaining point operations in their actual history order.
pub(super) fn render_balance(
    history: &History,
    fit: Option<[u32; 2]>,
    last: &Instance,
    frame: &super::super::cache::StageFrame,
    cache: &mut super::super::StockCache,
    spare: &mut Vec<Vec<f32>>,
) -> Result<Option<Arc<ImageF32>>, String> {
    use lx_op_colorbalancergb as balance;
    if last.operation != "channelmixerrgb" || frame.in_lab { return Ok(None); }
    let mut enabled = Vec::new();
    for id in history.order().entries().iter().skip_while(|id| *id != last).skip(1) {
        let state = history.effective(id).map_err(|e| e.to_string())?;
        if !state.enabled || id.operation == "finalscale" { continue; }
        enabled.push((id, state));
        if id.operation == "colorout" { break; }
    }
    let [(grade, controls), (tone, params), (out, _)] = enabled.as_slice() else {
        return Ok(None);
    };
    if grade.operation != "colorbalancergb" || tone.operation != "sigmoid"
        || out.operation != "colorout" { return Ok(None); }
    let started = Instant::now();
    let profile = balance::WorkProfile::linear_rec2020();
    let committed = balance::commit_params(&edit_params::color_balance(&controls.params)?, &profile);
    let process = balance::strip_processor(&committed, &profile);
    let sigmoid = sigmoid::commit_params(&sigmoid_params(&params.params)?);
    let colorout = colorout::commit(colorout::ProfileType::LinRec2020, colorout::Intent::RelativeColorimetric)
        .map_err(|e| e.to_string())?;
    let mut allocate = || super::super::overwrite_buffer(spare, frame.pixels.len());
    let (mut graded, mut mapped, mut output) = (allocate(), allocate(), allocate());
    let mut strips: Vec<_> = frame.pixels.chunks(LANES).zip(graded.chunks_mut(LANES))
        .zip(mapped.chunks_mut(LANES)).zip(output.chunks_mut(LANES)).collect();
    let error = std::sync::OnceLock::new();
    let cancelled = crate::cancel::strip_cancelled();
    lx_par::par_bands_mut(&mut strips, 1, 1, |_, batch| {
        let mut scratch = [0.0; LANES];
        for (((src, rgb), tone), dst) in batch {
            if cancelled() || error.get().is_some() { return; }
            let temp = &mut scratch[..src.len()];
            process(src, rgb);
            sigmoid::process(&sigmoid, rgb, src.len() / 4, tone);
            lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, tone, temp);
            if let Err(e) = colorout::process(&colorout, temp, dst, 4, src.len() / 4) {
                let _ = error.set(e.to_string());
                return;
            }
        }
    });
    crate::cancel::check()?;
    if let Some(error) = error.into_inner() { return Err(error); }
    let (w, h, roi) = (frame.w, frame.h, frame.roi);
    let image = Arc::new(ImageF32::new(w, h, 4, output).map_err(|e| e.to_string())?);
    let grade_key = super::super::cache::stage_hash(history, fit, grade)?;
    let tone_key = super::super::cache::stage_hash(history, fit, tone)?;
    cache.store_stage_shared(grade_key, Arc::new(graded), w, h, false, roi);
    cache.store_stage_shared(tone_key, Arc::new(mapped), w, h, false, roi);
    cache.store_stock_shared(history, fit, Arc::clone(&image))?;
    if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
        eprintln!("lx-pipe stage colorbalancergb-through-colorout {w}x{h} {:.2} ms",
            started.elapsed().as_secs_f64() * 1e3);
    }
    Ok(Some(image))
}
