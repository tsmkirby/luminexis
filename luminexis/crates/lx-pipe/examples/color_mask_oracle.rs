// SPDX-License-Identifier: GPL-3.0-or-later
//! Offscreen color and mask comparisons with shipped darktable CPU captures.

use lx_blend::{Roi, lab::MaskSettings, ranges::Parameters};
use lx_pipe::gpu::{ColorMaskKernels, ColorMaskRegion, Core};
use wgpu::util::DeviceExt;

fn words(bytes: &mut &[u8], count: usize) -> Vec<u32> {
    bytes
        .split_off(..count * 4)
        .unwrap()
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .collect()
}

fn word(bytes: &mut &[u8]) -> u32 {
    u32::from_le_bytes(bytes.split_off(..4).unwrap().try_into().unwrap())
}

fn upload(core: &Core, bytes: &[u8]) -> wgpu::Buffer {
    core.device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        })
}

fn buffer(core: &Core, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    core.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage,
        mapped_at_creation: false,
    })
}

#[derive(Default)]
struct Score {
    cases: usize,
    samples: usize,
    exact: usize,
    max_error: f32,
    failures: usize,
    first_failure: Option<String>,
}

impl Score {
    fn compare(
        &mut self,
        core: &Core,
        encoder: wgpu::CommandEncoder,
        staging: &wgpu::Buffer,
        reference: &[u8],
    ) {
        core.queue.submit([encoder.finish()]);
        let slice = staging.slice(..);
        let (send, receive) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |status| {
            send.send(status).unwrap()
        });
        core.wait();
        receive.recv().unwrap().unwrap();
        {
            let mapped = slice.get_mapped_range().unwrap();
            assert_eq!(mapped.len(), reference.len());
            for (i, (actual, expected)) in mapped
                .chunks_exact(4)
                .zip(reference.chunks_exact(4))
                .enumerate()
            {
                let actual = f32::from_le_bytes(actual.try_into().unwrap());
                let expected = f32::from_le_bytes(expected.try_into().unwrap());
                let error = (actual - expected).abs();
                if !(error <= 1e-5) {
                    self.failures += 1;
                    if self.first_failure.is_none() {
                        self.first_failure = Some(format!(
                            "case {}, sample {i}: {actual} vs {expected} ({error})",
                            self.cases
                        ));
                    }
                }
                self.max_error = self.max_error.max(error);
                self.exact += usize::from(actual.to_bits() == expected.to_bits());
            }
        }
        staging.unmap();
        self.cases += 1;
        self.samples += reference.len() / 4;
    }

    fn report(&self, label: &str) {
        println!(
            "{label}: {} cases, {} samples, {} exact, maximum absolute error {}",
            self.cases, self.samples, self.exact, self.max_error
        );
        assert_eq!(
            self.failures,
            0,
            "{label}: {}",
            self.first_failure.as_deref().unwrap_or("")
        );
    }
}

fn color(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8]) {
    use lx_blend::mask_profile::{InputCurve, MaskProfile};
    let rgb = bytes.starts_with(b"LXC3");
    let masks = bytes.starts_with(b"LXM1") || rgb;
    assert!(masks || bytes.starts_with(b"LXC2"));
    bytes = &bytes[4..];
    let space = word(&mut bytes);
    if rgb {
        assert!(space <= 1);
    } else {
        assert_eq!(space, if masks { 2 } else { 0 });
    }
    let shapes = word(&mut bytes);
    let rgb_profile = if rgb {
        assert_eq!(word(&mut bytes), 1);
        let kind = word(&mut bytes);
        let tables;
        let profile = if kind == 0 {
            None
        } else {
            assert!(kind <= 2);
            let matrix =
                std::array::from_fn(|_| std::array::from_fn(|_| f32::from_bits(word(&mut bytes))));
            tables = std::array::from_fn::<_, 3, _>(|_| {
                std::array::from_fn::<_, 8, _>(|_| f32::from_bits(word(&mut bytes)))
            });
            let coefficients: [[f32; 3]; 3] =
                std::array::from_fn(|_| std::array::from_fn(|_| f32::from_bits(word(&mut bytes))));
            let curves = std::array::from_fn(|i| {
                if kind == 2 {
                    InputCurve::new(&tables[i], coefficients[i])
                } else {
                    None
                }
            });
            Some(MaskProfile::new(matrix, curves))
        };
        Some(ColorMaskKernels::prepare_rgb_profile(
            &core.device,
            profile.as_ref(),
        ))
    } else {
        None
    };
    let boosts = std::array::from_fn(|_| f32::from_bits(word(&mut bytes)));
    let mut score = Score::default();
    for _ in 0..shapes {
        let [width, height, x, y, iw, ih, cases] = std::array::from_fn(|_| word(&mut bytes));
        let count = (width * height) as usize;
        let region = ColorMaskRegion {
            extent: [width, height],
            input_offset: [x, y],
            input_stride: iw,
            output_stride: width,
        };
        let input = upload(core, bytes.split_off(..(iw * ih * 16) as usize).unwrap());
        let processed = upload(core, bytes.split_off(..count * 16).unwrap());
        let form = upload(core, bytes.split_off(..count * 4).unwrap());
        let size = count * if masks { 4 } else { 16 };
        let result = buffer(
            core,
            size as u64,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let staging = buffer(
            core,
            size as u64,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        for _ in 0..cases {
            let [flags, mode, combine, opacity] = std::array::from_fn(|_| word(&mut bytes));
            let mut encoder = core.device.create_command_encoder(&Default::default());
            if masks {
                let points = std::array::from_fn(|_| {
                    std::array::from_fn(|_| f32::from_bits(word(&mut bytes)))
                });
                let ranges = Parameters {
                    flags,
                    points,
                    boosts,
                };
                let settings = MaskSettings {
                    opacity_percent: f32::from_bits(opacity),
                    conditional: mode & 4 != 0,
                    inclusive: combine & 2 != 0,
                    invert: combine & 1 != 0,
                };
                if let Some(profile) = &rgb_profile {
                    kernels
                        .rgb_mask(
                            &core.device,
                            &mut encoder,
                            region,
                            &ranges,
                            settings,
                            profile,
                            space == 0,
                            &input,
                            &processed,
                            &form,
                            &result,
                        )
                        .unwrap();
                } else {
                    kernels.lab_mask(
                        &core.device,
                        &mut encoder,
                        region,
                        &ranges,
                        settings,
                        &input,
                        &processed,
                        &form,
                        &result,
                    );
                }
            } else if flags & 255 == 0x18 && mode == 0 {
                kernels.scene_normal(
                    &core.device,
                    &mut encoder,
                    region,
                    flags >> 31 != 0,
                    combine != 0,
                    &input,
                    &processed,
                    &form,
                    &result,
                );
            } else {
                bytes.split_off(..size).unwrap();
                continue;
            }
            let reference = bytes.split_off(..size).unwrap();
            encoder.copy_buffer_to_buffer(&result, 0, &staging, 0, size as u64);
            score.compare(core, encoder, &staging, reference);
        }
    }
    assert!(bytes.is_empty());
    score.report(if rgb && space == 0 {
        "Scene RGB parametric mask"
    } else if rgb {
        "Display RGB parametric mask"
    } else if masks {
        "Lab parametric mask"
    } else {
        "Scene RGB Normal"
    });
}

fn tone(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8]) {
    assert_eq!(bytes.split_off(..4).unwrap(), b"LXR2");
    let mut score = Score::default();
    let mut blur_score = Score::default();
    for _ in 0..word(&mut bytes) {
        let [width, height, scale] = std::array::from_fn(|_| word(&mut bytes));
        let roi = Roi {
            x: 0,
            y: 0,
            width: width as usize,
            height: height as usize,
            scale: f32::from_bits(scale),
        };
        let count = roi.width * roi.height;
        let base: Vec<_> = words(&mut bytes, count)
            .into_iter()
            .map(f32::from_bits)
            .collect();
        let blurred = bytes.split_off(..count * 4).unwrap();
        bytes.split_off(..13 * count * 4).unwrap();
        let size = (count * 4) as u64;
        let staging = buffer(
            core,
            size,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        let scratch = buffer(core, size, wgpu::BufferUsages::STORAGE);
        let mask = upload(core, bytemuck::cast_slice(&base));
        let mut encoder = core.device.create_command_encoder(&Default::default());
        kernels
            .blur(
                &core.device,
                &mut encoder,
                [width, height],
                2.375 * roi.scale,
                &mask,
                &scratch,
            )
            .unwrap();
        encoder.copy_buffer_to_buffer(&mask, 0, &staging, 0, size);
        blur_score.compare(core, encoder, &staging, blurred);
        for (i, (brightness, opacity)) in [0.0, 0.435, -0.742, 1.0, -1.0, 0.0, 0.93]
            .into_iter()
            .zip([77.17, 59.3, 92.7, 100.0, 100.0, 0.01, 0.009])
            .enumerate()
        {
            let mut current = base.clone();
            if i == 6 {
                current.fill(0.0);
            } else {
                lx_blend::raw::prepare_mask(&mut current, opacity, i == 0 || i == 2);
            }
            // Keep the independent tone gate and exercise the resident blur-to-tone chain.
            if i == 1 {
                let chain = upload(core, bytemuck::cast_slice(&current));
                let mut encoder = core.device.create_command_encoder(&Default::default());
                kernels
                    .blur(
                        &core.device,
                        &mut encoder,
                        [width, height],
                        2.375 * roi.scale,
                        &chain,
                        &scratch,
                    )
                    .unwrap();
                kernels.tone(
                    &core.device,
                    &mut encoder,
                    [width, height],
                    -0.667,
                    brightness,
                    opacity,
                    &chain,
                );
                encoder.copy_buffer_to_buffer(&chain, 0, &staging, 0, size);
                blur_score.compare(core, encoder, &staging, &bytes[..size as usize]);
                lx_blend::refinement::blur(&mut current, roi, 2.375, 1.0).unwrap();
            }
            let mask = upload(core, bytemuck::cast_slice(&current));
            let mut encoder = core.device.create_command_encoder(&Default::default());
            kernels.tone(
                &core.device,
                &mut encoder,
                [width, height],
                if i & 1 != 0 { -0.667 } else { 0.213 },
                brightness,
                opacity,
                &mask,
            );
            encoder.copy_buffer_to_buffer(&mask, 0, &staging, 0, size);
            score.compare(
                core,
                encoder,
                &staging,
                bytes.split_off(..size as usize).unwrap(),
            );
        }
        bytes.split_off(..4 * count * 4).unwrap();
    }
    assert!(bytes.is_empty());
    score.report("Mask tone");
    blur_score.report("Mask blur and resident blur-to-tone");
}

fn circle(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8]) {
    use lx_blend::drawn::circle::Circle;
    assert_eq!(bytes.split_off(..4).unwrap(), b"LXD1");
    let image = std::array::from_fn(|_| word(&mut bytes));
    let [shapes, tiles, transforms] = std::array::from_fn(|_| word(&mut bytes));
    let mut score = Score::default();
    for transform in 0..transforms {
        for _ in 0..shapes {
            let [x, y, radius, feather] = std::array::from_fn(|_| f32::from_bits(word(&mut bytes)));
            let circle = Circle {
                center: [x, y],
                radius,
                feather,
            };
            let [_, _, width, height] = std::array::from_fn(|_| word(&mut bytes));
            bytes.split_off(..(width * height * 4) as usize).unwrap();
            for _ in 0..tiles {
                let [x, y, width, height, scale] = std::array::from_fn(|_| word(&mut bytes));
                let size = u64::from(width) * u64::from(height) * 4;
                let reference = bytes.split_off(..size as usize).unwrap();
                if transform != 0 {
                    continue;
                }
                let roi = Roi {
                    x: x as i32,
                    y: y as i32,
                    width: width as usize,
                    height: height as usize,
                    scale: f32::from_bits(scale),
                };
                let mask = buffer(
                    core,
                    size,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                );
                let staging = buffer(
                    core,
                    size,
                    wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                );
                let mut encoder = core.device.create_command_encoder(&Default::default());
                kernels
                    .circle(&core.device, &mut encoder, circle, image, roi, &mask)
                    .unwrap();
                encoder.copy_buffer_to_buffer(&mask, 0, &staging, 0, size);
                score.compare(core, encoder, &staging, reference);
            }
        }
    }
    assert!(bytes.is_empty());
    score.report("Circle ROI with identity transform");
}

fn bench_circle(core: &Core, kernels: &ColorMaskKernels) {
    use lx_blend::drawn::circle::Circle;
    let roi = Roi {
        x: 0,
        y: 0,
        width: 2048,
        height: 1536,
        scale: 1.0,
    };
    let circle = Circle {
        center: [0.4375, 0.625],
        radius: 0.39,
        feather: 0.08,
    };
    let mask = buffer(
        core,
        (roi.width * roi.height * 4) as u64,
        wgpu::BufferUsages::STORAGE,
    );
    let mut times = Vec::new();
    for i in 0..26 {
        let start = std::time::Instant::now();
        let mut encoder = core.device.create_command_encoder(&Default::default());
        kernels
            .circle(&core.device, &mut encoder, circle, [2048, 1536], roi, &mask)
            .unwrap();
        core.queue.submit([encoder.finish()]);
        core.wait();
        if i >= 5 {
            times.push(start.elapsed());
        }
    }
    times.sort_unstable();
    println!(
        "WGSL circle ROI: {:.3} ms",
        times[10].as_secs_f64() * 1000.0
    );
}

fn gaussian(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8], bench: bool) {
    assert_eq!(bytes.split_off(..4).unwrap(), b"LXGB");
    let mut score = Score::default();
    for _ in 0..word(&mut bytes) {
        let extent = [word(&mut bytes), word(&mut bytes)];
        let sigma = f32::from_bits(word(&mut bytes));
        let size = u64::from(extent[0]) * u64::from(extent[1]) * 4;
        let input = bytes.split_off(..size as usize).unwrap();
        let reference = bytes.split_off(..size as usize).unwrap();
        let usage = wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST;
        let mask = buffer(core, size, usage);
        let scratch = buffer(core, size, wgpu::BufferUsages::STORAGE);
        let staging = buffer(
            core,
            size,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        if bench {
            let mut gpu = Vec::new();
            let mut cpu = Vec::new();
            let original: Vec<_> = input
                .chunks_exact(4)
                .map(|word| f32::from_le_bytes(word.try_into().unwrap()))
                .collect();
            let roi = Roi {
                x: 0,
                y: 0,
                width: extent[0] as usize,
                height: extent[1] as usize,
                scale: 1.0,
            };
            let mut working = original.clone();
            for run in 0..26 {
                working.copy_from_slice(&original);
                let start = std::time::Instant::now();
                lx_blend::refinement::blur(&mut working, roi, sigma, 1.0).unwrap();
                let cpu_time = start.elapsed();
                core.queue.write_buffer(&mask, 0, input);
                core.queue.submit([]);
                core.wait();
                let start = std::time::Instant::now();
                let mut encoder = core.device.create_command_encoder(&Default::default());
                kernels
                    .blur(&core.device, &mut encoder, extent, sigma, &mask, &scratch)
                    .unwrap();
                core.queue.submit([encoder.finish()]);
                core.wait();
                if run >= 5 {
                    cpu.push(cpu_time);
                    gpu.push(start.elapsed());
                }
            }
            cpu.sort_unstable();
            gpu.sort_unstable();
            println!(
                "Mask Gaussian CPU {:.3} ms, resident WGSL {:.3} ms",
                cpu[10].as_secs_f64() * 1000.0,
                gpu[10].as_secs_f64() * 1000.0
            );
        }
        core.queue.write_buffer(&mask, 0, input);
        let mut encoder = core.device.create_command_encoder(&Default::default());
        kernels
            .blur(&core.device, &mut encoder, extent, sigma, &mask, &scratch)
            .unwrap();
        encoder.copy_buffer_to_buffer(&mask, 0, &staging, 0, size);
        score.compare(core, encoder, &staging, reference);
    }
    assert!(bytes.is_empty());
    score.report("Mask Gaussian against shipped OpenCL");
}

fn blend_cl(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8], bench: bool) {
    use lx_blend::ColorSpace;
    let space = match bytes.split_off(..4).unwrap() {
        b"LXSC" => ColorSpace::SceneRgb,
        b"LXLC" => ColorSpace::Lab,
        b"LXDC" => ColorSpace::DisplayRgb,
        _ => unreachable!(),
    };
    let [width, height, x, y, iw, ih, cases] = std::array::from_fn(|_| word(&mut bytes));
    let pixels = (width * height) as usize;
    let size = pixels * 16;
    let region = ColorMaskRegion {
        extent: [width, height],
        input_offset: [x, y],
        input_stride: iw,
        output_stride: width,
    };
    let input = upload(core, bytes.split_off(..(iw * ih * 16) as usize).unwrap());
    let processed = upload(core, bytes.split_off(..size).unwrap());
    let weights = upload(core, bytes.split_off(..pixels * 4).unwrap());
    let output = buffer(
        core,
        size as u64,
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    );
    let staging = buffer(
        core,
        size as u64,
        wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
    );
    let mut score = Score::default();
    for _ in 0..cases {
        let settings = lx_blend::scene::Settings {
            mode: lx_blend::BlendMode::from_bits(word(&mut bytes)),
            exposure: f32::from_bits(word(&mut bytes)),
            inherit_mask_display: word(&mut bytes) != 0,
        };
        if bench {
            assert_eq!(cases, 1);
            let mut times = Vec::new();
            for run in 0..26 {
                let start = std::time::Instant::now();
                let mut encoder = core.device.create_command_encoder(&Default::default());
                kernels.color_blend(
                    &core.device,
                    &mut encoder,
                    region,
                    space,
                    settings,
                    &input,
                    &processed,
                    &weights,
                    &output,
                );
                core.queue.submit([encoder.finish()]);
                core.wait();
                if run >= 5 {
                    times.push(start.elapsed());
                }
            }
            times.sort_unstable();
            println!(
                "{space:?} Normal {width}x{height}: WGSL median {:.3} ms",
                times[10].as_secs_f64() * 1000.0
            );
        }
        let mut encoder = core.device.create_command_encoder(&Default::default());
        kernels.color_blend(
            &core.device,
            &mut encoder,
            region,
            space,
            settings,
            &input,
            &processed,
            &weights,
            &output,
        );
        encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, size as u64);
        score.compare(core, encoder, &staging, bytes.split_off(..size).unwrap());
    }
    assert!(bytes.is_empty());
    score.report(&format!("{space:?} selectors against shipped OpenCL"));
}

fn gradient(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8]) {
    use lx_blend::drawn::{PointTransform, gradient::Gradient};
    struct Backtransform {
        kind: u32,
        image: [u32; 2],
    }
    impl PointTransform for Backtransform {
        fn forward(&self, _: &mut [[f32; 2]]) -> bool {
            unreachable!("the gradient ROI only backtransforms its grid");
        }

        fn backward(&self, points: &mut [[f32; 2]]) -> bool {
            if self.kind == 3 {
                lx_op_flip::distort_backtransform(
                    lx_op_flip::orientation::ROTATE_CCW_90_DEG,
                    self.image[0] as i32,
                    self.image[1] as i32,
                    points.as_flattened_mut(),
                );
            } else {
                for point in points {
                    let [x, y] = *point;
                    *point = match self.kind {
                        0 => [x, y],
                        1 => [x + 42.25, y + 27.125],
                        _ => [160.0 - y, x - 17.5],
                    };
                }
            }
            true
        }
    }

    assert_eq!(bytes.split_off(..4).unwrap(), b"LXT1");
    let image = std::array::from_fn(|_| word(&mut bytes));
    let [shapes, tiles, transforms] = std::array::from_fn(|_| word(&mut bytes));
    let mut score = Score::default();
    for kind in 0..transforms {
        let transform = Backtransform { kind, image };
        for _ in 0..shapes {
            let [x, y, rotation_degrees, compression, curvature] =
                std::array::from_fn(|_| f32::from_bits(word(&mut bytes)));
            let gradient = Gradient {
                anchor: [x, y],
                rotation_degrees,
                compression,
                curvature,
                sigmoidal: word(&mut bytes) != 0,
            };
            let [_, _, width, height] = std::array::from_fn(|_| word(&mut bytes));
            bytes.split_off(..(width * height * 4) as usize).unwrap();
            for _ in 0..tiles {
                let [x, y, width, height, scale] = std::array::from_fn(|_| word(&mut bytes));
                let size = u64::from(width) * u64::from(height) * 4;
                let roi = Roi {
                    x: x as i32,
                    y: y as i32,
                    width: width as usize,
                    height: height as usize,
                    scale: f32::from_bits(scale),
                };
                let mask = buffer(
                    core,
                    size,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                );
                let staging = buffer(
                    core,
                    size,
                    wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                );
                let mut encoder = core.device.create_command_encoder(&Default::default());
                kernels
                    .gradient(
                        &core.device,
                        &mut encoder,
                        gradient,
                        image,
                        roi,
                        &transform,
                        &mask,
                    )
                    .unwrap();
                encoder.copy_buffer_to_buffer(&mask, 0, &staging, 0, size);
                score.compare(
                    core,
                    encoder,
                    &staging,
                    bytes.split_off(..size as usize).unwrap(),
                );
            }
        }
    }
    assert!(bytes.is_empty());
    score.report("Gradient ROI with four point transforms");
}

fn detail_cl(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8]) {
    assert_eq!(bytes.split_off(..4).unwrap(), b"LXDT");
    let cases = word(&mut bytes);
    let mut scores = std::array::from_fn::<_, 5, _>(|_| Score::default());
    for _ in 0..cases {
        let extent = std::array::from_fn(|_| word(&mut bytes));
        let size = (extent[0] * extent[1] * 4) as usize;
        let image = upload(core, bytes.split_off(..4 * size).unwrap());
        let region = ColorMaskRegion {
            extent,
            input_offset: [0, 0],
            input_stride: extent[0],
            output_stride: extent[0],
        };
        let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC;
        let planes = std::array::from_fn::<_, 4, _>(|_| buffer(core, size as u64, usage));
        let [luminance, scharr, response, detail] = &planes;
        let staging = buffer(
            core,
            size as u64,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        for _ in 0..2 {
            let temperature = std::array::from_fn(|_| f32::from_bits(word(&mut bytes)));
            let level = f32::from_bits(word(&mut bytes));
            let mut encoder = core.device.create_command_encoder(&Default::default());
            kernels
                .detail_source(
                    &core.device,
                    &mut encoder,
                    region,
                    Some(temperature),
                    &image,
                    luminance,
                    scharr,
                )
                .unwrap();
            assert!(kernels.detail_mask(
                &core.device,
                &mut encoder,
                extent,
                level,
                scharr,
                response,
                detail
            ));
            assert!(!kernels.detail_mask(
                &core.device,
                &mut encoder,
                extent,
                0.0,
                scharr,
                response,
                detail
            ));
            core.queue.submit([encoder.finish()]);
            let mut detail_reference = &[][..];
            for (plane, score) in planes.iter().zip(&mut scores) {
                let mut encoder = core.device.create_command_encoder(&Default::default());
                encoder.copy_buffer_to_buffer(plane, 0, &staging, 0, size as u64);
                detail_reference = bytes.split_off(..size).unwrap();
                score.compare(core, encoder, &staging, detail_reference);
            }
            let mut encoder = core.device.create_command_encoder(&Default::default());
            let form = vec![0.625f32; size / 4];
            let weights = upload(core, bytemuck::cast_slice(&form));
            kernels.apply_detail(&core.device, &mut encoder, extent, detail, &weights);
            encoder.copy_buffer_to_buffer(&weights, 0, &staging, 0, size as u64);
            let expected: Vec<_> = detail_reference
                .chunks_exact(4)
                .map(|chunk| 0.625 * f32::from_le_bytes(chunk.try_into().unwrap()))
                .collect();
            scores[4].compare(core, encoder, &staging, bytemuck::cast_slice(&expected));
        }
    }
    assert!(bytes.is_empty());
    for (score, label) in scores.iter().zip([
        "Details luminance",
        "Details Scharr",
        "Details response",
        "Details blur",
        "Details apply",
    ]) {
        score.report(label);
    }
}

fn main() -> std::io::Result<()> {
    let core = Core::headless().expect("offscreen GPU");
    let kernels = ColorMaskKernels::new(&core.device);
    let mut args = std::env::args_os().skip(1);
    while let Some(path) = args.next() {
        if path == "bench-circle" {
            bench_circle(&core, &kernels);
            continue;
        }
        if path == "bench-blend" {
            blend_cl(
                &core,
                &kernels,
                &std::fs::read(args.next().expect("blend benchmark capture"))?,
                true,
            );
            continue;
        }
        if path == "bench-gauss" {
            gaussian(
                &core,
                &kernels,
                &std::fs::read(args.next().expect("Gaussian benchmark capture"))?,
                true,
            );
            continue;
        }
        let bytes = std::fs::read(path)?;
        if bytes.starts_with(b"LXD1") {
            circle(&core, &kernels, &bytes);
        } else if bytes.starts_with(b"LXR2") {
            tone(&core, &kernels, &bytes);
        } else if bytes.starts_with(b"LXGB") {
            gaussian(&core, &kernels, &bytes, false);
        } else if bytes.starts_with(b"LXT1") {
            gradient(&core, &kernels, &bytes);
        } else if bytes.starts_with(b"LXDT") {
            detail_cl(&core, &kernels, &bytes);
        } else if matches!(bytes.get(..4), Some(b"LXSC" | b"LXLC" | b"LXDC")) {
            blend_cl(&core, &kernels, &bytes, false);
        } else {
            color(&core, &kernels, &bytes);
        }
    }
    Ok(())
}
