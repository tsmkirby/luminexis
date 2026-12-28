use super::*;
use crate::raw_input::{RawInput, RawPixels};
use crate::raw_prefix::{
    StockCache,
    camera_look::tests::{compare, fixture},
    render_stock, render_stock_cached,
};

#[path="ashift_routes.rs"]
mod ashift_routes;

#[path="creative_tests.rs"]
mod creative_tests;

fn sensor(xtrans: bool, w: u32, h: u32) -> RawSource {
    let mut source =
        RawSource::from_ldr_raster(ImageF32::new(1, 1, 4, vec![0.; 4]).unwrap(), 1, None).unwrap();
    let filters = if xtrans { 9 } else { 0x94949494 };
    let data = (0..w * h)
        .map(|i| (400 + ((i % w) * 38 + (i / w) * 2) % 13000) as u16)
        .collect();
    source.input = RawInput {
        width: w,
        height: h,
        pixels: RawPixels::MosaicU16(data),
        crop: [0; 4],
        black: 0,
        black_separate: [0; 4],
        white: 16384,
        filters,
        xtrans: xtrans.then_some([
            [1, 2, 1, 1, 0, 1],
            [0, 1, 0, 2, 1, 2],
            [1, 2, 1, 1, 0, 1],
            [1, 0, 1, 1, 2, 1],
            [2, 1, 2, 0, 1, 0],
            [1, 0, 1, 1, 2, 1],
        ]),
        white_balance: [1.; 4],
        fuji_rotation_pos: 0,
        pixel_aspect_ratio: 1.,
    };
    source.metadata = lx_history::ImageMetadata {
        raw: true,
        raw_prepare: true,
        matrix_correction: true,
        filters,
        sensor_white_point: 16384,
        camera_white_balance: Some([1.; 4]),
        daylight_multipliers: Some([1.; 4]),
        input_profile_type: Some(lx_op_colorin::ProfileKind::StandardMatrix as i32),
        standard_camera_matrix: Some([1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.]),
        raw_buffer: Some(lx_history::RawBuffer {
            width: w,
            height: h,
            channels: 1,
            ..Default::default()
        }),
        ..Default::default()
    };
    source
}
fn profiled(source: &RawSource) -> History {
    let mut history = source.history(Default::default()).unwrap();
    let mut p = (*fixture().profile.unwrap()).clone();
    p.tone_curve = None;
    history.camera_profile = Some(([77; 32], Arc::new(p)));
    history
}
fn changed(a: &ImageF32, b: &ImageF32) {
    assert!(
        a.data
            .iter()
            .zip(&b.data)
            .any(|(x, y)| (x - y).abs() > 0.001)
    );
}
fn same(a: &ImageF32, b: &ImageF32) {
    assert!(bytemuck::cast_slice::<_, u32>(&a.data) == bytemuck::cast_slice::<_, u32>(&b.data));
}
const CALIBRATED: Option<[i16;15]> = Some([45,-30,13,20,-70,4,80,20,0,0,100,0,0,10,90]);

#[test]
fn calibration_hash_boundary() {
    let source=sensor(false,192,144);
    let mut h=profiled(&source);
    let keys=|h:&History| ["colorin","channelmixerrgb","sigmoid"].map(|op|
        crate::raw_prefix::cache::stage_hash(h,None,&Instance::base(op)).unwrap());
    let off=keys(&h);
    h.calibration=CALIBRATED;
    let on=keys(&h);
    assert_eq!(off[0],on[0]);
    assert_ne!(off[1],on[1]);
    assert_ne!(off[2],on[2]);
}

#[test]
fn calibration_mixer_input() {
    let mut pipe = GpuPipe::new().unwrap();
    let source = sensor(false, 384, 288);
    let mut h = source.history(Default::default()).unwrap();
    let mut capture = |h: &History| {
        prepare_gpu(&mut pipe, &source, h, Some([193, 145])).unwrap();
        pipe.capture_native_pre_mixer().unwrap().0
    };
    let before = capture(&h);
    h.calibration = CALIBRATED;
    changed(&before, &capture(&h));
    h.calibration = None;
    same(&before, &capture(&h));
}

#[test]
fn calibration_routes() {
    let mut pipe = GpuPipe::new().unwrap();
    for kind in 0..3 {
        let source = if kind==2 {
            let data = (0..384*288).flat_map(|i| [(i%53) as f32/53.,0.3,0.1,1.]).collect();
            RawSource::from_ldr_raster(ImageF32::new(384,288,4,data).unwrap(),1,None).unwrap()
        } else { sensor(kind==1,384,288) };
        let mut history = source.history(Default::default()).unwrap();
        let fit=Some([191,145]);
        let mut cache=StockCache::default();
        let mut session=NativeGpuSession::new(&mut pipe,&source);
        let off=render_stock_cached(&mut cache,&source,&history,fit).unwrap();
        let gpu_off=(kind!=2).then(||session.render(&history,fit,None).unwrap());
        history.calibration=CALIBRATED;
        let on=render_stock_cached(&mut cache,&source,&history,fit).unwrap();
        changed(&off,&on);
        same(&on,&render_stock(&source,&history,fit).unwrap());
        if let Some(off)=&gpu_off {
            let gpu_on=session.render(&history,fit,None).unwrap();
            changed(off,&gpu_on);
            compare(&on.data,&gpu_on.data);
        }
        history.calibration=None;
        same(&off,&render_stock_cached(&mut cache,&source,&history,fit).unwrap());
        if let Some(off)=gpu_off {same(&off,&session.render(&history,fit,None).unwrap());}
    }
}

#[test]
fn profile_curve_routes() {
    check_profile_curve_routes(None);
}
#[test]
fn calibration_profile_curve_routes() {
    check_profile_curve_routes(CALIBRATED);
}
fn check_profile_curve_routes(calibration: Option<[i16;15]>) {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let source = sensor(xt, 384, 288);
        let mut history = profiled(&source);
        history.calibration = calibration;
        let mut cache = StockCache::default();
        let fit = Some([192, 144]);
        let mut session = NativeGpuSession::new(&mut pipe, &source);
        let off = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
        let gpu_off = session.render(&history, fit, None).unwrap();
        history.camera_profile_curve = true;
        let on = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
        let gpu_on = session.render(&history, fit, None).unwrap();
        changed(&off, &on);
        changed(&gpu_off, &gpu_on);
        compare(&on.data, &gpu_on.data);
        history.camera_profile_curve = false;
        same(
            &off,
            &render_stock_cached(&mut cache, &source, &history, fit).unwrap(),
        );
        same(&gpu_off, &session.render(&history, fit, None).unwrap());
        history.camera_profile_curve = true;
        for op in ["filmicrgb", "agx", "basecurve"] {
            let mut other = history.clone();
            other.set_enabled("sigmoid", false).unwrap();
            other.add_module(op).unwrap();
            other.set_enabled(op, true).unwrap();
            other.camera_profile_curve = false;
            let original = render_stock(&source, &other, fit).unwrap();
            let original_gpu = session.render(&other, fit, None).unwrap();
            other.camera_profile_curve = true;
            same(&on, &render_stock(&source, &other, fit).unwrap());
            same(&gpu_on, &session.render(&other, fit, None).unwrap());
            other.camera_profile_curve = false;
            same(&original, &render_stock(&source, &other, fit).unwrap());
            same(&original_gpu, &session.render(&other, fit, None).unwrap());
            assert!(other.effective(&Instance::base(op)).unwrap().enabled);
            assert!(!other.effective(&Instance::base("sigmoid")).unwrap().enabled);
        }
        let full = render_stock(&source, &history, None).unwrap();
        let rect = [96, 96, 144, 96];
        let window = cache.render_window(&source, &history, rect).unwrap();
        let mut expected = Vec::new();
        for y in 96..192 {
            let i = ((y * full.w + 96) * 4) as usize;
            expected.extend_from_slice(&full.data[i..i + 144 * 4]);
        }
        compare(&window.data, &expected);
        let mut exports = NativeGpuSourceCache::default();
        let mut plain = history.clone();
        plain.camera_profile_curve = false;
        let detail = |pipe: &mut GpuPipe, c: &mut NativeGpuSourceCache, h: &History| {
            c.render_detail(pipe, &source, h, [0, 0, 384, 288], rect, Default::default())
                .unwrap()
        };
        changed(
            &detail(&mut pipe, &mut exports, &history),
            &detail(&mut pipe, &mut exports, &plain),
        );
        let half = |w: u32, h: u32| {
            Ok(lx_op_finalscale::Roi::new(
                0,
                0,
                (w / 2) as i32,
                (h / 2) as i32,
                0.5,
            ))
        };
        let mut exports = crate::raw_prefix::NativeGpuSourceCache::default();
        let resized = exports
            .try_render_resized_lab(&mut pipe, &source, &history, half)
            .unwrap()
            .unwrap();
        let other = exports
            .try_render_resized_lab(&mut pipe, &source, &plain, half)
            .unwrap()
            .unwrap();
        assert!(
            resized
                .data
                .iter()
                .zip(&other.data)
                .any(|(x, y)| (x - y).abs() > 0.001)
        );
        for scale in [1., 0.5] {
            let roi = |w: u32, h: u32| {
                Ok(lx_op_finalscale::Roi::new(
                    0,
                    0,
                    (w as f32 * scale) as i32,
                    (h as f32 * scale) as i32,
                    scale,
                ))
            };
            let stages =
                crate::raw_prefix::render_export_lab_stages(&source, &history, roi, |_, _| {})
                    .unwrap();
            let strips = crate::raw_prefix::render_export_lab(&source, &history, roi).unwrap();
            compare(&stages.data, &strips.data);
        }
        let mut blend = history.blend_params(&Instance::base("exposure")).unwrap();
        blend.mask_mode = 1 | 4;
        blend.space = 4;
        blend.mode = 0x18;
        blend.opacity = 100.;
        blend.channel_flags = 1;
        blend.ranges[0] = [0.05, 0.1, 0.4, 0.6];
        let id = history
            .add_masked_instance("exposure", "range".into(), None, &blend, &[])
            .unwrap();
        history.set_instance_param(&id, "exposure", 1.).unwrap();
        let masked_cpu = render_stock(&source, &history, None).unwrap();
        changed(&full, &masked_cpu);
        let masked = exports.render_lab(&mut pipe, &source, &history).unwrap();
        history.camera_profile_curve = false;
        changed(&masked_cpu, &render_stock(&source, &history, None).unwrap());
        let off_masked = exports.render_lab(&mut pipe, &source, &history).unwrap();
        assert!(
            masked
                .data
                .iter()
                .zip(&off_masked.data)
                .any(|(x, y)| (x - y).abs() > 0.001)
        );
    }
}
#[test]
fn profile_curve_bands() {
    check_profile_curve_bands(None);
}
#[test]
fn calibration_profile_curve_bands() {
    check_profile_curve_bands(CALIBRATED);
}
fn check_profile_curve_bands(calibration: Option<[i16;15]>) {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let source = sensor(xt, 192, 1824);
        let mut history = profiled(&source);
        history.calibration = calibration;
        history.camera_profile_curve = true;
        let mut cache = NativeGpuSourceCache::default();
        let full = cache.render_lab(&mut pipe, &source, &history).unwrap();
        let bands = cache
            .render_bands(
                &mut pipe,
                &source,
                &history,
                Default::default(),
                [192, 1824, 0],
                false,
                true,
                true,
            )
            .unwrap();
        compare(&full.data, &bands.data);
    }
}

#[test]
fn profile_curve_rotated_crop() {
    check_profile_curve_rotated_crop(None);
}
#[test]
fn calibration_profile_curve_rotated_crop() {
    check_profile_curve_rotated_crop(CALIBRATED);
}
fn check_profile_curve_rotated_crop(calibration: Option<[i16;15]>) {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let mut source = sensor(xt, 384, 288);
        source.metadata.orientation = lx_op_flip::exif_to_flip_bits(6);
        let mut h = profiled(&source);
        h.calibration = calibration;
        h.add_module("crop").unwrap();
        h.set_enabled("crop", true).unwrap();
        h.set_param("crop", "cx", 0.1).unwrap();
        h.set_param("crop", "cw", 0.9).unwrap();
        h.set_param("exposure", "exposure", 0.35).unwrap();
        h.add_module("colorbalancergb").unwrap();
        h.set_enabled("colorbalancergb", true).unwrap();
        h.set_param("colorbalancergb", "contrast", 0.1).unwrap();
        let mut session = NativeGpuSession::new(&mut pipe, &source);
        let cpu = render_stock(&source, &h, None).unwrap();
        assert!(cpu.w < 288 && cpu.h == 384);
        let gpu = session.render(&h, None, None).unwrap();
        h.camera_profile_curve = true;
        changed(&cpu, &render_stock(&source, &h, None).unwrap());
        changed(&gpu, &session.render(&h, None, None).unwrap());
        h.camera_profile_curve = false;
        same(&cpu, &render_stock(&source, &h, None).unwrap());
        same(&gpu, &session.render(&h, None, None).unwrap());
    }
}

#[test]
fn profile_curve_keys_exposure_and_analysis() {
    let source = sensor(false, 192, 144);
    let mut h = profiled(&source);
    let key = |h: &History, op: &str| {
        crate::raw_prefix::cache::stage_hash(h, None, &Instance::base(op)).unwrap()
    };
    let before = key(&h, "channelmixerrgb");
    let tone = key(&h, "sigmoid");
    h.camera_profile_curve = true;
    assert_eq!(before, key(&h, "channelmixerrgb"));
    assert_ne!(tone, key(&h, "sigmoid"));
    let e = commit_exposure(&source, &h.effective(&Instance::base("exposure")).unwrap()).unwrap();
    let (black, scale) = lx_op_exposure::black_scale(&e);
    let curve = crate::raw_prefix::camera_look::tone::prepare(&h).unwrap();
    for (x, y) in [(0.18, 0.3470238), (1., 0.99234027)] {
        let mut out = [0.; 4];
        curve.strip(&[(x - black) * scale; 4], &mut out);
        assert!((out[0] - y).abs() < 1e-5);
    }
    let mut pipe = GpuPipe::new().unwrap();
    pipe.set_profile_curve(Some(&curve));
    let mut gpu = pipe.analysis().unwrap();
    let src = ImageF32::new(16, 16, 4, vec![0.3; 16 * 16 * 4]).unwrap();
    let image = gpu.fit_mixer_checkpoint(&src).unwrap();
    let (params, sigmoid) = mixer_analysis_settings(&h).unwrap();
    let run = |gpu: &mut crate::gpu::AnalysisGpu| {
        gpu.encoded_mixer(&image, params, 1., &sigmoid, &[(None, Default::default())])
            .unwrap()
    };
    let off = run(&mut gpu);
    gpu.set_mixer_profile(Some(&pipe));
    assert_ne!(off, run(&mut gpu));
    gpu.set_mixer_profile(None);
    assert_eq!(off, run(&mut gpu));
    h.camera_profile = None;
    let no_profile = key(&h, "sigmoid");
    assert!(!h.uses_profile_curve());
    h.camera_profile_curve = false;
    assert_eq!(no_profile, key(&h, "sigmoid"));
}

#[test]
fn lcp_routes() {
    check_lcp_routes(None);
}
#[test]
fn calibration_lcp_routes() {
    check_lcp_routes(CALIBRATED);
}
fn check_lcp_routes(calibration: Option<[i16;15]>) {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let mut source = sensor(xt, 384, 288);
        source.metadata.focal_length = 50.;
        source.metadata.aperture = 4.;
        source.metadata.exif_crop_factor = 1.5;
        let mut h = source.history(Default::default()).unwrap();
        h.calibration = calibration;
        let mut cache = StockCache::default();
        let mut session = NativeGpuSession::new(&mut pipe, &source);
        let fit = Some([192, 144]);
        let off = render_stock_cached(&mut cache, &source, &h, fit).unwrap();
        let gpu_off = session.render(&h, fit, None).unwrap();
        attach_lcp(&mut h);
        let on = render_stock_cached(&mut cache, &source, &h, fit).unwrap();
        changed(&off, &on);
        let gpu_on = session.render(&h, fit, None).unwrap();
        changed(&gpu_off, &gpu_on);
        compare(&on.data, &gpu_on.data);
        let full = render_stock(&source, &h, None).unwrap();
        let window = cache.render_window(&source, &h, [96, 96, 144, 96]).unwrap();
        let mut expected = Vec::new();
        for y in 96..192 {
            let i = ((y * full.w + 96) * 4) as usize;
            expected.extend_from_slice(&full.data[i..i + 144 * 4]);
        }
        // Region output also has a 16-bit delivery contract.
        let code = |x: f32| (x.clamp(0., 1.) * 65535.).round() as u16;
        assert_eq!(window.data.len(), expected.len());
        let codes = window
            .data
            .iter()
            .zip(&expected)
            .map(|(&x, &y)| {
                assert!(x.is_finite() && y.is_finite());
                code(x).abs_diff(code(y))
            })
            .max()
            .unwrap();
        eprintln!("window max {codes} codes");
        assert!(codes <= 1);
        h.lens_profile = None;
        same(
            &off,
            &render_stock_cached(&mut cache, &source, &h, fit).unwrap(),
        );
        same(&gpu_off, &session.render(&h, fit, None).unwrap());
    }
}

#[test]
fn lcp_grid_flat_mask_and_gpu() {
    use lx_op_lens::{
        DEFAULT_WARP_INTERPOLATOR, LensCorrection, Pipe, Roi, VignetteDisplay,
        lcp::{Lcp, Plane},
    };
    let dimensions = [128, 96];
    let d = Plane {
        center: [62., 49.],
        focal: [97., 95.],
        radial: [0.15, -0.04, 0.02],
        tangent: [0.003, -0.002],
        scale: 1.,
    };
    let g = Plane {
        center: [63., 47.],
        focal: [99., 98.],
        radial: [0.; 3],
        tangent: [0.; 2],
        scale: 1.,
    };
    let red = Plane {
        scale: 1.002,
        radial: [0.01, -0.02, 0.03],
        ..g
    };
    let blue = Plane {
        scale: 0.999,
        center: [63.2, 46.8],
        ..g
    };
    let v = Plane {
        center: [64., 48.],
        focal: [88., 90.],
        radial: [-0.35, 0.05, -0.02],
        ..g
    };
    let m = Lcp::new(dimensions, Some(d), Some([red, g, blue]), Some(v));
    assert!(m.inverse_scale < 1. && m.inverse_scale > 0.8);
    let mut err = 0f64;
    let mut input = Vec::new();
    let mut mask = Vec::new();
    for y in 0..96 {
        for x in 0..128 {
            let p = [x as f32, y as f32];
            let xy = m.map(p);
            let u = (63.5 + (x as f64 - 63.5) * m.inverse_scale as f64 - 62.) / 97.;
            let w = (47.5 + (y as f64 - 47.5) * m.inverse_scale as f64 - 49.) / 95.;
            let r = u * u + w * w;
            let k = 1. + 0.15 * r - 0.04 * r * r + 0.02 * r * r * r;
            let gx = 62. + 97. * (u * k - 0.002 * (r + 2. * u * u) + 0.006 * u * w);
            let gy = 49. + 95. * (w * k + 0.003 * (r + 2. * w * w) - 0.004 * u * w);
            let t = ((gx - 63.) / 99.).powi(2) + ((gy - 47.) / 98.).powi(2);
            let k = 1.002 * (1. + 0.01 * t - 0.02 * t * t + 0.03 * t * t * t);
            let expected = [
                [63. + k * (gx - 63.), 47. + k * (gy - 47.)],
                [gx, gy],
                [63.2 + 0.999 * (gx - 63.), 46.8 + 0.999 * (gy - 47.)],
            ];
            for (a, b) in xy.into_iter().flatten().zip(expected.into_iter().flatten()) {
                err = err.max((a as f64 - b).abs() / 128.);
            }
            let z = ((x as f64 - 64.) / 88.).powi(2) + ((y as f64 - 48.) / 90.).powi(2);
            let falloff = 1. - 0.35 * z + 0.05 * z * z - 0.02 * z * z * z;
            err = err.max((m.gain(p) as f64 * falloff - 1.).abs());
            let subject = if (15..28).contains(&x) && (18..35).contains(&y) {
                1.
            } else {
                0.
            };
            mask.push(subject);
            input.extend([
                x as f32 / 128.,
                subject * falloff as f32,
                falloff as f32,
                1.,
            ]);
        }
    }
    eprintln!("f64 grid and flat max {err:e}");
    assert!(err < 1e-5);
    let pipe = Pipe {
        dimensions,
        interpolation: DEFAULT_WARP_INTERPOLATOR,
        monochrome: false,
        mask_display: 0,
    };
    let mut lens = LensCorrection::default();
    lens.lcp = Some(m);
    let roi = Roi::new(0, 0, 128, 96, 1.);
    let mut cpu = vec![0.; input.len()];
    let mut warped = vec![0.; mask.len()];
    lens.process(pipe, Default::default(), 4, &input, roi, &mut cpu, roi)
        .unwrap();
    lens.distort_mask(pipe, &mask, roi, &mut warped, roi)
        .unwrap();
    for (p, a) in cpu.chunks_exact(4).zip(warped) {
        assert!((p[1].clamp(0., 1.) - a).abs() < 1e-5);
        assert!((p[2] - 1.).abs() < 1e-5);
    }
    let mut point = [[20., 25.]];
    assert!(lens.distort_transform(pipe, &mut point));
    assert!(lens.distort_backtransform(pipe, &mut point));
    assert!((point[0][0] - 20.).abs() < 0.001 && (point[0][1] - 25.).abs() < 0.001);
    let gpu = GpuPipe::new()
        .unwrap()
        .eval_lens(&input, &lens, pipe, VignetteDisplay::default(), roi, roi)
        .unwrap();
    compare(&cpu, &gpu);
}

fn attach_lcp(h: &mut History) {
    let xml=br#"<root Lens="Synthetic" SensorFormatFactor="1" FocalLength="50">
          <PerspectiveModel FocalLengthX="0.55" ImageXCenter="0.51" RadialDistortParam1="-0.15" RadialDistortParam2="0.02" RadialDistortParam3="-0.01" TangentialDistortParam1="0.001">
            <ChromaticGreenModel FocalLengthX="0.55"/>
            <ChromaticRedGreenModel FocalLengthX="0.55" ScaleFactor="1.002"/>
            <ChromaticBlueGreenModel FocalLengthX="0.55" RadialDistortParam1="-0.01"/>
            <VignetteModel FocalLengthX="0.6" VignetteModelParam1="-0.3"/>
          </PerspectiveModel></root>"#;
    h.lens_profile = Some(([23; 32], Arc::new(lx_profiles::parse_lcp(xml).unwrap())));
}
#[test]
fn lcp_crop_export_and_keys() {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let mut source = sensor(xt, 384, 288);
        source.metadata.focal_length = 50.;
        source.metadata.orientation = lx_op_flip::exif_to_flip_bits(6);
        let mut h = source.history(Default::default()).unwrap();
        h.add_module("crop").unwrap();
        h.set_enabled("crop", true).unwrap();
        h.set_param("crop", "cx", 0.1).unwrap();
        h.set_param("crop", "cw", 0.9).unwrap();
        attach_lcp(&mut h);
        let key = |h: &History| cache_hash(h, None, through_camera).unwrap();
        let original = key(&h);
        h.lens_profile.as_mut().unwrap().0 = [44; 32];
        assert_ne!(original, key(&h));
        let cpu = render_stock(&source, &h, None).unwrap();
        assert!(cpu.w < 288 && cpu.h == 384);
        let mut session = NativeGpuSession::new(&mut pipe, &source);
        let gpu = session.render(&h, None, None).unwrap();
        compare(&cpu.data, &gpu.data);
        let half = |w: u32, h: u32| {
            Ok(lx_op_finalscale::Roi::new(
                0,
                0,
                (w / 2) as i32,
                (h / 2) as i32,
                0.5,
            ))
        };
        let mut exports = NativeGpuSourceCache::default();
        let resized = exports
            .try_render_whole_resized_lab(&mut pipe, &source, &h, half)
            .unwrap()
            .unwrap()
            .0;
        let strips = crate::raw_prefix::render_export_lab(&source, &h, half).unwrap();
        let stages =
            crate::raw_prefix::render_export_lab_stages(&source, &h, half, |_, _| {}).unwrap();
        compare(&strips.data, &stages.data);
        assert_eq!((resized.w, resized.h), (strips.w, strips.h));
        h.lens_profile = None;
        let off = exports
            .try_render_whole_resized_lab(&mut pipe, &source, &h, half)
            .unwrap()
            .unwrap()
            .0;
        changed(&off, &resized);
        changed(
            &strips,
            &crate::raw_prefix::render_export_lab(&source, &h, half).unwrap(),
        );
    }
}

#[test]
fn lcp_banded_export() {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let mut source = sensor(xt, 192, 1824);
        source.metadata.focal_length = 50.;
        let mut history = source.history(Default::default()).unwrap();
        attach_lcp(&mut history);
        let mut cache = NativeGpuSourceCache::default();
        cache.run_whole_lab(&mut pipe, &source, &history).unwrap();
        let full = read_gpu_lab(&mut pipe).unwrap();
        let bands = cache
            .render_bands(
                &mut pipe,
                &source,
                &history,
                Default::default(),
                [192, 1824, 0],
                false,
                true,
                true,
            )
            .unwrap();
        compare(&full.data, &bands.data);
    }
}

/// Every route samples the same pixels on a noisy camera-sized frame. The lens
/// window of this profile used to start in an odd column, where RCD gives a
/// slightly different grain than the window route's own tile phase.
#[test]
fn lcp_camera_sized_routes_agree() {
    let mut pipe = GpuPipe::new().unwrap();
    let (w, h) = (6244, 1200);
    let mut source = sensor(false, w, h);
    if let RawPixels::MosaicU16(data) = &mut source.input.pixels {
        let mut seed = 7u32;
        for v in data {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *v = (*v as u32 * 3 / 4 + (seed >> 20)) as u16;
        }
    }
    source.metadata.focal_length = 35.;
    source.metadata.exif_crop_factor = 52. / 35.;
    let mut history = source.history(Default::default()).unwrap();
    let xml = br#"<root Lens="Synthetic" SensorFormatFactor="1.5" FocalLength="35"><PerspectiveModel FocalLengthX="1.5" RadialDistortParam1="-0.03" RadialDistortParam2="0.01">
        <ChromaticRedGreenModel ScaleFactor="1.0003" RadialDistortParam1="0.0004"/><ChromaticGreenModel RadialDistortParam1="-0.03" RadialDistortParam2="0.01"/><ChromaticBlueGreenModel ScaleFactor="0.9997" RadialDistortParam1="-0.0004"/></PerspectiveModel></root>"#;
    history.lens_profile = Some(([24; 32], Arc::new(lx_profiles::parse_lcp(xml).unwrap())));
    let gpu = NativeGpuSourceCache::default()
        .render_export_linear(&mut pipe, &source, &history, false, Default::default(), None)
        .unwrap()
        .0;
    let full = render_stock(&source, &history, None).unwrap();
    compare(&full.data, &gpu.data);
    let cache = StockCache::default();
    compare(&cache.render_window(&source, &history, [0, 0, w, h]).unwrap().data, &gpu.data);
    // An interior window, away from every edge.
    let [x, y, ww, wh] = [2501, 333, 700, 500];
    let window = cache.render_window(&source, &history, [x, y, ww, wh]).unwrap();
    let expected: Vec<f32> = (y..y + wh)
        .flat_map(|row| {
            let start = ((row * w + x) * 4) as usize;
            full.data[start..start + ww as usize * 4].iter().copied()
        })
        .collect();
    compare(&window.data, &expected);
}

/// Fit sizes that do not divide the photo, on both sensor types and engines.
#[test]
fn lcp_uneven_fit_sizes() {
    let mut pipe = GpuPipe::new().unwrap();
    for (xt, w, h) in [(false, 1366, 911), (false, 1021, 1531), (true, 1290, 858)] {
        let mut source = sensor(xt, w, h);
        source.metadata.focal_length = 50.;
        let mut history = source.history(Default::default()).unwrap();
        attach_lcp(&mut history);
        for fit in [[1279, 719], [1000, 700], [997, 663], [613, 409], [401, 400], [333, 777], [211, 97]] {
            let cpu = render_stock(&source, &history, Some(fit)).unwrap();
            let gpu = NativeGpuSession::new(&mut pipe, &source).render(&history, Some(fit), None).unwrap();
            assert_eq!((cpu.w, cpu.h), (gpu.w, gpu.h));
            compare(&cpu.data, &gpu.data);
        }
    }
}

/// A drag starts from the lens-corrected picture that the cache keeps. It must
/// give the bits of a cold render, whatever was edited in between.
#[test]
fn lcp_cached_drag_equals_cold_render() {
    for xt in [false, true] {
        let mut source = sensor(xt, 1366, 911);
        source.metadata.focal_length = 50.;
        let mut history = source.history(Default::default()).unwrap();
        let mut cache = StockCache::default();
        for fit in [Some([997, 663]), None] {
            for (lens, exposure, contrast) in [
                (true, 0.7, 1.5), (true, 1.1, 1.5), (true, 1.1, 1.8), (false, 1.1, 1.8),
                (true, 0.2, 1.8), (true, 0.7, 1.5), (false, 0.7, 1.5), (true, 0.7, 1.5),
            ] {
                history.lens_profile = None;
                if lens { attach_lcp(&mut history); }
                history.set_param("exposure", "exposure", exposure).unwrap();
                history.set_param("sigmoid", "middle_grey_contrast", contrast).unwrap();
                let warm = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
                same(&render_stock(&source, &history, fit).unwrap(), &warm);
            }
        }
    }
}

#[test]
fn effects_vignette_routes() {
    let mut pipe = GpuPipe::new().unwrap();
    for style in lx_gc_effects::VignetteStyle::ALL {
        for kind in 0..3 {
            let source = if kind == 2 {
                let data = (0..384 * 288)
                    .flat_map(|i| [(i % 53) as f32 / 53., 0.3, 0.1, 1.])
                    .collect();
                RawSource::from_ldr_raster(ImageF32::new(384, 288, 4, data).unwrap(), 1, None)
                    .unwrap()
            } else {
                sensor(kind == 1, 384, 288)
            };
            let mut history = source.history(Default::default()).unwrap();
            let fit = Some([191, 145]);
            let mut cache = StockCache::default();
            let mut session = NativeGpuSession::new(&mut pipe, &source);
            let off = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
            let gpu_off = (kind != 2).then(|| session.render(&history, fit, None).unwrap());
            history.effects.vignette_style = style;
            history.effects.vignette_amount = -60.;
            let on = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
            changed(&off, &on);
            same(&on, &render_stock(&source, &history, fit).unwrap());
            if let Some(off) = &gpu_off {
                let gpu_on = session.render(&history, fit, None).unwrap();
                changed(off, &gpu_on);
                compare(&on.data, &gpu_on.data);
            }
            history.effects = Default::default();
            same(
                &off,
                &render_stock_cached(&mut cache, &source, &history, fit).unwrap(),
            );
            if let Some(off) = gpu_off {
                same(&off, &session.render(&history, fit, None).unwrap());
            }
        }
    }
}

#[test]
fn effects_glow_routes() {
    let mut pipe = GpuPipe::new().unwrap();
    for style in lx_gc_effects::GlowStyle::ALL {
        for kind in 0..3 {
            let source = if kind == 2 {
                let data = (0..384 * 288)
                    .flat_map(|i| [(i % 53) as f32 / 53., 0.3, 0.1, 1.])
                    .collect();
                RawSource::from_ldr_raster(ImageF32::new(384, 288, 4, data).unwrap(), 1, None)
                    .unwrap()
            } else {
                sensor(kind == 1, 384, 288)
            };
            let mut history = source.history(Default::default()).unwrap();
            let fit = Some([191, 145]);
            let mut cache = StockCache::default();
            let mut session = NativeGpuSession::new(&mut pipe, &source);
            let off = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
            let gpu_off = (kind != 2).then(|| session.render(&history, fit, None).unwrap());
            history.effects.glow_style = style;
            history.effects.glow[style as usize].amount = 70.;
            history.effects.glow[style as usize].highlights = 95.;
            let on = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
            changed(&off, &on);
            same(&on, &render_stock(&source, &history, fit).unwrap());
            if let Some(off) = &gpu_off {
                let gpu_on = session.render(&history, fit, None).unwrap();
                changed(off, &gpu_on);
                compare(&on.data, &gpu_on.data);
            }
            history.effects = Default::default();
            same(
                &off,
                &render_stock_cached(&mut cache, &source, &history, fit).unwrap(),
            );
            if let Some(off) = gpu_off {
                same(&off, &session.render(&history, fit, None).unwrap());
            }
        }
    }
}

#[test]
fn effects_bands() {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let source = sensor(xt, 192, 1824);
        let mut history = profiled(&source);
        history.effects.glow[0].amount = 55.;
        history.effects.vignette_amount = -40.;
        history.camera_profile_curve = true;
        let mut cache = NativeGpuSourceCache::default();
        let full = cache.render_lab(&mut pipe, &source, &history).unwrap();
        let bands = cache
            .render_bands(
                &mut pipe,
                &source,
                &history,
                Default::default(),
                [192, 1824, 0],
                false,
                true,
                true,
            )
            .unwrap();
        compare(&full.data, &bands.data);
    }
}

#[test]
fn effects_rotated_crop() {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let mut source = sensor(xt, 384, 288);
        source.metadata.orientation = lx_op_flip::exif_to_flip_bits(6);
        let mut h = profiled(&source);
        h.effects.glow[0].amount = 55.;
        h.effects.vignette_amount = -40.;
        h.add_module("crop").unwrap();
        h.set_enabled("crop", true).unwrap();
        h.set_param("crop", "cx", 0.1).unwrap();
        h.set_param("crop", "cw", 0.9).unwrap();
        h.set_param("exposure", "exposure", 0.35).unwrap();
        h.add_module("colorbalancergb").unwrap();
        h.set_enabled("colorbalancergb", true).unwrap();
        h.set_param("colorbalancergb", "contrast", 0.1).unwrap();
        let mut session = NativeGpuSession::new(&mut pipe, &source);
        let cpu = render_stock(&source, &h, None).unwrap();
        assert!(cpu.w < 288 && cpu.h == 384);
        let gpu = session.render(&h, None, None).unwrap();
        compare(&cpu.data, &gpu.data);
        h.camera_profile_curve = true;
        changed(&cpu, &render_stock(&source, &h, None).unwrap());
        changed(&gpu, &session.render(&h, None, None).unwrap());
        h.camera_profile_curve = false;
        same(&cpu, &render_stock(&source, &h, None).unwrap());
        same(&gpu, &session.render(&h, None, None).unwrap());
    }
}

#[test]
fn effects_detail_window() {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        for (width,height) in [(768,576),(3072,2112)] {
        let source = sensor(xt, width, height);
        let mut history = source.history(Default::default()).unwrap();
        history.effects.glow[0].amount = 65.;
        history.effects.vignette_amount = -65.;
        let rect = [96, 72, 480, 384];
        let whole = render_stock(&source, &history, None).unwrap();
        let cpu = StockCache::default()
            .render_window(&source, &history, rect)
            .unwrap();
        let gpu = NativeGpuSourceCache::default()
            .render_window(&mut pipe, &source, &history, rect, Default::default())
            .unwrap();
        let inner = |image: &ImageF32, ox: usize, oy: usize| {
            let mut pixels = Vec::new();
            for y in 64..320 {
                let start = ((y + oy) * image.w as usize + ox + 64) * 4;
                pixels.extend_from_slice(&image.data[start..start + 352 * 4]);
            }
            pixels
        };
        let reference = inner(&whole, 96, 72);
        compare(&reference, &inner(&cpu, 0, 0));
        compare(&reference, &inner(&gpu, 0, 0));
        }
    }
}

#[test]
fn effects_noisy_camera_fit() {
    let mut pipe = GpuPipe::new().unwrap();
    for xt in [false, true] {
        let mut source = sensor(xt, 4096, 3072);
        let RawPixels::MosaicU16(raw) = &mut source.input.pixels else {
            unreachable!()
        };
        let mut seed = 17u32;
        for value in raw.iter_mut() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *value += (seed >> 24) as u16;
        }
        source.metadata.orientation = lx_op_flip::exif_to_flip_bits(6);
        let mut h = source.history(Default::default()).unwrap();
        h.add_module("ashift").unwrap();
        h.set_param("ashift", "rotation", 3.25).unwrap();
        h.set_enabled("ashift", true).unwrap();
        h.add_module("crop").unwrap();
        h.set_param("crop", "cx", 0.09).unwrap();
        h.set_param("crop", "cw", 0.91).unwrap();
        h.set_enabled("crop", true).unwrap();
        h.effects.glow[0].amount = 60.;
        h.effects.vignette_amount = -45.;
        let fit = Some([1919, 1277]);
        let cpu = render_stock(&source, &h, fit).unwrap();
        let gpu = NativeGpuSession::new(&mut pipe, &source)
            .render(&h, fit, None)
            .unwrap();
        compare(&cpu.data, &gpu.data);
    }
}

#[test]
fn effects_raster_window() {
    let data = (0..384 * 288)
        .flat_map(|i| [(i % 53) as f32 / 53., 0.3, 0.1, 1.])
        .collect();
    let source = RawSource::from_ldr_raster(
        ImageF32::new(384, 288, 4, data).unwrap(), 1, None,
    ).unwrap();
    let mut history = source.history(Default::default()).unwrap();
    history.effects.vignette_amount = -60.;
    history.effects.glow[0].amount = 55.;
    let whole = render_stock(&source, &history, None).unwrap();
    let window = StockCache::default()
        .render_window(&source, &history, [17, 19, 161, 133]).unwrap();
    let expected: Vec<_> = (19..152).flat_map(|y| {
        let start = (y * 384 + 17) * 4;
        whole.data[start..start + 161 * 4].iter().copied()
    }).collect();
    compare(&expected, &window.data);
}

#[test]
fn effects_before_live_base_curve() {
    let mut pipe = GpuPipe::new().unwrap();
    for xtrans in [false,true] {
        let source=sensor(xtrans,512,384);
        let mut history=profiled(&source);
        history.camera_profile_curve=false;
        creative_tests::creative(&mut history);
        history.set_enabled("sigmoid",false).unwrap();
        history.add_module("basecurve").unwrap();
        history.set_enabled("basecurve",true).unwrap();
        let mut session=NativeGpuSession::new(&mut pipe,&source);
        for amount in [0.,55.,85.,0.] {
            history.effects.glow[0].amount=amount;
            history.effects.vignette_amount=-amount;
            history.effects.vignette_style=lx_gc_effects::VignetteStyle::ALL[0];
            let fit=Some([321,241]);
            let cpu=render_stock(&source,&history,fit).unwrap();
            compare(&cpu.data,&session.render(&history,fit,None).unwrap().data);
        }
    }
}
