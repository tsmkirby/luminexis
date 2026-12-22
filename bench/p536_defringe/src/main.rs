//! Apply the chosen LUMINEXIS defringe implementation to a rendered sRGB frame.
use lx_gc_defringe::{DefringeOptions, defringe};
use lx_lensfun::Database;
use lx_op_lens::{Interpolator, LensCorrection, LensParams, Pipe, Roi, VignetteDisplay};
use std::io::{self, Read, Write};

const TO_REC2020: [[f32; 3]; 3] = [
    [0.627404, 0.329283, 0.043313],
    [0.069097, 0.919540, 0.011362],
    [0.016391, 0.088013, 0.895595],
];
const TO_SRGB: [[f32; 3]; 3] = [
    [1.660491, -0.587641, -0.072850],
    [-0.124550, 1.132900, -0.008349],
    [-0.018151, -0.100579, 1.118730],
];

fn transform(matrix: [[f32; 3]; 3], [r, g, b]: [f32; 3]) -> [f32; 3] {
    matrix.map(|[a, d, c]| a * r + d * g + c * b)
}

fn linear(code: u8) -> f32 {
    let code = f32::from(code) / 255.0;
    if code <= 0.04045 {
        code / 12.92
    } else {
        ((code + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb(value: f32) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let code = if value <= 0.0031308 {
        12.92 * value
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    (code * 255.0).round() as u8
}

fn x100t_tca(data: &mut [f32], width: usize, height: usize, xml: &str) {
    let mut database = Database::default();
    database.load_file(xml).expect("read shipped Lensfun XML");
    let mut params = LensParams {
        modify_flags: 1,
        focal: 23.0,
        aperture: 5.6,
        distance: 1000.0,
        has_been_set: 1,
        ..LensParams::default()
    };
    params.set_camera("X100T");
    params.set_lens("X100 & compatibles (Standard)");
    let dimensions = [width as i32, height as i32];
    let pipe = Pipe {
        dimensions,
        interpolation: Interpolator::Bicubic,
        monochrome: false,
        mask_display: 0,
    };
    let roi = Roi::new(0, 0, dimensions[0], dimensions[1], 1.0);
    let mut lens = LensCorrection::default();
    lens.commit(
        &database,
        &params,
        &mut LensParams::default(),
        None,
        dimensions,
        false,
    );
    let flags = lens.available_corrections(dimensions, false).bits();
    assert_eq!(flags, 1, "TCA-only profile must be active");
    let mut output = vec![0.0; data.len()];
    let start = std::time::Instant::now();
    lens.process(
        pipe,
        VignetteDisplay::default(),
        3,
        data,
        roi,
        &mut output,
        roi,
    )
    .expect("apply native TCA");
    eprintln!(
        "operator_seconds={:.4} corrections={flags}",
        start.elapsed().as_secs_f64()
    );
    data.copy_from_slice(&output);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut ppm = Vec::new();
    io::stdin().read_to_end(&mut ppm)?;
    let mut fields = ppm.splitn(4, |byte| *byte == b'\n');
    assert_eq!(fields.next(), Some(b"P6".as_slice()));
    let size = fields.next().ok_or("missing PPM dimensions")?;
    let (width, height) = std::str::from_utf8(size)?
        .split_once(' ')
        .ok_or("invalid PPM dimensions")?;
    let (width, height): (usize, usize) = (width.parse()?, height.parse()?);
    assert_eq!(fields.next(), Some(b"255".as_slice()));
    let pixels = fields.next().ok_or("missing pixel data")?;
    assert_eq!(pixels.len(), width * height * 3);

    let mut rec2020 = Vec::with_capacity(pixels.len());
    for rgb in pixels.chunks_exact(3) {
        rec2020.extend(transform(
            TO_REC2020,
            [linear(rgb[0]), linear(rgb[1]), linear(rgb[2])],
        ));
    }
    if let Some(xml) = std::env::args().nth(1) {
        x100t_tca(&mut rec2020, width, height, &xml);
    } else {
        let start = std::time::Instant::now();
        let stats = defringe(&mut rec2020, width, height, &DefringeOptions::default());
        eprintln!(
            "operator_seconds={:.4} fraction={:.6}",
            start.elapsed().as_secs_f64(),
            stats.fraction
        );
    }
    let mut output = io::BufWriter::new(io::stdout().lock());
    write!(output, "P6\n{width} {height}\n255\n")?;
    let mut rgb = Vec::with_capacity(pixels.len());
    for value in rec2020.chunks_exact(3) {
        rgb.extend(transform(TO_SRGB, [value[0], value[1], value[2]]).map(srgb));
    }
    output.write_all(&rgb)?;
    Ok(())
}
