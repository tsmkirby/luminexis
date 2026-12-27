use lx_op_colorout::{Intent, ProfileType};
use lx_op_exposure::Data as Exposure;
use lx_op_rawprepare::{Call, Ctx, Data as RawPrepare, process_u16};
use lx_op_sigmoid::{Params as Sigmoid, commit_params, strip_processor};
use lx_op_temperature::{Data as Temperature, process, process_bayer_in_place};
use std::{env, fs, time::Instant};

#[allow(dead_code)]
#[path = "../../luminexis/crates/lx-pipe/src/raw_prefix/edit_params.rs"]
mod edit_params;

#[cfg(windows)]
#[link(name = "ucrt")]
unsafe extern "C" {
    fn cbrtf(x: f32) -> f32;
}

fn highlight_cube_root(x: f32) -> f32 {
    #[cfg(windows)]
    unsafe { cbrtf(x) }
    #[cfg(not(windows))]
    lx_op_highlights::cbrtf(x)
}

pub(crate) fn color_balance(bytes: &[u8]) -> Result<lx_op_colorbalancergb::Params, String> {
    let bytes: &[u8; 132] = bytes
        .try_into()
        .map_err(|_| "invalid colorbalancergb v5 parameters")?;
    let float = |index: usize| f32::from_bits(word(bytes, index * 4));
    Ok(lx_op_colorbalancergb::Params {
        shadows_Y: float(0),
        shadows_C: float(1),
        shadows_H: float(2),
        midtones_Y: float(3),
        midtones_C: float(4),
        midtones_H: float(5),
        highlights_Y: float(6),
        highlights_C: float(7),
        highlights_H: float(8),
        global_Y: float(9),
        global_C: float(10),
        global_H: float(11),
        shadows_weight: float(12),
        white_fulcrum: float(13),
        highlights_weight: float(14),
        chroma_shadows: float(15),
        chroma_highlights: float(16),
        chroma_global: float(17),
        chroma_midtones: float(18),
        saturation_global: float(19),
        saturation_highlights: float(20),
        saturation_midtones: float(21),
        saturation_shadows: float(22),
        hue_angle: float(23),
        brilliance_global: float(24),
        brilliance_highlights: float(25),
        brilliance_midtones: float(26),
        brilliance_shadows: float(27),
        mask_grey_fulcrum: float(28),
        vibrance: float(29),
        grey_fulcrum: float(30),
        contrast: float(31),
        saturation_formula: match word(bytes, 128) {
            0 => lx_op_colorbalancergb::SaturationFormula::JzAzBz,
            1 => lx_op_colorbalancergb::SaturationFormula::DtUcs,
            _ => return Err("invalid colorbalancergb saturation formula".into()),
        },
    })
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

pub(crate) fn sigmoid(capture: &[u8]) -> Sigmoid {
    let f = |offset: usize| f32::from_bits(word(capture, 24 + offset));
    Sigmoid {
        middle_grey_contrast: f(0),
        contrast_skewness: f(4),
        display_white_target: f(8),
        display_black_target: f(12),
        color_processing: word(capture, 40) as i32,
        hue_preservation: f(20),
        red_inset: f(24),
        red_rotation: f(28),
        green_inset: f(32),
        green_rotation: f(36),
        blue_inset: f(40),
        blue_rotation: f(44),
        purity: f(48),
        base_primaries: word(capture, 76) as i32,
    }
}

pub(crate) fn mixer_context(capture: &[u8]) -> lx_op_channelmixerrgb::CommitContext {
    use lx_op_channelmixerrgb::{CameraImage, Chroma, CommitContext};
    let f = |offset| f32::from_bits(word(capture, 24 + offset));
    let d = |offset| f64::from_le_bytes(capture[24 + offset..32 + offset].try_into().unwrap());
    CommitContext {
        chroma: Chroma {
            wb_coeffs: std::array::from_fn(|i| f(160 + i * 4)),
            d65_coeffs: std::array::from_fn(|i| d(176 + i * 8)),
            as_shot: std::array::from_fn(|i| d(208 + i * 8)),
            late_correction: word(capture, 264) != 0,
        },
        image: Some(CameraImage {
            wb_coeffs: std::array::from_fn(|i| f(244 + i * 4)),
            adobe_xyz_to_cam: std::array::from_fn(|r| std::array::from_fn(|c| f(260 + (r * 3 + c) * 4))),
            d65_color_matrix: std::array::from_fn(|i| f(308 + i * 4)),
            four_bayer: false,
            matrix_correction_supported: word(capture, 368) != 0,
        }),
    }
}

fn time_twice(output: &mut [f32], run: impl Fn(&mut [f32])) -> u128 {
    run(output);
    let start = Instant::now();
    run(output);
    start.elapsed().as_nanos()
}

pub(crate) fn colorequal(bytes: &[u8]) -> lx_op_colorequal::Params {
    let f = |index| f32::from_bits(word(bytes, 4 * index));
    lx_op_colorequal::Params {
        threshold: f(0),
        smoothing_hue: f(1),
        contrast: f(2),
        white_level: f(3),
        chroma_size: f(4),
        param_size: f(5),
        use_filter: word(bytes, 24) as i32,
        saturation: std::array::from_fn(|i| f(7 + i)),
        hue: std::array::from_fn(|i| f(15 + i)),
        brightness: std::array::from_fn(|i| f(23 + i)),
        hue_shift: f(31),
    }
}

fn run_strips(input: &[f32], output: &mut [f32], stage: &(impl Fn(&[f32], &mut [f32]) + Sync)) {
    // Stock Fit dispatches the point stages in 1,024-pixel strips.
    const LANES: usize = 1024 * 4;
    let mut strips: Vec<_> = output.chunks_mut(LANES).collect();
    lx_par::par_bands_mut(&mut strips, 1, 1, |first, batch| {
        for (source, dest) in input[first * LANES..].chunks(LANES).zip(batch) {
            stage(source, dest);
        }
    });
}

pub(crate) fn compare(
    output: &[f32],
    darktable: &[u8],
    lanes: usize,
) -> Result<(usize, f64, f64), Box<dyn std::error::Error>> {
    let mut max_error = 0.0_f64;
    let mut squared_error = 0.0;
    let mut count = 0;
    let mut unequal = 0;
    for (i, (&native, reference)) in output.iter().zip(darktable.chunks_exact(4)).enumerate() {
        if lanes == 4 && i % 4 == 3 {
            continue;
        }
        let reference = f32::from_le_bytes(reference.try_into().unwrap());
        if !native.is_finite() || !reference.is_finite() {
            return Err("nonfinite RAW module output".into());
        }
        let error = f64::from(native) - f64::from(reference);
        max_error = max_error.max(error.abs());
        squared_error += error * error;
        count += 1;
        unequal += usize::from(native.to_bits() != reference.to_bits());
    }
    Ok((unequal, max_error, (squared_error / f64::from(count)).sqrt()))
}

pub(crate) fn compare_lab(
    output: &[f32],
    reference: &[u8],
) -> Result<(usize, f64, f64), Box<dyn std::error::Error>> {
    let work = &lx_op_filmicrgb::color::LIN_REC2020;
    let columns = std::array::from_fn(|c| std::array::from_fn(|r| work.matrix_out[r][c]));
    let mut native_rgb = vec![0.0; output.len()];
    let reference = reference.chunks_exact(4)
        .map(|word| f32::from_le_bytes(word.try_into().unwrap())).collect::<Vec<_>>();
    let mut reference_rgb = vec![0.0; reference.len()];
    lx_op_colorout::lab_to_linear(&columns, output, &mut native_rgb);
    lx_op_colorout::lab_to_linear(&columns, &reference, &mut reference_rgb);
    let reference_bytes: Vec<_> = reference_rgb.into_iter().flat_map(f32::to_le_bytes).collect();
    let result = compare(&native_rgb, &reference_bytes, 4)?;
    if result.1 > 1e-5
        && let (Some(native), Some(reference)) = (env::var_os("P877_CPU_OUTPUT"), env::var_os("P877_CPU_REFERENCE"))
    {
        write_float_output(native, &native_rgb)?;
        fs::write(reference, reference_bytes)?;
    }
    Ok(result)
}

fn write_float_output(path: impl AsRef<std::path::Path>, output: &[f32]) -> std::io::Result<()> {
    use std::io::{BufWriter, Write};
    let mut file = BufWriter::new(fs::File::create(path)?);
    for value in output {
        file.write_all(&value.to_le_bytes())?;
    }
    file.flush()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [operation, fixture, route] = args.as_slice() else {
        return Err("expected a module name, captured fixture, and Fit or export route".into());
    };
    let capture = fs::read(fixture)?;
    if capture.len() < 24 || lx_par::threads() != 32 {
        return Err("expected a captured header and 32 native workers".into());
    }
    let word = |offset| word(&capture, offset);
    let width = word(0) as usize;
    let height = word(4) as usize;
    let filters = word(8);
    let scale = word(12);
    let in_width = word(16) as usize;
    let in_height = word(20) as usize;
    let spatial = matches!(operation.to_str(), Some("colorequal" | "atrous" | "bilat" | "hazeremoval"
        | "sharpen" | "shadhi" | "agx" | "filmicrgb" | "basecurve" | "rgbcurve" | "toneequal"));
    let lanes = if operation == "rawprepare" || operation == "temperature" || operation == "highlights" {
        1
    } else {
        4
    };
    let output_samples = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(lanes))
        .ok_or("invalid output ROI")?;
    let input_samples = in_width
        .checked_mul(in_height)
        .and_then(|n| n.checked_mul(lanes))
        .ok_or("invalid input ROI")?;
    let (header_size, bytes_per_input) = match operation.to_str() {
        Some("rawprepare") => (80, 2),
        Some("sigmoid") => (80, 4),
        Some("exposure") => (56, 4),
        Some("colorout") => (24, 4),
        Some("temperature") => (76, 4),
        Some("colorin") => (108, 4),
        Some("channelmixerrgb") => (372, 4),
        Some("colorbalancergb") => (156, 4),
        Some("highlights") => (232, 4),
        Some("finalscale") => (44, 4),
        Some("colorequal") => (168, 4),
        Some("atrous") => (288, 4),
        Some("bilat") => (60, 4),
        Some("hazeremoval") => (56, 4),
        Some("sharpen") => (52, 4),
        Some("shadhi") => (88, 4),
        Some("agx") => (184, 4),
        Some("filmicrgb") => (156, 4),
        Some("basecurve") => (560, 4),
        Some("rgbcurve") => (556, 4),
        Some("toneequal") => (112, 4),
        _ => return Err("unknown CPU benchmark module".into()),
    };
    let payload = header_size + input_samples * bytes_per_input;
    if capture.len() != payload + output_samples * 4
        || width == 0
        || height == 0
        || (lanes == 1 && filters == 0)
    {
        return Err("invalid CPU module fixture".into());
    }
    let source = &capture[header_size..payload];
    let ns;
    let mut output = vec![0.0; output_samples];
    if operation == "rawprepare" {
        let crop = std::array::from_fn(|i| word(24 + i * 4));
        let fields = word(72);
        let data = RawPrepare {
            crop,
            sub: std::array::from_fn(|i| f32::from_bits(word(40 + i * 4))),
            div: std::array::from_fn(|i| f32::from_bits(word(56 + i * 4))),
            black: fields as u16,
            white: (fields >> 16) as u16,
            apply_gainmaps: false,
        };
        let call = Call::new(
            width,
            height,
            in_width,
            [crop[0] as usize, crop[1] as usize],
        );
        let input = source
            .chunks_exact(2)
            .map(|word| u16::from_le_bytes(word.try_into().unwrap()))
            .collect::<Vec<_>>();
        let context = Ctx::plain();
        process_u16(&data, &call, &input, &context, &mut output);
        let start = Instant::now();
        let rows = process_u16(&data, &call, &input, &context, &mut output);
        ns = start.elapsed().as_nanos();
        if rows != height {
            return Err("rawprepare did not fill the captured output ROI".into());
        }
    } else if operation == "temperature" {
        if [in_width, in_height] != [width, height] {
            return Err("temperature input and output ROI differ".into());
        }
        let coeffs = std::array::from_fn(|i| f32::from_bits(word(24 + i * 4)));
        let pattern = capture[40..76].try_into()?;
        let input = source
            .chunks_exact(4)
            .map(|word| f32::from_le_bytes(word.try_into().unwrap()))
            .collect::<Vec<_>>();
        let data = Temperature { coeffs, preset: 0 };
        let run = |output: &mut [f32]| {
            if filters == 9 {
                process(&data, filters, pattern, width, &input, output);
            } else {
                process_bayer_in_place(&data, filters, width, output);
            }
        };
        output.copy_from_slice(&input);
        run(&mut output);
        output.copy_from_slice(&input);
        let start = Instant::now();
        run(&mut output);
        ns = start.elapsed().as_nanos();
    } else {
        let f = |offset: usize| f32::from_bits(word(24 + offset));
        let d = |offset: usize| {
            f64::from_le_bytes(capture[24 + offset..32 + offset].try_into().unwrap())
        };
        if operation != "highlights" && operation != "finalscale"
            && [in_width, in_height] != [width, height]
        {
            return Err("point module input and output ROI differ".into());
        }
        let input = source
            .chunks_exact(4)
            .map(|word| f32::from_le_bytes(word.try_into().unwrap()))
            .collect::<Vec<_>>();
        if spatial {
            let input_scale = f(8);
            let roi_scale = f32::from_bits(scale);
            let params = &capture[40..header_size];
            if operation == "colorequal" {
                use lx_op_colorequal as ce;
                let profile = Some(&ce::WORK_REC2020);
                let data = ce::commit_single_thread_reference(&colorequal(params), profile);
                let mut work = ce::Work::default();
                let mut run = || {
                    assert!(ce::process_in(&data, profile, &input, &mut output,
                                           width as i32, height as i32, roi_scale / input_scale,
                                           false, &mut work));
                };
                run();
                let start = Instant::now();
                run();
                ns = start.elapsed().as_nanos();
            } else if operation == "atrous" {
                use lx_op_atrous::{Frame, Params, process};
                let params = Params::from_history(2, params).ok_or("invalid atrous parameters")?;
                let frame = Frame {
                    width, height, full_width: word(24) as usize, full_height: word(28) as usize,
                    scale: roi_scale, input_scale,
                };
                // The shipped commit derives its octave cap from the full pipe.
                // This replay supports the full-size cap of six bands.
                if word(36) != 6 {
                    return Err("unsupported committed atrous octave cap".into());
                }
                ns = time_twice(&mut output, |output| process(&input, output, &params, frame));
            } else if operation == "bilat" {
                use lx_op_bilat::{Mode, Params, process};
                let params = Params {
                    mode: Mode::LocalLaplacian, sigma_r: f(20), sigma_s: f(24),
                    detail: f(28), midtone: f(32),
                };
                if word(40) != 1 {
                    return Err("expected committed local Laplacian mode".into());
                }
                ns = time_twice(&mut output, |output| {
                    process(&input, output, width, height, &params, input_scale, roi_scale);
                });
            } else if operation == "sharpen" {
                let data = lx_op_sharpen::commit(&lx_op_sharpen::Params {
                    radius: f(16), amount: f(20), threshold: f(24),
                });
                ns = time_twice(&mut output, |output| {
                    lx_op_sharpen::process(&data, &input, width, height, roi_scale, input_scale, output);
                });
            } else if operation == "shadhi" {
                let params = lx_op_shadhi::params_from_history(5, params).ok_or("invalid shadhi params")?;
                let data = lx_op_shadhi::commit(&params);
                ns = time_twice(&mut output, |output| {
                    lx_op_shadhi::process(&data, &input, width, height, roi_scale, input_scale, output);
                });
            } else if operation == "agx" {
                let data = lx_op_agx::commit_params(&edit_params::agx(params)?);
                ns = time_twice(&mut output, |output| {
                    lx_op_agx::process(&data, lx_op_agx::WORK_REC2020, &input, width * height, output);
                });
            } else if operation == "filmicrgb" {
                use lx_op_filmicrgb::{color::LIN_REC2020, pixels::{Ctx, process}};
                let data = lx_op_filmicrgb::commit_params(&edit_params::filmic(params)?);
                let context = Ctx {
                    roi_width: width, roi_height: height, roi_scale, iscale: input_scale,
                    buf_w: word(24), buf_h: word(28), fast_pipe: false,
                    work: Some(&LIN_REC2020), export: Some(&LIN_REC2020),
                };
                ns = time_twice(&mut output, |output| process(&data, &context, &input, width * height, output));
            } else if operation == "basecurve" {
                let data = lx_op_basecurve::commit_params(&edit_params::basecurve(params)?);
                let profile = lx_op_basecurve::rec2020_profile();
                ns = time_twice(&mut output, |output| {
                    lx_op_basecurve::process(&data, &input, width, height, roi_scale, input_scale, Some(&profile), output);
                });
            } else if operation == "rgbcurve" {
                let params = edit_params::rgbcurve(params)?;
                let profile = lx_op_rgbcurve::WorkProfile::default();
                // The production call commits LUTs internally. The oracle's
                // matching timed span includes commit_params before process.
                ns = time_twice(&mut output, |output| {
                    lx_op_rgbcurve::process_into(&input, output, width, height, &params, &profile);
                });
            } else if operation == "toneequal" {
                use lx_op_toneequal::{Params, Roi, commit_params, modify_roi_in, process_single_thread_reference};
                let params = Params::from_bytes(params).ok_or("invalid toneequal params")?;
                let mut data = commit_params(&params);
                let roi = Roi::new(0, 0, width as i64, height as i64, roi_scale);
                modify_roi_in(&mut data, (i64::from(word(24)), i64::from(word(28))), &roi);
                ns = time_twice(&mut output, |output| {
                    process_single_thread_reference(&data, &input, output, &roi).expect("valid toneequal fixture");
                });
            } else {
                use lx_op_hazeremoval::{Params, process};
                let params = Params::from_history(3, params).ok_or("invalid haze parameters")?;
                ns = time_twice(&mut output, |output| {
                    process(&input, output, width, height, params, roi_scale, input_scale);
                });
            }
        } else if operation == "highlights" {
            use lx_op_highlights::{CLIP_MAGICS, Ctx, Params, Roi, mode, opposed};
            let params = Params::from_bytes(&capture[24..72]).ok_or("invalid highlights parameters")?;
            if params.mode != mode::OPPOSED {
                return Err("expected opposed highlight recovery".into());
            }
            let mut ctx = Ctx::mosaic(filters);
            ctx.full_pipe = false;
            ctx.xtrans = std::array::from_fn(|i| capture[192 + i * 6..198 + i * 6].try_into().unwrap());
            ctx.temperature_coeffs = std::array::from_fn(|i| f(64 + i * 4));
            ctx.processed_maximum = std::array::from_fn(|i| f(80 + i * 4));
            ctx.temperature_enabled = word(120) != 0;
            ctx.late_correction = word(124) != 0;
            ctx.d65 = std::array::from_fn(|i| d(104 + i * 8));
            ctx.as_shot = std::array::from_fn(|i| d(136 + i * 8));
            let coord = |offset| i64::from(word(offset) as i32);
            let src = Roi::new(coord(72), coord(76), in_width as i64, in_height as i64);
            let dst = Roi::new(coord(80), coord(84), width as i64, height as i64);
            let clip = params.clip * CLIP_MAGICS[mode::OPPOSED as usize];
            let workers = if route == "fit" { 1 } else { 8 };
            let run = |cache: &mut opposed::OpposedCache, output: &mut [f32]| {
                opposed::process_opposed_reference_cached(
                    &ctx, cache, &src, &input, &dst, output, clip, workers, highlight_cube_root,
                ).map_err(|error| error.to_string())
            };
            let key = opposed::opposed_hash(ctx.piece_hash, clip, ctx.late_correction);
            let reuse = word(228) != 0;
            let mut cache = opposed::OpposedCache::cold();
            run(&mut cache, &mut output)?;
            if !reuse {
                cache = opposed::OpposedCache::cold();
            }
            if (cache.hash == key) != reuse {
                return Err("native opposed cache has the wrong timed-call state".into());
            }
            let start = Instant::now();
            run(&mut cache, &mut output)?;
            ns = start.elapsed().as_nanos();
            if cache.hash != key {
                return Err("native opposed chrominance was not populated".into());
            }
            println!("P859_OPPOSED_NATIVE\t{}\t{workers}\t{}", if reuse { "reuse" } else { "compute" }, cache.clipped);
        } else if operation == "finalscale" {
            use lx_op_finalscale::{Interpolator, Roi, Sampling, process};
            if route != "export-half" || scale != 0.5f32.to_bits() {
                return Err("native finalscale only runs on resized export".into());
            }
            let src = Roi::new(word(24) as i32, word(28) as i32, in_width as i32, in_height as i32, f(16));
            let dst = Roi::new(word(32) as i32, word(36) as i32, width as i32, height as i32, f32::from_bits(scale));
            ns = time_twice(&mut output, |output| {
                process(Interpolator::FRESH_CONFIG, Sampling::Export, output, &dst, &input, &src)
                    .expect("valid captured finalscale regions");
            });
        } else if operation == "colorin" {
            use lx_op_colorin::{CommitRequest, MatrixSource, Normalize, ProfileKind, commit};
            let mut piece = commit(&CommitRequest {
                source: MatrixSource::Builtin(ProfileKind::LinRec2020),
                work: ProfileKind::LinRec2020,
                normalize: Normalize::Off,
                blue_mapping: f(80) != 0.0,
                matrix_correction_supported: f(80) != 0.0,
            });
            piece.cmatrix = std::array::from_fn(|i| f(i * 4));
            let correction = std::array::from_fn(|i| f(64 + i * 4));
            ns = time_twice(&mut output, |output| {
                run_strips(&input, output, &|src, dst| assert!(piece.process(src, dst, correction)));
            });
        } else if operation == "channelmixerrgb" {
            use lx_op_channelmixerrgb as mixer;
            let params = mixer::Params::from_bytes(&capture[24..184])?;
            let context = mixer_context(&capture);
            let work = &lx_op_filmicrgb::color::LIN_REC2020;
            let profiles = mixer::Profiles { rgb_to_xyz: work.matrix_in, xyz_to_rgb: work.matrix_out };
            let piece = mixer::commit_params(&params, &context);
            if piece.adaptation == mixer::Adaptation::FullBradford {
                return Err("native mixer has no full Bradford path".into());
            }
            ns = time_twice(&mut output, |output| {
                run_strips(&input, output, &|src, dst| mixer::process(&piece, &context, &profiles, src, dst)
                           .expect("supported camera adaptation"));
            });
        } else if operation == "colorbalancergb" {
            use lx_op_colorbalancergb as balance;
            let params = color_balance(&capture[24..156])?;
            let profile = balance::WorkProfile::linear_rec2020();
            let committed = balance::commit_params(&params, &profile);
            let stage = balance::strip_processor(&committed, &profile);
            ns = time_twice(&mut output, |output| run_strips(&input, output, &stage));
        } else if operation == "exposure" {
            let data = Exposure::from_committed(f(4), f(8), f(12), f(16), false);
            ns = time_twice(&mut output, |output| {
                let stage = |src: &[f32], dst: &mut [f32]| {
                    lx_op_exposure::process(&data, src, src.len() / 4, 4, dst);
                };
                run_strips(&input, output, &stage);
            });
        } else if operation == "colorout" {
            let piece =
                lx_op_colorout::commit(ProfileType::LinRec2020, Intent::RelativeColorimetric)
                    .map_err(|error| error.to_string())?;
            ns = time_twice(&mut output, |output| {
                let stage = |src: &[f32], dst: &mut [f32]| {
                    lx_op_colorout::process(&piece, src, dst, 4, src.len() / 4)
                        .expect("matching RGBA Lab input and output slices");
                };
                if route == "fit" {
                    run_strips(&input, output, &stage);
                } else {
                    stage(&input, output);
                }
            });
        } else {
            let data = commit_params(&sigmoid(&capture));
            let stage = strip_processor(data);
            ns = time_twice(&mut output, |output| run_strips(&input, output, &stage));
        }
    }
    let (unequal, max_error, rms_error) = if matches!(operation.to_str(), Some("colorin" | "atrous" | "bilat" | "sharpen" | "shadhi")) {
        // These modules emit Lab. Compare in the pipe's linear working RGB.
        compare_lab(&output, &capture[payload..])?
    } else {
        compare(&output, &capture[payload..], lanes)?
    };
    if spatial {
        if !matches!(operation.to_str(), Some("atrous" | "bilat" | "sharpen" | "shadhi")) && max_error > 1e-5
            && let Some(path) = env::var_os("P877_CPU_OUTPUT")
        {
            write_float_output(path, &output)?;
        }
        println!("P873_CPU_PROOF\t{width}\t{height}\t{scale:08x}\t{ns}\t{unequal}\t{max_error:.9e}\t{rms_error:.9e}");
        return Ok(());
    }
    if max_error > 1e-5 {
        return Err(format!("RAW module output differs, max linear error {max_error:.9e}").into());
    }
    println!(
        "P859_CPU_MODULE_NATIVE\t{width}\t{height}\t{scale:08x}\t{ns}\t{unequal}\t{max_error:.9e}"
    );
    Ok(())
}
