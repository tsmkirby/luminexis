//! Offscreen printprof and page comparisons against bench/p612_print_oracle.c.
use lx_app::{
    export::{Intent as PrintIntent, Result},
    print::{Paper, Settings, render_page},
};
use lx_cms::{Flags, Format, Intent, PrinterInput, Profile, RgbCurve, Transform};
use lx_core::ImageF32;
use lx_op_colorout::{ProfileType, builtin_spec};
use std::{env, fs, path::PathBuf, process::Command, time::Instant};

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let exe = PathBuf::from(args.next().ok_or("Pass the path of print-oracle.exe")?);
    let runtime = PathBuf::from(args.next().ok_or("Pass the darktable install/bin path")?);
    let out = PathBuf::from(args.next().ok_or("Pass the ignored output directory")?);
    fs::create_dir_all(&out)?;
    let directory = tempfile::tempdir_in(&out)?;
    let destination = directory.path().join("wide-rgb.icc");
    let profile = Profile::rgb_output(
        (0.3457, 0.3585),
        [(0.7347, 0.2653), (0.1596, 0.8404), (0.0366, 0.0001)],
        RgbCurve::Gamma(1.8),
    )?;
    fs::write(&destination, profile.rgb_bytes()?)?;
    let mut destinations = vec![destination];
    destinations.extend(args.map(PathBuf::from));

    let settings = Settings {
        paper: Paper::FourBySix,
        landscape: true,
        margins: [0.; 4],
        alignment: [1, 1],
        ..Settings::default()
    };
    let [w, ph] = settings.dimensions()?;
    let h = ph * 2 / 3;
    let native = ImageF32 {
        w,
        h,
        channels: 4,
        data: (0..w * h)
            .flat_map(|i| {
                let x = (i % w) as f32 / (w - 1) as f32;
                let y = (i / w) as f32 / (h - 1) as f32;
                [x * x, y * y, (x * y).sqrt(), 1.0]
            })
            .collect(),
    };
    let spec = builtin_spec(ProfileType::LinRec2020).unwrap();
    let working = Profile::rgb_output(spec.white, spec.primaries, RgbCurve::Gamma(1.0))?;
    let to_lab = Transform::new(
        &working,
        Format::Rgba,
        &Profile::lab(),
        Format::LabA,
        Intent::RelativeColorimetric,
        Flags::NONE,
    )?;
    let mut lab = vec![0.0; native.data.len()];
    to_lab.apply(&native.data, &mut lab)?;
    let piece =
        lx_op_colorout::commit(ProfileType::Srgb, lx_op_colorout::Intent::Perceptual).unwrap();
    let mut rgb = vec![0.0; lab.len()];
    lx_op_colorout::process(&piece, &lab, &mut rgb, 4, lab.len() / 4).unwrap();
    let rgb16: Vec<u16> = rgb
        .chunks_exact(4)
        .flat_map(|p| {
            p[..3]
                .iter()
                .map(|v| (v * 65535.0).clamp(0.0, 65535.0).round() as u16)
        })
        .collect();
    let rgb8: Vec<u8> = rgb
        .chunks_exact(4)
        .flat_map(|p| {
            p[..3]
                .iter()
                .map(|v| (v * 255.0).clamp(0.0, 255.0).round() as u8)
        })
        .collect();
    let input16 = directory.path().join("input16.rgb");
    let input8 = directory.path().join("input8.rgb");
    fs::write(&input16, bytemuck::cast_slice(&rgb16))?;
    fs::write(&input8, &rgb8)?;
    let source = Profile::darktable_srgb_output();
    let mut paths = vec![runtime, PathBuf::from(r"C:\msys64\ucrt64\bin")];
    paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    let path_env = env::join_paths(paths)?;
    let expected_tile = directory.path().join("oracle-tile.rgb");
    let expected_page = directory.path().join("oracle-page.rgb");

    println!(
        "workers={} lcms={} page={w}x{ph} tile={w}x{h}",
        lx_par::threads(),
        lx_cms::version()
    );
    let mut raster_hashes = String::new();
    for (i, profile) in destinations.iter().enumerate() {
        let printer = Profile::from_file(profile)?;
        for (index, (intent, print_intent)) in [
            (Intent::Perceptual, PrintIntent::Perceptual),
            (Intent::RelativeColorimetric, PrintIntent::Relative),
            (Intent::Saturation, PrintIntent::Saturation),
            (Intent::AbsoluteColorimetric, PrintIntent::Absolute),
        ]
        .into_iter()
        .enumerate()
        {
            for bpc in [false, true] {
                for (depth, path, input) in [
                    (8, &input8, PrinterInput::Rgb8(&rgb8)),
                    (16, &input16, PrinterInput::Rgb16(&rgb16)),
                ] {
                    let status = Command::new(&exe)
                        .env("PATH", &path_env)
                        .arg("-")
                        .arg(profile)
                        .arg(path)
                        .arg(&expected_tile)
                        .args([
                            depth.to_string(),
                            w.to_string(),
                            h.to_string(),
                            index.to_string(),
                            u8::from(bpc).to_string(),
                            "152.4".into(),
                            "101.6".into(),
                            "300".into(),
                            "4".into(),
                        ])
                        .arg(&expected_page)
                        .status()?;
                    if !status.success() {
                        return Err(format!("Print oracle exited {status}").into());
                    }
                    let expected = fs::read(&expected_tile)?;
                    let oracle_ms = f64::from_le_bytes(expected[..8].try_into()?);
                    let start = Instant::now();
                    let tile =
                        lx_cms::printer_rgb8(input, w as usize, &source, &printer, intent, bpc)?;
                    let lx_ms = start.elapsed().as_secs_f64() * 1000.0;
                    compare(&tile, &expected[8..], "printprof tile")?;
                    if depth == 16 {
                        let settings = Settings {
                            printer_icc: Some(profile.clone()),
                            intent: print_intent,
                            bpc,
                            ..settings.clone()
                        };
                        let page =
                            render_page(&settings, std::slice::from_ref(&native), false, None)?;
                        compare(&page.pixels, &fs::read(&expected_page)?, "300-dpi page")?;
                        use std::fmt::Write;
                        writeln!(
                            raster_hashes,
                            "{i} {index} {bpc} {}",
                            blake3::hash(&page.pixels)
                        )?;
                    }
                    println!(
                        "{i} {index} {} {depth} {lx_ms:.3} {oracle_ms:.3}",
                        u8::from(bpc)
                    );
                }
            }
        }
    }
    fs::write(
        out.join(format!("raster-hashes-{}.txt", lx_par::threads())),
        raster_hashes,
    )?;
    Ok(())
}

fn compare(actual: &[u8], expected: &[u8], label: &str) -> Result<()> {
    if actual.len() != expected.len() {
        return Err(format!("{label}: {} bytes vs {}", actual.len(), expected.len()).into());
    }
    if actual != expected {
        let different = actual.iter().zip(expected).filter(|(a, b)| a != b).count();
        return Err(format!("{label}: {different}/{} bytes differ", actual.len()).into());
    }
    Ok(())
}
