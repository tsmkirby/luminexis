//! P8-44 offscreen access to the product's native pipeline and caches.
use lx_core::ImageF32;
use lx_history::{History, Instance, read_xmp, write_export_xmp};
use lx_pipe::{
    gpu::{BayerMode, GpuPipe, XTransMode},
    raw_input::{RawPixels, open},
    raw_prefix::{NativeGpuDisplay, NativeGpuSourceCache, StockCache, render_stock_cached_shared},
};
use sha2::{Digest, Sha256};
use std::{env, fs, path::Path, time::Instant};

const MODULES: &[&str] = &[
    "rawprepare",
    "temperature",
    "highlights",
    "demosaic",
    "exposure",
    "colorin",
    "channelmixerrgb",
    "colorbalancergb",
    "colorequal",
    "shadhi",
    "sigmoid",
    "colorout",
];

fn bytes_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

fn modules(history: &History, export: bool) -> Result<String, Box<dyn std::error::Error>> {
    let mut modules = Vec::new();
    for id in history.order().entries() {
        let state = history.effective(id)?;
        if state.enabled
            && (MODULES.contains(&id.operation.as_str())
                || (export && id.operation == "finalscale"))
        {
            modules.push(format!(
                "{}:{}:{:x}",
                id.operation,
                id.priority,
                Sha256::digest(&state.params)
            ));
        }
    }
    Ok(modules.join(","))
}

fn baseline(
    source: &lx_pipe::raw_input::RawSource,
    metric: &str,
) -> Result<History, Box<dyn std::error::Error>> {
    let mut history = source.history(Default::default())?;
    let entries = history.order().entries().to_vec();
    for id in entries {
        let wanted = (MODULES.contains(&id.operation.as_str()) && !matches!(id.operation.as_str(), "shadhi" | "colorequal"))
            || (metric.starts_with("export") && id.operation == "finalscale");
        let required_geometry =
            id.operation == "rotatepixels" && source.input.fuji_rotation_pos != 0;
        let enabled = wanted || required_geometry;
        if enabled {
            history.add_module(&id.operation)?;
        }
        if history.effective(&id)?.enabled != enabled {
            history.add_module(&id.operation)?;
            history.set_enabled(&id.operation, enabled)?;
        }
    }
    if metric == "highlights" {
        history.add_module("shadhi")?;
        history.set_param("shadhi", "shadows", 0.0)?;
        history.set_param("shadhi", "highlights", 0.0)?;
        history.set_enabled("shadhi", false)?;
    }
    if metric.contains("mixer") {
        history.add_module("colorequal")?;
        history.set_param("colorequal", "sat_green", 1.2)?;
        history.set_enabled("colorequal", true)?;
    }
    history.set_param("demosaic", "cs_enabled", 0.0)?;
    history.set_param("colorout", "type", 4.0)?;
    history.set_param("colorout", "intent", 1.0)?;
    history.set_param("colorbalancergb", "contrast", 0.035)?;
    history.set_param("colorbalancergb", "saturation_global", 0.015)?;
    Ok(history)
}

/// Create one shared XMP for the darktable CLI and the native export replay.
fn masked_export_history(history: &mut History, mask: &str) -> Result<(), Box<dyn std::error::Error>> {
    use lx_history::{BlendParams, StoredForm};
    let base = Instance::base("exposure");
    let defaults = history.defaults(&base)?;
    let mut blend = BlendParams::from_bytes(&defaults.blend)?;
    blend.mask_mode = BlendParams::UNIFORM;
    blend.opacity = 100.0;
    let forms = match mask {
        "radial" => {
            blend.mask_mode |= BlendParams::DRAWN;
            blend.form_id = 2;
            let circle = StoredForm {
                id: 1, kind: 1, name: "Radial exposure".into(), version: 6, point_count: 1,
                points: [0.48_f32, 0.51, 0.23, 0.08].into_iter().flat_map(f32::to_le_bytes).collect(),
                source: [0; 8],
            };
            let group = StoredForm {
                id: 2, kind: 4, name: "Exposure mask".into(), version: 6, point_count: 1,
                // Child id, parent id, USE | SHOW, and unit opacity.
                points: [1_u32, 2, 3, 1.0_f32.to_bits()].into_iter().flat_map(u32::to_le_bytes).collect(),
                source: [0; 8],
            };
            vec![circle, group]
        }
        "luminosity" => {
            blend.mask_mode |= BlendParams::PARAMETRIC;
            blend.space = 4; // Scene-referred RGB.
            blend.channel_flags = 1; // Input gray.
            blend.ranges[0] = [0.12, 0.24, 0.65, 0.85];
            Vec::new()
        }
        _ => return Err("expected radial or luminosity exposure mask".into()),
    };
    let local = history.add_masked_instance("exposure", format!("{mask} exposure"), None, &blend, &forms)?;
    history.set_instance_param(&local, "exposure", 0.75)?;
    Ok(())
}

fn crop_rgba(image: &ImageF32, rect: [u32; 4]) -> Result<ImageF32, String> {
    let [x, y, width, height] = rect;
    if image.channels != 4 || x + width > image.w || y + height > image.h {
        return Err("render does not cover requested ROI".into());
    }
    let stride = width as usize * 4;
    let mut data = Vec::with_capacity(stride * height as usize);
    for row in y..y + height {
        let offset = (row as usize * image.w as usize + x as usize) * 4;
        data.extend_from_slice(&image.data[offset..offset + stride]);
    }
    Ok(ImageF32 { w: width, h: height, channels: 4, data })
}

fn write_frame(path: &Path, image: &ImageF32) -> std::io::Result<()> {
    fs::write(path, bytemuck::cast_slice(&image.data))
}

fn gpu_demosaic(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let [fixture, out, mode] = args else {
        return Err("gpu-demosaic FIXTURE OUT MODE".into());
    };
    let bytes = fs::read(fixture)?;
    let word = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    if bytes.len() < 52 {
        return Err("short mosaic fixture".into());
    }
    let (w, h, filters, maximum) = (word(0), word(4), word(8), f32::from_bits(word(12)));
    let count = u64::from(w) * u64::from(h);
    if w < 24 || h < 24 || bytes.len() as u64 - 52 != count * 4 {
        return Err("invalid mosaic extent".into());
    }
    let input: Vec<_> = bytes[52..]
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap()))
        .collect();
    let pattern = std::array::from_fn(|y| std::array::from_fn(|x| bytes[16 + y * 6 + x]));
    let mut pipe = GpuPipe::new()?;
    println!("P844_ADAPTER\t{}", pipe.adapter_line());
    let method = if filters == 9 { "markesteijn-1" } else { "rcd" };
    let record = format!(
        "P844\tdemosaic\t{method}\tgpu\t32\t0,0,{w},{h},1\tf32-mosaic-to-camera-rgb\twarm-once\tgreen=off,smooth=off,capture=off\t{:x}",
        Sha256::digest(&bytes)
    );
    if mode == "resident" {
        let (time, pixels) = pipe.bench_resident_demosaic(
            &input, [w, h], filters, maximum, (filters == 9).then_some(&pattern))?;
        fs::write(out, bytemuck::cast_slice(&pixels))?;
        println!("{record}\nP844_NS\t{}", time.as_nanos());
        return Ok(());
    }
    let mut render = || {
        if filters == 9 {
            pipe.eval_xtrans(&input, w, h, &pattern, XTransMode::Markesteijn1)
        } else {
            pipe.eval_bayer(&input, w, h, filters, maximum, BayerMode::Rcd)
        }
    };
    drop(render()?);
    let start = (mode == "sample").then(Instant::now);
    let pixels = render()?;
    let elapsed = start.map(|timer| timer.elapsed());
    fs::write(out, bytemuck::cast_slice(&pixels))?;
    println!("{record}");
    if let Some(elapsed) = elapsed {
        println!("P844_NS\t{}", elapsed.as_nanos());
    }
    Ok(())
}

fn publish_tiff(path: &Path, image: &ImageF32) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{BufWriter, Write};
    use tiff::encoder::{TiffEncoder, colortype};
    let temporary = path.with_extension("part");
    let mut file = BufWriter::new(fs::File::create(&temporary)?);
    let mut encoder = TiffEncoder::new(&mut file)?;
    let mut raster = encoder.new_image::<colortype::RGB32Float>(image.w, image.h)?;
    raster.rows_per_strip(1)?;
    let mut row = vec![0.0; image.w as usize * 3];
    for source in image.data.chunks_exact(image.w as usize * 4) {
        for (rgb, rgba) in row.chunks_exact_mut(3).zip(source.chunks_exact(4)) {
            rgb.copy_from_slice(&rgba[..3]);
        }
        raster.write_strip(&row)?;
    }
    raster.finish()?;
    drop(encoder);
    file.flush()?;
    drop(file);
    fs::rename(temporary, path)?;
    Ok(())
}

fn compare_tiff(a: &Path, b: &Path, w: u32, h: u32) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::BufReader;
    use tiff::decoder::{Decoder, DecodingResult};
    let decode = |path| -> Result<Vec<f32>, Box<dyn std::error::Error>> {
        let mut decoder = Decoder::new(BufReader::new(fs::File::open(path)?))?
            .with_limits(tiff::decoder::Limits::unlimited());
        if decoder.dimensions()? != (w, h) || decoder.colortype()? != tiff::ColorType::RGB(32) {
            return Err("expected exact RGB32 TIFF geometry".into());
        }
        match decoder.read_image()? {
            DecodingResult::F32(pixels) if pixels.len() == w as usize * h as usize * 3 => {
                Ok(pixels)
            }
            _ => Err("expected RGB float TIFF samples".into()),
        }
    };
    let (left, right) = (decode(a)?, decode(b)?);
    let mut max_abs = 0.0_f64;
    let mut squared = 0.0_f64;
    let mut bad = 0;
    for (&a, &b) in left.iter().zip(&right) {
        if !a.is_finite() || !b.is_finite() {
            return Err("nonfinite TIFF output".into());
        }
        let diff = (f64::from(a) - f64::from(b)).abs();
        max_abs = max_abs.max(diff);
        squared += diff * diff;
        bad += usize::from(diff > 1e-5);
    }
    println!(
        "P844_RGB pixels={} over_1e-5={bad} max_abs={max_abs:e} rms={:e}",
        left.len() / 3,
        (squared / left.len() as f64).sqrt()
    );
    if bad != 0 {
        return Err("TIFF linear RGB parity failed".into());
    }
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if let [flag, a, b, w, h] = args.as_slice()
        && flag == "compare-tiff"
    {
        return compare_tiff(Path::new(a), Path::new(b), w.parse()?, h.parse()?);
    }
    if lx_par::threads() != 32 {
        return Err("expected 32 Rust workers".into());
    }
    if args.first().is_some_and(|arg| arg == "gpu-demosaic") {
        return gpu_demosaic(&args[1..]);
    }
    let [mode, raw, folder, backend, metric, bound_w, bound_h] = args.as_slice() else {
        return Err("usage: MODE RAW FOLDER cpu|gpu METRIC FIT_BOUND_W FIT_BOUND_H".into());
    };
    let dir = Path::new(folder);
    let source = open(Path::new(raw), 32)?;
    let RawPixels::MosaicU16(raw) = &source.input.pixels else {
        return Err("only u16 mosaics supported by this comparison".into());
    };
    let [left, top, right, bottom] = source.input.crop;
    let w = source.input.width - left - right;
    let h = source.input.height - top - bottom;
    if source.input.fuji_rotation_pos != 0 {
        return Err("diagonal sensor requires a common post-rotation ROI planner".into());
    }
    if source.metadata.orientation > 0 {
        return Err("nonidentity input orientation needs matching flip geometry".into());
    }
    let bw: u32 = bound_w.parse()?;
    let bh: u32 = bound_h.parse()?;
    let scale = (f64::from(bw) / f64::from(w))
        .min(f64::from(bh) / f64::from(h))
        .min(1.0);
    let fit = [
        0,
        0,
        (scale * f64::from(w)).floor() as u32,
        (scale * f64::from(h)).floor() as u32,
    ];
    let factor = if bw >= 2785 { 2 } else { 1 };
    let zoom = [128, 128, 1024 * factor, 768 * factor];
    let pan = [1280, 128, 1024 * factor, 768 * factor];
    let loupe = [512, 512, 384, 384];
    let edit = match metric.as_str() {
        "exposure" | "exposure-with-mixer" => Some(("exposure", "exposure", 0.15)),
        "mixer" => Some(("colorequal", "hue_blue", 3.0)),
        "contrast" => Some(("colorbalancergb", "contrast", 0.01)),
        "saturation" => Some(("colorbalancergb", "saturation_global", 0.02)),
        "highlights" => Some(("shadhi", "highlights", -2.0)),
        _ => None,
    };
    let steps = match metric.as_str() {
        "fit" => vec![(fit, scale as f32, false)],
        "zoom" => vec![(fit, scale as f32, false), (zoom, 1.0, false)],
        "pan" => vec![
            (fit, scale as f32, false),
            (zoom, 1.0, false),
            (pan, 1.0, false),
        ],
        "loupe" => vec![(fit, scale as f32, false), (loupe, 1.0, false)],
        "export-render" | "export-file" => vec![([0, 0, w, h], 1.0, false)],
        _ if edit.is_some() => vec![
            (fit, scale as f32, false),
            (fit, scale as f32, true),
            (fit, scale as f32, true),
            (fit, scale as f32, true),
        ],
        _ => return Err(format!("unknown metric {metric}").into()),
    };
    let mut history = if mode == "plan" {
        let mut history = baseline(&source, metric)?;
        let masked = metric == "export-file" && env::var_os("P873_EXPOSURE_MASK").is_some();
        if masked {
            let mask = env::var("P873_EXPOSURE_MASK")?;
            masked_export_history(&mut history, &mask)?;
        }
        let mut xmp = write_export_xmp(&history);
        if masked {
            // The benchmark uses a duplicate Exposure. The standard export
            // writer emits the built-in order version without the instance list.
            xmp = xmp.replacen("darktable:xmp_version=", &format!(
                "darktable:iop_order_list=\"{}\" darktable:xmp_version=",
                history.order().to_text(),
            ), 1);
        }
        fs::write(dir.join("base.xmp"), xmp)?;
        history
    } else {
        let xmp = fs::read_to_string(dir.join("base.xmp"))?;
        let history =
            History::load_import(source.metadata.clone(), Default::default(), read_xmp(&xmp)?)?;
        if !history.import_issues().is_empty() {
            return Err("native XMP import issues".into());
        }
        history
    };
    let detail_window = lx_pipe::raw_prefix::supports_detail_window(&source, &history);
    let mut plan = String::new();
    println!(
        "P844_RAW\t{}\t{}\t{:x}",
        source.input.width,
        source.input.height,
        Sha256::digest(bytemuck::cast_slice(raw))
    );
    let backend = backend.as_str();
    let mut gpu = if backend == "gpu" && mode != "plan" {
        Some(GpuPipe::new()?)
    } else {
        None
    };
    if let Some(pipe) = &mut gpu {
        println!("P844_ADAPTER\t{}", pipe.adapter_line());
        pipe.set_memory_budget(3 << 30);
        if let Some(prewarm) = pipe.start_native_develop_prewarm() {
            prewarm
                .join()
                .map_err(|_| "native Develop shader prewarm panicked")?;
        }
        // Initialize the X-Trans shader on a small throwaway mosaic. The
        // real decoded RAW has not entered the native render cache yet.
        if let Some(cfa) = source.input.xtrans.as_ref() {
            let warm = vec![0.25; 128 * 128];
            pipe.eval_xtrans(&warm, 128, 128, cfa, XTransMode::Markesteijn1)?;
        }
        // The stock Develop prewarm does not compile Color Balance RGB.
        // Initialize its actual UCS kernel on a throwaway tile as OpenCL does
        // during program setup, then release tile storage before the RAW job.
        pipe.eval_colorbalance(
            &[0.25; 16 * 16 * 4],
            16,
            16,
            &lx_op_colorbalancergb::Params {
                contrast: 0.035,
                saturation_global: 0.015,
                ..Default::default()
            },
            &lx_op_colorbalancergb::WorkProfile::linear_rec2020(),
        )?;
        pipe.reclaim_idle();
        pipe.reset_memory_peak();
        println!("P844_GPU_SETUP\tdevice-and-shader-prewarm-outside-render");
    }
    let mut stock = StockCache::default();
    let mut resident = NativeGpuSourceCache::default();
    // P8-77 measures the float TIFF export render before the encoder, with
    // the same in-place Color Output path as the production export queue.
    let mask_profile = if metric == "export-file" && env::var_os("P877_MASK_RENDER").is_some() {
        Some(lx_op_colorout::commit(
            lx_op_colorout::ProfileType::LinRec2020,
            lx_op_colorout::Intent::RelativeColorimetric,
        ).map_err(|error| error.to_string())?)
    } else {
        None
    };
    for (index, (roi, scale, changed)) in steps.into_iter().enumerate() {
        let [x, y, width, height] = roi;
        let (op, params) = if changed {
            let (op, field, amount) = edit.ok_or("missing edit")?;
            if op == "shadhi" {
                history.set_enabled(op, true)?;
            }
            history.set_param(op, field, amount * index as f64)?;
            let state = history.effective(&Instance::base(op))?;
            (op, bytes_hex(&state.params))
        } else {
            ("-", "-".to_owned())
        };
        if mode == "plan" {
            use std::fmt::Write;
            writeln!(
                plan,
                "{x} {y} {width} {height} {:08x} {op} {params}",
                scale.to_bits()
            )?;
            continue;
        }
        println!("P844_BEGIN\t{index}");
        eprintln!("P844_BEGIN\t{index}");
        let trace = (mode == "proof" && env::var_os("P844_STAGE_TRACE").is_some())
            .then(|| dir.join(format!("lx-{index}")));
        if let Some(pipe) = &mut gpu {
            pipe.set_native_stage_trace(trace.clone());
        }
        let detail = x != 0 || y != 0;
        let [px, py] = [x.saturating_sub(32), y.saturating_sub(32)];
        let padded = [px, py, (x + width + 32).min(w) - px, (y + height + 32).min(h) - py];
        let use_window = detail && detail_window && mode != "reference";
        if use_window {
            println!("P844_CONTEXT\t{index}\t{},{},{},{}", padded[0], padded[1], padded[2], padded[3]);
        } else if detail {
            println!("P844_ROUTE\t{index}\tfull-frame-crop\t{w}x{h}");
        }
        let start = (mode == "sample").then(Instant::now);
        let image = if detail && !use_window {
            let full = if let Some(pipe) = &mut gpu {
                resident.render_shared(pipe, &source, &history, None, trace.clone())?
            } else {
                render_stock_cached_shared(&mut stock, &source, &history, None)?
            };
            std::sync::Arc::new(crop_rgba(&full, roi)?)
        } else if let Some(profile) = &mask_profile {
            let mut lab = if let Some(pipe) = &mut gpu {
                resident.render_lab(pipe, &source, &history)?
            } else {
                lx_pipe::raw_prefix::render_export_lab_with_resize_policy(&source, &history, |w, h| {
                    Ok(lx_op_finalscale::Roi::new(0, 0, w as i32, h as i32, 1.0))
                }, true)?
            };
            lx_op_colorout::process_in_place(profile, &mut lab.data).map_err(|error| error.to_string())?;
            std::sync::Arc::new(lab)
        } else if metric.starts_with("export") {
            let lab = if let Some(pipe) = &mut gpu {
                resident.render_lab(pipe, &source, &history)?
            } else {
                lx_pipe::raw_prefix::render_export_lab(&source, &history, |w, h| {
                    Ok(lx_op_finalscale::Roi::new(0, 0, w as i32, h as i32, 1.0))
                })?
            };
            let profile = lx_op_colorout::commit(
                lx_op_colorout::ProfileType::LinRec2020,
                lx_op_colorout::Intent::RelativeColorimetric,
            )
            .map_err(|error| error.to_string())?;
            let colorout_start = (mode == "sample").then(Instant::now);
            let mut data = vec![0.0; lab.data.len()];
            lx_op_colorout::process(&profile, &lab.data, &mut data, 4, lab.data.len() / 4)
                .map_err(|error| error.to_string())?;
            if let Some(colorout_start) = colorout_start {
                eprintln!(
                    "lx-pipe stage colorout {}x{} {:.5} ms",
                    lab.w,
                    lab.h,
                    colorout_start.elapsed().as_secs_f64() * 1e3
                );
            }
            std::sync::Arc::new(ImageF32 { data, ..lab })
        } else if let Some(pipe) = &mut gpu {
            if use_window {
                let image = resident.render_window(
                    pipe, &source, &history, padded, NativeGpuDisplay::default(),
                )?;
                std::sync::Arc::new(crop_rgba(&image, [x - px, y - py, width, height])?)
            } else {
                resident.render_shared(pipe, &source, &history, Some([bw, bh]), trace)?
            }
        } else if use_window {
            let image = stock.render_window(&source, &history, padded)?;
            std::sync::Arc::new(crop_rgba(&image, [x - px, y - py, width, height])?)
        } else if metric == "fit" && let Some(trace) = trace {
            let mut tap_result = Ok(());
            let image = lx_pipe::raw_prefix::render_stages(
                &source,
                &history,
                Some([bw, bh]),
                |operation, pixels| {
                    if tap_result.is_ok() && MODULES.contains(&operation) {
                        tap_result = fs::write(
                            trace.with_file_name(format!("lx-{index}-{operation}.f32")),
                            bytemuck::cast_slice(pixels),
                        );
                    }
                },
            )?;
            tap_result?;
            std::sync::Arc::new(image)
        } else {
            render_stock_cached_shared(&mut stock, &source, &history, Some([bw, bh]))?
        };
        if metric == "export-file" {
            if mask_profile.is_some() && let Some(start) = start {
                println!("P877_RENDER_NS\t{}", start.elapsed().as_nanos());
            }
            publish_tiff(&dir.join(format!("lx-{index}.tif")), &image)?;
        }
        let elapsed = start.map(|timer| timer.elapsed());
        if (image.w, image.h, image.channels) != (width, height, 4) {
            return Err(format!(
                "native output extent {}x{} differs from {width}x{height}",
                image.w, image.h
            )
            .into());
        }
        if metric != "export-file" {
            let prefix = if mode == "reference" { "ref-lx" } else { "lx" };
            write_frame(&dir.join(format!("{prefix}-{index}.f32")), &image)?;
        }
        println!(
            "P844_BOUNDARY\t{}\t{}",
            if metric.starts_with("export") {
                "export-pipe"
            } else {
                "host-float-window"
            },
            if backend == "gpu" {
                "readback-and-finish"
            } else {
                "host"
            }
        );
        println!(
            "P844_STEP\t{index}\t{backend}\t32\t{x},{y},{width},{height},{:08x}\t{}",
            scale.to_bits(),
            modules(&history, metric.starts_with("export"))?
        );
        println!(
            "P844_CACHE\t{index}\t{} {} {} {} {} {}",
            stock.raw_renders,
            stock.demosaic_renders,
            stock.prefix_renders,
            stock.suffix_renders,
            resident.mosaic_uploads(),
            resident.camera_renders()
        );
        if let Some(elapsed) = elapsed {
            println!("P844_TIME\t{index}\t{}", elapsed.as_nanos());
        }
    }
    if mode == "plan" {
        fs::write(dir.join("steps.txt"), plan)?;
    }
    Ok(())
}
