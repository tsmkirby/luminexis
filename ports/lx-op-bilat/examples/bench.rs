use lx_op_bilat::{process, Mode, Params};
use std::{fs, path::Path, time::Instant};

fn lab_f(v: f64) -> f64 {
    let delta = 6.0 / 29.0;
    if v > delta * delta * delta {
        v.cbrt()
    } else {
        v / (3.0 * delta * delta) + 4.0 / 29.0
    }
}

fn read_ppm(path: &Path) -> (usize, usize, Vec<f32>) {
    let ppm = fs::read(path).unwrap();
    let mut fields = ppm.splitn(4, |b| *b == b'\n');
    assert_eq!(fields.next().unwrap(), b"P6");
    let dims = std::str::from_utf8(fields.next().unwrap()).unwrap();
    let dims: Vec<usize> = dims
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    let (w, h) = (dims[0], dims[1]);
    assert_eq!(fields.next().unwrap(), b"65535");
    let pixels = fields.next().unwrap();
    assert_eq!(pixels.len(), w * h * 6);
    let mut input = Vec::with_capacity(w * h * 4);
    for p in pixels.chunks_exact(6) {
        let r = u16::from_be_bytes([p[0], p[1]]) as f64 / 65535.0;
        let g = u16::from_be_bytes([p[2], p[3]]) as f64 / 65535.0;
        let b = u16::from_be_bytes([p[4], p[5]]) as f64 / 65535.0;
        let x = lab_f((0.4360747 * r + 0.3850649 * g + 0.1430804 * b) / 0.96422);
        let y = lab_f(0.2225045 * r + 0.7168786 * g + 0.0606169 * b);
        let z = lab_f((0.0139322 * r + 0.0971045 * g + 0.7141733 * b) / 0.82521);
        input.extend([
            (116.0 * y - 16.0) as f32,
            (500.0 * (x - y)) as f32,
            (200.0 * (y - z)) as f32,
            1.0,
        ]);
    }
    (w, h, input)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("path to linear 16-bit PPM or Lab f32");
    let path = Path::new(&path);
    let (w, h, input) = if path.extension().is_some_and(|ext| ext == "f32") {
        let dims = fs::read_to_string(path.with_file_name("dims.txt")).unwrap();
        let mut dims = dims.split_whitespace().map(|v| v.parse::<usize>().unwrap());
        let (w, h) = (dims.next().unwrap(), dims.next().unwrap());
        let bytes = fs::read(path).unwrap();
        assert_eq!(bytes.len(), w * h * 16);
        let input = bytes
            .chunks_exact(4)
            .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
            .collect();
        (w, h, input)
    } else {
        read_ppm(path)
    };
    let bilateral_only = args.next().as_deref() == Some("--bilateral-only");
    let mut output = vec![0.0; input.len()];
    println!("{w}x{h}, workers {}", lx_par::threads());
    for p in [
        Params::default(),
        Params {
            mode: Mode::Bilateral,
            sigma_s: 50.0,
            sigma_r: 20.0,
            ..Params::default()
        },
    ] {
        if bilateral_only && p.mode != Mode::Bilateral {
            continue;
        }
        process(&input, &mut output, w, h, &p, 1.0, 1.0);
        let mut times = [0.0; 5];
        for time in &mut times {
            let start = Instant::now();
            process(&input, &mut output, w, h, &p, 1.0, 1.0);
            *time = start.elapsed().as_secs_f64() * 1000.0;
            std::hint::black_box(&output);
        }
        times.sort_by(f64::total_cmp);
        println!("{:?} p50={:.2} ms runs={times:?}", p.mode, times[2]);
    }
}
