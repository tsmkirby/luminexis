# Profiled denoise

This crate implements darktable 5.6.2's scene-linear profiled denoise in Rust. It includes manual and automatic non-local means, RGB and Y0U0V0 wavelets, both variance-stabilising transforms, and headless variance-mode passthrough.

Use `ProfileDatabase::shipped` for the bundled camera noise profiles, `Params::for_image` for image defaults, and `commit` to resolve the profile and curve settings. Pass packed four-channel float pixels and separate input and output slices to `process`. Use `Geometry` to supply the ROI dimensions, full image dimensions, pipe type, scale and white-balance descriptors. `Params::from_history` reads versions 1 through 12.

The bundled `data/noiseprofiles.json` is the unchanged file from darktable 5.6.2. Benchmarks and differential captures use the installed darktable DLL through a separate offscreen harness. The crate has no darktable runtime dependency.

The CPU matches the shipped single-thread darktable reference on the synthetic mode and history fixtures. The GPU operator in `lx-pipe` runs after demosaic, with RAW-backed wavelet precision still under verification. See the [verification results](../../docs/tasks/P4-94-result.md) and the [source dossier](../../docs/ports/denoiseprofile.md).
