// The toneequal commit and filter kernels are compiled from the darktable sources under
// `src/gcc/` with the s4 Release flags and linked into this crate. `src/gcc/solve_like.c` says
// which commit-side functions live there and why; `src/gcc/kernels.c` says the same for the
// filter chain, and `src/boxfilter.rs` for the one filter primitive that is Rust.
//
// The flags are the ones `build/build.ninja` records for the `toneequal` object in the s4 build:
// GCC 16.2.0 (MSYS2 UCRT64), `-O3 -fopenmp -mtune=generic -ffast-math -fno-finite-math-only
// -fexpensive-optimizations -std=c99` on baseline SSE2 with no FMA. They are not cosmetic:
// `-ffast-math` is what turns the divisions in the filter kernels into `rcpps`/`rsqrtps` plus a
// Newton step, `-fno-finite-math-only` keeps NaNs behaving as the fixtures show, and
// `common/extra_optimizations.h` — which `toneequal.c` and the filter headers include first —
// supplies the `#pragma GCC optimize` set that decides the reciprocal scheme.
//
// One consequence is worth stating because it cost a debugging round: `#pragma GCC optimize`
// *resets* the command-line math flags for that translation unit. `box_filters.cc` carries its
// own pragma without `reciprocal-math`, so its `_store_scaled` keeps a real `divss`; the
// `toneequal.c` pragma does include it, so the guided filters use `rcpps`. That split is why
// `box_mean` is exact in Rust and the filters are not.

use std::path::{Path, PathBuf};
use std::process::Command;

fn msvc_lib() -> PathBuf {
    let known = PathBuf::from(
        r"C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Tools\MSVC\14.44.35207\bin\HostX64\x64\lib.exe",
    );
    if known.exists() {
        return known;
    }
    PathBuf::from("lib.exe")
}

/// The s4 Release flag set (`build.ninja`, the `toneequal` rule), minus what a standalone object
/// does not need.
fn gcc_flags() -> Vec<&'static str> {
    vec![
        "-O3",
        "-ffast-math",
        "-fno-finite-math-only",
        "-fexpensive-optimizations",
        "-fopenmp",
        "-mtune=generic",
        "-std=c99",
        "-DNDEBUG",
        "-D_USE_MATH_DEFINES",
    ]
}

fn cc_object(gcc: &Path, manifest: &Path, out: &Path, src: &str, obj_name: &str) -> PathBuf {
    let src_path = manifest.join("src/gcc").join(src);
    let obj = out.join(obj_name);
    let path = format!(
        r"C:\msys64\ucrt64\bin;C:\msys64\usr\bin;{}",
        std::env::var("PATH").unwrap_or_default()
    );
    let mut cmd = Command::new(gcc);
    cmd.env("PATH", &path).args(gcc_flags()).arg("-c").arg("-o").arg(&obj);
    cmd.arg("-I").arg(manifest.join("src/gcc")).arg(&src_path);
    let output = cmd.output().unwrap_or_else(|e| panic!("invoke gcc for {src}: {e}"));
    if !output.status.success() {
        panic!(
            "gcc failed to compile {}:\n{}",
            src_path.display(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    println!("cargo:rerun-if-changed={}", src_path.display());
    obj
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let gcc = PathBuf::from(r"C:\msys64\ucrt64\bin\gcc.exe");

    let headers = [
        "src/gcc/common/darktable.h",
        "src/gcc/common/math.h",
        "src/gcc/common/extra_optimizations.h",
        "src/gcc/common/imagebuf.h",
        "src/gcc/common/opencl.h",
        "src/gcc/common/box_filters.h",
        "src/gcc/common/gaussian.h",
        "src/gcc/common/fast_guided_filter.h",
        "src/gcc/common/eigf.h",
        "src/gcc/common/luminance_mask.h",
        "src/gcc/develop/imageop.h",
        "src/gcc/develop/imageop_math.h",
        "src/gcc/iop/choleski.h",
    ];
    for h in headers {
        println!("cargo:rerun-if-changed={}", manifest.join(h).display());
    }

    // `common/box_filters.cc` is deliberately absent: `dt_box_mean` lives in `src/boxfilter.rs`
    // and `src/gcc/kernels.c` forwards darktable's name to it, so the build holds one box mean.
    let objs = vec![
        cc_object(&gcc, &manifest, &out, "common/gaussian.c", "gaussian.o"),
        cc_object(&gcc, &manifest, &out, "solve_like.c", "solve_like.o"),
        cc_object(&gcc, &manifest, &out, "kernels.c", "kernels.o"),
    ];

    // `delayimp.lib` and the delay-load directive need a static library the MSVC linker accepts;
    // the GCC objects carry the `.drectve` section, which is enough.
    let lib = out.join("lx_toneequal_native.lib");
    let mut lib_cmd = Command::new(msvc_lib());
    lib_cmd.arg("/NOLOGO").arg(format!("/OUT:{}", lib.display()));
    for o in &objs {
        lib_cmd.arg(o);
    }
    let packed = lib_cmd.output().expect("lib.exe packs the toneequal objects");
    if !packed.status.success() {
        panic!(
            "lib.exe failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&packed.stdout),
            String::from_utf8_lossy(&packed.stderr)
        );
    }

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=lx_toneequal_native");
    println!("cargo:rustc-link-search=native={}", manifest.join("src/gcc").display());
    println!("cargo:rustc-link-lib=gomp");
    println!("cargo:rustc-link-arg=/DELAYLOAD:libgomp-1.dll");
    println!("cargo:rustc-link-arg=delayimp.lib");

    // The OpenMP regions delay-load libgomp from this directory, which the first kernel call adds
    // to the DLL search path. A rebuild while a test binary still holds the DLL open is harmless:
    // the copy is idempotent and the existing one is right.
    let msys = PathBuf::from(r"C:\msys64\ucrt64\bin");
    let native = manifest.join("target/native-dll");
    std::fs::create_dir_all(&native).expect("create native-dll");
    for dll in ["libgomp-1.dll", "libwinpthread-1.dll"] {
        let dst = native.join(dll);
        if dst.exists() {
            continue;
        }
        std::fs::copy(msys.join(dll), &dst).unwrap_or_else(|e| panic!("copy {dll}: {e}"));
    }
}
