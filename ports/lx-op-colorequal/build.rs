use std::path::PathBuf;
use std::process::Command;

fn msvc_lib() -> PathBuf {
    let known = PathBuf::from(r"C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Tools\MSVC\14.44.35207\bin\HostX64\x64\lib.exe");
    if known.exists() {
        return known;
    }
    PathBuf::from("lib.exe")
}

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
    let delay_src = manifest.join("src/gcc/delay_gomp.c");
    let delay_obj = out.join("delay_gomp.obj");
    let cl = msvc_lib().with_file_name("cl.exe");
    let delay = Command::new(&cl)
        .arg("/nologo")
        .arg("/c")
        .arg(format!("/Fo:{}", delay_obj.display()))
        .arg(&delay_src)
        .output()
        .expect("invoke cl for the gomp delay-load stub");
    if !delay.status.success() {
        panic!(
            "gcc failed to compile {}:\n{}",
            delay_src.display(),
            String::from_utf8_lossy(&delay.stderr)
        );
    }
    let lib = out.join("colorequal_luts.lib");
    let lib_exe = msvc_lib();
    let packed = Command::new(&lib_exe)
        .arg("/NOLOGO")
        .arg(format!("/OUT:{}", lib.display()))
        .arg(&obj)
        .arg(&delay_obj)
        .output()
        .expect("lib.exe packs the colorequal LUT object");
    if !packed.status.success() {
        panic!(
            "lib.exe failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&packed.stdout),
            String::from_utf8_lossy(&packed.stderr)
        );
    }
    // rustc-link-lib / rustc-link-search propagate to dependents. The .obj's
    // delay-load directive goes with them. The port's own binaries also get
    // the explicit delay-load below, which is the same directive.
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=colorequal_luts");
    println!("cargo:rustc-link-search=native={}", manifest.join("src/gcc").display());
    println!("cargo:rustc-link-lib=gomp");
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
