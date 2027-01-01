use super::*;

fn shifted(source: &RawSource) -> History {
    let mut h = source.history(Default::default()).unwrap();
    h.add_module("ashift").unwrap();
    for (field, value) in [
        ("rotation", 7.3),
        ("lensshift_v", -0.15),
        ("lensshift_h", 0.08),
        ("shear", 0.03),
    ] {
        h.set_param("ashift", field, value).unwrap();
    }
    h.set_enabled("ashift", true).unwrap();
    h
}

fn area(full: &ImageF32, [x, y, w, h]: [u32; 4]) -> Vec<f32> {
    (y..y + h)
        .flat_map(|row| {
            let i = ((row * full.w + x) * 4) as usize;
            full.data[i..i + (w * 4) as usize].iter().copied()
        })
        .collect()
}

#[test]
fn repair_tracks_sensor_mark() {
    for mode in ["plain", "turn", "crop", "straighten", "perspective", "lens", "all"] {
        let mut source = sensor(false, 512, 384);
        source.metadata.focal_length = 50.;
        if matches!(mode, "turn" | "all") {
            source.metadata.orientation = lx_op_flip::exif_to_flip_bits(6);
        }
        if let RawPixels::MosaicU16(raw) = &mut source.input.pixels {
            raw.fill(1500);
            for y in 119..126 { raw[512*y+141..512*y+148].fill(14000); }
        }
        let mut h = source.history(Default::default()).unwrap();
        if matches!(mode, "crop" | "all") {
            h.add_module("crop").unwrap();
            h.set_enabled("crop", true).unwrap();
            h.set_param("crop", "cx", 0.1).unwrap();
            h.set_param("crop", "cw", 0.9).unwrap();
        }
        if matches!(mode, "straighten" | "perspective" | "all") {
            h.add_module("ashift").unwrap();
            if mode != "perspective" { h.set_param("ashift", "rotation", 7.3).unwrap(); }
            if mode != "straighten" { h.set_param("ashift", "lensshift_v", -0.15).unwrap(); }
            h.set_enabled("ashift", true).unwrap();
        }
        if matches!(mode, "lens" | "all") {
            attach_lcp(&mut h);
            h.lens_flags = [true, false, false, true];
            h.add_module("lens").unwrap();
            h.set_enabled("lens", true).unwrap();
        }
        let mut cache = StockCache::default();
        let before = render_stock_cached(&mut cache, &source, &h, None).unwrap();
        h.retouch.patches.push(lx_gc_retouch::Patch {
            method: lx_gc_retouch::Method::Clone,
            points: vec![[144./512.,122./512.]], radius: 0.03,
            source: Some([0.25,0.2]), ..Default::default()
        });
        let fixed = render_stock_cached(&mut cache, &source, &h, None).unwrap();
        let peak = |image: &ImageF32| image.data.chunks_exact(4).map(|p|p[1]).fold(0f32,f32::max);
        assert!(peak(&fixed) < peak(&before)*0.8, "{mode} {} {}",peak(&before),peak(&fixed));
        same(&fixed, &render_stock_cached(&mut cache, &source, &h, None).unwrap());
    }
}

#[test]
fn repair_spanning_bands_and_cached_gpu() {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let source = sensor(xt, 768, 2800);
        let bands: Vec<_> = if xt {
            xtrans_sensor_bands(2800).collect()
        } else {
            export_sensor_bands(2800).collect()
        };
        let seam = bands[0].3 as f32 / 768.;
        let mut h = source.history(Default::default()).unwrap();
        let mut gpu = NativeGpuSourceCache::default();
        let mut cpu = StockCache::default();
        let plain = render_stock_cached(&mut cpu, &source, &h, None).unwrap();
        for (x, dx) in [(0.45, 0.22), (0.45, -0.19), (0.61, -0.19)] {
            h.retouch.patches = vec![lx_gc_retouch::Patch {
                method: lx_gc_retouch::Method::Clone,
                points: vec![[x, seam]], radius: 0.03, source: Some([dx, -0.68]),
                ..Default::default()
            }];
            let whole = render_stock_cached(&mut cpu, &source, &h, None).unwrap();
            changed(&whole, &plain);
            same(&whole, &render_stock(&source, &h, None).unwrap());
            let device = gpu.render_shared(&mut pipe, &source, &h, None, None).unwrap();
            compare(&whole.data, &device.data);
            for &(y, rows, first, n) in &bands {
                let rect = [0, y, 768, rows];
                let expected = area(&whole, [0,y+first,768,n]);
                let part = cpu.render_window(&source, &h, rect).unwrap();
                compare(&area(&part,[0,first,768,n]), &expected);
                let part = gpu.render_window(&mut pipe, &source, &h, rect, Default::default()).unwrap();
                compare(&area(&part,[0,first,768,n]), &expected);
            }
        }
    }
}

#[test]
fn ashift_cpu_routes() {
    for kind in 0..3 {
        let source = if kind == 2 {
            let data = (0..384 * 288)
                .flat_map(|i| [(i % 53) as f32 / 53., 0.3, 0.1, 1.])
                .collect();
            RawSource::from_ldr_raster(ImageF32::new(384, 288, 4, data).unwrap(), 1, None).unwrap()
        } else {
            sensor(kind == 1, 384, 288)
        };
        let mut history = shifted(&source);
        let mut cache = StockCache::default();
        let fit = Some([191, 143]);
        let first = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
        history.set_param("ashift", "rotation", 5.1).unwrap();
        let second = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
        changed(&first, &second);
        same(&second, &render_stock(&source, &history, fit).unwrap());
        let full = render_stock(&source, &history, None).unwrap();
        assert_ne!((full.w, full.h), (384, 288));
        for rect in [[67, 71, 109, 82], [0, 0, 95, 61], [0, 149, full.w, 17]] {
            let tile = cache.render_window(&source, &history, rect).unwrap();
            compare(&tile.data, &area(&full, rect));
        }
    }
}

#[test]
fn ashift_gpu_routes() {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let source = sensor(xt, 384, 288);
        let mut h = shifted(&source);
        let mut cache = NativeGpuSourceCache::default();
        for fit in [Some([191, 143]), None] {
            let cpu = render_stock(&source, &h, fit).unwrap();
            let gpu = cache
                .render_shared(&mut pipe, &source, &h, fit, None)
                .unwrap();
            assert_eq!((cpu.w, cpu.h), (gpu.w, gpu.h));
            compare(&cpu.data, &gpu.data);
            if fit.is_none() {
                let rect = [68, 74, 109, 81];
                let tile = cache
                    .render_window(&mut pipe, &source, &h, rect, Default::default())
                    .unwrap();
                compare(&tile.data, &area(&cpu, rect));
            }
        }
        h.add_module("flip").unwrap();
        h.set_param("flip", "orientation", 6.).unwrap();
        h.set_enabled("flip", true).unwrap();
        h.add_module("crop").unwrap();
        for (field, value) in [("cx", 0.14), ("cy", 0.18), ("cw", 0.84), ("ch", 0.78)] {
            h.set_param("crop", field, value).unwrap();
        }
        h.set_enabled("crop", true).unwrap();
        let cpu = render_stock(&source, &h, None).unwrap();
        let gpu = cache
            .render_shared(&mut pipe, &source, &h, None, None)
            .unwrap();
        compare(&cpu.data, &gpu.data);
        let mut stock = StockCache::default();
        for angle in [4., -8., 0.] {
            h.set_param("ashift", "rotation", angle).unwrap();
            let fit = Some([181, 143]);
            let cold = render_stock(&source, &h, fit).unwrap();
            let warm = render_stock_cached(&mut stock, &source, &h, fit).unwrap();
            same(&cold, &warm);
            let gpu = cache
                .render_shared(&mut pipe, &source, &h, fit, None)
                .unwrap();
            compare(&cold.data, &gpu.data);
        }
    }
}

#[test]
fn ashift_neutral_and_extreme() {
    let source = sensor(false, 576, 192);
    let mut h = source.history(Default::default()).unwrap();
    let baseline = render_stock(&source, &h, None).unwrap();
    h.add_module("ashift").unwrap();
    h.set_enabled("ashift", true).unwrap();
    same(&baseline, &render_stock(&source, &h, None).unwrap());
    for (param, value) in [
        ("rotation", 45.),
        ("lensshift_v", 0.46),
        ("lensshift_h", -0.46),
        ("shear", 0.2),
    ] {
        h.set_param("ashift", param, value).unwrap();
    }
    let fit = Some([251, 189]);
    let cpu = render_stock(&source, &h, fit).unwrap();
    assert!(cpu.data.chunks_exact(4).any(|p| p[0] > 0.01));
    let gpu = NativeGpuSourceCache::default()
        .render_shared(&mut GpuPipe::new().unwrap(), &source, &h, fit, None)
        .unwrap();
    compare(&cpu.data, &gpu.data);
}

#[test]
fn ashift_bands_lens_and_half_export() {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let mut source = sensor(xt, 768, 2016);
        source.metadata.focal_length = 50.;
        let mut h = shifted(&source);
        let mut cache = NativeGpuSourceCache::default();
        let full = render_stock(&source, &h, None).unwrap();
        let bands = cache
            .render_bands(
                &mut pipe,
                &source,
                &h,
                Default::default(),
                [full.w, full.h, 0],
                false,
                false,
                true,
            )
            .unwrap();
        compare(&full.data, &bands.data);
        let half = |w: u32, h: u32| {
            Ok(lx_op_finalscale::Roi::new(
                0,
                0,
                (w / 2) as i32,
                (h / 2) as i32,
                0.5,
            ))
        };
        let cpu = crate::raw_prefix::render_export_lab(&source, &h, half).unwrap();
        let stages =
            crate::raw_prefix::render_export_lab_stages(&source, &h, half, |_, _| {}).unwrap();
        compare(&cpu.data, &stages.data);
        let gpu = cache
            .try_render_whole_resized_lab(&mut pipe, &source, &h, half)
            .unwrap()
            .unwrap()
            .0;
        let linear = crate::raw_prefix::color::lab_to_working;
        compare(&linear(&cpu.data), &linear(&gpu.data));
        attach_lcp(&mut h);
        let fit = Some([313, 477]);
        let cpu = render_stock(&source, &h, fit).unwrap();
        let gpu = cache
            .render_shared(&mut pipe, &source, &h, fit, None)
            .unwrap();
        compare(&cpu.data, &gpu.data);
    }
}
