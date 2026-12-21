// SPDX-License-Identifier: GPL-3.0-or-later
//! Offscreen wavelet band smoke test on a partial workgroup extent.

use lx_pipe::gpu::{Core, DenoiseWaveletKernels};
use wgpu::util::DeviceExt;

fn main() {
    let core = Core::headless().expect("headless denoise device");
    let device = &core.device;
    let kernels = DenoiseWaveletKernels::new(device);
    let (width, height) = (13i32, 9i32);
    let extent = [width as u32, height as u32];
    let mut input: Vec<[f32; 4]> = (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                [
                    (x % 4) as f32,
                    (y % 3) as f32,
                    ((x + y) % 5) as f32,
                    (x + y) as f32,
                ]
            })
        })
        .collect();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let reference = match args.as_slice() {
        [] => None,
        [source, reference] => {
            let source = std::fs::read(source).unwrap();
            let expected = std::fs::read(reference).unwrap();
            input = bytemuck::pod_collect_to_vec(&source);
            assert_eq!(input.len(), (width * height) as usize);
            Some(bytemuck::pod_collect_to_vec::<u8, [f32; 4]>(&expected))
        }
        _ => panic!("expected a source and OpenCL capture"),
    };
    let threshold = if reference.is_some() {
        [0.125, 0.25, 0.5, 0.0]
    } else {
        [0.0; 4]
    };
    let size = (input.len() * size_of::<[f32; 4]>()) as u64;
    let src = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&input),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let storage = || {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        })
    };
    let coarse = storage();
    let detail = storage();
    let output = storage();
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 3 * size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    kernels.decompose(device, &mut encoder, extent, 1, 1.0, &src, &coarse, &detail);
    kernels.synthesize(
        device,
        &mut encoder,
        extent,
        threshold,
        &coarse,
        &detail,
        &output,
    );
    for (i, src) in [&coarse, &detail, &output].into_iter().enumerate() {
        encoder.copy_buffer_to_buffer(src, 0, &staging, i as u64 * size, size);
    }
    core.queue.submit([encoder.finish()]);
    let (send, recv) = std::sync::mpsc::channel();
    staging
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |status| {
            send.send(status).unwrap()
        });
    core.wait();
    recv.recv().unwrap().unwrap();
    let mapped = staging.slice(..).get_mapped_range().unwrap();
    let pixels: &[[f32; 4]] = bytemuck::cast_slice(&mapped);
    if let Some(expected) = reference {
        assert_eq!(pixels.len(), expected.len());
        let (mut exact, mut max_error) = (0, 0.0_f32);
        for (&a, b) in pixels.iter().flatten().zip(expected.into_iter().flatten()) {
            exact += usize::from(a.to_bits() == b.to_bits());
            let error = (a - b).abs();
            assert!(error <= 1.0e-5, "OpenCL band error {error} ({a} vs {b})");
            max_error = max_error.max(error);
        }
        println!(
            "{exact}/{} exact lanes against shipped OpenCL, max error {max_error:e}",
            pixels.len() * 4
        );
        return;
    }
    let taps = [1, 4, 6, 4, 1];
    for y in 0..height {
        for x in 0..width {
            let i = (y * width + x) as usize;
            let mut expected = [0.0; 4];
            for (j, ky) in taps.into_iter().enumerate() {
                for (k, kx) in taps.into_iter().enumerate() {
                    let yy = (y + (j as i32 - 2) * 2).clamp(0, height - 1);
                    let xx = (x + (k as i32 - 2) * 2).clamp(0, width - 1);
                    let sample = input[(yy * width + xx) as usize];
                    for c in 0..3 {
                        expected[c] += (ky * kx) as f32 / 256.0 * sample[c];
                    }
                }
            }
            expected[3] = input[i][3];
            assert_eq!(pixels[i].map(f32::to_bits), expected.map(f32::to_bits));
            let detail: [f32; 4] = std::array::from_fn(|c| input[i][c] - expected[c]);
            assert_eq!(
                pixels[input.len() + i].map(f32::to_bits),
                detail.map(f32::to_bits)
            );
            assert_eq!(
                pixels[2 * input.len() + i].map(f32::to_bits),
                input[i].map(f32::to_bits)
            );
        }
    }
    println!(
        "{} exact lanes across coarse, detail and reconstruction",
        pixels.len() * 4
    );
}
