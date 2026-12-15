use super::*;
use crate::instruments::{display_xyz, sampled_pixels};
use lx_chroma::colour::{lab_to_lch, xyz_to_oklab, y_to_lstar};
use lx_chroma::wheel::oklab_to_wheel;
use lx_semantic::{Grade, GradeRange};
use sha2::{Digest, Sha256};
use std::io::{BufWriter, Write};
use std::path::Path;

fn coordinates(pixels: &SharedPixelBuffer<Rgba8Pixel>) -> Vec<(usize, f64, f64)> {
    sampled_pixels(pixels)
        .map(|p| {
            let xyz = display_xyz(p);
            let lightness = y_to_lstar(xyz[1]);
            let band = if lightness < 35.0 {
                0
            } else if lightness <= 70.0 {
                1
            } else {
                2
            };
            let [_, chroma, hue] = lab_to_lch(xyz_to_oklab(xyz));
            let (y, x) = oklab_to_wheel(f64::from(hue)).to_radians().sin_cos();
            (band, x * f64::from(chroma), y * f64::from(chroma))
        })
        .collect()
}

fn export_oracle_samples(
    data: &Path,
    name: &std::ffi::OsStr,
    display: &SharedPixelBuffer<Rgba8Pixel>,
) {
    let mut pixels =
        BufWriter::new(std::fs::File::create(data.join(name).with_extension("rgb")).unwrap());
    for pixel in sampled_pixels(display) {
        pixels.write_all(&[pixel.r, pixel.g, pixel.b]).unwrap();
    }
    let measurement = crate::instruments::measure_harmony(display).unwrap();
    let mut points =
        BufWriter::new(std::fs::File::create(data.join(name).with_extension("cloud")).unwrap());
    for point in measurement.cloud.iter() {
        writeln!(
            points,
            "{},{:.12},{:.12}",
            point.pixel_index, point.wheel_hue, point.chroma
        )
        .unwrap();
    }
}

#[test]
#[ignore = "headless bridge measurement over all 360 settings per input"]
fn calibration_sweep() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/tasks");
    let corpus = std::env::var_os("LX_CALIBRATION_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Dev\LUMINEXIS_data\corpus\nikon"));
    let mut raws: Vec<_> = std::fs::read_dir(corpus)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("nef")))
        .collect();
    raws.sort();
    let hash = |p: &PathBuf| Sha256::digest(std::fs::read(p).unwrap());
    let before: Vec<_> = raws.iter().map(hash).collect();
    let data = crate::data_dir().join("wheel-calibration");
    std::fs::create_dir_all(&data).unwrap();
    let ramp = data.join("ramp.png");
    harmony::write_ramp(&ramp).unwrap();
    let paths = crate::default_paths();
    let eng = Engine::start(paths.runtime, data.join("config"), data.join("cache")).unwrap();
    let lut = EncodeLut::new();
    let inverse = std::env::var_os("LX_CALIBRATION_INVERSE").is_some();
    let capture_only = std::env::var_os("LX_CALIBRATION_CAPTURE").is_some();
    let csv = if capture_only {
        data.join("capture.csv")
    } else if inverse {
        data.join("inverse.csv")
    } else {
        root.join("P5-04-wheel-sweep.csv")
    };
    let mut out = BufWriter::new(std::fs::File::create(csv).unwrap());
    let (angle, radius) = if inverse {
        ("wheel_hue", "wheel_radius")
    } else {
        ("native_hue", "native_chroma")
    };
    writeln!(out, "image,handle,{angle},{radius},zone,count,dx,dy").unwrap();
    let patches = [0, 32, 64, 128, 192, 255];
    let mut pixels = SharedPixelBuffer::new(patches.len().pow(3) as u32, 1);
    let mut out_pixels = pixels.make_mut_slice().iter_mut();
    for r in patches {
        for g in patches {
            for b in patches {
                *out_pixels.next().unwrap() = Rgba8Pixel { r, g, b, a: 255 };
            }
        }
    }
    export_oracle_samples(&data, "patches".as_ref(), &pixels);
    for path in std::iter::once(&ramp).chain(&raws) {
        let id = match eng.load(path) {
            Ok(id) => id,
            Err(error) if path != &ramp => {
                eprintln!("cannot load {}: {error}", path.display());
                continue;
            }
            Err(error) => panic!("load grey ramp: {error}"),
        };
        let (mut applier, baseline) = Applier::prepare(&eng, id).unwrap();
        let bounds = (384, 384);
        let original = match render_at_fit(&eng, id, bounds) {
            Ok(img) => {
                let display = encode_frame(&img, &lut).pixels;
                if path == &ramp || raws.iter().take(3).any(|p| p == path) {
                    export_oracle_samples(&data, path.file_stem().unwrap(), &display);
                }
                coordinates(&display)
            }
            Err(error) if path != &ramp => {
                eprintln!("cannot render {}: {error}", path.display());
                continue;
            }
            Err(error) => panic!("render grey ramp: {error}"),
        };
        if capture_only {
            continue;
        }
        for range in GradeRange::ALL {
            for hue in (0..360).step_by(15) {
                let hue = f64::from(hue) + if inverse { 7.5 } else { 0.0 };
                for chroma in [0.1, 0.25, 0.5, 0.75, 1.0] {
                    let mut trial = baseline.clone();
                    let grade = Grade {
                        chroma,
                        hue,
                        ..baseline.grade(range)
                    };
                    trial.set_grade(
                        range,
                        if inverse {
                            lx_semantic::wheel_map::native_position(range, grade)
                        } else {
                            grade
                        },
                    );
                    applier.apply(&eng, id, &trial).unwrap();
                    let shifted = coordinates(
                        &encode_frame(&render_at_fit(&eng, id, bounds).unwrap(), &lut).pixels,
                    );
                    assert_eq!(original.len(), shifted.len(), "Fit sample count changed");
                    let mut deltas = [(0, 0.0, 0.0); 3];
                    for (&(zone, x, y), &(_, tx, ty)) in original.iter().zip(&shifted) {
                        let (n, dx, dy) = &mut deltas[zone];
                        *n += 1;
                        *dx += tx - x;
                        *dy += ty - y;
                    }
                    for (zone, (n, dx, dy)) in deltas.into_iter().enumerate() {
                        let denom = f64::from(n.max(1));
                        writeln!(
                            out,
                            "{},{},{hue},{chroma},{zone},{n},{:.9},{:.9}",
                            path.file_stem().unwrap().to_string_lossy(),
                            range as usize,
                            dx / denom,
                            dy / denom
                        )
                        .unwrap();
                    }
                }
            }
        }
        applier.apply(&eng, id, &baseline).unwrap();
        out.flush().unwrap();
        eprintln!("swept {}", path.display());
    }
    for (path, before) in raws.iter().zip(before) {
        let after = hash(path);
        assert_eq!(before, after, "{}", path.display());
        eprintln!("{} {after:x}", path.display());
    }
}
