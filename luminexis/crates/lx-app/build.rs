fn main() {
    // The colorequal LUT is compiled C and calls libgomp. cargo does not pass
    // lx-pipe's rustc-link-arg through to this package, so without these two
    // lines the exe has a hard import and fails 0xc0000135 unless the DLL is
    // already on PATH. Delay-load keeps process start independent of libgomp;
    // the DLL is loaded only if the LUT actually runs.
    println!("cargo:rustc-link-arg=/DELAYLOAD:libgomp-1.dll");
    println!("cargo:rustc-link-arg=delayimp.lib");

    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/app.slint", config).unwrap();
}
