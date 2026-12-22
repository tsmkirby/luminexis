use super::*;
use crate::instruments::{display_xyz, sampled_pixels, wheel_context};
use lx_dtbridge::Engine;
use lx_chroma::colour::{lab_to_lch, xyz_to_oklab, y_to_lstar};
use lx_chroma::wheel::oklab_to_wheel;
use lx_semantic::{Grade, GradeRange};
use sha2::{Digest, Sha256};
use std::io::{BufWriter, Write};
use std::path::Path;

const TONES: usize = 24;

fn coordinates(pixels: &SharedPixelBuffer<Rgba8Pixel>) -> Vec<(usize, f64, f64, usize, [f64; 2])> {
    coordinates_xyz(sampled_pixels(pixels).map(display_xyz))
}

fn coordinates_float(img: &ImageF32) -> Vec<(usize, f64, f64, usize, [f64; 2])> {
    use crate::display::REC2020_TO_SRGB;
    use lx_chroma::colour::linear_srgb_to_xyz;
    let count = (img.w * img.h) as usize;
    coordinates_xyz(img.data.chunks_exact(img.channels as usize)
        .step_by((count / 8192).max(1))
        .map(|p| {
            let rgb = REC2020_TO_SRGB.map(|r| (r[0]*p[0] + r[1]*p[1] + r[2]*p[2]).clamp(0.0, 1.0));
            // Float display RGB after the same matrix and display clamp.
            linear_srgb_to_xyz(rgb)
        }))
}

fn coordinates_xyz(xyz: impl Iterator<Item = [f32; 3]>) -> Vec<(usize, f64, f64, usize, [f64; 2])> {
    xyz.map(|xyz| {
            let lightness = y_to_lstar(xyz[1]);
            let band = if lightness < 35.0 {
                0
            } else if lightness <= 70.0 {
                1
            } else {
                2
            };
            let lab = xyz_to_oklab(xyz);
            let [_, chroma, hue] = lab_to_lch(lab);
            let (y, x) = oklab_to_wheel(f64::from(hue)).to_radians().sin_cos();
            let bin = lx_semantic::wheel_map::tone_bin(lightness);
            (
                band,
                x * f64::from(chroma),
                y * f64::from(chroma),
                bin,
                [lab[1], lab[2]].map(f64::from),
            )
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
    if crate::test_support::run_isolated() {
        return;
    }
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
    let scratch = tempfile::tempdir_in(&data).unwrap();
    let ramp = data.join("ramp.png");
    harmony::write_ramp(&ramp).unwrap();
    let paths = crate::default_paths();
    let eng = Engine::start(paths.runtime, data.join("config"), data.join("cache")).unwrap();
    let lut = EncodeLut::new();
    let live = std::env::var_os("LX_CALIBRATION_LIVE").is_some();
    let training_grid = std::env::var_os("LX_CALIBRATION_TRAINING").is_some();
    let inverse = live || std::env::var_os("LX_CALIBRATION_INVERSE").is_some();
    let capture_only = std::env::var_os("LX_CALIBRATION_CAPTURE").is_some();
    let refine = std::env::var_os("LX_CALIBRATION_REFINE");
    let profile = std::env::var_os("LX_CALIBRATION_PROFILE").is_some();
    let ramp_only =
        profile || refine.is_some() || std::env::var_os("LX_CALIBRATION_RAMP_ONLY").is_some();
    assert!(!(profile && inverse));
    let mut tone_csv = profile.then(|| {
        let mut file =
            BufWriter::new(std::fs::File::create(data.join("tone-response.csv")).unwrap());
        writeln!(file, "handle,hue,chroma,tone,count,a,b").unwrap();
        file
    });
    let csv = if capture_only {
        data.join("capture.csv")
    } else if live {
        data.join("live.csv")
    } else if inverse {
        data.join("inverse.csv")
    } else if refine.is_some() {
        data.join("refinement.csv")
    } else {
        data.join("native.csv")
    };
    let mut out = BufWriter::new(std::fs::File::create(csv).unwrap());
    let (angle, radius) = if inverse {
        ("wheel_hue", "wheel_radius")
    } else {
        ("native_hue", "native_chroma")
    };
    let header = format!("image,handle,{angle},{radius},zone,count,dx,dy,achieved_radius,clamped,s_h,s_c,m_h,m_c,h_h,h_c");
    writeln!(out, "{header}").unwrap();
    // Preserve the original wheel-plane displacement capture. For native grading,
    // also measure the mean OKLab displacement and map its direction to the wheel.
    let mut oklab_csv = live.then(|| {
        let mut file = BufWriter::new(std::fs::File::create(data.join("live-oklab-delta.csv")).unwrap());
        writeln!(file, "{header}").unwrap();
        file
    });
    let mut float_csv = live.then(|| {
        let mut file = BufWriter::new(std::fs::File::create(data.join("ramp-float.csv")).unwrap());
        writeln!(file, "{header}").unwrap();
        file
    });
    let mut settings: Vec<(usize, f64, f64)> = if refine.is_none() || profile {
        (0..3)
            .flat_map(|range| {
                (0..360).step_by(15).flat_map(move |hue| {
                    let hue = f64::from(hue) + if inverse && !training_grid { 7.5 } else { 0.0 };
                    [0.1, 0.25, 0.5, 0.75, 1.0].map(|chroma| (range, hue, chroma))
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    if let Some(plan) = refine {
        settings.extend(std::fs::read_to_string(plan).unwrap().lines().map(|line| {
            let mut fields = line.split(',');
            (
                fields.next().unwrap().parse().unwrap(),
                fields.next().unwrap().parse().unwrap(),
                fields.next().unwrap().parse().unwrap(),
            )
        }));
    }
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
    for path in std::iter::once(&ramp).chain(raws.iter().filter(|_| !ramp_only)) {
        let copy = if path == &ramp {
            path.clone()
        } else {
            let copy = scratch.path().join(path.file_name().unwrap());
            std::fs::copy(path, &copy).unwrap();
            copy
        };
        let id = match eng.load(&copy) {
            Ok(id) => id,
            Err(error) if path != &ramp => {
                eprintln!("cannot load {}: {error}", path.display());
                continue;
            }
            Err(error) => panic!("load grey ramp: {error}"),
        };
        let (mut applier, baseline) = Applier::prepare(&eng, id).unwrap();
        let bounds = (384, 384);
        let (original, context, float_original) = match render_at_fit(&eng, id, bounds) {
            Ok(img) => {
                let display = encode_frame(&img, &lut).pixels;
                if path == &ramp || raws.iter().take(3).any(|p| p == path) {
                    export_oracle_samples(&data, path.file_stem().unwrap(), &display);
                }
                (
                    coordinates(&display),
                    (path != &ramp && inverse && !live).then(|| wheel_context(&display)),
                    (live && path == &ramp).then(|| coordinates_float(&img)),
                )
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
        let mut tones = [(0, [0.0; 2]); TONES];
        for &(_, _, _, tone, ab) in &original {
            tones[tone].0 += 1;
            for (total, value) in tones[tone].1.iter_mut().zip(ab) {
                *total += value;
            }
        }
        if let Some(file) = &mut tone_csv {
            for (tone, (n, [a, b])) in tones.into_iter().enumerate() {
                let n = f64::from(n.max(1));
                writeln!(
                    file,
                    "-1,0,0,{tone},{},{:.9},{:.9}",
                    tones[tone].0,
                    a / n,
                    b / n
                )
                .unwrap();
            }
        }
        for &(handle, hue, chroma) in &settings {
            let range = GradeRange::ALL[handle];
            let mut trial = baseline.clone();
            let grade = Grade {
                chroma,
                hue,
                ..baseline.grade(range)
            };
            let (achieved, clamped) = if live {
                let mut live_grade = trial.live_grade();
                live_grade.handles[handle] = lx_grade::Handle {
                    hue: hue as f32, radius: chroma as f32, luminance: 0.0,
                };
                trial.set_live_grade(live_grade);
                (chroma, false)
            } else if inverse {
                let mut requested = lx_semantic::wheel_map::positions(GradeRange::ALL.map(|r| baseline.grade(r)));
                requested[handle] = grade;
                let solution = lx_semantic::wheel_map::solve(requested, context.as_ref());
                for (range, native) in GradeRange::ALL.into_iter().zip(solution.native) {
                    trial.set_grade(range, native);
                }
                let result = solution.handles[handle];
                (result.grade.chroma, result.clamped)
            } else {
                trial.set_grade(range, grade);
                (chroma, false)
            };
            let [s, m, h] = GradeRange::ALL.map(|range| trial.grade(range));
            applier.apply(&eng, id, &trial).unwrap();
            let rendered = if live {
                super::hybrid::render_graded(&eng, id, &trial, bounds)
            } else {
                render_at_fit(&eng, id, bounds)
            };
            let rendered = rendered.unwrap();
            let shifted = coordinates(&encode_frame(&rendered, &lut).pixels);
            if let (Some(file), Some(base)) = (&mut float_csv, &float_original) {
                let target = coordinates_float(&rendered);
                assert_eq!(base.len(), target.len());
                let mut deltas = [(0, 0.0, 0.0); 3];
                for (&(zone, x, y, _, _), &(_, tx, ty, _, _)) in base.iter().zip(&target) {
                    let (n, dx, dy) = &mut deltas[zone];
                    *n += 1;
                    *dx += tx - x;
                    *dy += ty - y;
                }
                for (zone, (n, dx, dy)) in deltas.into_iter().enumerate() {
                    let denom = f64::from(n.max(1));
                    writeln!(file, "ramp,{handle},{hue},{chroma},{zone},{n},{:.9},{:.9},{achieved:.9},{clamped},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9}",
                        dx / denom, dy / denom, s.hue, s.chroma, m.hue, m.chroma, h.hue, h.chroma).unwrap();
                }
            }
            assert_eq!(original.len(), shifted.len(), "Fit sample count changed");
            let mut deltas = [(0, 0.0, 0.0); 3];
            let mut shifts = [[0.0; 2]; TONES];
            let mut lab_deltas = [[0.0; 2]; 3];
            for (&(zone, x, y, tone, ab), &(_, tx, ty, _, tab)) in original.iter().zip(&shifted) {
                let (n, dx, dy) = &mut deltas[zone];
                *n += 1;
                *dx += tx - x;
                *dy += ty - y;
                for i in 0..2 {
                    shifts[tone][i] += tab[i] - ab[i];
                    lab_deltas[zone][i] += tab[i] - ab[i];
                }
            }
            if let Some(file) = &mut tone_csv {
                for (tone, [a, b]) in shifts.into_iter().enumerate() {
                    let n = tones[tone].0;
                    let divisor = f64::from(n.max(1));
                    writeln!(
                        file,
                        "{handle},{hue},{chroma},{tone},{n},{:.9},{:.9}",
                        a / divisor,
                        b / divisor
                    )
                    .unwrap();
                }
            }
            for (zone, (n, dx, dy)) in deltas.into_iter().enumerate() {
                let denom = f64::from(n.max(1));
                writeln!(
                            out,
                            "{},{handle},{hue},{chroma},{zone},{n},{:.9},{:.9},{achieved:.9},{clamped},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9}",
                            path.file_stem().unwrap().to_string_lossy(),
                            dx / denom,
                            dy / denom,
                            s.hue, s.chroma, m.hue, m.chroma, h.hue, h.chroma,
                        )
                        .unwrap();
                if let Some(file) = &mut oklab_csv {
                    let [a, b] = lab_deltas[zone].map(|v| v / denom);
                    let magnitude = a.hypot(b);
                    let theta = oklab_to_wheel(b.atan2(a).to_degrees()).to_radians();
                    let (dy, dx) = theta.sin_cos();
                    writeln!(
                        file,
                        "{},{handle},{hue},{chroma},{zone},{n},{:.9},{:.9},{achieved:.9},{clamped},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9}",
                        path.file_stem().unwrap().to_string_lossy(),
                        dx * magnitude,
                        dy * magnitude,
                        s.hue, s.chroma, m.hue, m.chroma, h.hue, h.chroma,
                    ).unwrap();
                }
            }
        }
        applier.apply(&eng, id, &baseline).unwrap();
        out.flush().unwrap();
        if let Some(file) = &mut float_csv { file.flush().unwrap(); }
        if let Some(file) = &mut oklab_csv { file.flush().unwrap(); }
        if let Some(file) = &mut tone_csv {
            file.flush().unwrap();
        }
        eprintln!("swept {}", path.display());
    }
    for (path, before) in raws.iter().zip(before) {
        let after = hash(path);
        assert_eq!(before, after, "{}", path.display());
        eprintln!("{} {after:x}", path.display());
    }
}
