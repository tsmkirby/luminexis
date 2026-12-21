# P7-04b result

Implemented the darktable 5.6.2 rotatepixels CPU port and its WGSL twin. The crate covers v1 parameter bytes, metadata defaults, commit, ROI negotiation, both point maps, the mask callback and four-channel processing for bilinear, bicubic, Lanczos2 and Lanczos3. The port reuses the shipped interpolation arithmetic translated for finalscale. Native RAW input exposes the sensor metadata, and the native GPU graph runs the committed operation between optional denoise and lens, before flip and crop. Darktable is used only for this port's capture and benchmark code. [Source dossier](../ports/rotatepixels.md)

## Verification

The capture programs were built against the s4 headers into ignored `target/p704`. Direct calls resolved the installed plugin exports and used the installed interpolation library. The corpus program tapped the inputs at the enabled rotatepixels callback, with later stages disabled. The direct harness replayed the same input at both worker counts. All source paths were read-only and all darktable work was offscreen.

- Plugin SHA-256 `ffa5545c1b218c4993e0db29bbdf66c0764a0390051aaa199e4ff9ece3a7339c`.
- Imported `libdarktable.dll` SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`.

```powershell
$env:CARGO_BUILD_JOBS = "4"
$dt = "C:/Dev/LUMINEXIS/spikes/s4_dt_build"
$python = "C:/msys64/ucrt64/bin/python.exe"
$dest = "target/p704"
& $python ports/lx-op-rotatepixels/oracle/build.py $dt $dest --dump-lowering
& $python ports/lx-op-rotatepixels/oracle/capture.py $dt $dest
& $python ports/lx-op-rotatepixels/oracle/capture.py $dt $dest C:/Dev/LUMINEXIS_data/corpus/rawspeed
& $python ports/lx-op-rotatepixels/oracle/capture.py $dt $dest --timing
foreach ($threads in 1, 8) {
    $env:LX_THREADS = "$threads"
    cargo test --offline --manifest-path ports/lx-op-rotatepixels/Cargo.toml --release -- --nocapture
}
cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --release --test rotatepixels_twin --test geometry_twin --lib -- --nocapture
```

- **CPU, one and eight workers.** The synthetic and corpus tests passed at both settings. Each run checked 26 captures, 52 ROIs, 10,088 transformed point lanes, 9,182,328 mask pixels and 36,729,312 raster lanes. The two RAFs accounted for 36,641,408 raster lanes. Every compared bit pattern matched the corresponding shipped capture.
- **GPU.** All three rotatepixels tests passed on the NVIDIA GeForce RTX 4090 with Vulkan. The gate compared all 36,729,312 raster lanes with the shipped CPU output. Maximum absolute error was `5.9604645e-7`, within `1e-5`. The graph test checked stage order, full and half-scale dimensions through flip, a cached rerun and disabling the stage.
- **DX12 software adapter.** With `LX_GPU_ADAPTER=warp`, `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --release --test rotatepixels_twin wgsl_matches_synthetic_captures -- --nocapture` passed 87,904 lanes with a maximum error of `2.9802322e-7`.
- **Regression.** The normal `lx-pipe` library and geometry runs passed 27 and 12 tests, respectively. The existing opt-in annotations left one library test and two geometry tests ignored.
- **Read-only corpus.** Both SHA-256 hashes matched before and after the capture.

| Corpus RAF | Rotation position | Actual input → output | SHA-256 before and after |
| --- | ---: | --- | --- |
| `Fujifilm_-_FinePix_S2Pro_-_3_2.RAF` | 1439 | 3565×3567 → 2032×3006 | `9fe1bf1361f015d9db862228e4a26b23d69e81015ed4a032eaefb8242ae9ad42` |
| `Fujifilm_-_FinePix_S5000_-_4_3.RAF` | 1423 | 2497×2499 → 2008×1520 | `dabd5e74521a6980156be9fd4b88d0c37b0fe4d0e0e6f5c12db8cffff1b76297` |

## Speed

Medians in milliseconds over seven warm Lanczos3 runs on an Intel Core i9-13900K and RTX 4090. CPU timings cover the process callback only. The device-resident WGSL column uses GPU timestamps. The standalone WGSL wall column includes input upload, dispatch and result readback.

| Corpus RAF | Darktable CPU 1 | Rust CPU 1 | Darktable CPU 8 | Rust CPU 8 | Darktable OpenCL | WGSL device-resident | WGSL standalone wall |
| --- | ---: | ---: | ---: | ---: | --- | ---: | ---: |
| FinePix S2Pro | 471.412 | 253.361 | 59.776 | 36.024 | CPU fallback | 0.582 | 197.511 |
| FinePix S5000 | 185.569 | 134.218 | 28.735 | 22.183 | CPU fallback | 0.299 | 80.217 |

Rust CPU at eight workers took 60% and 77% of darktable's eight-worker time on the S2Pro and S5000, respectively. Device-resident WGSL took under 1% and about 1%, respectively. Full host transfers make the standalone GPU call slower than the eight-worker CPU stage for both images.

## Remaining items

- **Darktable OpenCL timing.** The installed rotatepixels DLL exports no `process_cl`, so there is no darktable OpenCL kernel to time. Its OpenCL pipeline uses the CPU callback measured above.
- **Full application parity.** This gate starts from the input of rotatepixels and the native graph test uses a synthetic mosaic. Native import/history orchestration must route whole application renders through the graph before end-to-end RAF parity can be qualified.
- **Full-resolution DX12 software coverage.** WARP exceeded the existing five-second device poll limit on the full-resolution test. The software native graph also hit an FXC array l-value error in the upstream RCD border shader. The hardware Vulkan run passed both checks.
- **Source review.** The independent dossier review described in `docs/PORTING.md` remains pending.

## Proposed STATUS row

| Rotate pixels (P7-04b) | Bit-exact against darktable 5.6.2 at one and eight workers across both FinePix corpus RAFs and 24 synthetic cases. | WGSL maximum absolute error `5.96e-7`. Native RAW geometry stage before lens and flip. | Rust CPU 1.30–1.66× faster at eight workers. Device-resident WGSL 0.30–0.58 ms on RTX 4090. Darktable uses CPU for this module. [Rotatepixels port](ports/rotatepixels.md) |

## Proposed README text

Native RAW geometry includes diagonal sensor rotation for the Fujifilm FinePix S2Pro and S5000. Their full-resolution rotatepixels stages match darktable 5.6.2 bit for bit on the CPU at one and eight workers. The native GPU stage agrees within `1e-5` and runs before lens correction and orientation.
