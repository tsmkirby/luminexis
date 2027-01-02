//! The common camera-matrix chain has no spatial dependencies. Keep all
//! resumable checkpoints, but consume each strip before leaving the cache.
use super::*;
pub(super) mod fringe;
use lx_op_channelmixerrgb as mixer;

const LANES: usize = 1024 * 4;

// A strip walk overlaps different stages on different workers. Report
// summed worker time separately from the wall clock around the whole walk.
#[derive(Default)]
struct StripTimes([std::sync::atomic::AtomicU64; 8]);

impl StripTimes {
    fn enabled() -> Option<Self> {
        std::env::var_os("LX_FIT_TIMELINE").map(|_| Self::default())
    }

    fn report(&self) {
        let ms = self.0.each_ref().map(|t| t.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e6);
        eprintln!("fit-strip worker_ms exposure/colorin/lab-rgb/mixer/balance/sigmoid/rgb-lab/colorout {ms:.2?}");
    }
}

#[inline]
fn mark(start: &mut Option<Instant>, totals: &Option<StripTimes>, index: usize) {
    if let (Some(t), Some(totals)) = (start, totals) {
        let now = Instant::now();
        totals.0[index].fetch_add((now - *t).as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        *t = now;
    }
}

/// The exposure stage when it is the only work between demosaic and input colour.
pub(super) fn single_exposure(source: &RawSource, history: &History, export: bool, lens_done: bool)
    -> Result<Option<lx_op_exposure::Data>, String>
{
    leading_exposure(source, history, export, false, lens_done)
}

pub(super) fn leading_exposure(source: &RawSource, history: &History, export: bool, after_haze: bool, lens_done: bool)
    -> Result<Option<lx_op_exposure::Data>, String>
{
    let mut haze = false;
    let mut exposure = None;
    for id in history.order().entries().iter().skip_while(|id| id.operation != "demosaic")
        .skip(1).take_while(|id| id.operation != "colorin")
    {
        let state = history.effective(id).map_err(|e| e.to_string())?;
        if !state.enabled { continue; }
        match id.operation.as_str() {
            "flip" if super::super::geometry::flip_orientation(source, &state)?.is_none() => {}
            "lens" if lens_done && id.priority == 0 => {}
            "hazeremoval" if after_haze && !haze && exposure.is_none() => haze = true,
            "exposure" if exposure.is_none() && (state.blend.is_empty()
                || state.blend.get(..4) == Some(&[0; 4])) => {
                exposure = Some(super::super::commit_pipe_exposure(source, &state, export)?);
            }
            _ => return Ok(None),
        }
    }
    Ok(exposure)
}

type PointStage<'a> = Box<dyn Fn(&[f32], &mut [f32]) -> Result<(), String> + Sync + 'a>;

/// What [`run_points`] left in the camera buffer.
pub(super) struct Points {
    /// The last stage of the history that it covers.
    pub last: Instance,
    pub in_lab: bool,
}

/// Run an unobserved export from the camera picture through every leading
/// stage that works on single pixels, strip by strip and in place. A strip
/// passes all stages while it is in the cache, and no stage needs a second
/// full-size picture.
pub(super) fn run_points(
    source: &RawSource,
    history: &History,
    camera: &mut Arc<Vec<f32>>,
    exposure: &lx_op_exposure::Data,
    own_size: bool,
    spare: Option<&mut Vec<Vec<f32>>>,
    live: Option<([u32; 2], &mut LiveFringe, &mut Option<ImageF32>)>,
) -> Result<Option<Points>, String> {
    use lx_op_colorbalancergb as balance;
    let (colorin, correction) = super::super::color::commit_colorin(source, history)?;
    let input = history.effective(&Instance::base("colorin")).map_err(|e| e.to_string())?;
    if !colorin.matrix_valid || word(&input.params, 528) != lx_op_colorin::ProfileKind::LinRec2020 as u32 {
        return Ok(None);
    }
    let started = Instant::now();
    let profile = balance::WorkProfile::linear_rec2020();
    let mut points = Points { last: Instance::base("colorin"), in_lab: true };
    let mut spatial = false;
    let mut texture_lab = false;
    let mut enabled = Vec::new();
    for id in history.order().entries().iter().skip_while(|id| **id != points.last).skip(1) {
        let state = history.render_effective(id).map_err(|e| e.to_string())?;
        if !state.enabled { continue; }
        if id.operation=="sigmoid" && (history.effects.vignette_amount!=0. || history.effects.needs_scene()) {spatial=true;break;}
        // An export at the picture's own size leaves finalscale without work.
        let point = matches!(id.operation.as_str(), "channelmixerrgb" | "colorbalancergb" | "sigmoid")
            || (own_size && id.operation == "finalscale");
        let output = id.operation == "colorout";
        // Uniform Texture requires Lab and disables RGB checkpoints.
        // Finish the conversion before this strip leaves the worker.
        texture_lab = spare.is_some() && id.operation == "atrous"
            && word(&state.blend, 0) == BlendParams::UNIFORM;
        enabled.push((id, state));
        if !point {
            spatial = matches!(id.operation.as_str(), "bilat" | "atrous" | "colorequal" | "colorout" | "finalscale");
            if !output { enabled.pop(); }
            break;
        }
    }
    if spare.is_some() && (!spatial || enabled.is_empty()) { return Ok(None); }
    if live.is_some() && !enabled.last().is_some_and(|(id, _)| id.operation == "colorout") {
        return Ok(None);
    }
    let grades = enabled.iter().filter(|(id, _)| id.operation == "colorbalancergb")
        .map(|(_, state)| {
            let (params, controls) = edit_params::color_balance(&state.params)?;
            Ok((balance::commit_params(&params, &profile), controls))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut grades = grades.iter();

    let to_lab: fn(&[f32], &mut [f32]) -> Result<(), String> = |src, dst| {
        lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, src, dst);
        Ok(())
    };
    let to_rgb: fn(&[f32], &mut [f32]) -> Result<(), String> = |src, dst| {
        lab_to_working_into(src, dst);
        Ok(())
    };
    let mut stages: Vec<PointStage<'_>> = Vec::new();
    stages.push(Box::new(move |src, dst| {
        lx_op_exposure::process(exposure, src, src.len() / 4, 4, dst);
        Ok(())
    }));
    let colorin = &colorin;
    stages.push(Box::new(move |src, dst| {
        colorin.process(src, dst, correction).then_some(())
            .ok_or_else(|| "colorin could not process the camera input profile matrix".into())
    }));
    for (id, state) in enabled {
        if id.operation == "colorout" {
            // Its input is Lab. The caller finishes it.
            if !points.in_lab { stages.push(Box::new(to_lab)); }
            points.in_lab = true;
            break;
        }
        if points.in_lab { stages.push(Box::new(to_rgb)); }
        points.in_lab = false;
        match id.operation.as_str() {
            "channelmixerrgb" => {
                let (settings, context, profiles) =
                    super::super::color::commit_channel_context(source, history, id)?;
                let look = super::super::camera_look::prepare(source, history, id);
                let piece = mixer::commit_params(&settings, &context);
                stages.push(Box::new(move |src, dst| {
                    mixer::process(&piece, &context, &profiles, src, dst).map_err(|e| e.to_string())?;
                    if let Some(look) = &look { look.strip(dst); }
                    Ok(())
                }));
            }
            "colorbalancergb" => {
                let (committed, controls) = grades.next().expect("one grade per stage");
                let grade = balance::strip_processor(committed, &profile);
                stages.push(Box::new(move |src, dst| {
                    grade(src, dst);
                    controls.apply(dst);
                    Ok(())
                }));
            }
            "sigmoid" => {
                let map_tone = tone_processor(history, &state.params)?;
                stages.push(Box::new(move |src, dst| {
                    map_tone(src, dst);
                    Ok(())
                }));
            }
            _ => {}
        }
        points.last = id.clone();
    }
    if texture_lab && !points.in_lab {
        stages.push(Box::new(to_lab));
        points.in_lab = true;
    }

    if let Some((extent, request, output)) = live {
        let piece = colorout::commit(colorout::ProfileType::LinRec2020, colorout::Intent::RelativeColorimetric)
            .map_err(|e| e.to_string())?;
        stages.push(Box::new(move |src, dst| colorout::process(&piece, src, dst, 4, src.len()/4)
            .map(|_| ()).map_err(|e| e.to_string())));
        *output = Some(fringe::walk(camera, extent, &stages, request)?);
        return Ok(Some(points));
    }
    let error = std::sync::OnceLock::new();
    let cancelled = crate::cancel::strip_cancelled();
    // A detail drag keeps its camera pixels. Read directly from that
    // checkpoint instead of cloning the whole image before the first strip.
    let input = spare.map(|spare| {
        let output = super::super::overwrite_buffer(spare, camera.len());
        std::mem::replace(camera, Arc::new(output))
    });
    let pixels = Arc::make_mut(camera);
    let mut strips: Vec<_> = pixels.chunks_mut(LANES).collect();
    lx_par::par_bands_mut(&mut strips, 1, 1, |first, batch| {
        let mut scratch = [[0.0; LANES]; 2];
        for (offset, strip) in batch.iter_mut().enumerate() {
            if cancelled() || error.get().is_some() { return; }
            let len = strip.len();
            for (i, stage) in stages.iter().enumerate() {
                let [a, b] = &mut scratch;
                let (src, dst): (&[f32], &mut [f32]) = if i % 2 == 0 { (&b[..len], &mut a[..len]) } else { (&a[..len], &mut b[..len]) };
                let src = if i == 0 {
                    let start = (first + offset) * LANES;
                    input.as_ref().map_or(&**strip, |frame| &frame[start..start + len])
                } else { src };
                if let Err(e) = stage(src, dst) {
                    let _ = error.set(e);
                    return;
                }
            }
            strip.copy_from_slice(&scratch[(stages.len() + 1) % 2][..len]);
        }
    });
    crate::cancel::check()?;
    if let Some(error) = error.into_inner() { return Err(error); }
    if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
        eprintln!("lx-pipe stage points-through-{} {} pixels, {} steps, {:.2} ms",
            points.last.operation, pixels.len() / 4, stages.len(), started.elapsed().as_secs_f64() * 1e3);
    }
    Ok(Some(points))
}

pub(super) fn render_default(
    vignette: Option<lx_gc_effects::vignette::Plan>,
    source: &RawSource,
    history: &History,
    fit: Option<[u32; 2]>,
    camera: &CameraRgb,
    cache: &mut super::super::StockCache,
    spare: &mut Vec<Vec<f32>>,
    exposure: Option<&lx_op_exposure::Data>,
) -> Result<Option<Arc<ImageF32>>, String> {
    use lx_op_colorbalancergb as balance;
    let mut enabled = Vec::new();
    for id in history.order().entries().iter().skip_while(|id| id.operation != "colorin") {
        let state = history.render_effective(id).map_err(|e| e.to_string())?;
        if !state.enabled || id.operation == "finalscale" { continue; }
        enabled.push((id, state));
        if id.operation == "colorout" { break; }
    }
    let [(input, profile), (mix, _), between @ .., (tone, params), (out, _)] = enabled.as_slice() else {
        return Ok(None);
    };
    // Contrast and Saturation add one more point stage to the default chain.
    let grade = match between {
        [] => None,
        [(id, state)] if id.operation == "colorbalancergb" => Some((id, state)),
        _ => return Ok(None),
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
    let look = super::super::camera_look::prepare(source, history, mix);
    let working = balance::WorkProfile::linear_rec2020();
    let committed = grade.map(|(_, state)| -> Result<_, String> {
        let (params, controls) = edit_params::color_balance(&state.params)?;
        Ok((balance::commit_params(&params, &working), controls))
    }).transpose()?;
    let balance = committed.as_ref()
        .map(|(committed, controls)| (balance::strip_processor(committed, &working), controls));
    let map_tone = tone_processor(history, &params.params)?;
    let colorout = colorout::commit(colorout::ProfileType::LinRec2020, colorout::Intent::RelativeColorimetric)
        .map_err(|e| e.to_string())?;
    let len = camera.pixels.len();
    // The successful default walk replaces this checkpoint anyway.
    // Reclaim its pages only if no other reader still owns them.
    cache.retire_colorin(spare);
    let mut allocate = || super::super::overwrite_buffer(spare, len);
    // A detail or one-shot full render never resumes an intermediate stage.
    // Keep its checkpoint planes in worker scratch only.
    let transient = cache.window.is_some();
    // With exposure inside this walk the retained camera picture is a complete
    // starting point for every edit before the mixer, and one more walk from it
    // costs less than resuming from a Lab plane. Do not store that plane then.
    let keep_lab = !transient && exposure.is_none();
    let mut checkpoint = |keep: bool| if keep { allocate() } else { Vec::new() };
    let mut mixed = checkpoint(!transient);
    let mut graded = checkpoint(!transient && balance.is_some());
    let mut mapped = checkpoint(!transient);
    let mut lab = checkpoint(keep_lab);
    let mut output = checkpoint(true);
    if std::env::var_os("LX_PIPE_MEMORY").is_some() {
        eprintln!("lx-memory stock camera={} checkpoints={} output={} transient={transient}",
            camera.pixels.len() * 4, (lab.len() + mixed.len() + graded.len() + mapped.len()) * 4, output.len() * 4);
    }
    // 16 KiB per plane. Each operation receives a complete strip small
    // enough to stay on its current worker in the ported kernels.
    let mut kept = [&mut lab, &mut mixed, &mut graded, &mut mapped].map(|plane| plane.chunks_mut(LANES));
    let mut strips: Vec<_> = camera.pixels.chunks(LANES).zip(output.chunks_mut(LANES))
        .map(|(src, dst)| (src, dst, kept.each_mut().map(|chunks| chunks.next()))).collect();
    let error = std::sync::OnceLock::new();
    let timings = StripTimes::enabled();
    let cancelled = crate::cancel::strip_cancelled();
    lx_par::par_bands_mut(&mut strips, 1, 1, |first, batch| {
        let mut scratch = [0.0; LANES];
        let mut local = vec![0.0; 4 * LANES];
        for (offset,(src, dst, saved)) in batch.iter_mut().enumerate() {
            // A stage without a checkpoint writes to the worker's own strip.
            let mut own = local.chunks_exact_mut(LANES);
            let [lab, rgb, graded, tone] = saved.each_mut().map(|plane| match plane {
                Some(plane) => &mut **plane,
                None => &mut own.next().expect("one strip per stage")[..src.len()],
            });
            if cancelled() || error.get().is_some() { return; }
            let temp = &mut scratch[..src.len()];
            let mut stamp = timings.as_ref().map(|_| Instant::now());
            let input = if let Some(data) = exposure {
                lx_op_exposure::process(data, src, src.len() / 4, 4, temp);
                mark(&mut stamp, &timings, 0);
                &*temp
            } else {
                *src
            };
            if !colorin.process(input, lab, correction) {
                let _ = error.set(String::from("colorin failed to process camera matrix"));
                return;
            }
            mark(&mut stamp, &timings, 1);
            lab_to_working_into(lab, temp);
            mark(&mut stamp, &timings, 2);
            if let Err(e) = mixer::process(&piece, &context, &profiles, temp, rgb) {
                let _ = error.set(e.to_string());
                return;
            }
            if let Some(look) = &look { look.strip(rgb); }
            mark(&mut stamp, &timings, 3);
            let toned = if let Some((balance, controls)) = &balance {
                balance(rgb, graded);
                controls.apply(graded);
                mark(&mut stamp, &timings, 4);
                &*graded
            } else {
                &*rgb
            };
            let start = (first + offset) * (LANES / 4);
            let width = camera.roi.width as usize;
            if let Some(plan) = vignette.filter(|v| v.scene()) {
                temp.copy_from_slice(toned);
                plan.strip(temp, start, width);
                map_tone(temp, tone);
            } else {
                map_tone(toned, tone);
                if let Some(plan) = vignette { plan.strip(tone, start, width); }
            }
            mark(&mut stamp, &timings, 5);
            lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, tone, temp);
            mark(&mut stamp, &timings, 6);
            if let Err(e) = colorout::process(&colorout, temp, dst, 4, src.len() / 4) {
                let _ = error.set(e.to_string());
                return;
            }
            mark(&mut stamp, &timings, 7);
        }
    });
    if let Some(timings) = timings { timings.report(); }
    crate::cancel::check()?;
    if let Some(error) = error.into_inner() { return Err(error); }
    let roi = camera.roi;
    let (w, h) = (roi.width as u32, roi.height as u32);
    let image = Arc::new(ImageF32::new(w, h, 4, output).map_err(|e| e.to_string())?);
    if transient { return Ok(Some(image)); }
    let mix_key = super::super::cache::stage_hash(history, fit, mix)?;
    let tone_key = super::super::cache::stage_hash(history, fit, tone)?;
    let grade_key = grade.map(|(id, _)| super::super::cache::stage_hash(history, fit, id)).transpose()?;
    if keep_lab {
        cache.store_colorin_shared(history, fit, Arc::new(lab), w, h, true, roi)?;
    } else {
        cache.restart_from_camera();
    }
    cache.store_stage_shared(mix_key, Arc::new(mixed), w, h, false, roi);
    if let Some(key) = grade_key {
        cache.store_stage_shared(key, Arc::new(graded), w, h, false, roi);
    }
    cache.store_stage_shared(tone_key, Arc::new(mapped), w, h, false, roi);
    cache.store_stock_shared(history, fit, Arc::clone(&image))?;
    if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
        let first = if exposure.is_some() { "exposure" } else { "colorin" };
        eprintln!("lx-pipe stage {first}-through-colorout {w}x{h} {:.2} ms",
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
        let state = history.render_effective(id).map_err(|e| e.to_string())?;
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
    let (settings, chroma) = edit_params::color_balance(&controls.params)?;
    let committed = balance::commit_params(&settings, &profile);
    let process = balance::strip_processor(&committed, &profile);
    let map_tone = tone_processor(history, &params.params)?;
    let colorout = colorout::commit(colorout::ProfileType::LinRec2020, colorout::Intent::RelativeColorimetric)
        .map_err(|e| e.to_string())?;
    let mut allocate = || super::super::overwrite_buffer(spare, frame.pixels.len());
    let (mut graded, mut mapped, mut output) = (allocate(), allocate(), allocate());
    let mut strips: Vec<_> = frame.pixels.chunks(LANES).zip(graded.chunks_mut(LANES))
        .zip(mapped.chunks_mut(LANES)).zip(output.chunks_mut(LANES)).collect();
    let error = std::sync::OnceLock::new();
    let timings = StripTimes::enabled();
    let cancelled = crate::cancel::strip_cancelled();
    lx_par::par_bands_mut(&mut strips, 1, 1, |_, batch| {
        let mut scratch = [0.0; LANES];
        for (((src, rgb), tone), dst) in batch {
            if cancelled() || error.get().is_some() { return; }
            let temp = &mut scratch[..src.len()];
            let mut stamp = timings.as_ref().map(|_| Instant::now());
            process(src, rgb);
            chroma.apply(rgb);
            mark(&mut stamp, &timings, 4);
            map_tone(rgb, tone);
            mark(&mut stamp, &timings, 5);
            lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, tone, temp);
            mark(&mut stamp, &timings, 6);
            if let Err(e) = colorout::process(&colorout, temp, dst, 4, src.len() / 4) {
                let _ = error.set(e.to_string());
                return;
            }
            mark(&mut stamp, &timings, 7);
        }
    });
    if let Some(timings) = timings { timings.report(); }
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

/// Resume at the immutable scene checkpoint. Keep the vignette and tone
/// intermediate in worker scratch so neither needs a full-frame copy.
pub(super) fn render_vignette(
    history: &History,
    fit: Option<[u32; 2]>,
    last: &Instance,
    frame: &super::super::cache::StageFrame,
    cache: &mut super::super::StockCache,
    spare: &mut Vec<Vec<f32>>,
    plan: lx_gc_effects::vignette::Plan,
) -> Result<Option<Arc<ImageF32>>, String> {
    if frame.in_lab
        || !matches!(
            last.operation.as_str(),
            "channelmixerrgb" | "colorbalancergb"
        )
    {
        return Ok(None);
    }
    let mut params = None;
    for id in history
        .order()
        .entries()
        .iter()
        .skip_while(|id| *id != last)
        .skip(1)
    {
        let state = history.render_effective(id).map_err(|e| e.to_string())?;
        if !state.enabled || id.operation == "finalscale" {
            continue;
        }
        match id.operation.as_str() {
            "sigmoid" if params.is_none() => params = Some(state.params),
            "colorout" => break,
            _ => return Ok(None),
        }
    }
    let Some(params) = params else {
        return Ok(None);
    };
    let map_tone = tone_processor(history, &params)?;
    let out = colorout::commit(
        colorout::ProfileType::LinRec2020,
        colorout::Intent::RelativeColorimetric,
    )
    .map_err(|e| e.to_string())?;
    let mut output = super::super::overwrite_buffer(spare, frame.pixels.len());
    let error = std::sync::OnceLock::new();
    let cancelled = crate::cancel::strip_cancelled();
    lx_par::par_bands_mut(&mut output, 4, LANES / 4, |first, band| {
        let mut a = [0.; LANES];
        let mut b = [0.; LANES];
        for (i, dst) in band.chunks_mut(LANES).enumerate() {
            if cancelled() {
                return;
            }
            let start = first + i * (LANES / 4);
            let src = &frame.pixels[start * 4..start * 4 + dst.len()];
            let (tmp, tone) = (&mut a[..dst.len()], &mut b[..dst.len()]);
            if plan.scene() {
                tmp.copy_from_slice(src);
                plan.strip(tmp, start, frame.w as usize);
                map_tone(tmp, tone);
            } else {
                map_tone(src, tone);
                plan.strip(tone, start, frame.w as usize);
            }
            lx_op_colorin::linear_rgb_to_lab(&LIN_REC2020.matrix_in, tone, tmp);
            if let Err(e) = colorout::process(&out, tmp, dst, 4, dst.len() / 4) {
                let _ = error.set(e.to_string());
                return;
            }
        }
    });
    crate::cancel::check()?;
    if let Some(e) = error.into_inner() {
        return Err(e);
    }
    let image = Arc::new(ImageF32::new(frame.w, frame.h, 4, output).map_err(|e| e.to_string())?);
    cache.store_stock_shared(history, fit, Arc::clone(&image))?;
    Ok(Some(image))
}
