//! Full-size RAW input parity against the shipped darktable RAW loader.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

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
    let [left, top, right, bottom] = raw.crop;
    let (channels, bpp, pixels): (u8, u8, &[u8]) = match &raw.pixels {
        RawPixels::MosaicU16(pixels) => (1, 2, bytemuck::cast_slice(pixels)),
        RawPixels::MosaicF32(pixels) => (1, 4, bytemuck::cast_slice(pixels)),
        RawPixels::LinearRgba(pixels) => (4, 16, bytemuck::cast_slice(pixels)),
    };
    for (name, native) in [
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
        ("raw_black_level", raw.black.to_string()),
        ("black_separate", csv(raw.black_separate)),
        ("white_point", raw.white.to_string()),
        (
            "white_balance_bits",
            csv(raw.white_balance.map(f32::to_bits)),
        ),
    ] {
        let oracle = fields
            .get(name)
            .ok_or_else(|| format!("missing oracle field {name}"))?;
        if native != *oracle {
            return Err(format!("{name}: native {native}, oracle {oracle}"));
        }
    }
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

#[test]
fn native_raw_input_matches_shipped_loader() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let runtime = root.join("luminexis/runtime/darktable");
    let probe = root.join("ports/lx-rawspeed/target/p485/dll_dump.exe");
    assert!(
        probe.is_file(),
        "Build the oracle with ports/lx-rawspeed/oracle/build-dll.ps1"
    );
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rawspeed-inputs-{}", std::process::id()));
    for name in ["config", "cache", "tmp"] {
        fs::create_dir_all(scratch.join(name)).unwrap();
    }
    let paths = std::env::join_paths(std::iter::once(runtime.join("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();

    let files = corpus_files(root);
    let mut failures = Vec::new();
    let (mut decoded, mut rejected) = (0, 0);
    let (mut native_time, mut oracle_time) = (Duration::ZERO, Duration::ZERO);
    for batch in files.chunks(4) {
        let hashes: Vec<_> = batch.iter().map(|file| hash(file).unwrap()).collect();
        let dumps: Vec<_> = (0..batch.len())
            .map(|i| scratch.join(format!("{i}.lxd")))
            .collect();
        let mut command = Command::new(&probe);
        command
            .creation_flags(0x0800_0000)
            .env("PATH", &paths)
            .arg(runtime.join("share/darktable"))
            .arg(runtime.join("lib/darktable"))
            .arg(scratch.join("config"))
            .arg(scratch.join("cache"))
            .arg(scratch.join("tmp"));
        for (file, dump) in batch.iter().zip(&dumps) {
            command.arg(file).arg(dump);
        }
        let output = command
            .output()
            .expect("start the shipped RAW loader oracle");
        for ((file, dump), before) in batch.iter().zip(dumps).zip(hashes) {
            let result = (|| {
                if !output.status.success() {
                    return Err(format!(
                        "oracle process {}: {}",
                        output.status,
                        String::from_utf8_lossy(&output.stderr)
                    ));
                }
                let dump = fs::read(&dump).map_err(|error| error.to_string())?;
                let split = dump
                    .windows(2)
                    .position(|bytes| bytes == b"\n\n")
                    .ok_or("invalid oracle dump")?;
                let header =
                    std::str::from_utf8(&dump[..split]).map_err(|error| error.to_string())?;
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
                        compare(&fields, &dump[split + 2..], &raw)?;
                        native_time += elapsed;
                        oracle_time += Duration::from_micros(fields["decode_us"].parse().unwrap());
                        decoded += 1;
                    }
                    (Some(&"0"), Err(error)) => {
                        return Err(format!("native decode failed: {error}"));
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
            if dump.exists() {
                fs::remove_file(dump).unwrap();
            }
        }
    }
    eprintln!(
        "{decoded} exact, {rejected} both rejected, {} differences across {} inputs; matched subsets decode totals native {native_time:?}, oracle {oracle_time:?}",
        failures.len(),
        files.len()
    );
    assert!(
        decoded > 0 && failures.is_empty(),
        "{}",
        failures.join("\n")
    );
}
