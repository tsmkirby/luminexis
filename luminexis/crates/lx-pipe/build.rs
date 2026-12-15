fn main() {
    // libgomp is only used if a test calls colorequal's compiled-C LUT.
    // Delay-load keeps process start independent of that DLL.
    println!("cargo:rustc-link-arg=/DELAYLOAD:libgomp-1.dll");
    println!("cargo:rustc-link-arg=delayimp.lib");
}
