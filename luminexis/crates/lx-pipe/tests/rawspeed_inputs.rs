//! Full-size RAW input parity against the shipped darktable RAW loader.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[path = "../../../test-support/mod.rs"]
mod test_support;

use lx_pipe::raw_input::{self, RawInput, RawPixels};
use sha2::{Digest, Sha256};

fn corpus(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    const RAW: &[&str] = &[
        "3fr", "arw", "cr2", "cr3", "crw", "dcr", "dcs", "dng", "erf", "iiq", "kdc", "mef", "mos",
        "mrw", "nef", "nrw", "orf", "pef", "raf", "raw", "rw2", "srw", "sti", "x3f",
    ];
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            corpus(&path, files)?;
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| RAW.contains(&ext.to_ascii_lowercase().as_str()))
        {
            files.push(path);
        }
    }
    Ok(())
}

fn hash(path: &Path) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 1024 * 1024];
    loop {
        let read = file.read(&mut chunk)?;
        if read == 0 {
            return Ok(hash.finalize().into());
        }
        hash.update(&chunk[..read]);
    }
}

fn corpus_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for dir in ["bench/work/corpus", "bench/work/fullcorpus/rawspeed"] {
        let start = files.len();
        corpus(&root.join(dir), &mut files).unwrap();
        assert!(files.len() > start, "empty corpus directory {dir}");
    }
    files.sort();
    files
}

// Run even when the shipped DLL probe is unavailable. A reject is allowed,
// but any panic (including from a decoder worker) fails the debug gate.
#[cfg(debug_assertions)]
#[test]
fn debug_decode_is_overflow_clean_across_corpus() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let files = corpus_files(root);
    let mut failures = Vec::new();
    for file in &files {
        let before = hash(file).unwrap();
        let result = std::panic::catch_unwind(|| raw_input::decode(file));
        assert_eq!(
            hash(file).unwrap(),
            before,
            "changed corpus file {}",
            file.display()
        );
        if result.is_err() {
            failures.push(file.display().to_string());
        }
    }
    eprintln!("checked {} RAW inputs with debug assertions", files.len());
    assert!(
        failures.is_empty(),
        "decoder panicked on:\n{}",
        failures.join("\n")
    );
}

fn csv(values: impl IntoIterator<Item = impl std::fmt::Display>) -> String {
    values
        .into_iter()
        .map(|value| format!("{value},"))
        .collect()
}

fn compare(fields: &BTreeMap<&str, &str>, expected: &[u8], raw: &RawInput) -> Result<(), String> {
    compare_fields(fields, expected, raw, true)
}

fn compare_except_levels(
    fields: &BTreeMap<&str, &str>,
    expected: &[u8],
    raw: &RawInput,
) -> Result<(), String> {
    compare_fields(fields, expected, raw, false)
}

fn compare_fields(
    fields: &BTreeMap<&str, &str>,
    expected: &[u8],
    raw: &RawInput,
    check_levels: bool,
) -> Result<(), String> {
    let [left, top, right, bottom] = raw.crop;
    let (channels, bpp) = match &raw.pixels {
        RawPixels::MosaicU16(_) => (1, 2),
        RawPixels::MosaicF32(_) => (1, 4),
        RawPixels::LinearRgba(_) => (4, 16),
        RawPixels::FoveonRgbU16(_) => (3, 6),
        RawPixels::Unavailable(error) => return Err(error.to_string()),
    };
    let mut checks = vec![
        (
            "uncropped_dimensions",
            format!("{},{}", raw.width, raw.height),
        ),
        (
            "dimensions",
            format!("{},{}", raw.width - left - right, raw.height - top - bottom),
        ),
        ("crop_offset", format!("{left},{top}")),
        ("channels", channels.to_string()),
        ("bpp", bpp.to_string()),
        ("filters", raw.filters.to_string()),
        ("xtrans", csv(raw.xtrans.iter().flatten().flatten())),
        (
            "white_balance_bits",
            csv(raw.white_balance.map(f32::to_bits)),
        ),
    ];
    if check_levels {
        checks.extend([
            ("raw_black_level", raw.black.to_string()),
            ("black_separate", csv(raw.black_separate)),
            ("white_point", raw.white.to_string()),
        ]);
    }
    for (name, native) in checks {
        let oracle = fields
            .get(name)
            .ok_or_else(|| format!("missing oracle field {name}"))?;
        if native != *oracle {
            return Err(format!("{name}: native {native}, oracle {oracle}"));
        }
    }
    compare_pixels(expected, raw)
}

fn compare_pixels(expected: &[u8], raw: &RawInput) -> Result<(), String> {
    let pixels: &[u8] = match &raw.pixels {
        RawPixels::MosaicU16(pixels) => bytemuck::cast_slice(pixels),
        RawPixels::MosaicF32(pixels) => bytemuck::cast_slice(pixels),
        RawPixels::LinearRgba(pixels) => bytemuck::cast_slice(pixels),
        RawPixels::FoveonRgbU16(pixels) => bytemuck::cast_slice(pixels),
        RawPixels::Unavailable(error) => return Err(error.to_string()),
    };
    if pixels != expected {
        let index = pixels.iter().zip(expected).position(|(a, b)| a != b);
        return Err(format!(
            "pixel bytes differ (first differing byte {index:?}, lengths {}/{})",
            pixels.len(),
            expected.len()
        ));
    }
    Ok(())
}

/// The oracle writes one framed header and pixel payload per input. Read one
/// payload at a time to keep memory bounded and avoid sharing or disk contention.
fn read_record(input: &mut impl BufRead) -> Result<(String, Vec<u8>), String> {
    let mut header = String::new();
    input.read_line(&mut header).map_err(|e| e.to_string())?;
    if header != "LXRAWSPEED-DLL 1\n" {
        return Err(format!("invalid oracle record header: {header:?}"));
    }
    loop {
        let start = header.len();
        if input.read_line(&mut header).map_err(|e| e.to_string())? == 0 {
            return Err("truncated oracle header".into());
        }
        if &header[start..] == "\n" {
            break;
        }
    }
    let bytes = header
        .lines()
        .find_map(|line| line.strip_prefix("payload_bytes="))
        .ok_or("oracle did not report its payload length")?
        .parse::<usize>()
        .map_err(|e| e.to_string())?;
    let mut pixels = vec![0; bytes];
    input
        .read_exact(&mut pixels)
        .map_err(|e| format!("read oracle pixels: {e}"))?;
    Ok((header, pixels))
}

const LOSSY_FUJI: &[&str] = &[
    "Fujifilm_-_X-S10_-_14bit_14bit_compressed_(3_2).RAF",
    "Fujifilm_-_X-T30_III_-_14bit_compressed_(3_2).RAF",
];

const IIQ_SV2: &[&str] = &[
    "Leaf_-_Credo_40_-_IIQ_Sv2_(4_3).IIQ",
    "Phase_One_-_IQ180_-_IIQ_Sv2_(4_3).IIQ",
];

/// The shipped loader refuses format 6. The mosaic must be what the LibRaw port
/// unpacks and corrects, in RawSpeed's layout for the camera.
fn compare_iiq_sv2(file: &Path, raw: &RawInput) -> Result<(), String> {
    let bytes = fs::read(file).map_err(|e| e.to_string())?;
    let iiq = lx_libraw::decoders::phase_one::Iiq::open(&bytes).map_err(|e| e.to_string())?;
    let mut expected = iiq.unpack_with_workers(1).map_err(|e| e.to_string())?;
    iiq.correct_sensor(&mut expected, 1)
        .map_err(|e| e.to_string())?;
    if (raw.width as usize, raw.height as usize) != (iiq.width, iiq.height) {
        return Err("IIQ Sv2 dimensions differ from LibRaw".into());
    }
    if (raw.black, raw.black_separate, raw.white) != (0, [0; 4], 65532 - iiq.black()) {
        return Err(format!(
            "IIQ Sv2 levels {} {:?} {}",
            raw.black, raw.black_separate, raw.white
        ));
    }
    // RGGB from the uncropped origin.
    if raw.filters != 0x9494_9494 {
        return Err(format!("IIQ Sv2 filters {:#x}", raw.filters));
    }
    compare_pixels(bytemuck::cast_slice(&expected), raw)
}

#[test]
fn iiq_sv2_files_open_with_their_sensor_correction() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    for (name, size, crop) in [
        (IIQ_SV2[0], [7372, 5536], [42, 8, 20, 48]),
        (IIQ_SV2[1], [5216, 3932], [42, 16, 20, 50]),
    ] {
        let file = root
            .join("bench/work/fullcorpus/rawspeed/samsung-phaseone")
            .join(name);
        let before = hash(&file).unwrap();
        let source = raw_input::open(&file, 32).unwrap();
        let input = &source.input;
        assert_eq!([input.width, input.height], size, "{name}");
        assert_eq!(input.crop, crop, "{name}");
        assert!(input.white_balance[..3].iter().all(|gain| *gain >= 1.0));
        assert!(source.metadata.standard_camera_matrix.is_some());
        compare_iiq_sv2(&file, input).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(hash(&file).unwrap(), before, "changed {name}");
    }
}

#[test]
fn native_raw_input_matches_shipped_loader() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let runtime = root.join("luminexis/runtime/darktable");
    let probe = root.join("ports/lx-rawspeed/target/p532/dll_dump_stream.exe");
    assert!(
        probe.is_file(),
        "Build the oracle with ports/lx-rawspeed/oracle/build-dll.ps1 -Stream"
    );
    let temp = test_support::scratch("rawspeed-inputs-");
    let scratch = temp.path();
    for name in ["config", "cache", "tmp"] {
        fs::create_dir_all(scratch.join(name)).unwrap();
    }
    let paths = std::env::join_paths(std::iter::once(runtime.join("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();

    let files = corpus_files(root);
    let mut failures = Vec::new();
    let (mut decoded, mut rejected, mut lossy, mut sv2) = (0, 0, 0, 0);
    let (mut native_time, mut oracle_time) = (Duration::ZERO, Duration::ZERO);
    for batch in files.chunks(4) {
        let hashes: Vec<_> = batch.iter().map(|file| hash(file).unwrap()).collect();
        let mut command = Command::new(&probe);
        command
            .creation_flags(0x0800_0000)
            .env("PATH", &paths)
            .arg(runtime.join("share/darktable"))
            .arg(runtime.join("lib/darktable"))
            .arg(scratch.join("config"))
            .arg(scratch.join("cache"))
            .arg(scratch.join("tmp"));
        for file in batch {
            command.arg(file).arg("-");
        }
        let mut child = command
            .stdout(Stdio::piped())
            .spawn()
            .expect("start the shipped RAW loader oracle");
        let mut stream = BufReader::new(child.stdout.take().expect("oracle stdout"));
        for (file, before) in batch.iter().zip(hashes) {
            let result = (|| {
                let (header, pixels) = read_record(&mut stream)?;
                let fields: BTreeMap<_, _> = header
                    .lines()
                    .filter_map(|line| line.split_once('='))
                    .collect();
                let start = Instant::now();
                let raw = std::panic::catch_unwind(|| raw_input::decode(file))
                    .map_err(|_| "native decoder panicked")?;
                let elapsed = start.elapsed();
                match (fields.get("result"), raw) {
                    (Some(&"0"), Ok(raw)) => {
                        compare(&fields, &pixels, &raw)?;
                        native_time += elapsed;
                        oracle_time += Duration::from_micros(fields["decode_us"].parse().unwrap());
                        decoded += 1;
                    }
                    (Some(&"0"), Err(error)) => {
                        return Err(format!("native decode failed: {error}"));
                    }
                    // Lossy Fuji files the shipped loader refuses: the mosaic
                    // must be exactly what the LibRaw port unpacks.
                    (Some(_), Ok(raw))
                        if LOSSY_FUJI.iter().any(|name| file.ends_with(name)) =>
                    {
                        let bytes = fs::read(file).map_err(|e| e.to_string())?;
                        let raf = lx_libraw::decoders::fuji::Raf::open(&bytes)
                            .map_err(|e| e.to_string())?;
                        let expected = raf.unpack_with_workers(1).map_err(|e| e.to_string())?;
                        if (raw.width as usize, raw.height as usize, raw.filters)
                            != (raf.width, raf.height, 9)
                        {
                            return Err("lossy Fuji layout differs from LibRaw".into());
                        }
                        compare_pixels(bytemuck::cast_slice(&expected), &raw)?;
                        lossy += 1;
                    }
                    (Some(_), Ok(raw)) if IIQ_SV2.iter().any(|name| file.ends_with(name)) => {
                        compare_iiq_sv2(file, &raw)?;
                        sv2 += 1;
                    }
                    (Some(result), Ok(_)) => {
                        return Err(format!("native decoded, oracle rejected ({result})"));
                    }
                    (Some(_), Err(_)) => rejected += 1,
                    (None, _) => return Err("missing oracle result".into()),
                }
                Ok(())
            })();
            assert_eq!(
                hash(file).unwrap(),
                before,
                "changed corpus file {}",
                file.display()
            );
            if let Err(error) = result {
                failures.push(format!("{}: {error}", file.display()));
            }
        }
        let trailing = io::copy(&mut stream, &mut io::sink()).expect("drain oracle stdout");
        let status = child.wait().expect("wait for RAW loader oracle");
        if !status.success() || trailing != 0 {
            failures.push(format!(
                "{batch:?}: oracle status {status}, {trailing} trailing bytes"
            ));
        }
    }
    eprintln!(
        "{decoded} exact, {lossy} lossy Fuji exact to LibRaw, {sv2} IIQ Sv2 exact to LibRaw, {rejected} both rejected, {} differences across {} inputs; matched subsets decode totals native {native_time:?}, oracle {oracle_time:?}",
        failures.len(),
        files.len()
    );
    assert!(
        decoded > 0 && failures.is_empty(),
        "{}",
        failures.join("\n")
    );
}

#[test]
fn libraw_raw_input_matches_shipped_loader() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let runtime = std::env::var_os("P491_DARKTABLE_RUNTIME")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("luminexis/runtime/darktable"));
    let probe = root.join("ports/lx-rawspeed/target/p532/libraw_dll_dump_stream.exe");
    assert!(
        probe.is_file(),
        "Build the oracle with ports/lx-rawspeed/oracle/build-dll.ps1 -Stream -LibRaw"
    );
    let temp = test_support::scratch("libraw-inputs-");
    let scratch = temp.path();
    for name in ["config", "cache", "tmp"] {
        fs::create_dir_all(scratch.join(name)).unwrap();
    }
    let paths = std::env::join_paths(std::iter::once(runtime.join("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();

    let mut failures = Vec::new();
    for (family, count) in [("cr3", 12), ("x3f", 2)] {
        let corpus = Path::new("C:/Dev/LUMINEXIS_data/corpus/libraw").join(family);
        let manifest = fs::read(corpus.join("manifest.json")).unwrap();
        let manifest: Vec<serde_json::Value> =
            serde_json::from_slice(manifest.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&manifest))
                .unwrap();
        assert_eq!(manifest.len(), count, "unexpected {family} corpus size");
        for workers in [1, 8] {
            for entry in &manifest {
                let file = corpus.join(entry["file"].as_str().unwrap());
                let before = hash(&file).unwrap();
                assert_eq!(
                    format!(
                        "{:x}",
                        sha2::digest::generic_array::GenericArray::from(before)
                    ),
                    entry["sha256"].as_str().unwrap()
                );
                let result = (|| {
                    let oracle = Command::new(&probe)
                        .creation_flags(0x0800_0000)
                        .env("PATH", &paths)
                        .env("OMP_NUM_THREADS", workers.to_string())
                        .env("OMP_DYNAMIC", "FALSE")
                        .arg(runtime.join("share/darktable"))
                        .arg(runtime.join("lib/darktable"))
                        .arg(scratch.join("config"))
                        .arg(scratch.join("cache"))
                        .arg(scratch.join("tmp"))
                        .arg(&file)
                        .arg("-")
                        .output()
                        .map_err(|error| error.to_string())?;
                    if !oracle.status.success() {
                        return Err(format!(
                            "oracle {}: {}",
                            oracle.status,
                            String::from_utf8_lossy(&oracle.stderr)
                        ));
                    }
                    let mut stream = oracle.stdout.as_slice();
                    let (header, pixels) = read_record(&mut stream)?;
                    if !stream.is_empty() {
                        return Err(format!("{} trailing oracle bytes", stream.len()));
                    }
                    let fields: BTreeMap<_, _> = header
                        .lines()
                        .filter_map(|line| line.split_once('='))
                        .collect();
                    let raw = std::panic::catch_unwind(|| raw_input::decode_libraw(&file, workers))
                        .map_err(|_| "native decoder panicked")?;
                    if family == "x3f" {
                        // DT_IMAGEIO_UNSUPPORTED_FORMAT in the shipped build.
                        return match (fields.get("result"), raw) {
                            (Some(&"3"), Err(error))
                                if error.kind == lx_rawspeed::ErrorKind::RawDecoder =>
                            {
                                Ok(())
                            }
                            (status, _) => Err(format!(
                                "expected X3F rejection as unsupported, oracle result {status:?}"
                            )),
                        };
                    }
                    if fields.get("result") != Some(&"0") {
                        return Err(format!("oracle rejected CR3 ({:?})", fields.get("result")));
                    }
                    let raw = raw.map_err(|error| error.to_string())?;
                    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if name.contains("EOS_R6_Mark_III") {
                        // Shipped darktable 5.6.2 LibRaw reads ColorData SubVer 66
                        // with the older 3778 offsets, so black/white are wrong.
                        // Mosaic, crop and white balance still have to match.
                        compare_except_levels(&fields, &pixels, &raw)?;
                        if raw.black != 512 || raw.white != 13995 {
                            return Err(format!(
                                "R6 Mark III levels native black {} white {}",
                                raw.black, raw.white
                            ));
                        }
                        Ok(())
                    } else {
                        compare(&fields, &pixels, &raw)
                    }
                })();
                assert_eq!(
                    hash(&file).unwrap(),
                    before,
                    "changed corpus file {}",
                    file.display()
                );
                if let Err(error) = result {
                    failures.push(format!("{} at {workers} workers: {error}", file.display()));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    eprintln!("12 CR3 inputs (R6 Mark III mosaic exact; levels from ColorData SubVer 66) and 2 expected X3F rejections at each of 1 and 8 workers");
}
