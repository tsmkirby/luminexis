// SPDX-License-Identifier: GPL-3.0-or-later
//! Offscreen full-operator capture for the profiled denoise oracle.

use lx_op_denoiseprofile::{Camera, Geometry, Params, Pixel, commit};
use lx_pipe::gpu::{Core, DenoiseProfile};
use std::{
    env, fs,
    sync::mpsc,
    time::{Duration, Instant},
};
use wgpu::util::DeviceExt;

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    assert!(
        (7..=8).contains(&args.len()),
        "params input output width height workers repeats [history version]"
    );
    let parse = |i: usize| args[i].parse::<usize>().unwrap();
    let (width, height, repeats) = (parse(3), parse(4), parse(6));
    let version = args.get(7).map_or(12, |value| value.parse().unwrap());
    let params = Params::from_history(version, &fs::read(&args[0]).unwrap(), None).unwrap();
    let settings = commit(&params, None, Camera::default());
    let input = fs::read(&args[1]).unwrap();
    assert_eq!(input.len(), width * height * size_of::<Pixel>());

    let core = Core::headless().expect("headless GPU");
    let device = &core.device;
    let mut geometry = Geometry::full_frame(width, height);
    if let Ok(roi) = env::var("P494_ROI") {
        let values: Vec<_> = roi.split(',').collect();
        assert_eq!(
            values.len(),
            4,
            "full width,full height,ROI scale,input scale"
        );
        geometry.full_width = values[0].parse().unwrap();
        geometry.full_height = values[1].parse().unwrap();
        geometry.roi_scale = values[2].parse().unwrap();
        geometry.input_scale = values[3].parse().unwrap();
    }
    geometry.temperature = [2.0, 1.0, 1.5];
    geometry.processed_maximum = [1.5, 1.0, 2.25, 0.0];
    let kernel = DenoiseProfile::new(device);
    let source = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("profiled denoise source"),
        contents: &input,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let size = input.len() as u64;
    let output = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("profiled denoise result"),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("profiled denoise readback"),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let run = || {
        let mut encoder = device.create_command_encoder(&Default::default());
        kernel
            .encode(device, &mut encoder, &settings, geometry, &source, &output)
            .unwrap();
        let submission = core.queue.submit([encoder.finish()]);
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(120)),
            })
            .unwrap();
    };
    run();
    let start = Instant::now();
    for _ in 0..repeats {
        run();
    }
    println!(
        "{:.6} ms",
        start.elapsed().as_secs_f64() * 1000.0 / repeats as f64
    );

    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, size);
    core.queue.submit([encoder.finish()]);
    let (tx, rx) = mpsc::channel();
    staging
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |status| tx.send(status).unwrap());
    core.wait();
    rx.recv().unwrap().unwrap();
    fs::write(&args[2], &*staging.slice(..).get_mapped_range().unwrap()).unwrap();
}
