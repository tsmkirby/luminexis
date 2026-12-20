# P4-82 GPU twins and soft-proof preview

## Done

- Read the CPU port dossiers and prior timing reports, the wgpu 30 decision, and the existing GPU dispatch and precision conventions.
- Recorded SHA-256 hashes for the Leica RAW, the full-frame Lab and PPM inputs, and the bundled Shadows and highlights, Local contrast and Little CMS libraries in `luminexis/target/p482-artifacts/originals-before.csv`.
- Gaussian Shadows and highlights uses the CPU coefficient builder and preserves the recurrence order in both axes. The shader filters only L and the fourth lane, which are the two lanes read from the blurred image by the mixer. GPU bands own whole lines, and the transpose preserves coordinates at odd edges.
- Gaussian release gates on RTX 4090 Vulkan matched every lane bit for bit across all three orders, one-pixel and odd-sized borders, dispatch seams, and the complete 5976 × 3984 Leica Labx frame. Explicit coefficient splats keep vector multiplies under the existing SPIR-V `NoContraction` pass. A fused reciprocal correction removes the chroma error from hardware division.
- Bilateral gathers five range bins per spatial cell in CPU raster order, carrying the exact running sums between bounded submissions. It runs the same separable X/Y smooth and Z derivative as the CPU grid. The same synthetic and full Leica gates matched bit for bit.
- Native Shadows and highlights runs after the tone mapper and before grade and finalscale. The position follows [darktable's v5.0 module order](https://github.com/darktable-org/darktable/blob/release-5.6.2/src/common/iop_order.c#L490). The native GPU test covers enabling, switching the algorithm, repeated values, and exact disabled restoration with one source upload. The native Lab conversion uses the built-in linear Rec.2020 work profile and [darktable's D50 white point](https://github.com/darktable-org/darktable/blob/release-5.6.2/src/common/colorspaces_inline_conversions.h#L129).
- The app bridge routes Shadows and Highlights to `shadhi`. Blacks and Whites retain their tone equalizer bindings. An imported enabled module keeps its starting strengths as the neutral reference. The headless D750 basic-controls test passed, including directional response and exact neutral restoration.
- Local Laplacian keeps seven Gaussian pyramids on the GPU and follows the CPU's separate reduction trees for paired and odd tail columns. Local contrast bilateral shares the grid blur and slice interpolation with Shadows and highlights and preserves the CPU's six logical splat slices and in-place merge order. Both pass the border, odd size, dispatch seam and full Leica gates bit for bit. The native test exercises both modes after Shadows and highlights with grade downstream, one source upload and exact restoration on disable.
- Soft proof and gamut check reuse owned tables from the CPU `colorout` piece. `lx-cms` copies quantized and sampled tone curves, matrix coefficients, and the original Little CMS 16-bit CLUTs. The GPU reproduces Little CMS's fast-floor rounding at gamut transitions. A Leica sample whose scaled input is 34303.99999964237 distinguishes that rule from plain truncation. Under the narrow gamut profile, the full-frame display comparison passed in both modes with a maximum of one 8-bit code, zero p99.9 error, maximum OKLab ΔE × 100 of 0.3161372, and exact warning membership. The two synthetic ICC runs, sRGB and the P4-34 narrow profile, matched every display code in both modes.
- The native preview keeps the finalscale buffer resident. After loading a proofing piece, switching among normal, proof and gamut-warning modes replays only colorout and gamma. The native toggle test checks retained warning output and exact restoration of the normal display. The pinned [Little CMS 2.20 transform API](https://github.com/mm2/Little-CMS/blob/lcms2.20/src/cmsxform.c#L1325) exposes the colour and gamut pipelines needed by the wrapper.
- Offline release suites passed for `lx-pipe` (77), `lx-app` (64), `lx-cms` (2), `lx-op-shadhi` (3) and `lx-op-bilat` (2). The five dedicated full-Leica tests also passed in a separate run. The first app run used `d750.nef` as the fixture name, which failed a Library title check for `Nikon`. The rerun used the same corpus bytes in an ignored copy named as the D750 fixture expects. The existing test and its assertion stayed intact.
- All 14 recorded SHA-256 hashes matched before and after. The manifests and logs live in `luminexis/target/p482-artifacts`.
- `luminexis/target/p482-artifacts` contains four XMPs and `darktable-timings.ps1` for the owner's OpenCL-on and OpenCL-off runs. The script uses the existing Leica copy and writes exports, logs and configuration to its own directory.

## Measured

Reference medians supplied with the task, in milliseconds on the full Leica M10:

- Shadows and highlights Gaussian, CPU port 181 and darktable OpenCL 73.
- Shadows and highlights bilateral, CPU port 52 and darktable OpenCL 56.
- Local Laplacian, CPU port 77 and darktable OpenCL 82.
- Local contrast bilateral, CPU port 29 and darktable OpenCL 34.
- CPU soft proof and gamut check about 390. The GPU Fit target is under 16.

Gaussian resident GPU median **49.499 ms** compared with the 73 ms darktable OpenCL reference. Release samples after one warmup were 51.933, 50.234, 48.597, 49.499 and 48.859 ms. The benchmark sums GPU timestamps across the two recurrence passes, two transposes and the mixer, with uploads and readback outside the measurement.

Bilateral resident GPU median **23.507 ms** compared with the 56 ms OpenCL reference. The five release samples were 23.869, 23.359, 23.507, 24.471 and 22.815 ms. The first implementation gathered each range bin in its own invocation and measured 80.708 ms. Gathering all five bins per spatial cell shared each Lab sample while retaining the raster-order accumulation for each bin.

On the same Leica Lab sequence, Local Laplacian was **6.140 ms** versus 82 ms OpenCL and Local contrast bilateral was **30.754 ms** versus 34 ms OpenCL. The release samples were 6.140, 6.119, 6.146, 6.146 and 6.133 ms for Laplacian and 31.163, 30.830, 30.754, 30.355 and 30.301 ms for bilateral.

Final rerun medians were **49.357 ms** for Gaussian Shadows and highlights, **21.437 ms** for bilateral Shadows and highlights, **6.129 ms** for Local Laplacian and **30.178 ms** for bilateral Local contrast. The corresponding samples and the final full-frame comparisons are in the timing logs and `full-leica-gates.log`.

Soft proof measured **0.367 ms GPU / 1.208 ms wall at Fit** and **5.547 ms GPU / 16.113 ms wall full**. Gamut warning measured **0.521 ms GPU / 1.805 ms wall at Fit** and **7.287 ms GPU / 15.377 ms wall full**. These are release medians for proof plus gamma over five runs after one warmup, against the prior full CPU time of about 390 ms. Fit used an evenly decimated 1600 × 1067 Lab sample from the full frame. Profile table construction and upload took 138–151 ms once per installed transform. Upload of the Lab image, readback, and conversion from the native RGB checkpoint to Lab are outside these timings. The individual samples are in `luminexis/target/p482-artifacts/proof-bench.log`.

```powershell
$env:CARGO_TARGET_DIR = (Join-Path $PWD 'luminexis/target')
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test shadhi_twin -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test shadhi_twin full_leica -- --ignored --test-threads=1
cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench -- --shadhi-gaussian
cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench -- --shadhi-bilateral
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test local_contrast_twin -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test local_contrast_twin full_leica -- --ignored --test-threads=1
cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench -- --local-laplacian
cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench -- --local-bilateral
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test soft_proof_preview -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test soft_proof_preview full_leica -- --ignored --test-threads=1
cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench -- --soft-proof
```

Run the CLI timing script for each of the four Lab modules with the matching XMP. The script runs one warmup and five timed exports per invocation. The `-d perf` module timing line is the comparison value. The prior soft-proof CPU measurement used the colorout proof transform, which does not have a darktable OpenCL path.

```powershell
$cli = 'C:/path/to/darktable-cli.exe'
foreach ($mode in 'shadhi-gaussian', 'shadhi-bilateral', 'local-laplacian', 'local-bilateral') {
    & .\luminexis\target\p482-artifacts\darktable-timings.ps1 -DarktableCli $cli -Mode $mode -Backend opencl
    & .\luminexis\target\p482-artifacts\darktable-timings.ps1 -DarktableCli $cli -Mode $mode -Backend cpu
}
```

## Open

- The owner can rerun the darktable comparisons using the staged XMPs and script. The numbers here use the supplied darktable references.
- WGSL fallback accuracy is unverified. The reported parity uses the Vulkan precise shader path.
- The soft-proof GPU path requires shader f64 and supports the implemented Little CMS stages. An unsupported transform returns an installation error so the caller can retain the exact CPU path. The app's current RAW bridge uses the darktable Shadows and highlights module for semantic slider edits. Both modes have a resident GPU path through the native graph.
