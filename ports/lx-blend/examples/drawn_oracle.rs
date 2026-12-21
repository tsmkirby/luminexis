//! Compare native drawn masks against the shipped rasterizers in oracle/drawn.c.
use lx_blend::{
    MaskPlane, Roi,
    drawn::{
        GroupChild, PointTransform, circle::Circle, combine_group_full, combine_group_roi,
        ellipse::Ellipse, gradient::Gradient,
    },
};
use std::{env, fs};

struct Capture<'a>(std::slice::ChunksExact<'a, u8>);

impl Capture<'_> {
    fn word(&mut self) -> u32 {
        u32::from_le_bytes(self.0.next().expect("fixture word").try_into().unwrap())
    }

    fn float(&mut self) -> f32 {
        f32::from_bits(self.word())
    }

    fn roi(&mut self, scale: f32) -> Roi {
        Roi {
            x: self.word() as i32,
            y: self.word() as i32,
            width: self.word() as usize,
            height: self.word() as usize,
            scale: if scale == 0.0 { self.float() } else { scale },
        }
    }

    fn samples(&mut self, count: usize) -> Vec<f32> {
        (0..count).map(|_| self.float()).collect()
    }

    fn compare(&mut self, samples: &[f32], label: impl std::fmt::Debug) -> usize {
        let mut mismatches = 0;
        for (index, &value) in samples.iter().enumerate() {
            let expected = self.word();
            if value.to_bits() != expected {
                if mismatches == 0 {
                    eprintln!(
                        "{label:?}, sample {index}: {value:?} ({:08x}) vs {:?} ({expected:08x})",
                        value.to_bits(),
                        f32::from_bits(expected),
                    );
                }
                mismatches += 1;
            }
        }
        mismatches
    }
}

struct FixtureTransform(u32, [u32; 2]);

impl PointTransform for FixtureTransform {
    fn forward(&self, points: &mut [[f32; 2]]) -> bool {
        if self.0 == 3 {
            lx_op_flip::distort_transform(
                lx_op_flip::orientation::ROTATE_CCW_90_DEG,
                self.1[0] as i32,
                self.1[1] as i32,
                points.as_flattened_mut(),
            );
            return true;
        }
        for point in points {
            let [x, y] = *point;
            *point = match self.0 {
                0 => [x, y],
                1 => [x - 42.25, y - 27.125],
                _ => [y + 17.5, 160.0 - x],
            };
        }
        true
    }

    fn backward(&self, points: &mut [[f32; 2]]) -> bool {
        if self.0 == 3 {
            lx_op_flip::distort_backtransform(
                lx_op_flip::orientation::ROTATE_CCW_90_DEG,
                self.1[0] as i32,
                self.1[1] as i32,
                points.as_flattened_mut(),
            );
            return true;
        }
        for point in points {
            let [x, y] = *point;
            *point = match self.0 {
                0 => [x, y],
                1 => [x + 42.25, y + 27.125],
                _ => [160.0 - y, x - 17.5],
            };
        }
        true
    }
}

fn shapes(capture: &mut Capture<'_>, kind: &[u8]) {
    let name = match kind {
        b"LXD1" => "Circle",
        b"LXE1" => "Ellipse",
        _ => "Gradient",
    };
    let image_size = [capture.word(), capture.word()];
    let circles = capture.word();
    let rois = capture.word();
    let transforms = capture.word();
    let (mut full_samples, mut roi_samples, mut full_mismatches, mut roi_mismatches) = (0, 0, 0, 0);
    for t in 0..transforms {
        for c in 0..circles {
            let center = [capture.float(), capture.float()];
            let gradient = (name == "Gradient").then(|| Gradient {
                anchor: center,
                rotation_degrees: capture.float(),
                compression: capture.float(),
                curvature: capture.float(),
                sigmoidal: capture.word() != 0,
            });
            let ellipse = (name == "Ellipse").then(|| Ellipse {
                center,
                radii: [capture.float(), capture.float()],
                rotation_degrees: capture.float(),
                feather: capture.float(),
                proportional_feather: capture.word() != 0,
            });
            let circle = (name == "Circle").then(|| Circle {
                center,
                radius: capture.float(),
                feather: capture.float(),
            });
            let transform = FixtureTransform(t, image_size);
            let expected_full_roi = capture.roi(1.0);
            let (full_roi, weights) = if let Some(gradient) = gradient {
                gradient.rasterize(image_size, &transform)
            } else if let Some(ellipse) = ellipse {
                ellipse.rasterize(image_size, &transform)
            } else {
                circle.unwrap().rasterize(image_size, &transform)
            }
            .unwrap();
            assert_eq!(full_roi, expected_full_roi, "{name} {c}, transform {t}");
            full_mismatches += capture.compare(&weights, ("full", t, c, full_roi));
            full_samples += weights.len();
            for _ in 0..rois {
                let roi = capture.roi(0.0);
                let mut weights = vec![-1.0; roi.width * roi.height];
                if let Some(gradient) = gradient {
                    gradient.rasterize_roi(image_size, roi, &transform, &mut weights)
                } else if let Some(ellipse) = ellipse {
                    ellipse.rasterize_roi(image_size, roi, &transform, &mut weights)
                } else {
                    circle
                        .unwrap()
                        .rasterize_roi(image_size, roi, &transform, &mut weights)
                }
                .unwrap();
                roi_mismatches += capture.compare(&weights, ("roi", t, c, roi));
                roi_samples += weights.len();
            }
        }
    }
    println!(
        "{name} full area: {} cases, {full_samples} samples, {full_mismatches} differing bits",
        transforms * circles
    );
    println!(
        "{name} ROI: {} cases, {roi_samples} samples, {roi_mismatches} differing bits",
        transforms * circles * rois
    );
    assert_eq!((full_mismatches, roi_mismatches), (0, 0));
}

fn groups(capture: &mut Capture<'_>) {
    let roi = Roi {
        x: -5,
        y: 2,
        width: capture.word() as usize,
        height: capture.word() as usize,
        scale: 0.5,
    };
    let cases = capture.word();
    let count = roi.width * roi.height;
    let a = capture.samples(count);
    let b = capture.samples(count);
    let a = MaskPlane::new(roi, &a).unwrap();
    let b = MaskPlane::new(roi, &b).unwrap();
    let mut output = vec![0.0; count];
    let mut mismatches = 0;
    for i in 0..cases {
        let first = capture.word();
        let second = capture.word();
        let missing = capture.word();
        let status = capture.word();
        let children = [
            GroupChild {
                plane: a,
                state: first,
                opacity: capture.float(),
            },
            GroupChild {
                plane: b,
                state: second,
                opacity: capture.float(),
            },
        ];
        let children = if missing == 0 { &children[..] } else { &[] };
        for (index, weight) in output.iter_mut().enumerate() {
            *weight = (index % 4) as f32 * 0.125;
        }
        assert_eq!(
            combine_group_roi(roi, &mut output, children).unwrap(),
            status != 0
        );
        mismatches += capture.compare(&output, ("group", i, first, second));
    }
    println!(
        "Group ROI: {cases} cases, {} samples",
        count * cases as usize
    );
    assert_eq!(mismatches, 0);
}

fn full_groups(capture: &mut Capture<'_>) {
    let extent = [capture.word() as usize, capture.word() as usize];
    let cases = capture.word();
    let a = capture.roi(1.0);
    let a_values = capture.samples(a.width * a.height);
    let b = capture.roi(1.0);
    let b_values = capture.samples(b.width * b.height);
    let planes = [
        MaskPlane::new(a, &a_values).unwrap(),
        MaskPlane::new(b, &b_values).unwrap(),
    ];
    let mut samples = 0;
    let mut mismatches = 0;
    for case in 0..cases {
        let ids = [capture.word() as usize - 1, capture.word() as usize - 1];
        let states = [capture.word(), capture.word()];
        let opacity = [capture.float(), capture.float()];
        let children: [_; 2] = std::array::from_fn(|i| GroupChild {
            plane: planes[ids[i]],
            state: states[i],
            opacity: opacity[i],
        });
        let expected = capture.roi(1.0);
        let (roi, output) = combine_group_full(extent, &children).unwrap().unwrap();
        assert_eq!(roi, expected, "full-area group {case}");
        samples += output.len();
        mismatches += capture.compare(&output, ("group-full", case));
    }
    println!("Group full area: {cases} cases, {samples} samples");
    assert_eq!(mismatches, 0);
}

fn bench_circle() {
    let roi = Roi {
        x: 0,
        y: 0,
        width: 2048,
        height: 1536,
        scale: 1.0,
    };
    let circle = Circle {
        center: [0.4375, 0.625],
        radius: 0.39,
        feather: 0.08,
    };
    let mut output = vec![0.0; roi.width * roi.height];
    let mut times = [0.0; 21];
    for i in -5..times.len() as i32 {
        let start = std::time::Instant::now();
        circle
            .rasterize_roi(
                [2048, 1536],
                roi,
                &lx_blend::drawn::Identity,
                std::hint::black_box(&mut output),
            )
            .unwrap();
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        if i >= 0 {
            times[i as usize] = elapsed;
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "Rust circle ROI {} worker(s): {:.3} ms",
        lx_par::threads(),
        times[times.len() / 2]
    );
}

fn main() -> std::io::Result<()> {
    let path = env::args_os().nth(1).expect("capture path or benchmark");
    if path == "bench-circle" {
        bench_circle();
        return Ok(());
    }
    let bytes = fs::read(path)?;
    let mut capture = Capture(bytes[4..].chunks_exact(4));
    println!("lx-par workers: {}", lx_par::threads());
    match &bytes[..4] {
        kind @ (b"LXD1" | b"LXE1" | b"LXT1") => shapes(&mut capture, kind),
        b"LXG1" => groups(&mut capture),
        b"LXF1" => full_groups(&mut capture),
        _ => panic!("unknown drawn fixture"),
    }
    assert!(capture.0.remainder().is_empty());
    assert_eq!(capture.0.next(), None);
    Ok(())
}
