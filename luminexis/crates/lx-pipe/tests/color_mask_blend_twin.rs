// SPDX-License-Identifier: GPL-3.0-or-later

use lx_blend::{BlendMode, ColorSpace, lab::MaskSettings, ranges::Parameters, scene::Settings};
use lx_pipe::gpu::{ColorMaskKernels, ColorMaskRegion, Core};
use wgpu::util::DeviceExt;

#[test]
fn display_normal_forms_match_with_reused_bindings() {
    let core = Core::headless().expect("offscreen GPU");
    let kernels = ColorMaskKernels::new(&core.device);
    let region = ColorMaskRegion {
        extent: [67, 5],
        input_offset: [3, 2],
        input_stride: 73,
        output_stride: 71,
    };
    let [width, height] = region.extent.map(|n| n as usize);
    let input_stride = region.input_stride as usize;
    let output_stride = region.output_stride as usize;
    let pixels = |len, multiplier| {
        (0..len)
            .map(|i| ((i * multiplier + 13) % 257) as f32 / 128.0 - 0.25)
            .collect::<Vec<_>>()
    };
    let source = pixels(input_stride * (height + 2) * 4, 17);
    let destination = pixels(output_stride * height * 4, 31);
    let coverage: Vec<_> = (0..width * height)
        .map(|i| ((i * 19) % 65) as f32 / 64.0)
        .collect();
    let upload = |data: &[f32]| {
        core.device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: bytemuck::cast_slice(data),
                usage: wgpu::BufferUsages::STORAGE,
            })
    };
    let input = upload(&source);
    let processed = upload(&destination);
    let form = upload(&coverage);
    let size = (destination.len() * size_of::<f32>()) as u64;
    let new_buffer = |size, usage| {
        core.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let output = new_buffer(
        size,
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    );
    let staging = new_buffer(
        size * 3,
        wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
    );
    let profile = ColorMaskKernels::prepare_rgb_profile(&core.device, None);
    let ranges = Parameters::for_space(ColorSpace::DisplayRgb);
    for case in 0..8 {
        let reverse = case & 1 != 0;
        let inherit = case & 2 != 0;
        let invert = case & 4 != 0;
        let blend = Settings {
            mode: BlendMode::from_bits(0x18 | (u32::from(reverse) << 31)),
            exposure: 0.0,
            inherit_mask_display: inherit,
        };
        let mask = MaskSettings {
            opacity_percent: 73.75,
            conditional: false,
            inclusive: false,
            invert,
        };
        let bound = kernels.bind_display_normal(
            &core.device,
            region,
            mask,
            blend,
            &input,
            &processed,
            &form,
            &output,
        );
        let mut encoder = core.device.create_command_encoder(&Default::default());
        kernels
            .color_mask_blend(
                &core.device,
                &mut encoder,
                region,
                ColorSpace::DisplayRgb,
                &ranges,
                mask,
                blend,
                &profile,
                &input,
                &processed,
                &form,
                &output,
            )
            .unwrap();
        encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, size);
        for dispatch in 1..3 {
            bound(&mut encoder);
            encoder.copy_buffer_to_buffer(&output, 0, &staging, dispatch * size, size);
        }
        core.queue.submit([encoder.finish()]);
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
        core.wait();
        {
            let mapped = slice.get_mapped_range().unwrap();
            let actual: &[f32] = bytemuck::cast_slice(&mapped);
            for (dispatch, pixels) in actual.chunks_exact(destination.len()).enumerate() {
                for y in 0..height {
                    for x in 0..width {
                        let src = ((y + 2) * input_stride + x + 3) * 4;
                        let dst = (y * output_stride + x) * 4;
                        let (a, b) = if reverse {
                            (&destination[dst..dst + 4], &source[src..src + 4])
                        } else {
                            (&source[src..src + 4], &destination[dst..dst + 4])
                        };
                        let form = coverage[y * width + x];
                        let weight =
                            (mask.opacity_percent * 0.01) * if invert { 1.0 - form } else { form };
                        let expected = [
                            a[0] * (1.0 - weight) + b[0] * weight,
                            a[1] * (1.0 - weight) + b[1] * weight,
                            a[2] * (1.0 - weight) + b[2] * weight,
                            if inherit { a[3] } else { weight },
                        ];
                        for (channel, expected) in expected.into_iter().enumerate() {
                            let actual = pixels[dst + channel];
                            assert!(
                                (actual - expected).abs() <= 1e-5,
                                "case {case}, dispatch {dispatch}, ({x},{y}) channel {channel}: {actual} vs {expected}"
                            );
                        }
                    }
                    assert!(
                        pixels[(y * output_stride + width) * 4..(y + 1) * output_stride * 4]
                            .iter()
                            .all(|&value| value == 0.0)
                    );
                }
            }
        }
        staging.unmap();
    }
}
