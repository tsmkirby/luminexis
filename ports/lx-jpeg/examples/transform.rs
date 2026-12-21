//! File driver for the jpegtran parity matrix.
use std::{env, fs, process::ExitCode};

use lx_jpeg::{
    drop_jpeg, transform, ArithmeticConditioning, MarkerCopy, Progression, RestartInterval, Transform,
    TransformOptions,
};

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let input = args.next().expect("input JPEG");
    let output = args.next().expect("output JPEG");
    let mut options = TransformOptions::default();
    let mut icc = Vec::new();
    let mut insert = None;
    while let Some(switch) = args.next() {
        match switch.as_str() {
            "-flip" => {
                options.operation = match args.next().as_deref() {
                    Some("horizontal") => Transform::FlipHorizontal,
                    Some("vertical") => Transform::FlipVertical,
                    _ => panic!("invalid flip"),
                };
            }
            "-rotate" => {
                options.operation = match args.next().as_deref() {
                    Some("90") => Transform::Rotate90,
                    Some("180") => Transform::Rotate180,
                    Some("270") => Transform::Rotate270,
                    _ => panic!("invalid rotation"),
                };
            }
            "-transpose" => options.operation = Transform::Transpose,
            "-transverse" => options.operation = Transform::Transverse,
            "-crop" | "-roll" | "-wipe" | "-drop" => match args.next().expect("crop geometry").parse() {
                Ok(crop) => {
                    if switch == "-drop" {
                        let crop: lx_jpeg::CropSpec = crop;
                        if crop.size.iter().any(Option::is_some) {
                            eprintln!("InvalidCrop");
                            return ExitCode::FAILURE;
                        }
                        insert = Some((crop.offset, fs::read(args.next().expect("insert JPEG")).unwrap()));
                        continue;
                    }
                    options.crop = Some(crop);
                    if switch == "-roll" {
                        options.operation = Transform::Roll;
                    } else if switch == "-wipe" {
                        options.operation = Transform::Wipe;
                    }
                }
                Err(error) => {
                    eprintln!("{:?}", error.kind);
                    return ExitCode::FAILURE;
                }
            },
            "-trim" => options.trim = true,
            "-perfect" => options.perfect = true,
            "-grayscale" => options.grayscale = true,
            "-copy" => {
                options.copy_markers = match args.next().as_deref() {
                    Some("none") => MarkerCopy::None,
                    Some("comments") => MarkerCopy::Comments,
                    Some("all") => MarkerCopy::All,
                    Some("icc") => MarkerCopy::Icc,
                    _ => panic!("invalid marker copy option"),
                };
            }
            "-icc" => {
                icc = fs::read(args.next().expect("ICC profile")).unwrap();
                assert!(!icc.is_empty(), "empty ICC profile");
            }
            "-arithmetic" => options.arithmetic = Some(ArithmeticConditioning::default()),
            "-progressive" => options.progression = Progression::DefaultScript,
            "-optimize" => options.optimize_huffman = true,
            "-restart" => {
                let interval = args.next().expect("restart interval");
                options.restart = if let Some(blocks) = interval.strip_suffix('B') {
                    RestartInterval::Mcus(blocks.parse().unwrap())
                } else {
                    RestartInterval::Rows(interval.parse().unwrap())
                };
            }
            _ => panic!("unknown switch {switch}"),
        }
    }
    options.icc_profile = &icc;
    let canvas = fs::read(input).unwrap();
    let result = if let Some((offset, insert)) = insert {
        drop_jpeg(&canvas, &insert, offset, &options)
    } else {
        transform(&canvas, &options)
    };
    match result {
        Ok(jpeg) => {
            fs::write(output, jpeg).unwrap();
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{:?}", error.kind);
            ExitCode::FAILURE
        }
    }
}
