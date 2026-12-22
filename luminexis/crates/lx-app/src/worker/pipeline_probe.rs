//! Offscreen probe for the staged native history route.

use super::{Applier, BridgeHistory, EditHistory};
use super::native_gpu::PreparedGpu;
use lx_dtbridge::{Engine, RenderSize};
use lx_semantic::{ControlId, RenderingCharacter, mixer};
use std::borrow::Borrow;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

/// Probe the same semantic edit sequence on each render path. The native
/// modes open the RAW source without loading the bridge DLL.
pub fn run(paths: &[String], backend: Option<&str>) -> Result<(), String> {
    if paths.is_empty() {
        return Err("usage: lx-app --pipeline-probe PATH [PATH ...]".into());
    }
    let started = Instant::now();
    let timing = std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some();
    let engine = match backend.unwrap_or(super::Worker::DEFAULT_ENGINE) {
        "bridge" => {
            let paths = crate::default_paths();
            Some(
                Engine::start(&paths.runtime, &paths.config, &paths.cache)
                    .map_err(|error| error.to_string())?,
            )
        }
        "native" | "native-gpu" => None,
        backend => return Err(format!("unknown LX_PIPELINE backend {backend:?}")),
    };
    let native_gpu = backend == Some("native-gpu")
        && std::env::var("LX_GPU").as_deref() != Ok("off");
    let prewarm = native_gpu && std::env::var_os("LX_PIPELINE_PROBE_PREWARM").is_some();
    let use_cache = std::env::var_os("LX_PIPELINE_PROBE_NO_CACHE").is_none();
    let cache = crate::default_paths().cache;
    let mut fallback = (backend == Some("native-gpu") && !native_gpu)
        .then(|| "GPU disabled by LX_GPU".to_owned());
    let mut gpu = if native_gpu && !prewarm {
        match PreparedGpu::open(cache.clone(), false, use_cache) {
            Ok(gpu) => Some(gpu),
            Err(error) => {
                fallback = Some(error);
                None
            }
        }
    } else {
        None
    };
    let mut gpu_start = prewarm.then(|| PreparedGpu::start(cache, use_cache));
    let frame_mode = std::env::var("LX_PIPELINE_PROBE_FRAMES").ok();
    let trace = std::env::var_os("LX_PIPELINE_PROBE_STAGES").is_some();
    let stage_output = std::env::var_os("LX_PIPELINE_PROBE_SAVE_STAGES");
    let trace_cases = std::env::var("LX_PIPELINE_PROBE_TRACE_CASES").ok();
    let sidecar = std::env::var_os("LX_PIPELINE_PROBE_XMP");
    let lens_database = std::env::var_os("LX_PIPELINE_PROBE_LENS_DB")
        .map(|installed| {
            use lx_pipe::raw_input::{LensDatabaseSources, load_lens_database};
            let sources = LensDatabaseSources {
                installed: installed.into(),
                system_updates: Default::default(),
                user_data: Default::default(),
            };
            load_lens_database(&sources).map(std::sync::Arc::new)
        })
        .transpose()
        .map_err(|error| error.to_string())?;
    for (index, path) in paths.iter().enumerate() {
        let first_start = (timing && index == 0).then_some(started);
        let result = match &engine {
            Some(engine) => engine.load(path).map_err(|e| e.to_string()).and_then(|id| {
                if let Some(sidecar) = &sidecar {
                    engine.apply_xmp(id, sidecar).map_err(|e| e.to_string())?;
                    let history = BridgeHistory(engine, id);
                    let case = if history.module_rows()?.iter().any(|(name, enabled)| name == "lens" && *enabled) {
                        "lens"
                    } else {
                        "masked"
                    };
                    snapshot(path, case, &history, &[])?;
                    frame(path, &format!("{case}-fit"), || {
                        engine.preview_render(id, RenderSize::Fit(1600, 1600))
                    });
                    frame(path, &format!("{case}-full"), || engine.render(id, RenderSize::Full));
                    return Ok(());
                }
                if frame_mode.as_deref() == Some("full-first") {
                    bridge_frame_with_start(path, "full", first_start, || engine.render(id, RenderSize::Full));
                    return Ok(());
                }
                let mut history = BridgeHistory(engine, id);
                if frame_mode.as_deref() == Some("route-loupe") {
                    let fit = RenderSize::Fit(256, 256);
                    engine.preview_render(id, fit).map_err(|error| error.to_string())?;
                    let (mut applier, baseline) = Applier::prepare_history(&mut history)?;
                    applier.apply_history(&mut history, &loupe_probe_state(&baseline))?;
                    engine.preview_render(id, fit).map_err(|error| error.to_string())?;
                    frame(path, "edited-loupe", || engine.render(id, RenderSize::Full));
                    return Ok(());
                }
                if frame_mode.is_some() {
                    // Record stock reference frames even if settings replay fails.
                    bridge_frame_with_start(path, "fit", first_start, || {
                        engine.preview_render(id, RenderSize::Fit(1600, 1600))
                    });
                    if frame_mode.as_deref() == Some("warm") {
                        frame(path, "warm-fit", || {
                            engine.preview_render(id, RenderSize::Fit(1600, 1600))
                        });
                    }
                    frame(path, "full", || engine.render(id, RenderSize::Full));
                    if frame_mode.as_deref() == Some("warm") {
                        frame(path, "warm-full", || engine.render(id, RenderSize::Full));
                    }
                }
                replay(path, &mut history, |case, _| {
                    if frame_mode.as_deref() == Some("all") {
                        frame(path, &format!("{case}-fit"), || {
                            engine.preview_render(id, RenderSize::Fit(1600, 1600))
                        });
                        frame(path, &format!("{case}-full"), || {
                            engine.render(id, RenderSize::Full)
                        });
                    }
                })
            }),
            None => {
                let decode_started = Instant::now();
                let decoded = super::native::open_source(Path::new(path));
                if timing {
                    eprintln!("native first decode {path} {:?}", decode_started.elapsed());
                }
                decoded.and_then(|mut source| {
                    if let Some(database) = &lens_database {
                        source.load_lens(Path::new(path), database.clone())?;
                    }
                    let mut history = if let Some(sidecar) = &sidecar {
                        let xml = std::fs::read_to_string(sidecar).map_err(|e| e.to_string())?;
                        let xmp = lx_history::read_xmp(&xml).map_err(|e| e.to_string())?;
                        let history = lx_history::History::load_import(
                            source.metadata.clone(),
                            Default::default(),
                            xmp,
                        )
                        .map_err(|e| e.to_string())?;
                        if !history.import_issues().is_empty() {
                            return Err(format!(
                                "invalid masked history {:?}",
                                history.import_issues()
                            ));
                        }
                        history
                    } else {
                        source
                            .history(Default::default())
                            .map_err(|e| e.to_string())?
                    };
                    if let Some(start) = gpu_start.take() {
                        match start.join() {
                            Ok(Ok(prepared)) => gpu = Some(prepared),
                            Ok(Err(error)) => fallback = Some(error),
                            Err(_) => fallback = Some("native Bayer prewarm panicked".to_owned()),
                        }
                    }
                    let mut native = gpu.as_mut()
                        .map(|gpu| lx_pipe::raw_prefix::NativeGpuSession::new(&mut gpu.pipe, &source));
                    let mut first = first_start;
                    let mut render = |history: &lx_history::History, case: &str, bounds| {
                        frame_with_start(path, case, first.take(), || {
                            let name = Path::new(path).file_name().unwrap().to_string_lossy();
                            let prefix = stage_output.as_ref()
                                .filter(|_| trace_cases.as_ref().is_none_or(|cases| cases.split(',').any(|selected| selected == case)))
                                .map(|directory| Path::new(directory).join(format!("{name}-{case}")));
                            let reason = if let Some(session) = &mut native {
                                match session.render_shared(history, bounds, prefix.clone()) {
                                    Ok(image) => {
                                        println!("backend\t{path}\t{case}\tnative-gpu\t");
                                        return Ok(image);
                                    }
                                    Err(error) => Some(error),
                                }
                            } else {
                                fallback.clone()
                            };
                            println!("backend\t{path}\t{case}\tnative-cpu\t{}", reason.as_deref().unwrap_or_default());
                            let mut write_error = None;
                            let image = lx_pipe::raw_prefix::render_stages(
                                &source,
                                history,
                                bounds,
                                |stage, pixels| {
                                    if let Some(prefix) = &prefix {
                                        let stem = prefix.file_name().unwrap().to_string_lossy();
                                        let destination = prefix.with_file_name(format!("{stem}-{stage}.f32"));
                                        if let Err(error) = std::fs::write(destination, bytemuck::cast_slice(pixels)) {
                                            write_error = Some(format!("write {stage} stage trace: {error}"));
                                        }
                                    }
                                    if trace {
                                        use sha2::{Digest, Sha256};
                                        let packed = Sha256::digest(bytemuck::cast_slice(pixels));
                                        println!(
                                            "native-stage\t{path}\t{case}\t{stage}\t{packed:x}"
                                        );
                                    }
                                },
                            )?;
                            match write_error {
                                Some(error) => Err(error),
                                None => Ok(Arc::new(image)),
                            }
                        });
                    };
                    if sidecar.is_some() {
                        let case = if history.effective(&lx_history::Instance::base("lens"))
                            .is_ok_and(|state| state.enabled)
                        {
                            "lens"
                        } else {
                            "masked"
                        };
                        snapshot(path, case, &history, &[])?;
                        render(&history, &format!("{case}-fit"), Some([1600, 1600]));
                        render(&history, &format!("{case}-full"), None);
                        return Ok(());
                    }
                    if frame_mode.as_deref() == Some("full-first") {
                        render(&history, "full", None);
                        return Ok(());
                    }
                    if frame_mode.is_some() {
                        render(&history, "fit", Some([1600, 1600]));
                        if frame_mode.as_deref() == Some("warm") {
                            render(&history, "warm-fit", Some([1600, 1600]));
                        }
                        render(&history, "full", None);
                        if frame_mode.as_deref() == Some("warm") {
                            render(&history, "warm-full", None);
                        }
                    }
                    replay(path, &mut history, |case, history| {
                        if frame_mode.as_deref() == Some("all") {
                            render(history, &format!("{case}-fit"), Some([1600, 1600]));
                            render(history, &format!("{case}-full"), None);
                        }
                    })
                })
            }
        };
        if let Err(error) = result {
            println!("error\t{path}\t{error}");
        }
    }
    Ok(())
}

pub(super) fn loupe_probe_state(baseline: &lx_semantic::SemanticState) -> lx_semantic::SemanticState {
    let mut edited = baseline.clone();
    edited.set(ControlId::Exposure, 0.75);
    edited.set(ControlId::Shadows, 25.0);
    edited.set(ControlId::Vibrance, 12.0);
    edited.set_mixer(mixer::IDS[0], 20.0);
    edited.set_character(RenderingCharacter::AgX);
    edited
}

fn replay<H: EditHistory>(
    path: &str,
    history: &mut H,
    mut edited_frame: impl FnMut(&str, &H),
) -> Result<(), String> {
    snapshot(path, "stock", history, &[])?;
    let (mut applier, baseline) = Applier::prepare_history(history)?;
    let mut tone = baseline.clone();
    tone.set(ControlId::Exposure, 0.75);
    tone.set(ControlId::Shadows, 25.0);
    tone.set(ControlId::Highlights, -20.0);
    tone.set(ControlId::Blacks, -12.0);
    let mut colour = tone.clone();
    let mixer = mixer::IDS[0];
    colour.set_mixer(mixer, 20.0);
    colour.set(ControlId::Vibrance, 12.0);
    let mut agx = colour.clone();
    agx.set_character(RenderingCharacter::AgX);
    for (case, state) in [
        ("tone", tone),
        ("mixer", colour),
        ("agx", agx),
        ("reset", baseline),
    ] {
        applier.apply_history(history, &state)?;
        snapshot(path, case, history, &applier.written)?;
        edited_frame(case, history);
    }
    Ok(())
}

fn snapshot(
    path: &str,
    case: &str,
    history: &impl EditHistory,
    writes: &[lx_semantic::NativeWrite],
) -> Result<(), String> {
    let rows = history.module_rows()?;
    let fields = [
        ("flip", "orientation"),
        ("demosaic", "demosaicing_method"),
        ("highlights", "mode"),
        ("exposure", "exposure"),
        ("colorin", "type"),
        ("colorin", "type_work"),
        ("channelmixerrgb", "illuminant"),
        ("channelmixerrgb", "x"),
        ("channelmixerrgb", "y"),
        ("temperature", "red"),
        ("temperature", "green"),
        ("temperature", "blue"),
    ];
    let mut values = Vec::new();
    for (module, field) in fields
        .into_iter()
        .chain(writes.iter().map(|w| (w.module, w.field)))
    {
        if rows.iter().any(|(name, _)| name == module) {
            let value = history
                .get_param(module, field)
                .map_err(|error| format!("{case} {module}.{field}: {error}"))?;
            values.push(format!("{module}.{field}={:016x}", value.to_bits()));
        }
    }
    let sequence = rows
        .into_iter()
        .map(|(module, enabled)| format!("{module}={}", u8::from(enabled)))
        .collect::<Vec<_>>()
        .join(",");
    println!("history\t{path}\t{case}\t{sequence}\t{}", values.join(","));
    Ok(())
}

fn frame<E: std::fmt::Display>(
    path: &str,
    size: &str,
    render: impl FnOnce() -> Result<lx_core::ImageF32, E>,
) {
    bridge_frame_with_start(path, size, None, render);
}

fn bridge_frame_with_start<E: std::fmt::Display>(
    path: &str,
    size: &str,
    startup: Option<Instant>,
    render: impl FnOnce() -> Result<lx_core::ImageF32, E>,
) {
    frame_with_start(path, size, startup, || {
        render().inspect(|_| println!("backend\t{path}\t{size}\tbridge\t"))
    });
}

fn frame_with_start<E: std::fmt::Display, I: Borrow<lx_core::ImageF32>>(
    path: &str,
    size: &str,
    startup: Option<Instant>,
    render: impl FnOnce() -> Result<I, E>,
) {
    let started = Instant::now();
    match render() {
        Ok(image) => {
            let elapsed = started.elapsed().as_micros();
            if let Some(startup) = startup {
                eprintln!("first returned frame {path} {size} {:?}", startup.elapsed());
            }
            let image = image.borrow();
            let pixels = bytemuck::cast_slice(&image.data);
            let hash = blake3::hash(pixels);
            if let Some(dir) = std::env::var_os("LX_PIPELINE_PROBE_SAVE_FRAMES") {
                let name = Path::new(path)
                    .file_name()
                    .expect("photo filename")
                    .to_string_lossy();
                let destination = Path::new(&dir).join(format!("{name}-{size}.f32"));
                if let Err(error) = std::fs::write(destination, pixels) {
                    println!("frame-error\t{path}\t{size}\t{error}");
                    return;
                }
            }
            println!(
                "frame\t{path}\t{size}\t{}\t{}\t{hash}\t{elapsed}",
                image.w, image.h
            );
        }
        Err(error) => println!("frame-error\t{path}\t{size}\t{error}"),
    }
}
