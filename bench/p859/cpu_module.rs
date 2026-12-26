use lx_op_colorout::{Intent, ProfileType};
use lx_op_exposure::Data as Exposure;
use lx_op_rawprepare::{Call, Ctx, Data as RawPrepare, process_u16};
use lx_op_sigmoid::{Params as Sigmoid, commit_params, strip_processor};
use lx_op_temperature::{Data as Temperature, process, process_bayer_in_place};
use std::{env, fs, time::Instant};

fn time_twice(output: &mut [f32], run: impl Fn(&mut [f32])) -> u128 {
    run(output);
    let start = Instant::now();
    run(output);
    start.elapsed().as_nanos()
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

fn compare(
    output: &[f32],
    darktable: &[u8],
    lanes: usize,
) -> Result<(usize, f64), Box<dyn std::error::Error>> {
    let mut max_error = 0.0_f64;
    let mut unequal = 0;
    for (i, (&native, reference)) in output.iter().zip(darktable.chunks_exact(4)).enumerate() {
        if lanes == 4 && i % 4 == 3 {
            continue;
        }
        let reference = f32::from_le_bytes(reference.try_into().unwrap());
        if !native.is_finite() || !reference.is_finite() {
            return Err("nonfinite RAW module output".into());
        }
        max_error = max_error.max((f64::from(native) - f64::from(reference)).abs());
        unequal += usize::from(native.to_bits() != reference.to_bits());
    }
    if max_error > 1e-5 {
        return Err(format!("RAW module output differs, max linear error {max_error:.9e}").into());
    }
    Ok((unequal, max_error))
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
    let word = |offset| u32::from_le_bytes(capture[offset..offset + 4].try_into().unwrap());
    let width = word(0) as usize;
    let height = word(4) as usize;
    let filters = word(8);
    let scale = word(12);
    let in_width = word(16) as usize;
    let in_height = word(20) as usize;
    let lanes = if operation == "sigmoid" || operation == "exposure" || operation == "colorout" {
        4
    } else {
        1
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
        if [in_width, in_height] != [width, height] {
            return Err("point module input and output ROI differ".into());
        }
        let input = source
            .chunks_exact(4)
            .map(|word| f32::from_le_bytes(word.try_into().unwrap()))
            .collect::<Vec<_>>();
        if operation == "exposure" {
            let data = Exposure::from_committed(f(4), f(8), f(12), f(16), false);
            ns = time_twice(&mut output, |output| {
                let stage = |src: &[f32], dst: &mut [f32]| {
                    lx_op_exposure::process(&data, src, src.len() / 4, 4, dst);
                };
                if route == "fit" {
                    run_strips(&input, output, &stage);
                } else {
                    stage(&input, output);
                }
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
            let data = commit_params(&Sigmoid {
                middle_grey_contrast: f(0),
                contrast_skewness: f(4),
                display_white_target: f(8),
                display_black_target: f(12),
                color_processing: word(40) as i32,
                hue_preservation: f(20),
                red_inset: f(24),
                red_rotation: f(28),
                green_inset: f(32),
                green_rotation: f(36),
                blue_inset: f(40),
                blue_rotation: f(44),
                purity: f(48),
                base_primaries: word(76) as i32,
            });
            ns = time_twice(&mut output, |output| {
                if route == "fit" {
                    run_strips(&input, output, &strip_processor(data));
                } else {
                    lx_op_sigmoid::process(&data, &input, width * height, output);
                }
            });
        }
    }
    let (unequal, max_error) = compare(&output, &capture[payload..], lanes)?;
    println!(
        "P859_CPU_MODULE_NATIVE\t{width}\t{height}\t{scale:08x}\t{ns}\t{unequal}\t{max_error:.9e}"
    );
    Ok(())
}
