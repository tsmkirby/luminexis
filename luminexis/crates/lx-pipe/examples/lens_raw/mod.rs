//! Read the full-resolution linear fixtures produced by the lens CPU runner.
use lx_lensfun::Database;
use lx_op_lens::{
    DEFAULT_WARP_INTERPOLATOR, LensCorrection, LensParams, Method, PARAM_BYTES, Pipe, Roi,
    embedded::{ExifPass, extract_embedded},
};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

pub const CASES: [&str; 4] = ["nikon-z62", "fuji-xt5", "sony-a7r5", "nikon-vignette"];

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

pub fn raw_path(case: &str) -> PathBuf {
    let filename = match case {
        "nikon-z62" | "nikon-vignette" => "nikon/Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
        "fuji-xt5" => "fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF",
        "sony-a7r5" => "sony/Sony_-_ILCE-7RM5_-_14bit_14bit_compressed_(3_2).ARW",
        _ => panic!("unknown lens benchmark {case}"),
    };
    std::env::var_os("LX_LENS_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:/Dev/LUMINEXIS_data/corpus"))
        .join(filename)
}

pub fn load(case: &str) -> (Vec<f32>, LensCorrection, Pipe, Roi) {
    let root = root();
    let bench = root.join("ports/lx-op-lens/target/bench");
    let mut db = Database::default();
    assert!(db.load_directory(root.join("bench/work/lensfun-db/version_1")));
    let params = fs::read(bench.join(format!("{case}-params.bin")))
        .expect("run the CPU lens benchmark to prepare parameters");
    let params = LensParams::from_bytes(&params[..PARAM_BYTES]).unwrap();
    let metadata = if params.selected_method() == Method::EmbeddedMetadata {
        Some(
            extract_embedded(raw_path(case), ExifPass::Additional)
                .unwrap()
                .expect("embedded correction"),
        )
    } else {
        None
    };
    let mut input = BufReader::new(
        File::open(bench.join(format!("{case}.ppm")))
            .expect("run the CPU lens benchmark to prepare the full-resolution PPM"),
    );
    let mut lines = (&mut input).lines();
    assert_eq!(lines.next().unwrap().unwrap(), "P6");
    let dims = lines.next().unwrap().unwrap();
    let dimensions: [i32; 2] = dims
        .split_whitespace()
        .map(|word| word.parse().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert_eq!(lines.next().unwrap().unwrap(), "65535");
    let [w, h] = dimensions;
    let roi = Roi::new(0, 0, w, h, 1.0);
    let mut pixels = Vec::with_capacity(roi.samples() * 4);
    let mut row = vec![0; w as usize * 6];
    for _ in 0..h {
        input.read_exact(&mut row).unwrap();
        for pixel in row.as_chunks::<6>().0 {
            pixels.extend(
                pixel
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&sample| f32::from(u16::from_be_bytes(sample)) / 65535.0),
            );
            pixels.push(1.0);
        }
    }
    let mut lens = LensCorrection::default();
    lens.commit(
        &db,
        &params,
        &mut LensParams::default(),
        metadata.as_ref(),
        dimensions,
        false,
    );
    let pipe = Pipe {
        dimensions,
        interpolation: DEFAULT_WARP_INTERPOLATOR,
        monochrome: false,
        mask_display: 1,
    };
    (pixels, lens, pipe, roi)
}

#[allow(dead_code)]
pub fn benchmark(case: &str) {
    let (pixels, lens, pipe, roi) = load(case);
    let mut gpu = lx_pipe::gpu::GpuPipe::new().expect("headless wgpu device");
    println!(
        "{case} {}x{} · {}",
        roi.width,
        roi.height,
        gpu.adapter_line()
    );
    gpu.bench_lens(&pixels, &lens, pipe, roi, 1).unwrap();
    let results = gpu.bench_lens(&pixels, &lens, pipe, roi, 3).unwrap();
    for (device, wall) in results {
        println!(
            "lens: {:.3} ms device, {:.3} ms wall including staging",
            device.as_secs_f64() * 1000.0,
            wall.as_secs_f64() * 1000.0
        );
    }
}
