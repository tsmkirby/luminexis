use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let gcc = PathBuf::from(r"C:\msys64\ucrt64\bin\gcc.exe");
    let src = manifest.join("src/gcc/commit_like.c");
    let obj = out.join("commit_like.o");
    let iop = PathBuf::from(r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\src\src\iop");
    let path = format!(
        r"C:\msys64\ucrt64\bin;C:\msys64\usr\bin;{}",
        std::env::var("PATH").unwrap_or_default()
    );
    let output = Command::new(&gcc)
        .env("PATH", &path)
        .args([
            "-O3",
            "-ffast-math",
            "-fno-finite-math-only",
            "-fexpensive-optimizations",
            "-fopenmp",
            "-mtune=generic",
            "-std=c99",
            "-c",
            "-o",
        ])
        .arg(&obj)
        .arg("-I")
        .arg(manifest.join("src/gcc"))
        .arg("-I")
        .arg(&iop)
        .arg(&src)
        .output()
        .expect("invoke gcc for the colorequal LUT lowering");
    if !output.status.success() {
        panic!(
            "gcc failed to compile {}:\n{}",
            src.display(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    println!("cargo:rustc-link-arg={}", obj.display());
    println!("cargo:rustc-link-arg={}", manifest.join("src/gcc/gomp.lib").display());
    // Loaded on the first LUT build, after `SetDllDirectoryW` points at native-dll.
    println!("cargo:rustc-link-arg=/DELAYLOAD:libgomp-1.dll");
    println!("cargo:rustc-link-arg=delayimp.lib");
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed={}", manifest.join("src/gcc/common/darktable.h").display());
    println!("cargo:rerun-if-changed={}", manifest.join("src/gcc/common/imagebuf.h").display());
    println!("cargo:rerun-if-changed={}", manifest.join("src/gcc/gomp.def").display());

    // The solver is an OpenMP region. Delay-load resolves libgomp from this
    // directory, which `commit_params` adds to the DLL search path.
    let msys = PathBuf::from(r"C:\msys64\ucrt64\bin");
    let native = manifest.join("target/native-dll");
    std::fs::create_dir_all(&native).expect("create native-dll");
    for dll in ["libgomp-1.dll", "libwinpthread-1.dll"] {
        std::fs::copy(msys.join(dll), native.join(dll))
            .unwrap_or_else(|e| panic!("copy {dll}: {e}"));
    }
}
