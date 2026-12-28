use super::*;
use lx_profiles::{HueSatMap, LookTable};

pub(crate) fn fixture() -> Look {
    let data = |k: f32| {
        (0..36)
            .flat_map(|i| {
                let s = (i % 3) as f32;
                [
                    k * (i % 7) as f32,
                    1. + s * k * 0.03,
                    1. + k * (i / 12) as f32 * 0.04,
                ]
            })
            .collect()
    };
    let p = CameraProfile {
        unique_camera_model: "Synthetic".into(),
        name: "Test".into(),
        uuid: None,
        copyright: None,
        illuminant1: 17,
        illuminant2: Some(21),
        color_matrix1: identity_matrix(),
        color_matrix2: Some(identity_matrix()),
        calibration1: None,
        calibration2: None,
        forward_matrix1: None,
        forward_matrix2: None,
        huesat: Some(HueSatMap {
            hue_divs: 4,
            sat_divs: 3,
            val_divs: 3,
            encoding: 1,
            data1: data(1.),
            data2: Some(data(-0.5)),
        }),
        look: Some(LookTable {
            hue_divs: 4,
            sat_divs: 3,
            val_divs: 3,
            encoding: 0,
            data: data(0.7),
        }),
        tone_curve: Some(vec![(0., 0.), (1., 0.)]),
        baseline_exposure_offset: 0.25,
    };
    Look {
        calibration: None,
        hash: [1; 32],
        profile: Some(Arc::new(p)),
        extra: None,
        input: identity_matrix().map(|v| v as f32),
        output: identity_matrix().map(|v| v as f32),
        weight: 0.31,
        gain: 0.25f32.exp2(),
    }
}
pub(crate) fn pixels(n: usize) -> Vec<f32> {
    let mut pixels: Vec<_> = (0..n)
        .flat_map(|i| {
            [
                (i % 101) as f32 / 87.,
                (i % 79) as f32 / 83.,
                (i % 37) as f32 / 32.,
                0.75,
            ]
        })
        .collect();
    pixels[..12].copy_from_slice(&[
        f32::NAN,
        -0.,
        1.,
        1.,
        -1.,
        f32::INFINITY,
        0.,
        1.,
        1.5,
        0.2,
        0.4,
        1.,
    ]);
    pixels
}
pub(crate) fn compare(a: &[f32], b: &[f32]) {
    assert_eq!(a.len(), b.len());
    let mut max = 0f32;
    for (&x, &y) in a.iter().zip(b) {
        assert!(x.is_finite() && y.is_finite());
        max = max.max((x - y).abs());
    }
    eprintln!("max difference {max:e}");
    assert!(max <= 1e-5);
}
#[test]
fn lanes_and_strips() {
    let look = fixture();
    let mut a = pixels(4101);
    let mut b = a.clone();
    let mut c = a.clone();
    look.apply(&mut a);
    for pix in b.chunks_exact_mut(4) {
        look.strip(pix);
    }
    for strip in c.chunks_mut(4096) {
        look.strip(strip);
    }
    compare(&a, &b);
    compare(&a, &c);
    if std::env::var_os("LX_DCP_KERNEL_MS").is_some() {
        let input = pixels(1024 * 1024);
        let mut dst = input.clone();
        let mut samples = Vec::new();
        for _ in 0..9 {
            dst.copy_from_slice(&input);
            let start = std::time::Instant::now();
            look.apply(&mut dst);
            samples.push(start.elapsed().as_secs_f64() * 1000.);
        }
        samples.sort_by(f64::total_cmp);
        eprintln!(
            "DCP {} workers, ms {:?}, {}",
            lx_par::threads(),
            samples,
            lx_profiles::hex_hash(&lx_profiles::hash_bytes(bytemuck::cast_slice(&dst)))
        );
    }
}
#[test]
fn matrix_and_neutrals() {
    let mut p = (*fixture().profile.unwrap()).clone();
    p.huesat = None;
    p.look = None;
    p.baseline_exposure_offset = 0.;
    let work = rows(lx_op_filmicrgb::color::LIN_REC2020.matrix_in);
    let cam = [0.8, 0.1, 0.1, 0.15, 0.78, 0.07, 0.02, 0.2, 0.78];
    for (temp, w) in [(2856., 0.), (6500., 1.)] {
        assert_eq!(weight(&p, temp), w);
        let t = mul(cam, diag([1. + w, 1., 2. - w]));
        let undo = inv(t).unwrap();
        let forward = mul(work, mul(t, diag(mv(undo, [1.; 3]))));
        p.forward_matrix1 = Some(forward);
        p.forward_matrix2 = Some(forward);
        let look = build([1; 32], Arc::new(p.clone()), t, work, w).unwrap();
        let mut a = pixels(200);
        let b = a.split_off(12);
        let mut out = b.clone();
        look.apply(&mut out);
        compare(&b, &out);
        p.forward_matrix1 = None;
        p.forward_matrix2 = None;
        let look = build([1; 32], Arc::new(p.clone()), t, work, w).unwrap();
        let mut gray = [0.7; 4];
        look.apply(&mut gray);
        compare(&gray, &[0.7; 4]);
    }
}
#[test]
fn profile_cache_and_region() {
    use crate::{
        raw_input,
        raw_prefix::{StockCache, render_stock, render_stock_cached},
    };
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/corpus/d750.nef");
    let digest = || lx_profiles::hash_bytes(&std::fs::read(&path).unwrap());
    let before = digest();
    let mut source = raw_input::open(&path, lx_par::threads()).unwrap();
    // Keep a small Bayer rectangle in memory for full-resolution comparisons.
    let raw = &mut source.input;
    let raw_input::RawPixels::MosaicU16(data) = &mut raw.pixels else {
        panic!()
    };
    for y in 0..512 {
        let i = (y + 900) * raw.width as usize + 1000;
        data.copy_within(i..i + 768, y * 768);
    }
    data.truncate(512 * 768);
    raw.width = 768;
    raw.height = 512;
    raw.crop = [0; 4];
    let mut history = source.history(Default::default()).unwrap();
    let mut cache = StockCache::default();
    let fit = Some([360, 240]);
    let original = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
    history.camera_profile = Some(([1; 32], fixture().profile.unwrap()));
    let mut custom = history.clone();
    let id = Instance::base("channelmixerrgb");
    custom
        .set_param("channelmixerrgb", "illuminant", 7.)
        .unwrap();
    let mut weights = Vec::new();
    for (x, y) in [(0.44757, 0.40745), (0.3127, 0.329)] {
        custom.set_param("channelmixerrgb", "x", x).unwrap();
        custom.set_param("channelmixerrgb", "y", y).unwrap();
        weights.push(prepare(&source, &custom, &id).unwrap().weight);
    }
    assert!(
        weights[1] - weights[0] > 0.9,
        "custom white balance weights {weights:?}"
    );
    let edited = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
    assert!(
        edited
            .data
            .iter()
            .zip(&original.data)
            .any(|(x, y)| (x - y).abs() > 0.001)
    );
    compare(
        &edited.data,
        &render_stock(&source, &history, fit).unwrap().data,
    );
    history.camera_profile = None;
    let restored = render_stock_cached(&mut cache, &source, &history, fit).unwrap();
    assert!(
        original
            .data
            .iter()
            .zip(&restored.data)
            .all(|(x, y)| x.to_bits() == y.to_bits())
    );
    assert_eq!(cache.demosaic_renders, 1);
    history.camera_profile = Some(([1; 32], fixture().profile.unwrap()));
    let full = render_stock(&source, &history, None).unwrap();
    let rect = [128, 96, 352, 224];
    let window = cache.render_window(&source, &history, rect).unwrap();
    assert_eq!([window.w, window.h], [352, 224]);
    let mut expected = Vec::new();
    for y in 96..320 {
        let i = ((y * full.w + 128) * 4) as usize;
        expected.extend_from_slice(&full.data[i..i + 352 * 4]);
    }
    compare(&window.data, &expected);
    let mut pipe = crate::gpu::GpuPipe::new().unwrap();
    let mut session = crate::raw_prefix::NativeGpuSession::new(&mut pipe, &source);
    let a = session.render(&history, fit, None).unwrap();
    history.camera_profile = None;
    let b = session.render(&history, fit, None).unwrap();
    assert!(
        a.data
            .iter()
            .zip(&b.data)
            .any(|(x, y)| (x - y).abs() > 0.001)
    );
    history.camera_profile = Some(([1; 32], fixture().profile.unwrap()));
    let restored = session.render(&history, fit, None).unwrap();
    assert!(
        a.data
            .iter()
            .zip(&restored.data)
            .all(|(x, y)| x.to_bits() == y.to_bits())
    );
    let mut changed = (*fixture().profile.unwrap()).clone();
    changed.baseline_exposure_offset = -1.;
    history.camera_profile = Some(([2; 32], Arc::new(changed)));
    let changed = session.render(&history, fit, None).unwrap();
    assert!(
        a.data
            .iter()
            .zip(&changed.data)
            .any(|(x, y)| (x - y).abs() > 0.001)
    );
    history.camera_profile = Some(([1; 32], fixture().profile.unwrap()));
    let restored = session.render(&history, fit, None).unwrap();
    assert!(
        a.data
            .iter()
            .zip(&restored.data)
            .all(|(x, y)| x.to_bits() == y.to_bits())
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
    let mut plain = history.clone();
    plain.camera_profile = None;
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
            crate::raw_prefix::render_export_lab_stages(&source, &history, roi, |_, _| {}).unwrap();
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
    let masked = exports.render_lab(&mut pipe, &source, &history).unwrap();
    history.camera_profile = None;
    let unprofiled = exports.render_lab(&mut pipe, &source, &history).unwrap();
    assert!(
        masked
            .data
            .iter()
            .zip(&unprofiled.data)
            .any(|(x, y)| (x - y).abs() > 0.001)
    );
    assert_eq!(digest(), before);
}

// Independent f64 reference. Sum the eight cell weights directly and use the
// six conventional HSV sectors rather than the kernel's triangular waves.
fn reference(
    rgb: V,
    dims: [usize; 3],
    encoded: bool,
    data: &[f32],
    second: Option<&[f32]>,
    weight: f64,
) -> V {
    let [r, g, b] = rgb;
    let v = r.max(g).max(b);
    let d = v - r.min(g).min(b);
    let s = if v == 0. { 0. } else { d / v };
    let h = if d == 0. {
        0.
    } else if v == r {
        ((g - b) / d).rem_euclid(6.)
    } else if v == g {
        2. + (b - r) / d
    } else {
        4. + (r - g) / d
    };
    let [nh, ns, nv] = dims;
    let mut z = v.min(1.);
    if encoded {
        z = if z <= 0.0031308 {
            z * 12.92
        } else {
            1.055 * z.powf(1. / 2.4) - 0.055
        };
    }
    let x = h * nh as f64 / 6.;
    let y = s * (ns - 1) as f64;
    z *= (nv - 1) as f64;
    let mut change = [0.; 3];
    for mask in 0..8 {
        let mut factor = 1.;
        let mut pos = [0; 3];
        for (i, u) in [x, y, z].into_iter().enumerate() {
            let high = (mask >> i) & 1;
            pos[i] = u.floor() as usize + high;
            factor *= if high == 1 { u.fract() } else { 1. - u.fract() };
        }
        let index = ((pos[2].min(nv - 1) * nh + pos[0] % nh) * ns + pos[1].min(ns - 1)) * 3;
        for c in 0..3 {
            let a = data[index + c] as f64;
            let b = second.map_or(a, |t| t[index + c] as f64);
            change[c] += factor * ((1. - weight) * a + weight * b);
        }
    }
    let h = (h + change[0] / 60.).rem_euclid(6.);
    let s = (s * change[1]).clamp(0., 1.);
    // Encode, scale, decode (DNG 1.7 and RawTherapee's hsdApply agree).
    let v = if encoded {
        let e = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
        let e = e * change[2];
        if e <= 0.04045 { e / 12.92 } else { ((e + 0.055) / 1.055).powf(2.4) }
    } else {
        v * change[2]
    };
    let a = v * (1. - s);
    let b = v * (1. - s * h.fract());
    let c = v * (1. - s * (1. - h.fract()));
    match h as usize {
        0 => [v, c, a],
        1 => [b, v, a],
        2 => [a, v, c],
        3 => [a, b, v],
        4 => [c, a, v],
        _ => [v, a, b],
    }
}
#[test]
fn tables_against_f64() {
    let look = fixture();
    let map = look.profile.as_ref().unwrap().huesat.as_ref().unwrap();
    let table = look.profile.as_ref().unwrap().look.as_ref().unwrap();
    let mut input = pixels(1031).split_off(12);
    input.extend_from_slice(&[
        1., 0., 0.0000001, 1., 1., 0.0000001, 0., 1., 0.9999999, 0.2, 0.1, 1., 1.0000001, 0.2, 0.1,
        1.,
    ]);
    let mut expected = input.clone();
    for px in expected.chunks_exact_mut(4) {
        let v = reference(
            [px[0] as f64, px[1] as f64, px[2] as f64],
            [4, 3, 3],
            true,
            &map.data1,
            map.data2.as_deref(),
            look.weight as f64,
        );
        let v = reference(
            v.map(|x| x * look.gain as f64),
            [4, 3, 3],
            false,
            &table.data,
            None,
            0.,
        );
        px[..3].copy_from_slice(&v.map(|x| x as f32));
    }
    look.apply(&mut input);
    compare(&input, &expected);
    let end = &input[input.len() - 16..];
    compare(&end[..4], &end[4..8]);
    compare(&end[8..12], &end[12..]);
    assert!(end[12] > 1.);
}
