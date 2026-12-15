fn main() {
    // These apply to this package's own bins, tests and examples. Dependents
    // do not inherit rustc-link-arg, and link.exe ignores /DELAYLOAD in a
    // .drectve section (LNK4229). lx-app/build.rs repeats the same two args.
    println!("cargo:rustc-link-arg=/DELAYLOAD:libgomp-1.dll");
    println!("cargo:rustc-link-arg=delayimp.lib");
    // Both ports call libgomp-1.dll, but colorequal's gomp.lib can shadow
    // toneequal's copy and leave GOMP_atomic_* unresolved. Give the latter
    // its own link name so downstream binaries inherit the same import library.
    let gomp = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../../../ports/lx-op-toneequal/src/gcc/gomp.lib");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::copy(&gomp, out.join("lx_toneequal_gomp.lib")).expect("copy toneequal OpenMP import library");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=dylib=lx_toneequal_gomp");
    println!("cargo:rerun-if-changed={}", gomp.display());
}
