// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare synthetic raster defaults and effective profiles with colorin.

use std::path::Path;

use lx_camdata::CameraData;
use lx_camdata::profiles::{IccState, ImageProfile, InputProfile, ProfileKind, RasterProfile};

fn main() {
    let path = std::env::args_os().nth(1).expect("capture TSV path");
    let capture = std::fs::read_to_string(path).unwrap();
    let data = CameraData::bundled();
    let camera = data.identify("", "");
    let mut image = ImageProfile::default();
    let mut icc = IccState::Missing;
    let mut case = "";
    let mut total = 0;
    for line in capture
        .lines()
        .filter_map(|line| line.strip_prefix("CAM\t"))
    {
        let (label, value) = line.split_once('\t').unwrap_or((line, ""));
        match label {
            "photo" => {
                case = Path::new(value).file_name().unwrap().to_str().unwrap();
                let profile = match case {
                    "untagged.png" | "display-p3.png" => RasterProfile::Png { icc: false },
                    "icc.png" | "cicp-and-icc.png" | "unspecified-cicp-and-icc.png" => {
                        RasterProfile::Png { icc: true }
                    }
                    "linear.pfm" => RasterProfile::Pfm,
                    _ => panic!("unrecognized fixture {case}"),
                };
                icc = if case.contains("icc") {
                    IccState::Available
                } else {
                    IccState::Missing
                };
                image = ImageProfile {
                    raster: profile,
                    ldr: case.ends_with(".png"),
                    ..Default::default()
                };
            }
            "reject" => panic!("{case} rejected at {value}"),
            "profile" => {
                let expected = value.split('\t').next().unwrap().parse::<i32>().unwrap();
                assert_eq!(image.default_kind() as i32, expected, "{case} default");
            }
            "effective" => {
                let effective = match image.resolve(&camera, image.default_kind(), icc, false) {
                    InputProfile::Builtin(kind) => kind,
                    InputProfile::EmbeddedIcc => ProfileKind::EmbeddedIcc,
                    other => panic!("{case} produced {other:?}"),
                };
                assert_eq!(
                    effective as i32,
                    value.parse::<i32>().unwrap(),
                    "{case} effective"
                );
                total += 1;
            }
            _ => {}
        }
    }
    assert_eq!(total, 6);
    println!("{total} raster default and effective profile cases matched");
}
