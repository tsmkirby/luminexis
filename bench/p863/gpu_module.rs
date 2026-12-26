//! Resident replay of the supported P8-62 CPU module fixtures.
#[allow(dead_code)]
#[path = "../p859/cpu_module.rs"]
mod fixture;

use lx_pipe::gpu::{GpuPipe, Stage};
use std::{env, fs};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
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
