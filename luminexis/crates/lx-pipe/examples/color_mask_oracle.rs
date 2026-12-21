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

fn profile_blend(core: &Core, dispatch: impl Fn(&mut wgpu::CommandEncoder)) {
    let queries = core.timestamps.then(|| {
        (
            core.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("blend timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            buffer(
                core,
                16,
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            buffer(
                core,
                16,
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            ),
        )
    });
    let mut host = Vec::new();
    let mut encode = Vec::new();
    let mut gpu = Vec::new();
    for run in 0..26 {
        // Keep the wall-clock check comparable with the shipped benchmark.
        // Measure timestamps in a second submission, outside the wall interval.
        let start = std::time::Instant::now();
        let mut encoder = core.device.create_command_encoder(&Default::default());
        dispatch(&mut encoder);
        let commands = encoder.finish();
        let encoded = start.elapsed();
        core.queue.submit([commands]);
        core.wait();
        if run >= 5 {
            host.push(start.elapsed().as_secs_f64() * 1000.0);
            encode.push(encoded.as_secs_f64() * 1000.0);
        }
    }
    if let Some((set, resolved, staging)) = &queries {
        for run in 0..26 {
            let mut encoder = core.device.create_command_encoder(&Default::default());
            let stamp = |encoder: &mut wgpu::CommandEncoder, index| {
                encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("blend timestamp"),
                    timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
                        query_set: set,
                        beginning_of_pass_write_index: None,
                        end_of_pass_write_index: Some(index),
                    }),
                });
            };
            stamp(&mut encoder, 0);
            dispatch(&mut encoder);
            stamp(&mut encoder, 1);
            encoder.resolve_query_set(set, 0..2, resolved, 0);
            encoder.copy_buffer_to_buffer(resolved, 0, staging, 0, 16);
            core.queue.submit([encoder.finish()]);
            let slice = staging.slice(..);
            slice.map_async(wgpu::MapMode::Read, |status| status.unwrap());
            core.wait();
            {
                let mapped = slice.get_mapped_range().unwrap();
                let first = u64::from_le_bytes(mapped[..8].try_into().unwrap());
                let last = u64::from_le_bytes(mapped[8..16].try_into().unwrap());
                if run >= 5 {
                    gpu.push((last - first) as f64 * f64::from(core.timestamp_period) / 1e6);
                }
            }
            staging.unmap();
        }
    }
    host.sort_by(f64::total_cmp);
    encode.sort_by(f64::total_cmp);
    gpu.sort_by(f64::total_cmp);
    print!("wall {:.3} ms, encode {:.3} ms", host[10], encode[10]);
    if let Some(gpu) = gpu.get(10) {
        print!(", GPU span {gpu:.3} ms");
    }
    println!();
}

#[derive(Default)]
struct Score {
    cases: usize,
    samples: usize,
    exact: usize,
    max_error: f32,
    max_error_sample: (usize, usize),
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
        self.compare_lane(core, encoder, staging, reference, false);
    }

    fn compare_lane(
        &mut self,
        core: &Core,
        encoder: wgpu::CommandEncoder,
        staging: &wgpu::Buffer,
        reference: &[u8],
        alpha_only: bool,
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
            let (stride, offset) = if alpha_only { (16, 12) } else { (4, 0) };
            assert_eq!(mapped.len() / stride, reference.len() / 4);
            for (i, (actual, expected)) in mapped
                .chunks_exact(stride)
                .map(|pixel| &pixel[offset..offset + 4])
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
                if error > self.max_error {
                    self.max_error = error;
                    self.max_error_sample = (self.cases, i);
                }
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
            "{label}: {}. Maximum error at case {}, sample {}",
            self.first_failure.as_deref().unwrap_or(""),
            self.max_error_sample.0,
            self.max_error_sample.1,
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
    let mut fused_score = Score::default();
    let mut single_channels = [0u32; 2];
    let default_profile = ColorMaskKernels::prepare_rgb_profile(&core.device, None);
    let blend_space = match space {
        0 => lx_blend::ColorSpace::SceneRgb,
        1 => lx_blend::ColorSpace::DisplayRgb,
        _ => lx_blend::ColorSpace::Lab,
    };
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
        let fused_buffers = masks.then(|| {
            let output = buffer(
                core,
                (count * 16) as u64,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            );
            let staging = buffer(
                core,
                (count * 16) as u64,
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            );
            (output, staging)
        });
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
                let active = flags & 0xffff;
                if settings.conditional && active.is_power_of_two() {
                    let negative = usize::from((flags >> 16) & active != 0);
                    single_channels[negative] |= active;
                }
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
                let (output, fused_staging) = fused_buffers.as_ref().unwrap();
                let mut fused = core.device.create_command_encoder(&Default::default());
                kernels
                    .color_mask_blend(
                        &core.device,
                        &mut fused,
                        region,
                        blend_space,
                        &ranges,
                        settings,
                        lx_blend::scene::Settings {
                            mode: lx_blend::BlendMode::from_bits(0x18),
                            exposure: 0.0,
                            inherit_mask_display: false,
                        },
                        rgb_profile.as_ref().unwrap_or(&default_profile),
                        &input,
                        &processed,
                        &form,
                        output,
                    )
                    .unwrap();
                fused.copy_buffer_to_buffer(output, 0, fused_staging, 0, (count * 16) as u64);
                fused_score.compare_lane(core, fused, fused_staging, &bytes[..size], true);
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
    if masks {
        fused_score.report(&format!("{blend_space:?} fused parametric mask alpha"));
        let required = if rgb { 0x77ff } else { 0x3377 };
        assert_eq!(
            single_channels, [required; 2],
            "{blend_space:?} channel coverage by polarity"
        );
        println!(
            "{blend_space:?}: {} single-channel gates in both polarities",
            required.count_ones()
        );
    }
}

fn guided(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8]) {
    assert_eq!(bytes.split_off(..4).unwrap(), b"LXGF");
    let mut score = Score::default();
    for case in 0..word(&mut bytes) {
        let [width, height] = std::array::from_fn(|_| word(&mut bytes));
        let size = u64::from(width) * u64::from(height) * 4;
        let guide_pixels = bytes.split_off(..size as usize * 4).unwrap();
        let input_offset = if case % 2 == 0 { [0, 0] } else { [3, 2] };
        let input_stride = width + input_offset[0];
        let mut registered = vec![0; (input_stride * (height + input_offset[1]) * 16) as usize];
        for y in 0..height {
            let from = (y * width * 16) as usize;
            let to = (((y + input_offset[1]) * input_stride + input_offset[0]) * 16) as usize;
            let span = (width * 16) as usize;
            registered[to..to + span].copy_from_slice(&guide_pixels[from..from + span]);
        }
        let guide = upload(core, &registered);
        let mask_data = bytes.split_off(..size as usize).unwrap();
        let scratch_size = ColorMaskKernels::guided_scratch_size([width, height]).unwrap();
        let scratch = [(); 2].map(|_| buffer(core, scratch_size, wgpu::BufferUsages::STORAGE));
        let staging = buffer(
            core,
            size,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        let region = ColorMaskRegion {
            extent: [width, height],
            input_offset,
            input_stride,
            output_stride: width,
        };
        for _ in 0..3 {
            let radius = word(&mut bytes);
            let weight = f32::from_bits(word(&mut bytes));
            let epsilon = f32::from_bits(word(&mut bytes));
            let mask = upload(core, mask_data);
            let mut encoder = core.device.create_command_encoder(&Default::default());
            kernels
                .guided_feather(
                    &core.device,
                    &mut encoder,
                    region,
                    radius,
                    weight,
                    epsilon,
                    &guide,
                    &mask,
                    [&scratch[0], &scratch[1]],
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
    assert!(bytes.is_empty());
    score.report("Guided feather against shipped OpenCL");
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

struct Backtransform {
    kind: u32,
    image: [u32; 2],
}
impl lx_blend::drawn::PointTransform for Backtransform {
    fn forward(&self, points: &mut [[f32; 2]]) -> bool {
        if self.kind == 3 {
            lx_op_flip::distort_transform(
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
                    1 => [x - 42.25, y - 27.125],
                    _ => [y + 17.5, 160.0 - x],
                };
            }
        }
        true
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

fn conic(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8]) {
    use lx_blend::drawn::{circle::Circle, ellipse::Ellipse};
    let ellipse_fixture = bytes.split_off(..4).unwrap() == b"LXE1";
    let image = std::array::from_fn(|_| word(&mut bytes));
    let [shapes, tiles, transforms] = std::array::from_fn(|_| word(&mut bytes));
    let mut score = Score::default();
    let mut identity_score = Score::default();
    for kind in 0..transforms {
        let transform = Backtransform { kind, image };
        for _ in 0..shapes {
            let center = std::array::from_fn(|_| f32::from_bits(word(&mut bytes)));
            let ellipse = ellipse_fixture.then(|| Ellipse {
                center,
                radii: std::array::from_fn(|_| f32::from_bits(word(&mut bytes))),
                rotation_degrees: f32::from_bits(word(&mut bytes)),
                feather: f32::from_bits(word(&mut bytes)),
                proportional_feather: word(&mut bytes) != 0,
            });
            let circle = (!ellipse_fixture).then(|| Circle {
                center,
                radius: f32::from_bits(word(&mut bytes)),
                feather: f32::from_bits(word(&mut bytes)),
            });
            let [_, _, width, height] = std::array::from_fn(|_| word(&mut bytes));
            bytes.split_off(..(width * height * 4) as usize).unwrap();
            for _ in 0..tiles {
                let [x, y, width, height, scale] = std::array::from_fn(|_| word(&mut bytes));
                let size = u64::from(width) * u64::from(height) * 4;
                let reference = bytes.split_off(..size as usize).unwrap();
                let roi = Roi {
                    x: x as i32,
                    y: y as i32,
                    width: width as usize,
                    height: height as usize,
                    scale: f32::from_bits(scale),
                };
                let mask = upload(
                    core,
                    bytemuck::cast_slice(&vec![-1.0f32; size as usize / 4]),
                );
                let staging = buffer(
                    core,
                    size,
                    wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                );
                let mut encoder = core.device.create_command_encoder(&Default::default());
                if let Some(ellipse) = ellipse {
                    kernels
                        .ellipse(
                            &core.device,
                            &mut encoder,
                            ellipse,
                            image,
                            roi,
                            &transform,
                            &mask,
                        )
                        .unwrap();
                } else {
                    kernels
                        .transformed_circle(
                            &core.device,
                            &mut encoder,
                            circle.unwrap(),
                            image,
                            roi,
                            &transform,
                            &mask,
                        )
                        .unwrap();
                }
                encoder.copy_buffer_to_buffer(&mask, 0, &staging, 0, size);
                score.compare(core, encoder, &staging, reference);
                if let Some(circle) = circle.filter(|_| kind == 0) {
                    let mut encoder = core.device.create_command_encoder(&Default::default());
                    kernels
                        .circle(&core.device, &mut encoder, circle, image, roi, &mask)
                        .unwrap();
                    encoder.copy_buffer_to_buffer(&mask, 0, &staging, 0, size);
                    identity_score.compare(core, encoder, &staging, reference);
                }
            }
        }
    }
    assert!(bytes.is_empty());
    if !ellipse_fixture {
        identity_score.report("Circle ROI with identity transform");
    }
    score.report(if ellipse_fixture {
        "Transformed ellipse ROI"
    } else {
        "Transformed circle ROI"
    });
}

fn stroke(core: &Core, kernels: &ColorMaskKernels, mut outline: &[u8], mut raster: &[u8]) {
    use lx_blend::drawn::{
        brush::Sample,
        path::{Border, Outline},
    };
    let brush = match outline.split_off(..4).unwrap() {
        b"LXBP" => true,
        b"LXPO" => false,
        _ => panic!("unknown outline capture"),
    };
    assert_eq!(
        raster.split_off(..4).unwrap(),
        if brush { b"LXB1" } else { b"LXP1" }
    );
    for _ in 0..2 {
        assert_eq!(word(&mut outline), word(&mut raster));
    }
    let shapes = word(&mut raster);
    assert_eq!(word(&mut outline), shapes);
    assert_eq!(word(&mut outline), 0);
    let tiles = word(&mut raster);
    let transforms = word(&mut raster);
    assert_eq!(word(&mut outline), transforms);
    let mut score = Score::default();
    for _ in 0..shapes * transforms {
        let knots = word(&mut outline) as usize;
        assert_eq!(word(&mut raster) as usize, knots);
        let form_size = knots * if brush { 11 * 4 } else { 9 * 4 };
        assert_eq!(
            outline.split_off(..form_size),
            raster.split_off(..form_size)
        );
        let count = word(&mut outline) as usize;
        assert_eq!(word(&mut outline) as usize, count);
        let mut pairs = || {
            (0..count)
                .map(|_| std::array::from_fn::<_, 2, _>(|_| f32::from_bits(word(&mut outline))))
                .collect::<Vec<_>>()
        };
        let centers = pairs();
        let borders = pairs();
        let control = 3 * knots;
        let brush_samples = brush.then(|| {
            let payload = pairs();
            (control..count)
                .map(|i| Sample {
                    center: centers[i],
                    border: borders[i],
                    hardness: payload[i][0],
                    density: payload[i][1],
                })
                .collect::<Vec<_>>()
        });
        let path_borders = (!brush).then(|| {
            borders[control..]
                .iter()
                .map(|&[x, y]| match (x, y) {
                    (x, y) if x == -f32::MAX && y == -f32::MAX => Border::End,
                    (x, y) if x == -f32::MAX => Border::SkipTo(y as usize - control),
                    _ => Border::Point([x, y]),
                })
                .collect::<Vec<_>>()
        });
        let [_, _, width, height] = std::array::from_fn(|_| word(&mut raster));
        raster.split_off(..(width * height * 4) as usize).unwrap();
        for _ in 0..tiles {
            let [x, y, width, height, scale] = std::array::from_fn(|_| word(&mut raster));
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
            if let Some(samples) = &brush_samples {
                kernels
                    .brush(&core.device, &mut encoder, samples, roi, &mask)
                    .unwrap();
            } else {
                let outline = Outline {
                    centers: &centers[control..],
                    borders: path_borders.as_deref().unwrap(),
                };
                kernels
                    .path(&core.device, &mut encoder, &outline, roi, &mask)
                    .unwrap();
            }
            encoder.copy_buffer_to_buffer(&mask, 0, &staging, 0, size);
            score.compare(
                core,
                encoder,
                &staging,
                raster.split_off(..size as usize).unwrap(),
            );
        }
    }
    assert!(outline.is_empty() && raster.is_empty());
    score.report(if brush {
        "Brush ROI from shipped sampled outlines"
    } else {
        "Path ROI from shipped sampled outlines"
    });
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

fn blend_cl(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8], bench: bool, fused: bool) {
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
    let profile = ColorMaskKernels::prepare_rgb_profile(&core.device, None);
    let ranges = Parameters::for_space(space);
    let mask = MaskSettings {
        opacity_percent: 100.0,
        conditional: false,
        inclusive: false,
        invert: false,
    };
    let mut score = Score::default();
    let mut covered = std::collections::BTreeSet::new();
    for _ in 0..cases {
        let settings = lx_blend::scene::Settings {
            mode: lx_blend::BlendMode::from_bits(word(&mut bytes)),
            exposure: f32::from_bits(word(&mut bytes)),
            inherit_mask_display: word(&mut bytes) != 0,
        };
        assert!(
            covered.insert((
                settings.mode.bits(),
                settings.exposure.to_bits(),
                settings.inherit_mask_display,
            )),
            "duplicate selector case: {settings:?}"
        );
        let dispatch = |encoder: &mut wgpu::CommandEncoder| {
            if fused {
                kernels
                    .color_mask_blend(
                        &core.device,
                        encoder,
                        region,
                        space,
                        &ranges,
                        mask,
                        settings,
                        &profile,
                        &input,
                        &processed,
                        &weights,
                        &output,
                    )
                    .unwrap();
            } else {
                kernels.color_blend(
                    &core.device,
                    encoder,
                    region,
                    space,
                    settings,
                    &input,
                    &processed,
                    &weights,
                    &output,
                );
            }
        };
        if bench {
            assert_eq!(cases, 1);
            print!("{space:?} Normal {width}x{height} fused={fused}: ");
            profile_blend(core, dispatch);
            if fused && matches!(space, ColorSpace::DisplayRgb) {
                let bound = kernels.bind_display_normal(
                    &core.device,
                    region,
                    mask,
                    settings,
                    &input,
                    &processed,
                    &weights,
                    &output,
                );
                print!("{space:?} Normal {width}x{height} prepared bindings: ");
                profile_blend(core, bound);
            }
        }
        let mut encoder = core.device.create_command_encoder(&Default::default());
        dispatch(&mut encoder);
        encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, size as u64);
        let previous_failures = score.failures;
        score.compare(core, encoder, &staging, bytes.split_off(..size).unwrap());
        if previous_failures != score.failures {
            eprintln!(
                "case {} mode {:?}: {} samples outside tolerance",
                score.cases - 1,
                settings.mode,
                score.failures - previous_failures
            );
        }
    }
    assert!(bytes.is_empty());
    if !bench {
        let exposures: &[f32] = if matches!(space, ColorSpace::SceneRgb) {
            &[-1.0, 0.0, 1.0]
        } else {
            &[0.0]
        };
        for &exposure in exposures {
            for selector in 0..=0xff {
                for order in [0, 0x8000_0000] {
                    for inherit in [false, true] {
                        assert!(
                            covered.contains(&(selector | order, exposure.to_bits(), inherit)),
                            "missing {space:?} selector {selector:#04x} order {order:#010x}, exposure {exposure}, inherit alpha {inherit}"
                        );
                    }
                }
            }
        }
    }
    let path = if fused { "fused" } else { "prepared" };
    score.report(&format!("{space:?} {path} selectors against shipped OpenCL"));
}

fn gradient(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8]) {
    use lx_blend::drawn::gradient::Gradient;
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
        if path == "brush" || path == "path" {
            stroke(
                &core,
                &kernels,
                &std::fs::read(args.next().expect("stroke outline capture"))?,
                &std::fs::read(args.next().expect("stroke raster capture"))?,
            );
            continue;
        }
        if path == "bench-circle" {
            bench_circle(&core, &kernels);
            continue;
        }
        if path == "bench-blend" || path == "bench-fused" || path == "fused-blend" {
            blend_cl(
                &core,
                &kernels,
                &std::fs::read(args.next().expect("blend benchmark capture"))?,
                path != "fused-blend",
                path != "bench-blend",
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
        if matches!(bytes.get(..4), Some(b"LXD1" | b"LXE1")) {
            conic(&core, &kernels, &bytes);
        } else if bytes.starts_with(b"LXR2") {
            tone(&core, &kernels, &bytes);
        } else if bytes.starts_with(b"LXGF") {
            guided(&core, &kernels, &bytes);
        } else if bytes.starts_with(b"LXGB") {
            gaussian(&core, &kernels, &bytes, false);
        } else if bytes.starts_with(b"LXT1") {
            gradient(&core, &kernels, &bytes);
        } else if bytes.starts_with(b"LXDT") {
            detail_cl(&core, &kernels, &bytes);
        } else if matches!(bytes.get(..4), Some(b"LXSC" | b"LXLC" | b"LXDC")) {
            blend_cl(&core, &kernels, &bytes, false, false);
        } else {
            color(&core, &kernels, &bytes);
        }
    }
    Ok(())
}
