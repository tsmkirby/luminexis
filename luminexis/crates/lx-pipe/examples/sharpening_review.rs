use lx_op_filmicrgb::color::{LIN_REC2020, srgb_profile};
use lx_pipe::gpu::GpuPipe;
use lx_pipe::sharpening::{Output, Sharpening};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// The review input is darktable-cli's little-endian, uncompressed,
/// interleaved float32 Rec.2020 TIFF export.
fn input(path: &Path) -> (usize, usize, Vec<f32>) {
    let data = std::fs::read(path).unwrap();
    assert_eq!(&data[..4], b"II\x2a\0");
    let u16_at = |i| u16::from_le_bytes(data[i..i + 2].try_into().unwrap());
    let u32_at = |i| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
    let ifd = u32_at(4) as usize;
    let tag = |number| -> Vec<u32> {
        let i = (0..u16_at(ifd) as usize)
            .map(|i| ifd + 2 + 12 * i)
            .find(|&i| u16_at(i) == number)
            .unwrap();
        let bytes = match u16_at(i + 2) {
            3 => 2,
            4 => 4,
            kind => panic!("TIFF tag {number} has unsupported type {kind}"),
        };
        let n = u32_at(i + 4) as usize;
        let offset = if n * bytes <= 4 {
            i + 8
        } else {
            u32_at(i + 8) as usize
        };
        (0..n)
            .map(|j| {
                if bytes == 2 {
                    u16_at(offset + j * 2).into()
                } else {
                    u32_at(offset + j * 4)
                }
            })
            .collect()
    };
    assert_eq!(tag(258), [32; 3]);
    assert_eq!(tag(259), [1]);
    assert_eq!(tag(277), [3]);
    assert_eq!(tag(339), [3; 3]);
    let (w, h) = (tag(256)[0] as usize, tag(257)[0] as usize);
    let mut pixels = Vec::with_capacity(w * h * 4);
    let lightness = |v: f32| {
        if v > 216.0 / 24389.0 {
            v.cbrt()
        } else {
            ((24389.0 / 27.0) * v + 16.0) / 116.0
        }
    };
    for (offset, bytes) in tag(273).into_iter().zip(tag(279)) {
        for rgb in data[offset as usize..(offset + bytes) as usize].chunks_exact(12) {
            let rgb: [f32; 3] = std::array::from_fn(|i| {
                f32::from_le_bytes(rgb[i * 4..i * 4 + 4].try_into().unwrap())
            });
            let f: [f32; 3] = std::array::from_fn(|i| {
                let row = LIN_REC2020.matrix_in[i];
                let xyz = (row[0] * rgb[0] + row[1] * rgb[1]) + row[2] * rgb[2];
                lightness(xyz / [0.9642, 1.0, 0.8249][i])
            });
            pixels.extend([
                116.0 * f[1] - 16.0,
                500.0 * (f[0] - f[1]),
                200.0 * (f[1] - f[2]),
                1.0,
            ]);
        }
    }
    assert_eq!(pixels.len(), w * h * 4);
    (w, h, pixels)
}

fn srgb8(v: f32) -> u8 {
    let rgb = if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (255.0 * rgb.clamp(0.0, 1.0)).round() as u8
}

fn encode(path: &Path, w: usize, h: usize, mut row: impl FnMut(usize, &mut Vec<u8>)) {
    let mut command = Command::new("C:/msys64/ucrt64/bin/ffmpeg.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            &format!("{w}x{h}"),
            "-i",
            "-",
            "-q:v",
            "2",
            "-threads",
            "2",
        ])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut rgb = Vec::with_capacity(w * 3);
    let mut stdin = child.stdin.take().unwrap();
    for y in 0..h {
        rgb.clear();
        row(y, &mut rgb);
        stdin.write_all(&rgb).unwrap();
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let root = Path::new(&args[1]);
    let dir = Path::new(&args[2]);
    let mode = args.get(3).map(String::as_str);
    let mut pipe = GpuPipe::new().unwrap();
    let profile = srgb_profile();
    let matrix: [[f32; 4]; 3] =
        std::array::from_fn(|c| std::array::from_fn(|r| profile.matrix_out[r][c]));
    let mut max_corpus: f32 = 0.0;
    for name in ["leica", "d750", "z62", "canon"] {
        let (w, h, lab) = input(&root.join(format!("{name}.tif")));
        let out_dir = dir.join(name);
        std::fs::create_dir_all(&out_dir).unwrap();
        // Keep the comparison unsharpened after the 2026-12-21 owner decision (P6-16).
        let baseline = Sharpening { amount: 0.0, ..Sharpening::default() };
        let mut variants = vec![("baseline", baseline, Output::Image)];
        let balanced = Sharpening {
            amount: 45.0,
            radius: 1.0,
            detail: 25.0,
            masking: 55.0,
        };
        if mode != Some("baseline") {
            variants.extend([
                ("starting-point", balanced, Output::Image),
                (
                    "usm-only",
                    Sharpening {
                        detail: 0.0,
                        masking: 0.0,
                        ..balanced
                    },
                    Output::Image,
                ),
                (
                    "detail-100",
                    Sharpening {
                        detail: 100.0,
                        ..balanced
                    },
                    Output::Image,
                ),
                (
                    "masking-0",
                    Sharpening {
                        masking: 0.0,
                        ..balanced
                    },
                    Output::Image,
                ),
                (
                    "radius-0_5",
                    Sharpening {
                        radius: 0.5,
                        ..balanced
                    },
                    Output::Image,
                ),
                (
                    "radius-3",
                    Sharpening {
                        radius: 3.0,
                        ..balanced
                    },
                    Output::Image,
                ),
                (
                    "amount-150",
                    Sharpening {
                        amount: 150.0,
                        ..balanced
                    },
                    Output::Image,
                ),
                ("alt-amount", balanced, Output::Amount),
                ("alt-radius", balanced, Output::Radius),
                ("alt-detail", balanced, Output::Detail),
                ("alt-masking", balanced, Output::Masking),
            ]);
        }
        for (label, controls, output) in variants {
            let rendered;
            let pixels = if label == "baseline" {
                &lab
            } else {
                rendered = pipe
                    .eval_sharpening(&lab, w as u32, h as u32, controls, 1.0, output, None)
                    .unwrap();
                &rendered
            };
            if mode != Some("verify") || label == "baseline" {
                let render_rgb = |x: usize, y: usize, rgb: &mut Vec<u8>| {
                    let i = (y * w + x) * 4;
                    let px = [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]];
                    let [r, g, b, _] =
                        lx_op_colorout::lab_to_linear_rgb(px, &matrix[0], &matrix[1], &matrix[2]);
                    rgb.extend([srgb8(r), srgb8(g), srgb8(b)]);
                };
                if label == "baseline" {
                    let step = (w.max(h) / 800).max(1);
                    encode(
                        &out_dir.join("thumbnail.jpg"),
                        w / step,
                        h / step,
                        |y, rgb| {
                            for x in 0..w / step {
                                render_rgb(x * step, y * step, rgb);
                            }
                        },
                    );
                    if mode == Some("baseline") {
                        continue;
                    }
                }
                if mode != Some("verify") {
                    encode(&out_dir.join(format!("{label}.jpg")), w, h, |y, rgb| {
                        for x in 0..w {
                            render_rgb(x, y, rgb);
                        }
                    });
                    // Chosen from the unsharpened thumbnails. Coordinates denote centers.
                    let positions = match name {
                        "leica" => [(0.48, 0.45), (0.20, 0.18)],
                        "d750" => [(0.55, 0.51), (0.18, 0.53)],
                        "z62" => [(0.69, 0.29), (0.54, 0.86)],
                        _ => [(0.76, 0.42), (0.30, 0.22)],
                    };
                    for (crop, (x, y)) in positions.into_iter().enumerate() {
                        let (left, top) =
                            ((x * w as f32) as usize - 240, (y * h as f32) as usize - 160);
                        encode(
                            &out_dir.join(format!("crop{}-{label}.png", crop + 1)),
                            480,
                            320,
                            |y, rgb| {
                                for x in 0..480 {
                                    render_rgb(x + left, y + top, rgb);
                                }
                            },
                        );
                    }
                }
            }
            if label != "baseline" {
                let cpu = controls.render(&lab, w, h, 1.0, output, None);
                let max = cpu
                    .iter()
                    .zip(pixels)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f32::max);
                let mut delta: Vec<_> = pixels
                    .chunks_exact(4)
                    .zip(lab.chunks_exact(4))
                    .map(|(a, b)| (a[0] - b[0]).abs())
                    .collect();
                let index = delta.len() * 99 / 100;
                let (_, p99, _) = delta.select_nth_unstable_by(index, f32::total_cmp);
                println!(
                    "{name} {w}x{h} {label} GPU {:.2} ms max {max:e} ΔL* p99 {:.2}",
                    pipe.last_twin_time().as_secs_f64() * 1000.0,
                    *p99
                );
                max_corpus = max_corpus.max(max);
            }
        }
    }
    assert!(max_corpus <= 1e-5, "corpus CPU/GPU maximum {max_corpus:e}");
}
