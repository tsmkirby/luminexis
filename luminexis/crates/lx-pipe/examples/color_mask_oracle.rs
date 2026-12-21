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
                assert!(
                    error <= 1e-5,
                    "case {}, sample {i}: {actual} vs {expected} ({error})",
                    self.cases
                );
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
    }
}

fn color(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8]) {
    let masks = bytes.starts_with(b"LXM1");
    assert!(masks || bytes.starts_with(b"LXC2"));
    bytes = &bytes[4..];
    assert_eq!(word(&mut bytes), if masks { 2 } else { 0 });
    let shapes = word(&mut bytes);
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
    score.report(if masks {
        "Lab parametric mask"
    } else {
        "Scene RGB Normal"
    });
}

fn tone(core: &Core, kernels: &ColorMaskKernels, mut bytes: &[u8]) {
    assert_eq!(bytes.split_off(..4).unwrap(), b"LXR2");
    let mut score = Score::default();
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
        bytes.split_off(..14 * count * 4).unwrap();
        let size = (count * 4) as u64;
        let staging = buffer(
            core,
            size,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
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
            if i == 1 {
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

fn main() -> std::io::Result<()> {
    let core = Core::headless().expect("offscreen GPU");
    let kernels = ColorMaskKernels::new(&core.device);
    for path in std::env::args_os().skip(1) {
        if path == "bench-circle" {
            bench_circle(&core, &kernels);
            continue;
        }
        let bytes = std::fs::read(path)?;
        if bytes.starts_with(b"LXD1") {
            circle(&core, &kernels, &bytes);
        } else if bytes.starts_with(b"LXR2") {
            tone(&core, &kernels, &bytes);
        } else {
            color(&core, &kernels, &bytes);
        }
    }
    Ok(())
}
