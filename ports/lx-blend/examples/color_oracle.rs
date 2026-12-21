//! Compare RGB and Lab blending and channel display against oracle/color.c.

use lx_blend::{
    BlendMode, ColorSpace, MaskPlane, Roi, channel_display, display, lab,
    mask_profile::{InputCurve, MaskProfile},
    rgb_mask, scene,
};
use std::{collections::BTreeMap, env, fs};

fn floats(words: &mut impl Iterator<Item = u32>, count: usize) -> Vec<f32> {
    let values: Vec<_> = words.take(count).map(f32::from_bits).collect();
    assert_eq!(values.len(), count);
    values
}

fn main() -> std::io::Result<()> {
    let bytes = fs::read(env::args_os().nth(1).expect("missing capture path"))?;
    let format = match &bytes[..4] {
        b"LXC2" => 0,
        b"LXM1" => 1,
        b"LXC3" => 2,
        _ => panic!("unknown color fixture format"),
    };
    let chunks = bytes[4..].chunks_exact(4);
    assert!(chunks.remainder().is_empty());
    let mut words = chunks.map(|word| u32::from_le_bytes(word.try_into().unwrap()));
    let space = words.next().unwrap();
    assert!(space <= 2, "unexpected colourspace");
    let shapes = words.next().unwrap();
    println!("lx-par workers: {}", lx_par::threads());
    let mask_capture = format == 1 || (format == 2 && words.next().unwrap() != 0);
    let profile_kind = if format == 2 {
        words.next().unwrap()
    } else {
        0
    };
    let lut;
    let profile = if profile_kind == 0 {
        None
    } else {
        let matrix =
            std::array::from_fn(|_| std::array::from_fn(|_| f32::from_bits(words.next().unwrap())));
        lut = std::array::from_fn::<_, 3, _>(|_| {
            std::array::from_fn::<_, 8, _>(|_| f32::from_bits(words.next().unwrap()))
        });
        let coeff = std::array::from_fn::<_, 3, _>(|_| {
            std::array::from_fn(|_| f32::from_bits(words.next().unwrap()))
        });
        let curves = std::array::from_fn(|c| {
            if profile_kind == 2 {
                InputCurve::new(&lut[c], coeff[c])
            } else {
                None
            }
        });
        Some(MaskProfile::new(matrix, curves))
    };
    let icc = (profile_kind == 3).then(|| {
        lx_blend::mask_profile::scene_icc_to_lab(
            &lx_cms::Profile::srgb(),
            lx_cms::Intent::Perceptual,
        )
        .unwrap()
    });
    let boosts: [f32; 16] = floats(&mut words, 16).try_into().unwrap();
    let mut cases = 0;
    let mut mask_cases = 0;
    let mut mask_samples = 0;
    let mut mask_mismatches = BTreeMap::new();
    let mut samples = 0;
    let mut display_cases = 0;
    let mut display_samples = 0;
    let mut display_mismatches = BTreeMap::new();
    let mut mismatches_by_mode = BTreeMap::new();

    for _ in 0..shapes {
        let [width, height, x, y, iw, ih, shape_cases] =
            std::array::from_fn(|_| words.next().unwrap() as usize);
        let input_roi = Roi {
            x: -5,
            y: 8,
            width: iw,
            height: ih,
            scale: 0.5,
        };
        let roi = Roi {
            x: input_roi.x + x as i32,
            y: input_roi.y + y as i32,
            width,
            height,
            scale: input_roi.scale,
        };
        let count = width * height;
        let input = floats(&mut words, iw * ih * 4);
        let processed = floats(&mut words, count * 4);
        let weights = floats(&mut words, count);
        let mask = MaskPlane::new(roi, &weights).unwrap();
        let mut output = processed.clone();

        let mut refined = weights.clone();
        for _ in 0..shape_cases {
            if mask_capture {
                let [flags, mode, combine, opacity] =
                    std::array::from_fn(|_| words.next().unwrap());
                let points = std::array::from_fn(|_| {
                    std::array::from_fn(|_| f32::from_bits(words.next().unwrap()))
                });
                let params = lx_blend::ranges::Parameters {
                    flags,
                    points,
                    boosts,
                };
                refined.copy_from_slice(&weights);
                let settings = lab::MaskSettings {
                    opacity_percent: f32::from_bits(opacity),
                    conditional: mode & 4 != 0,
                    inclusive: combine & 2 != 0,
                    invert: combine & 1 != 0,
                };
                if space == 2 {
                    lab::make_parametric_mask(
                        &input,
                        input_roi,
                        &processed,
                        roi,
                        &mut refined,
                        &params,
                        settings,
                    )
                } else {
                    let mask_space = if let Some(rgb_to_lab) = &icc {
                        rgb_mask::RgbMaskSpace::SceneIcc {
                            profile: profile.as_ref().unwrap(),
                            rgb_to_lab,
                        }
                    } else if space == 0 {
                        rgb_mask::RgbMaskSpace::Scene(profile.as_ref())
                    } else {
                        rgb_mask::RgbMaskSpace::Display(profile.as_ref())
                    };
                    rgb_mask::make_parametric_mask(
                        &input,
                        input_roi,
                        &processed,
                        roi,
                        &mut refined,
                        &params,
                        settings,
                        mask_space,
                    )
                }
                .unwrap();
                mask_cases += 1;
                mask_samples += count;
                for (sample, &value) in refined.iter().enumerate() {
                    let expected = words.next().unwrap();
                    if value.to_bits() != expected {
                        let count = mask_mismatches.entry((flags, combine)).or_insert(0);
                        if *count == 0 {
                            let src = ((y + sample / width) * iw + x + sample % width) * 4;
                            let dst = sample * 4;
                            eprintln!(
                                "{width}x{height} sample {sample}, flags={flags:08x} combine={combine}:                                        {value:?} ({:08x}) vs {:?} ({expected:08x}), input {:?}, output {:?}, form {:?}",
                                value.to_bits(),
                                f32::from_bits(expected),
                                &input[src..src + 3],
                                &processed[dst..dst + 3],
                                weights[sample]
                            );
                        }
                        *count += 1;
                    }
                }
                continue;
            }
            let [mode, request, inherited, exposure] =
                std::array::from_fn(|_| words.next().unwrap());
            let exposure = f32::from_bits(exposure);
            output.copy_from_slice(&processed);
            if request != 0 {
                let space = match space {
                    0 => ColorSpace::SceneRgb,
                    1 => ColorSpace::DisplayRgb,
                    _ => ColorSpace::Lab,
                };
                channel_display::render(
                    &input,
                    input_roi,
                    &mut output,
                    roi,
                    mask,
                    space,
                    request,
                    &boosts,
                    inherited != 0,
                    profile.as_ref(),
                )
                .unwrap();
                display_cases += 1;
                display_samples += output.len();
            } else if space == 0 {
                scene::blend(
                    &input,
                    input_roi,
                    &mut output,
                    roi,
                    mask,
                    scene::Settings {
                        mode: BlendMode::from_bits(mode),
                        exposure,
                        inherit_mask_display: inherited != 0,
                    },
                )
                .unwrap();
            } else {
                let blend = if space == 1 {
                    display::blend
                } else {
                    lab::blend
                };
                blend(
                    &input,
                    input_roi,
                    &mut output,
                    roi,
                    mask,
                    BlendMode::from_bits(mode),
                    inherited != 0,
                )
                .unwrap();
            }
            if request == 0 {
                cases += 1;
                samples += output.len();
            }

            for (i, &value) in output.iter().enumerate() {
                let expected = words.next().unwrap();
                if value.to_bits() != expected {
                    let count = if request == 0 {
                        mismatches_by_mode.entry(mode & 255).or_insert(0)
                    } else {
                        display_mismatches.entry(request).or_insert(0)
                    };
                    if *count == 0 {
                        let pixel = i / 4;
                        let source = ((y + pixel / width) * iw + x + pixel % width) * 4;
                        eprintln!(
                            "{width}x{height} mode {mode:#x} request {request:#x} EV {exposure} lane {i}: \
                             got {value:?} ({:08x}), expected {:?} ({expected:08x}), \
                             input {:?}, processed {:?}, weight {:?}",
                            value.to_bits(),
                            f32::from_bits(expected),
                            &input[source..source + 4],
                            &processed[pixel * 4..pixel * 4 + 4],
                            weights[pixel]
                        );
                    }
                    *count += 1;
                }
            }
        }
    }
    assert_eq!(words.next(), None);
    if mask_capture {
        println!(
            "Color space {space}, profile {profile_kind}: {mask_cases} mask cases, {mask_samples} samples"
        );
        assert!(
            mask_mismatches.is_empty(),
            "mask mismatches by flags and combine: {mask_mismatches:x?}"
        );
        return Ok(());
    }
    println!(
        "Color space {space}: {cases} blend cases, {samples} blend samples, {display_cases} channel display cases, {display_samples} channel display samples."
    );
    assert!(
        mismatches_by_mode.is_empty(),
        "mismatches by mode byte: {mismatches_by_mode:x?}"
    );
    assert!(
        display_mismatches.is_empty(),
        "mismatches by request: {display_mismatches:x?}"
    );
    Ok(())
}
