fn main() {
    // These apply to this package's own bins, tests and examples. Dependents
    // do not inherit rustc-link-arg, and link.exe ignores /DELAYLOAD in a
    // .drectve section (LNK4229). lx-app/build.rs repeats the same two args.
    println!("cargo:rustc-link-arg=/DELAYLOAD:libgomp-1.dll");
    println!("cargo:rustc-link-arg=delayimp.lib");
}
