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
