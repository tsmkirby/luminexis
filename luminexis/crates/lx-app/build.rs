fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/app.slint", config).unwrap();

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        const ICON: &str = "assets/brand/luminexis.ico";
        println!("cargo:rerun-if-changed={ICON}");
        winresource::WindowsResource::new()
            .set_icon(ICON)
            .set("ProductName", "LUMINEXIS")
            .set("FileDescription", "LUMINEXIS photo editor")
            .set("CompanyName", "")
            .set("LegalCopyright", "GPL-3.0")
            .set_version_info(
                winresource::VersionInfo::FILEFLAGS,
                winresource::VersionInfo::VS_FF_PRERELEASE,
            )
            .compile_for("lx-app")
            .expect("compile LUMINEXIS Windows icon and version resource");
    }
}
