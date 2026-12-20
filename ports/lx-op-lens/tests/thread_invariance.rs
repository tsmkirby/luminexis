// SPDX-License-Identifier: GPL-3.0-or-later

use lx_lensfun::Database;
use lx_op_lens::embedded::{EmbeddedCorrection, SonyCorrection};
use lx_op_lens::{
    kernel_threads, Interpolator, LensCorrection, LensParams, Method, Pipe, Roi, VignetteDisplay,
    VignetteParams,
};
use std::{
    env, fs,
    io::{BufWriter, Write},
    path::Path,
    process::Command,
};

fn write_samples(output: &mut impl Write, data: impl IntoIterator<Item = f32>) {
    for value in data {
        output.write_all(&value.to_le_bytes()).unwrap();
    }
}

fn render(path: &Path) {
    let mut sink = BufWriter::new(fs::File::create(path).unwrap());
    sink.write_all(&(kernel_threads() as u64).to_le_bytes())
        .unwrap();
    let mut db = Database::default();
    db.load_data(include_str!("../../lx-lensfun/oracle/fixtures/models.xml"))
        .unwrap();
    let mut committed = LensCorrection::default();
    let mut defaults = LensParams::default();
    let correction = EmbeddedCorrection::Sony(SonyCorrection {
        count: 4,
        distortion: [0, -55, -108, -210, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        red: [0, 8, 12, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        blue: [0, -8, -10, -30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        vignetting: [0, 300, 700, 1400, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    });
    let roi_in = Roi::new(6, 3, 177, 133, 0.75);
    let roi_out = Roi::new(9, 7, 167, 123, 0.75);
    let pixels: Vec<_> = (0..roi_in.samples() * 4)
        .map(|i| (i * 107 % 401) as f32 / 128.0 - 0.5)
        .collect();
    let mask: Vec<_> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[1])
        .collect();
    for (method, reverse) in [
        (Method::Lensfun, false),
        (Method::Lensfun, true),
        (Method::EmbeddedMetadata, false),
        (Method::OnlyVignette, false),
    ] {
        let mut params = LensParams {
            method: method as i32,
            focal: 43.0,
            aperture: 2.8,
            distance: 0.8,
            inverse: i32::from(reverse),
            metadata_version: 1,
            scale: 1.12,
            vignette: VignetteParams {
                strength: 0.6,
                radius: 0.49,
                steepness: 0.85,
            },
            has_been_set: 1,
            ..LensParams::default()
        };
        params.set_camera("STRASSE 12");
        params.set_lens("20-52mm f/2.8 Test 1");
        let pipe = Pipe {
            dimensions: [257, 193],
            interpolation: Interpolator::Lanczos3,
            monochrome: false,
            mask_display: 0,
        };
        committed.commit(
            &db,
            &params,
            &mut defaults,
            Some(&correction),
            pipe.dimensions,
            false,
        );
        if method != Method::OnlyVignette {
            assert_ne!(
                committed
                    .available_corrections(pipe.dimensions, false)
                    .bits(),
                0
            );
        }
        let mut warp = vec![-99.0; 4 * roi_out.samples()];
        let mut warped_mask = vec![-99.0; roi_out.samples()];
        let display = VignetteDisplay {
            mask: true,
            full_pipe: true,
        };
        assert_eq!(
            committed.process(pipe, display, 4, &pixels, roi_in, &mut warp, roi_out),
            Ok(1)
        );
        committed
            .distort_mask(pipe, &mask, roi_in, &mut warped_mask, roi_out)
            .unwrap();
        let mut points: Vec<_> = (0..409)
            .map(|i| [(i * 37 % 257) as f32 + 0.25, (i * 71 % 193) as f32 + 0.5])
            .collect();
        committed.distort_transform(pipe, &mut points);
        committed.distort_backtransform(pipe, &mut points);
        write_samples(
            &mut sink,
            warp.into_iter()
                .chain(warped_mask)
                .chain(points.into_iter().flatten()),
        );
    }
    sink.flush().unwrap();
}

/// A fresh process is required for each actual pool width because lx-par uses a global pool.
#[test]
fn all_widths_match() {
    if let Some(path) = env::var_os("LX_LENS_THREAD_WORKER") {
        render(Path::new(&path));
        return;
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("thread-check");
    fs::create_dir_all(&folder).unwrap();
    let output = folder.join(format!("{}.bin", std::process::id()));
    let exe = env::current_exe().unwrap();
    let width = std::thread::available_parallelism().unwrap().get();
    let mut serial = Vec::new();
    for workers in 1..=width {
        let status = Command::new(&exe)
            .args(["--exact", "all_widths_match"])
            .env("LX_THREADS", workers.to_string())
            .env("LX_LENS_THREAD_WORKER", &output)
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "{}",
            String::from_utf8_lossy(&status.stdout)
        );
        let data = fs::read(&output).unwrap();
        assert_eq!(
            u64::from_le_bytes(data[..8].try_into().unwrap()),
            workers as u64
        );
        if workers == 1 {
            serial.extend_from_slice(&data[8..]);
        } else {
            assert_eq!(serial.len(), data.len() - 8);
            assert_eq!(
                serial.iter().zip(&data[8..]).position(|(a, b)| a != b),
                None,
                "width {workers}"
            );
        }
    }
    println!(
        "{} bit-exact words at every pool width from 1 through {width}",
        serial.len() / 4
    );
}
