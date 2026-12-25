use lx_core::ImageF32;
use lx_history::{BlendParams, History, Instance, StoredForm};
use lx_pipe::{
    gpu::{Core, GpuPipe},
    raw_input::{RawSource, open},
    raw_prefix::{self, NativeGpuDisplay, NativeGpuSourceCache, StockCache},
    sharpening::{Output, Sharpening},
};
use std::{fs, io::Read, path::Path, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn crop(frame: &ImageF32, [x, y, w, h]: [u32; 4]) -> Result<ImageF32> {
    if frame.channels != 4 || x + w > frame.w || y + h > frame.h {
        return Err("crop outside the rendered extent".into());
    }
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let start = ((row * frame.w + x) * 4) as usize;
        data.extend_from_slice(&frame.data[start..start + (w * 4) as usize]);
    }
    Ok(ImageF32::new(w, h, 4, data)?)
}

fn save(dir: &Path, name: &str, frame: &ImageF32) -> Result<()> {
    fs::write(
        dir.join(format!("{name}.f32")),
        bytemuck::cast_slice(&frame.data),
    )?;
    println!("A_FRAME\t{name}\t{}\t{}", frame.w, frame.h);
    Ok(())
}

fn configure(source: &RawSource, variant: &str) -> Result<(History, Sharpening)> {
    let mut history = source.history(Default::default())?;
    history.set_param("demosaic", "cs_enabled", 0.0)?;
    history.set_param("colorout", "type", 4.0)?;
    history.set_param("colorout", "intent", 1.0)?;
    let sharpen = match variant {
        "default" | "masked" | "agx" | "filmic" | "mixer-1" | "mixer-2" | "mixer-4"
        | "mixer-8" | "resize-matrix" | "edge-repeat" => Sharpening::default(),
        "off" => Sharpening {
            amount: 0.0,
            ..Default::default()
        },
        "max" => Sharpening {
            amount: 150.0,
            radius: 3.0,
            detail: 100.0,
            masking: 100.0,
        },
        _ => return Err("unknown picture variant".into()),
    };
    if let Some(size) = variant.strip_prefix("mixer-") {
        let size: f64 = size.parse()?;
        history.add_module("colorequal")?;
        history.set_enabled("colorequal", true)?;
        for (field, value) in [
            ("chroma_size", size), ("param_size", size), ("use_filter", 1.0),
            ("sat_red", 1.25),
        ] {
            history.set_param("colorequal", field, value)?;
        }
    }
    if let Some(tone) = match variant {
        "agx" => Some("agx"),
        "filmic" => Some("filmicrgb"),
        _ => None,
    } {
        history.set_enabled("sigmoid", false)?;
        history.add_module(tone)?;
        history.set_enabled(tone, true)?;
    }
    if variant == "masked" {
        for (operation, field, value) in [
            ("colorbalancergb", "contrast", 0.12),
            ("colorbalancergb", "saturation_global", 0.14),
            ("shadhi", "shadows", 0.0),
            ("shadhi", "highlights", -18.0),
        ] {
            history.add_module(operation)?;
            history.set_enabled(operation, true)?;
            history.set_param(operation, field, value)?;
        }
        // Use the editor's circle and single-child group record formats.
        let circle = StoredForm {
            id: 101,
            kind: 1,
            name: "Circle".into(),
            version: 6,
            point_count: 1,
            points: [0.47_f32, 0.52, 0.22, 0.08]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect(),
            source: [0; 8],
        };
        let group = StoredForm {
            id: 102,
            kind: 4,
            name: "P8-44 circle".into(),
            version: 6,
            point_count: 1,
            points: [101_u32, 102, 3, 1.0_f32.to_bits()]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect(),
            source: [0; 8],
        };
        let mut blend = history.blend_params(&Instance::base("exposure"))?;
        blend.mask_mode = BlendParams::UNIFORM | BlendParams::DRAWN;
        blend.opacity = 70.0;
        blend.form_id = group.id;
        let id = history.add_masked_instance(
            "exposure",
            "P8-44 masked exposure".into(),
            None,
            &blend,
            &[circle, group],
        )?;
        history.set_instance_param(&id, "exposure", 0.4)?;
    }
    Ok((history, sharpen))
}

fn fallback() -> Result<Core> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: adapter.features() & wgpu::Features::SHADER_F64,
        required_limits: adapter.limits(),
        ..Default::default()
    }))?;
    println!("A_FALLBACK features={:?}", device.features());
    Ok(Core::from_device(device, queue, adapter.get_info()))
}

fn export(
    source: &RawSource,
    history: &History,
    gpu: Option<&mut GpuPipe>,
    extent: [u32; 2],
    scale: f64,
    fixed_long: bool,
) -> Result<ImageF32> {
    let mut edit = history.clone();
    edit.add_module("finalscale")?;
    edit.set_enabled("finalscale", true)?;

    let geometry = |w: u32, h: u32| {
        let scale = if fixed_long { 2048.0 / f64::from(w.max(h)) } else { scale };
        lx_op_finalscale::Roi::new(0, 0, (f64::from(w) * scale).floor() as i32,
                                   (f64::from(h) * scale).floor() as i32, scale as f32)
    };
    let lab = if let Some(gpu) = gpu {
        #[cfg(feature = "final")]
        {
            let lab = raw_prefix::render_gpu_lab(gpu, source, &edit)?;
            raw_prefix::resize_export_lab(lab, |fw, fh| Ok(geometry(fw, fh)))?
        }
        #[cfg(not(feature = "final"))]
        {
            let roi = geometry(extent[0], extent[1]);
            raw_prefix::render_gpu_lab(gpu, source, &edit,
                (scale != 1.0 || fixed_long).then_some((roi.width as u32, roi.height as u32, roi.scale)))?
        }
    } else {
        let roi = |fw, fh| Ok(geometry(fw, fh));
        #[cfg(feature = "final")]
        {
            raw_prefix::render_export_lab_with_resize_policy(source, &edit, roi, true)?
        }
        #[cfg(not(feature = "final"))]
        {
            raw_prefix::render_export_lab_stages_with_resize_policy(source, &edit, roi, true, |_, _| {})?
        }
    };
    let profile = lx_op_colorout::commit(
        lx_op_colorout::ProfileType::LinRec2020,
        lx_op_colorout::Intent::RelativeColorimetric,
    )?;
    let mut data = vec![0.0; lab.data.len()];
    lx_op_colorout::process(&profile, &lab.data, &mut data, 4, lab.data.len() / 4)?;
    Ok(ImageF32 { data, ..lab })
}

#[cfg(feature = "round6")]
fn texture_bytes(core: &Core, texture: &wgpu::Texture, rect: [u32; 4]) -> Result<Vec<u8>> {
    let [x, y, w, h] = rect;
    let stride = (w * 4).div_ceil(256) * 256;
    let buf = core.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("P8-44 published region proof"),
        size: u64::from(stride) * u64::from(h),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = core.device.create_command_encoder(&Default::default());
    let mut origin = texture.as_image_copy();
    origin.origin = wgpu::Origin3d { x, y, z: 0 };
    encoder.copy_texture_to_buffer(
        origin,
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    let submission = core.queue.submit([encoder.finish()]);
    let (send, receive) = std::sync::mpsc::channel();
    buf.slice(..).map_async(wgpu::MapMode::Read, move |status| {
        let _ = send.send(status);
    });
    core.device.poll(wgpu::PollType::Wait {
        submission_index: Some(submission),
        timeout: Some(Duration::from_secs(10)),
    })?;
    receive.recv_timeout(Duration::from_secs(10))??;
    let view = buf.slice(..).get_mapped_range()?;
    Ok(view
        .chunks_exact(stride as usize)
        .flat_map(|row| row[..(w * 4) as usize].iter().copied())
        .collect())
}

fn compare(a: &Path, b: &Path, width: usize, bit_exact: bool) -> Result<()> {
    let mut a = fs::File::open(a)?;
    let mut b = fs::File::open(b)?;
    let bytes = a.metadata()?.len() as usize;
    if width == 0 || bytes == 0 || bytes % (16 * width) != 0 || bytes as u64 != b.metadata()?.len()
    {
        return Err("comparison extents differ".into());
    }
    let height = bytes / (16 * width);
    let mut left = [0u8; 65536];
    let mut right = [0u8; 65536];
    let (mut rgb_bits, mut alpha_bits, mut over, mut max_code, mut depth) = (0, 0, 0, 0, 0);
    let mut maximum = 0.0f64;
    for offset in (0..bytes).step_by(left.len()) {
        let count = (bytes - offset).min(left.len());
        a.read_exact(&mut left[..count])?;
        b.read_exact(&mut right[..count])?;
        for (index, (old, new)) in left[..count]
            .chunks_exact(4)
            .zip(right[..count].chunks_exact(4))
            .enumerate()
        {
            if index % 4 == 3 {
                alpha_bits += usize::from(old != new);
                continue;
            }
            rgb_bits += usize::from(old != new);
            let old = f32::from_le_bytes(old.try_into()?);
            let new = f32::from_le_bytes(new.try_into()?);
            if !old.is_finite() || !new.is_finite() {
                return Err("nonfinite RGB".into());
            }
            let difference = (f64::from(old) - f64::from(new)).abs();
            maximum = maximum.max(difference);
            let code = |v: f32| (f64::from(v).clamp(0.0, 1.0) * 65535.0).round() as u16;
            max_code = max_code.max(code(old).abs_diff(code(new)));
            if difference > 1e-5 {
                over += 1;
                let pixel = (offset / 16) + index / 4;
                let (x, y) = (pixel % width, pixel / width);
                depth = depth.max(x.min(width - x - 1).min(y.min(height - y - 1)));
            }
        }
    }
    println!(
        "A_COMPARE pixels={} rgb_unequal_bits={rgb_bits} alpha_unequal_bits={alpha_bits} \
              over_1e-5={over} max_abs={maximum:.9e} max_code16={max_code} max_depth={depth}",
        bytes / 16
    );
    if (bit_exact && rgb_bits + alpha_bits != 0) || (!bit_exact && over != 0 && max_code > 1) {
        return Err("picture gate failed".into());
    }
    Ok(())
}

// Mirrors the work/publish geometry in lx-app worker/native.rs. The integer
// visible rectangle is the common comparison even when the pan margins differ.
fn detail_geometry(
    visible: [u32; 4],
    full: [u32; 2],
    xtrans: bool,
    gpu: bool,
    loupe: bool,
) -> ([u32; 4], [u32; 4]) {
    let mut work = [0; 4];
    let mut publish = [0; 4];
    for axis in 0..2 {
        let extent = full[axis];
        let low = visible[axis];
        let width = visible[axis + 2];
        let high = low + width;
        let (origin, end, start, limit) = if cfg!(feature = "round6") && (xtrans || gpu) {
            let (grid, halo) = if xtrans { (96, 64) } else { (736, 48) };
            let pad = width.div_ceil(if loupe { 4 } else { 12 });
            let origin = low.saturating_sub(halo + 2) / grid * grid;
            let start = low
                .saturating_sub(pad)
                .max(if origin == 0 { 0 } else { origin + halo });
            let end = (high + pad).min(extent);
            let limit = if xtrans {
                (end + halo).min(extent)
            } else {
                ((end + 36).saturating_sub(10).div_ceil(92) * 92 + 20).min(extent)
            };
            (origin, end, start, limit)
        } else {
            let pad = width.div_ceil(4);
            let start = low.saturating_sub(pad);
            let end = (high + pad).min(extent);
            let origin = start.saturating_sub(144) / 736 * 736;
            (origin, end, start, (end + 144).min(extent))
        };
        work[axis] = origin;
        work[axis + 2] = limit - origin;
        publish[axis] = start;
        publish[axis + 2] = end - start;
    }
    (work, publish)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [mode, left, right, width, gate] = args.as_slice()
        && mode == "compare"
    {
        return compare(
            Path::new(left),
            Path::new(right),
            width.parse()?,
            gate == "bits",
        );
    }
    let [photo, directory, backend, variant] = args.as_slice() else {
        return Err("usage: RAW DIRECTORY cpu|gpu|fallback default|off|max|masked".into());
    };
    if lx_par::threads() != 32 {
        return Err("expected 32 workers".into());
    }
    let dir = Path::new(directory);
    let source = open(Path::new(photo), 32)?;
    let [left, top, right, bottom] = source.input.crop;
    let w = source.input.width - left - right;
    let h = source.input.height - top - bottom;
    let (history, sharpen) = configure(&source, if variant == "masked-export-only" { "masked" } else { variant })?;
    let mut stock = StockCache::default();
    let mut resident = NativeGpuSourceCache::default();
    let core = match backend.as_str() {
        "cpu" => None,
        "gpu" => Some(Core::headless_vulkan()?),
        "fallback" => Some(fallback()?),
        _ => return Err("unknown picture backend".into()),
    };
    let mut gpu = core.clone().map(GpuPipe::with_core).transpose()?;
    let display = NativeGpuDisplay {
        sharpening: Some((sharpen, Output::Image)),
        scale: NativeGpuDisplay::PHOTO_SCALE,
        ..Default::default()
    };
    let masked = variant == "masked";
    let mut failures = 0;
    let mut run = |name: &str, task: &mut dyn FnMut() -> Result<()>| {
        if let Err(error) = task() {
            failures += 1;
            println!("A_ERROR\t{name}\t{error}");
        }
    };
    let export_only = matches!(variant.as_str(), "edge-repeat" | "masked-export-only");
    if !export_only { run("fit", &mut || {
        let bounds = Some([1169, 782]);
        let fit = if let Some(pipe) = &mut gpu {
            if masked {
                resident.render_shared_drawn_display(pipe, &source, &history, bounds, display)?
            } else {
                resident.render_shared_display(pipe, &source, &history, bounds, display)?
            }
        } else {
            let frame =
                raw_prefix::render_stock_cached_shared(&mut stock, &source, &history, bounds)?;
            let scale = NativeGpuDisplay::photo_scale((frame.w, frame.h), (w, h));
            std::sync::Arc::new(sharpen.render_rec2020(&frame, scale, Output::Image))
        };
        save(dir, "fit", &fit)
    }); }
    let export_sizes = if variant == "masked-export-only" {
        vec![("export-full", 1.0)]
    } else if variant == "edge-repeat" {
        vec![("export-031", 0.31), ("export-2048", 1.0)]
    } else if variant == "resize-matrix" {
        vec![("export-full", 1.0), ("export-025", 0.25), ("export-031", 0.31),
             ("export-050", 0.5), ("export-075", 0.75), ("export-2048", 1.0)]
    } else {
        vec![("export-full", 1.0), ("export-resized", 0.5)]
    };
    for (name, scale) in export_sizes {
        run(name, &mut || {
            save(
                dir,
                name,
                &export(&source, &history, gpu.as_mut(), [w, h], scale, name == "export-2048")?,
            )
        });
    }
    if export_only {
        return if failures == 0 { Ok(()) } else { Err(format!("{failures} edge render errors").into()) };
    }
    let mut full = None;
    #[cfg(feature = "round6")]
    let mut surface = None;
    run("full-reference", &mut || {
        let frame = if let Some(pipe) = &mut gpu {
            #[cfg(feature = "round6")]
            {
                resident.render_resident_display(pipe, &source, &history, None, masked, display)?;
                pipe.ensure_native_display()?;
                surface = Some(pipe.display_texture()?);
                std::sync::Arc::new(pipe.read_native_linear_rec2020()?)
            }
            #[cfg(not(feature = "round6"))]
            {
                if masked {
                    resident.render_shared_drawn_display(pipe, &source, &history, None, display)?
                } else {
                    resident.render_shared_display(pipe, &source, &history, None, display)?
                }
            }
        } else {
            let frame =
                raw_prefix::render_stock_cached_shared(&mut stock, &source, &history, None)?;
            std::sync::Arc::new(sharpen.render_rec2020(&frame, 1.0, Output::Image))
        };
        full = Some(frame);
        Ok(())
    });
    if let Some(full) = full {
        if variant == "max" || variant == "default" {
            // Capture-sharpened export takes the app's full linear Rec.2020
            // Develop path. Own-size Rec.2020 export publishes it unchanged.
            run("export-sharpened-full", &mut || save(dir, "export-sharpened-full", &full));
        }
        let (w, h) = (full.w, full.h);
        let positions = [
            ("zoom-centre", w / 2 - 192, h / 2 - 128),
            ("zoom-tl", 0, 0),
            ("zoom-tr", w - 384, 0),
            ("zoom-bl", 0, h - 256),
            ("zoom-br", w - 384, h - 256),
            ("pan-before", 575, 575),
            ("pan-after", 577, 577),
            ("pan-bayer-before", 735, 735),
            ("pan-bayer-after", 737, 737),
            ("loupe-left", 0, h / 2 - 128),
            ("loupe-right", w - 384, h / 2 - 128),
            ("loupe-top", w / 2 - 192, 0),
            ("loupe-bottom", w / 2 - 192, h - 256),
        ];

        for (name, x, y) in positions {
            run(name, &mut || {
                let roi = [x, y, 384, 256];
                let reference = crop(&full, roi)?;
                save(dir, &format!("{name}-full-crop"), &reference)?;
                if !raw_prefix::supports_detail_window(&source, &history) {
                    println!("A_ROUTE\t{name}\tfull-frame-fallback");
                    return save(dir, name, &reference);
                }
                let (window, published) = detail_geometry(
                    roi,
                    [w, h],
                    source.input.xtrans.is_some(),
                    gpu.is_some(),
                    name.starts_with("loupe"),
                );
                let [left, top, _, _] = window;
                let [px, py, pw, ph] = published;
                let image = if let Some(pipe) = &mut gpu {
                    #[cfg(feature = "round6")]
                    {
                        let core = core.as_ref().ok_or("no GPU texture device")?;
                        let (texture, read) = resident
                            .resident_detail(pipe, &source, &history, window, published, display)?;
                        if let Some(full_texture) = &surface {
                            let expected = texture_bytes(core, full_texture, published)?;
                            let actual = texture_bytes(core, &texture, [0, 0, pw, ph])?;
                            let unequal =
                                expected.iter().zip(&actual).filter(|(a, b)| a != b).count();
                            let max = expected
                                .iter()
                                .zip(&actual)
                                .map(|(a, b)| a.abs_diff(*b))
                                .max()
                                .unwrap();
                            println!("A_TEXTURE\t{name}\t{}\t{unequal}\t{max}", actual.len());
                        }
                        read()?
                    }
                    #[cfg(not(feature = "round6"))]
                    {
                        let frame =
                            resident.render_window(pipe, &source, &history, window, display)?;
                        crop(&frame, [px - left, py - top, pw, ph])?
                    }
                } else {
                    let buffer = stock.render_window(&source, &history, window)?;
                    let sharpened = sharpen.render_rec2020(&buffer, 1.0, Output::Image);
                    crop(&sharpened, [px - left, py - top, pw, ph])?
                };
                println!(
                    "A_ROUTE\t{name}\tcontext={window:?} published={published:?} visible={roi:?}"
                );
                save(
                    dir,
                    &format!("{name}-published-full-crop"),
                    &crop(&full, published)?,
                )?;
                save(dir, &format!("{name}-published"), &image)?;
                save(dir, name, &crop(&image, [x - px, y - py, 384, 256])?)
            });
        }
    }
    if failures != 0 {
        return Err(format!("{failures} picture render errors").into());
    }
    Ok(())
}
