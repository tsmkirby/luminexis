use std::{env, fs};

use lx_jpeg::{
    has_multiple_scans, BufferedDecoder, DecodeOptions, ErrorKind, MarkerCopy, Transform,
    TransformOptions, TransformWorkspace,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    let read = fs::read(&args[1])?;
    let operations = [
        Transform::None,
        Transform::FlipHorizontal,
        Transform::FlipVertical,
        Transform::Transpose,
        Transform::Transverse,
        Transform::Rotate90,
        Transform::Rotate180,
        Transform::Rotate270,
        Transform::Wipe,
        Transform::None,
        Transform::Roll,
    ];
    let policies = [
        MarkerCopy::None,
        MarkerCopy::Comments,
        MarkerCopy::All,
        MarkerCopy::AllExceptIcc,
        MarkerCopy::Icc,
    ];
    let options = TransformOptions {
        operation: operations[args[3].parse::<usize>()?],
        perfect: args[4] == "1",
        trim: args[5] == "1",
        grayscale: args[6] == "1",
        copy_markers: policies[args[7].parse::<usize>()?],
        crop: if args[8] == "-" {
            None
        } else {
            Some(args[8].parse()?)
        },
        ..TransformOptions::default()
    };
    let mut buffered = BufferedDecoder::new(&read, DecodeOptions::default())?;
    println!(
        "header {} {}",
        u8::from(has_multiple_scans(&read)?),
        u8::from(buffered.input_complete())
    );
    let workspace = match TransformWorkspace::request(&read, options) {
        Ok(workspace) => workspace,
        Err(error) if error.kind == ErrorKind::ImperfectTransform => {
            println!("imperfect");
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    let [width, height] = workspace.output_dimensions();
    let [h, v] = workspace.imcu_dimensions();
    let [x, y] = workspace.imcu_offset();
    println!("workspace {width} {height} {h} {v} {x} {y}");
    let coefficients = workspace.read_coefficients()?;
    while buffered.advance_scan()?.is_some() {}
    println!("coefficients {}", u8::from(buffered.input_complete()));
    let adjusted = coefficients.adjust_parameters()?;
    let p = adjusted.parameters();
    println!(
        "parameters {} {} {} {}",
        p.width,
        p.height,
        p.precision,
        p.components.len()
    );
    for component in &p.components {
        println!(
            "{} {} {} {}",
            component.id, component.sampling[0], component.sampling[1], component.quantization_slot
        );
    }
    for (slot, table) in p.quantization.iter().enumerate() {
        if let Some(table) = table {
            print!("table {slot}");
            for &value in table {
                print!(" {value}");
            }
            println!();
        }
    }
    fs::write(&args[2], adjusted.copy_markers().execute()?)?;
    Ok(())
}
