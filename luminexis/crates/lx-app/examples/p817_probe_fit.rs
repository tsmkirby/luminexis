//! Probe: which darktable-cli export box yields the app's 1169x782 Fit for the D750?
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn main() {
    let cli = PathBuf::from(r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin\darktable-cli.exe");
    let install = PathBuf::from(r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install");
    let raw = PathBuf::from(r"C:\Dev\LUMINEXIS-wbpresets\bench\work\corpus\d750.nef");
    let job = PathBuf::from(r"D:\Dev-temp\luminexis\P8-17\probe");
    let _ = std::fs::remove_dir_all(&job);
    std::fs::create_dir_all(&job).unwrap();
    let runtime = PathBuf::from(r"C:\Dev\LUMINEXIS-wbpresets\luminexis\runtime\darktable");
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(std::iter::once(runtime.join("bin")).chain(std::env::split_paths(&inherited))).unwrap();
    for (w, h) in [(1169u32, 782u32), (1169, 783), (1170, 782), (1170, 783), (1168, 782), (1169, 784)] {
        let out = job.join(format!("o-{w}x{h}.tif"));
        let status = Command::new(&cli)
            .env("PATH", &path)
            .arg(&raw)
            .arg(out.to_str().unwrap().replace('\\', "/"))
            .args(["--width", &w.to_string(), "--height", &h.to_string(), "--icc-type", "LIN_REC2020",
                "--icc-intent", "RELATIVE_COLORIMETRIC", "--hq", "false", "--apply-custom-presets", "false",
                "--core", "--datadir"])
            .arg(install.join("share/darktable"))
            .arg("--moduledir").arg(install.join("lib/darktable"))
            .arg("--configdir").arg(job.join("config"))
            .arg("--cachedir").arg(job.join("cache"))
            .arg("--tmpdir").arg(&job)
            .args(["--library", ":memory:", "--conf", "write_sidecar_files=never", "--conf",
                "plugins/imageio/format/tiff/bpp=32", "--conf", "plugins/imageio/format/tiff/compress=0",
                "--conf", "opencl=FALSE", "--disable-opencl"])
            .stdin(Stdio::null())
            .output();
        match status {
            Ok(output) if output.status.success() => {
                use tiff::decoder::{Decoder, Limits};
                let mut decoder = Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).unwrap()))
                    .unwrap().with_limits(Limits::unlimited());
                let dims = decoder.dimensions().unwrap();
                println!("box {w}x{h} -> {}x{}", dims.0, dims.1);
            }
            Ok(output) => println!("box {w}x{h} -> failed {}", output.status),
            Err(error) => println!("box {w}x{h} -> {error}"),
        }
    }
}
