//! Resident replay of the supported P8-62 CPU module fixtures.
#[allow(dead_code)]
#[path = "../p859/cpu_module.rs"]
mod fixture;

use lx_pipe::gpu::{GpuPipe, Stage};
use std::{env, fs};

fn floats(samples: &[u8]) -> Vec<f32> {
    samples.chunks_exact(4).map(|v| f32::from_le_bytes(v.try_into().unwrap())).collect()
}

fn report_proof(op: &str, output: &[f32], reference: &[u8], channels: usize) -> Result<(), Box<dyn std::error::Error>> {
    if output.len().checked_mul(4) != Some(reference.len()) {
        return Err("GPU output does not match captured shape".into());
    }
    let (unequal, maximum, rms) = if matches!(op, "atrous" | "bilat") {
        fixture::compare_lab(output, reference)?
    } else {
        fixture::compare(output, reference, channels)?
    };
    println!("P873_GPU_PROOF\t{op}\t{unequal}\t{maximum:.9e}\t{rms:.9e}");
    if maximum > 1e-5 && let Some(path) = env::var_os("P873_NATIVE_OUTPUT") {
        write_float_output(path, output)?;
    }
    Ok(())
}

fn write_float_output(path: impl AsRef<std::path::Path>, output: &[f32]) -> std::io::Result<()> {
    use std::io::{BufWriter, Write};
    let mut file = BufWriter::new(fs::File::create(path)?);
    for value in output {
        file.write_all(&value.to_le_bytes())?;
    }
    file.flush()
}

fn proof(op: &str, capture: &[u8], path: &str, timed: bool) -> Result<(), Box<dyn std::error::Error>> {
    let (header, channels) = match op {
        "colorequal" => (168, 4),
        "atrous" => (288, 4),
        "bilat" => (60, 4),
        "hazeremoval" => (56, 4),
        "highlights" => (232, 1),
        "colorout" => (24, 4),
        "finalscale" => (44, 4),
        _ => return Err("no P8-73 GPU proof dispatch for this module".into()),
    };
    if capture.len() < header {
        return Err("truncated GPU proof capture".into());
    }
    let word = |offset: usize| u32::from_le_bytes(capture[offset..offset + 4].try_into().unwrap());
    let f = |offset: usize| f32::from_bits(word(offset));
    let [w, h, iw, ih] = [word(0), word(4), word(16), word(20)];
    let boundary = header + iw as usize * ih as usize * channels * 4;
    let out_bytes = w as usize * h as usize * channels * 4;
    if boundary + out_bytes != capture.len() || w == 0 || h == 0
        || (matches!(op, "colorequal" | "atrous" | "bilat" | "hazeremoval" | "colorout") && [w, h] != [iw, ih])
    {
        return Err("invalid GPU proof geometry".into());
    }
    let input = floats(&capture[header..boundary]);
    let scale = f(12);
    let mut pipe = GpuPipe::new()?;
    println!("P863_ADAPTER\t{}", pipe.adapter_line());
    let mut elapsed = None;
    let output = match op {
        "colorequal" if timed => {
            pipe.upload_rgba(&input, w, h)?;
            pipe.set_colorequal(&fixture::colorequal(&capture[40..header]),
                               &lx_op_colorequal::WORK_REC2020, scale / f(32));
            let (time, output) = pipe.bench_resident_point_stage(Stage::ColorEqual, 1)?;
            elapsed = Some(time);
            output
        }
        "colorequal" => pipe.eval_colorequal(
            &input, w, h, &fixture::colorequal(&capture[40..header]),
            &lx_op_colorequal::WORK_REC2020, scale / f(32),
        )?,
        "atrous" => {
            if word(36) != 6 {
                return Err("unsupported committed atrous octave cap".into());
            }
            let params = lx_op_atrous::Params::from_history(2, &capture[40..header])
                .ok_or("invalid atrous parameters")?;
            let (time, output) = pipe.bench_resident_texture(&input, [w, h], &params, lx_op_atrous::Frame {
                width: w as usize, height: h as usize, full_width: word(24) as usize,
                full_height: word(28) as usize, scale, input_scale: f(32),
            })?;
            elapsed = Some(time);
            output
        }
        "bilat" => {
            use lx_op_bilat::{Mode, Params};
            if word(40) != 1 {
                return Err("expected local Laplacian mode".into());
            }
            let params = Params {
                mode: Mode::LocalLaplacian, sigma_r: f(44), sigma_s: f(48),
                detail: f(52), midtone: f(56),
            };
            let (time, output) = pipe.bench_resident_clarity(&input, [w, h], &params, f(32), scale)?;
            elapsed = Some(time);
            output
        }
        "hazeremoval" => {
            let params = lx_op_hazeremoval::Params::from_history(3, &capture[40..header])
                .ok_or("invalid haze removal parameters")?;
            let (time, output) = pipe.bench_resident_haze(&input, [w, h], params, scale, f(32))?;
            elapsed = Some(time);
            output
        }
        "highlights" => {
            use lx_op_highlights::{Ctx, Data, Params, Roi, mode};
            let params = Params::from_bytes(&capture[24..72]).ok_or("invalid highlights parameters")?;
            if params.mode != mode::OPPOSED || word(228) != 0 || scale != 1.0 {
                return Err("expected a scale-one cold Opposed capture".into());
            }
            let double = |offset| f64::from_le_bytes(capture[offset..offset + 8].try_into().unwrap());
            let mut ctx = Ctx::mosaic(word(8));
            ctx.xtrans = std::array::from_fn(|i| capture[192+6*i..198+6*i].try_into().unwrap());
            ctx.temperature_coeffs = std::array::from_fn(|i| f(88 + 4*i));
            ctx.processed_maximum = std::array::from_fn(|i| f(104 + 4*i));
            ctx.temperature_enabled = word(120) != 0;
            ctx.late_correction = word(124) != 0;
            ctx.d65 = std::array::from_fn(|i| double(128 + 8*i));
            ctx.as_shot = std::array::from_fn(|i| double(160 + 8*i));
            let coord = |offset| i64::from(word(offset) as i32);
            let (time, output) = pipe.bench_resident_highlights(&input, &Data { params }, &ctx,
                &Roi::new(coord(72), coord(76), iw.into(), ih.into()),
                &Roi::new(coord(80), coord(84), w.into(), h.into()),
            )?;
            elapsed = Some(time);
            output
        }
        "finalscale" => {
            use lx_op_finalscale::Roi;
            if scale != 0.5 || f(40) != 1.0 || (24..40).step_by(4).any(|offset| word(offset) != 0) {
                return Err("expected zero-origin half-size export of a scale-one image".into());
            }
            let input_roi = Roi::new(0, 0, iw as i32, ih as i32, f(40));
            let output_roi = Roi::new(0, 0, w as i32, h as i32, scale);
            let (time, output) = pipe.bench_resident_finalscale(&input, input_roi, output_roi)?;
            elapsed = Some(time);
            output
        }
        "colorout" => {
            let (time, output) = pipe.bench_resident_colorout(&input, [w, h])?;
            elapsed = Some(time);
            output
        }
        _ => unreachable!(),
    };
    if timed {
        write_float_output(path, &output)?;
        println!("P873_NATIVE_TIMED\t{}", elapsed.ok_or("missing resident timing")?.as_nanos());
        Ok(())
    } else {
        report_proof(op, &output, &fs::read(path)?, channels)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if lx_par::threads() != 32 {
        return Err("expected 32 native workers".into());
    }
    if let [mode, op, path, reference] = args.as_slice() {
        if mode == "prove" {
            return proof(op, &fs::read(path)?, reference, false);
        }
        if mode == "compare-rgba" {
            return report_proof(op, &floats(&fs::read(path)?), &fs::read(reference)?, if op == "highlights" { 1 } else { 4 });
        }
        if mode == "compare-cpu" {
            // The capture ends with darktable's own CPU picture.
            let capture = fs::read(path)?;
            let output = fs::read(reference)?;
            let start = capture.len().checked_sub(output.len()).ok_or("short capture")?;
            return report_proof(op, &floats(&output), &capture[start..], if op == "highlights" { 1 } else { 4 });
        }
        if mode == "time-resident" {
            return proof(op, &fs::read(path)?, reference, true);
        }
    }
    let [op, path, count] = args.as_slice() else {
        return Err("usage: p863-gpu-module MODULE CAPTURE REPEATS".into());
    };
    let repeats: usize = count.parse()?;
    let capture = fs::read(path)?;
    let (header, in_bytes, channels) = match op.as_str() {
        "rawprepare" => (80, 2, 1),
        "temperature" => (76, 4, 1),
        "exposure" => (56, 4, 4),
        "colorin" => (108, 4, 4),
        "channelmixerrgb" => (372, 4, 4),
        "colorbalancergb" => (156, 4, 4),
        "sigmoid" => (80, 4, 4),
        _ => return Err("no resident production replay for this module".into()),
    };
    if capture.len() < header {
        return Err("truncated fixture header".into());
    }
    let word = |offset: usize| u32::from_le_bytes(capture[offset..offset + 4].try_into().unwrap());
    let f = |offset: usize| f32::from_bits(word(offset));
    let extent = [word(0), word(4)];
    let input_extent = [word(16), word(20)];
    let pixels = |[w, h]: [u32; 2]| -> Option<usize> {
        (w as usize).checked_mul(h as usize)?.checked_mul(channels)
    };
    let in_len = pixels(input_extent).and_then(|n| n.checked_mul(in_bytes)).ok_or("invalid input")?;
    let out_len = pixels(extent).and_then(|n| n.checked_mul(4)).ok_or("invalid output")?;
    let boundary = in_len.checked_add(header).ok_or("invalid input extent")?;
    if in_len == 0 || out_len == 0 || boundary.checked_add(out_len) != Some(capture.len())
        || (op != "rawprepare" && extent != input_extent)
    {
        return Err("fixture does not match the production replay geometry".into());
    }
    let bytes = &capture[header..boundary];
    let floats = |samples: &[u8]| -> Vec<f32> {
        samples.chunks_exact(4).map(|v| f32::from_le_bytes(v.try_into().unwrap())).collect()
    };
    let mut pipe = GpuPipe::new()?;
    println!("P863_ADAPTER\t{}", pipe.adapter_line());
    let (elapsed, output) = if op == "rawprepare" {
        let crop = std::array::from_fn(|i| word(24 + 4 * i));
        let data = lx_op_rawprepare::Data {
            crop,
            sub: std::array::from_fn(|i| f(40 + 4 * i)),
            div: std::array::from_fn(|i| f(56 + 4 * i)),
            black: word(72) as u16,
            white: (word(72) >> 16) as u16,
            apply_gainmaps: word(76) != 0,
        };
        let call = lx_op_rawprepare::Call::new(
            extent[0] as usize, extent[1] as usize, input_extent[0] as usize,
            [crop[0] as usize, crop[1] as usize],
        );
        let input: Vec<_> = bytes.chunks_exact(2).map(|v| u16::from_le_bytes(v.try_into().unwrap())).collect();
        pipe.bench_resident_rawprepare(&input, &data, &call, repeats)?
    } else if op == "temperature" {
        let data = lx_op_temperature::Data {
            coeffs: std::array::from_fn(|i| f(24 + 4 * i)),
            preset: 0,
        };
        pipe.bench_resident_temperature(&floats(bytes), &data, word(8), capture[40..76].try_into()?, extent, repeats)?
    } else {
        pipe.upload_rgba(&floats(bytes), extent[0], extent[1])?;
        let stage = match op.as_str() {
            "exposure" => {
                let data = lx_op_exposure::Data::from_committed(f(28), f(32), f(36), f(40), false);
                pipe.set_exposure(&data)?;
                Stage::Exposure
            }
            "colorin" => {
                use lx_op_colorin::{CommitRequest, MatrixSource, Normalize, ProfileKind, commit};
                let mut piece = commit(&CommitRequest {
                    source: MatrixSource::Builtin(ProfileKind::LinRec2020),
                    work: ProfileKind::LinRec2020,
                    normalize: Normalize::Off,
                    blue_mapping: f(104) != 0.0,
                    matrix_correction_supported: f(104) != 0.0,
                });
                piece.cmatrix = std::array::from_fn(|i| f(24 + i * 4));
                pipe.bench_set_colorin_rec2020(&piece, std::array::from_fn(|i| f(88 + i * 4)))?;
                Stage::ColorIn
            }
            "channelmixerrgb" => {
                let params = lx_op_channelmixerrgb::Params::from_bytes(&capture[24..184])?;
                let work = &lx_op_filmicrgb::color::LIN_REC2020;
                let profiles = lx_op_channelmixerrgb::Profiles {
                    rgb_to_xyz: work.matrix_in, xyz_to_rgb: work.matrix_out,
                };
                pipe.set_channelmixerrgb(&params, &fixture::mixer_context(&capture), &profiles)?;
                Stage::ChannelMixerRgb
            }
            "colorbalancergb" => {
                let params = fixture::color_balance(&capture[24..156])?;
                pipe.set_colorbalance(&params, &lx_op_colorbalancergb::WorkProfile::linear_rec2020());
                Stage::ColorBalanceRgb
            }
            "sigmoid" => {
                pipe.set_sigmoid(&lx_op_sigmoid::commit_params(&fixture::sigmoid(&capture)));
                Stage::Sigmoid
            }
            _ => unreachable!(),
        };
        pipe.bench_resident_point_stage(stage, repeats)?
    };
    let mut reference = floats(&capture[boundary..]);
    if op == "colorin" {
        let work = &lx_op_filmicrgb::color::LIN_REC2020;
        let columns = std::array::from_fn(|c| std::array::from_fn(|r| work.matrix_out[r][c]));
        let mut linear = vec![0.0; reference.len()];
        lx_op_colorout::lab_to_linear(&columns, &reference, &mut linear);
        reference = linear;
    }
    if output.len() != reference.len() {
        return Err("GPU output did not fill the captured extent".into());
    }
    let (mut over, mut max_error) = (0usize, 0.0f64);
    for (i, (&actual, &expected)) in output.iter().zip(&reference).enumerate() {
        if channels == 4 && i % 4 == 3 {
            continue;
        }
        let error = if actual.is_finite() && expected.is_finite() {
            (f64::from(actual) - f64::from(expected)).abs()
        } else {
            f64::INFINITY
        };
        over += usize::from(error > 1e-5);
        max_error = max_error.max(error);
    }
    println!("P863_LX_GPU\t{op}\t{repeats}\t{}\t{over}\t{max_error:.9e}", elapsed.as_nanos());
    Ok(())
}
