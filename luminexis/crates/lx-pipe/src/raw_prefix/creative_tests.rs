use super::*;

pub(super) fn creative(h: &mut History) {
    let bytes = b"LUT_3D_SIZE 2
0 0 0
0.8 0.1 0
0 0.9 0
0.9 0.8 0
0 0 0.9
0.8 0 1
0 0.8 1
1 1 1";
    h.look = Some((
        lx_profiles::look_hash(bytes),
        Arc::new(lx_profiles::PreparedLook::parse(bytes, true).unwrap()),
        1.2,
    ));
}
#[test]
fn creative_fit_and_presence() {
    let mut pipe = GpuPipe::new().unwrap();
    let mut source = sensor(false, 384, 288);
    source.metadata.focal_length = 50.;
    let mut h = profiled(&source);
    let fit = Some([193, 145]);
    let mut cache = StockCache::default();
    let mut preview = crate::raw_prefix::PresencePreview::default();
    for curve in [false, true] {
        h.camera_profile_curve = curve;
        let baseline = render_stock(&source, &h, fit).unwrap();
        creative(&mut h);
        let on = render_stock_cached(&mut cache, &source, &h, fit).unwrap();
        changed(&on, &baseline);
        let mut session = NativeGpuSession::new(&mut pipe, &source);
        same(&on, &render_stock(&source, &h, fit).unwrap());
        compare(&on.data, &session.render(&h, fit, None).unwrap().data);
        h.look.as_mut().unwrap().2 = 0.4;
        let less = render_stock_cached(&mut cache, &source, &h, fit).unwrap();
        changed(&less, &on);
        compare(&less.data, &session.render(&h, fit, None).unwrap().data);
        h.look = None;
        same(
            &baseline,
            &render_stock_cached(&mut cache, &source, &h, fit).unwrap(),
        );
        compare(&baseline.data, &session.render(&h, fit, None).unwrap().data);
    }
    attach_lcp(&mut h);
    creative(&mut h);
    let mut render = |h: &History| {
        preview
            .render(&mut pipe, &source, h, h, fit, |_| {})
            .unwrap()
            .0
    };
    let on = render(&h);
    let look = h.look.take();
    changed(&on, &render(&h));
    h.look = look;
    same(&on, &render(&h));
    h.look.as_mut().unwrap().2 = 0.2;
    changed(&on, &render(&h));
    h.look.as_mut().unwrap().2 = 1.2;
    for flags in [
        [false, true, true, true],
        [true, false, true, true],
        [true, true, false, true],
        [false, false, false, true],
        [true, true, true, false],
    ] {
        h.lens_flags = flags;
        let cold = render_stock(&source, &h, fit).unwrap();
        same(
            &cold,
            &render_stock_cached(&mut cache, &source, &h, fit).unwrap(),
        );
        compare(&cold.data, &render(&h).data);
        if !flags[0] {
            changed(&cold, &on);
        }
        if !flags[..3].contains(&true) {
            let mut plain = h.clone();
            plain.lens_profile = None;
            same(&cold, &render_stock(&source, &plain, fit).unwrap());
        }
    }
    same(&on, &render(&h));
}

#[test]
fn creative_camera_routes() {
    let mut pipe = GpuPipe::new().unwrap();
    let (w, h) = (6244, 1824);
    let mut source = sensor(false, w, h);
    if let RawPixels::MosaicU16(data) = &mut source.input.pixels {
        let mut seed = 7u32;
        for v in data {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *v = (*v as u32 * 3 / 4 + (seed >> 20)) as u16;
        }
    }
    let mut hist = source.history(Default::default()).unwrap();
    creative(&mut hist);
    let mut exports = NativeGpuSourceCache::default();
    let fit = Some([1433, 747]);
    let fit_cpu = render_stock(&source, &hist, fit).unwrap();
    let fit_gpu = NativeGpuSession::new(&mut pipe, &source)
        .render(&hist, fit, None)
        .unwrap();
    compare(&fit_cpu.data, &fit_gpu.data);
    let full = exports
        .render_export_linear(&mut pipe, &source, &hist, false, Default::default(), None)
        .unwrap()
        .0;
    compare(
        &full.data,
        &render_stock(&source, &hist, None).unwrap().data,
    );
    let cache = StockCache::default();
    compare(
        &full.data,
        &cache
            .render_window(&source, &hist, [0, 0, w, h])
            .unwrap()
            .data,
    );
    let rect = [2501, 333, 700, 500];
    let window = cache.render_window(&source, &hist, rect).unwrap();
    let detail = exports
        .render_detail(
            &mut pipe,
            &source,
            &hist,
            [0, 0, w, h],
            rect,
            Default::default(),
        )
        .unwrap();
    let crop: Vec<_> = (333..833)
        .flat_map(|y| {
            let i = (y * w as usize + 2501) * 4;
            full.data[i..i + 700 * 4].iter().copied()
        })
        .collect();
    compare(&crop, &window.data);
    compare(&window.data, &detail.data);
    let half = |w: u32, h: u32| {
        Ok(lx_op_finalscale::Roi::new(
            0,
            0,
            (w / 2) as i32,
            (h / 2) as i32,
            0.5,
        ))
    };
    let cpu = crate::raw_prefix::render_export_lab(&source, &hist, half).unwrap();
    let gpu = exports
        .try_render_whole_resized_lab(&mut pipe, &source, &hist, half)
        .unwrap()
        .unwrap()
        .0;
    let rgb = |image: &ImageF32| {
        let mut data = vec![0.; image.data.len()];
        crate::raw_prefix::stock::linear_rec2020_output(&image.data, &mut data).unwrap();
        data
    };
    compare(&rgb(&cpu), &rgb(&gpu));
    drop((cpu, gpu));
    let bands = exports
        .render_bands(
            &mut pipe,
            &source,
            &hist,
            Default::default(),
            [w, h, 0],
            false,
            true,
            true,
        )
        .unwrap();
    compare(&full.data, &rgb(&bands));
    drop((bands, full));
    let mut blend = hist.blend_params(&Instance::base("exposure")).unwrap();
    blend.mask_mode = 1 | 4;
    blend.space = 4;
    blend.mode = 0x18;
    blend.opacity = 100.;
    blend.channel_flags = 1;
    blend.ranges[0] = [0.05, 0.1, 0.4, 0.6];
    let id = hist
        .add_masked_instance("exposure", "range".into(), None, &blend, &[])
        .unwrap();
    hist.set_instance_param(&id, "exposure", 1.).unwrap();
    let masked = exports.render_lab(&mut pipe, &source, &hist).unwrap();
    compare(
        &render_stock(&source, &hist, None).unwrap().data,
        &rgb(&masked),
    );
}

#[test]
fn creative_xmp_mappers() {
    let xml = br#"<x xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:PresetType="Look"
        crs:SupportsAmount="True" crs:ToneCurvePV2012="0,0 128,115 255,255"
        crs:ToneCurvePV2012Red="0,0 128,119 255,255"
        crs:ConvertToGrayscale="True" crs:GrayMixerRed="12" crs:GrayMixerBlue="-20"/>"#;
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let mut source = sensor(xt, 384, 288);
        source.metadata.orientation = lx_op_flip::exif_to_flip_bits(6);
        let mut h = profiled(&source);
        h.add_module("crop").unwrap();
        h.set_enabled("crop", true).unwrap();
        h.set_param("crop", "cx", 0.1).unwrap();
        h.set_param("crop", "cw", 0.9).unwrap();
        let mut session = NativeGpuSession::new(&mut pipe, &source);
        for op in ["sigmoid", "filmicrgb", "agx", "basecurve"] {
            let mut other = h.clone();
            if op != "sigmoid" {
                other.set_enabled("sigmoid", false).unwrap();
                other.add_module(op).unwrap();
                other.set_enabled(op, true).unwrap();
            }
            let fit = Some([192, 144]);
            let plain = render_stock(&source, &other, fit).unwrap();
            other.look = Some((
                lx_profiles::look_hash(xml),
                Arc::new(lx_profiles::PreparedLook::parse(xml, false).unwrap()),
                1.,
            ));
            let cpu = render_stock(&source, &other, fit).unwrap();
            changed(&plain, &cpu);
            eprintln!("mapper {op} xtrans {xt}");
            compare(&cpu.data, &session.render(&other, fit, None).unwrap().data);
        }
    }
}

/// The table of a look belongs behind the table of the camera profile, before
/// the tone curve. The same table inside a profile is the reference.
#[test]
fn creative_table_runs_in_the_camera_stage() {
    let table_only = br#"<x xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:PresetType="Look" crs:SupportsAmount="True"/>"#;
    let with_curve = br#"<x xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:PresetType="Look"
        crs:SupportsAmount="True" crs:ToneCurvePV2012="0,0 128,115 255,255"/>"#;
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let source = sensor(xt, 384, 288);
        let with = profiled(&source);
        let mut table = with.camera_profile.as_ref().unwrap().1.look.clone().unwrap();
        // Strong and dependent on brightness, so that its place shows.
        for (i, v) in table.data.iter_mut().enumerate() {
            *v = match i % 3 { 0 => (i / 9) as f32 * 1.5, 1 => 1. + (i / 36) as f32 * 0.2, _ => 1.1 - (i / 36) as f32 * 0.15 };
        }
        let profile = |look| {
            let mut history = with.clone();
            let mut profile = (*with.camera_profile.as_ref().unwrap().1).clone();
            profile.look = look;
            history.camera_profile = Some(([if profile.look.is_some() { 7 } else { 8 }; 32], Arc::new(profile)));
            history
        };
        let look = |xml: &[u8], amount| {
            let look = lx_profiles::PreparedLook::parse(xml, false).unwrap().with_table(table.clone());
            Some((lx_profiles::look_hash(xml), Arc::new(look), amount))
        };
        for curve in [false, true] {
            let mut reference = profile(Some(table.clone()));
            reference.camera_profile_curve = curve;
            let mut looked = profile(None);
            looked.camera_profile_curve = curve;
            let mut bare = looked.clone();
            bare.camera_profile = None;
            let mut cache = StockCache::default();
            let mut session = NativeGpuSession::new(&mut pipe, &source);
            for fit in [Some([193, 145]), None] {
                let expected = render_stock(&source, &reference, fit).unwrap();
                looked.look = None;
                let plain = render_stock(&source, &looked, fit).unwrap();
                looked.look = look(table_only, 1.);
                assert!(looked.finishing_look().is_none());
                let actual = render_stock_cached(&mut cache, &source, &looked, fit).unwrap();
                compare(&expected.data, &actual.data);
                changed(&plain, &actual);
                for (xml, amount) in [(&table_only[..], 0.5), (&with_curve[..], 1.3), (&table_only[..], 2.)] {
                    for history in [&mut looked, &mut bare] {
                        history.look = look(xml, amount);
                        let cpu = render_stock_cached(&mut cache, &source, history, fit).unwrap();
                        same(&render_stock(&source, history, fit).unwrap(), &cpu);
                        if fit.is_some() {
                            compare(&cpu.data, &session.render(history, fit, None).unwrap().data);
                        }
                        changed(&cpu, &actual);
                    }
                }
            }
        }
    }
}

#[test]
fn user_tone_curve_profiles() {
    let mut pipe = GpuPipe::new().unwrap();
    let mut display = NativeGpuDisplay::default();
    display.grade.curve.parametric.lights = 40.;
    display.grade.curve.points[1].add([0.4, 0.47]).unwrap();
    for xt in [false, true] {
        let mut source = sensor(xt, 384, 288);
        source.metadata.focal_length = 50.;
        source.metadata.orientation = lx_op_flip::exif_to_flip_bits(6);
        let mut h = profiled(&source);
        creative(&mut h);
        attach_lcp(&mut h);
        h.add_module("crop").unwrap();
        h.set_enabled("crop", true).unwrap();
        h.set_param("crop", "cx", 0.1).unwrap();
        h.set_param("crop", "cw", 0.9).unwrap();
        let mut session = NativeGpuSession::new(&mut pipe, &source);
        for op in ["sigmoid", "filmicrgb", "agx", "basecurve", "profile"] {
            let mut edit = h.clone();
            if op == "profile" {
                edit.camera_profile_curve = true;
            } else if op != "sigmoid" {
                edit.set_enabled("sigmoid", false).unwrap();
                edit.add_module(op).unwrap();
                edit.set_enabled(op, true).unwrap();
            }
            let fit = Some([145, 193]);
            let mut cpu = render_stock(&source, &edit, fit).unwrap();
            lx_grade::process_in_place(&mut cpu.data, &display.grade);
            let before = session.render_shared_display(&edit, fit, Default::default()).unwrap();
            let after = session.render_shared_display(&edit, fit, display).unwrap();
            changed(&before, &after);
            eprintln!("xt={xt} mapper={op}");
            compare(&cpu.data, &after.data);
            same(&before, &session.render_shared_display(&edit, fit, Default::default()).unwrap());
        }
    }
}

#[test]
fn user_tone_curve_bands() {
    let mut pipe = GpuPipe::new().unwrap();
    let mut display = NativeGpuDisplay::default();
    display.grade.curve.parametric.darks = -30.;
    for xt in [false, true] {
        let source = sensor(xt, 192, 1824);
        let mut history = profiled(&source);
        history.camera_profile_curve = true;
        let mut cache = NativeGpuSourceCache::default();
        let full = cache.render_shared_display(&mut pipe, &source, &history, None, display).unwrap();
        let bands = cache.render_bands(&mut pipe, &source, &history, display,
            [192, 1824, 0], false, false, true).unwrap();
        compare(&full.data, &bands.data);
    }
}
