# P4-95 sharpening engine result

The CPU and offscreen GPU evaluators expose Amount, Radius, Detail and Masking, with four neutral Lab Alt outputs. Amount 0 is bitwise identity for the colour output. With Masking 0, Detail 0 selects the existing darktable USM. Detail 100 selects the GreyCard capture branch through the documented luminance conversion. The engine preserves chroma and the fourth lane on the colour output.

The CPU capture reference retains GreyCard's relative luminance, pedestal, blur reductions, threshold modes, tile extent, stop floor, and RGB rescaling. The blended engine uses the fixed-radius, full-blend capture configuration. The GPU implements both convolution kernels, with host conversions, edge mask and composition. The independently callable stage adds no bridge dependency. The four-control ranges, defaults, scale, endpoint handling and preview equations are in [SHARPENING.md](../design/SHARPENING.md). Source attribution is in [THIRD_PARTY.md](../THIRD_PARTY.md).

## Verification

- `cargo test --offline --release --manifest-path ports/lx-op-sharpen/Cargo.toml -- --nocapture`, with `LX_THREADS=1` and `8`. Nine tests passed at each worker count. Shipped darktable 5.6.2 captures match bit for bit for all 36 cases at each worker count on channels 0–2. The USM port preserves its original caller-initialized interior fourth-lane convention. SHA-256 matched before and after for all 108 files read from the original capture directory.
- `cargo run --offline --release --manifest-path target/p495/greycard-reference/Cargo.toml` executed the original GreyCard sharpening source, with only its numerical dependencies extracted into the harness. The separate `target/p495/capture-candidate` harness called the port. Across six synthetic cases and one and eight workers, all four runs produced the same 265,480 bit patterns including RGB, mask and floating-point statistics. The fixture checksums and explicit worker comparison are retained in `ports/lx-op-sharpen/tests/capture_oracle.rs`.
- `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test sharpening_twin -- --nocapture` passed all three tests. On RTX 4090 Vulkan the five outputs at Detail 0, 38 and 100 across four synthetic Lab frames and multiple scales gave 60 comparisons with maximum absolute error zero. The tolerance remains `1e-5`. The endpoint checks exercise bitwise identity, USM selection and an edge-selective mask. The precise shader build prevents USM multiply-add contraction, and the capture shader corrects approximate GPU division before each Richardson–Lucy update.
- The same test command with `LX_GPU_ADAPTER=warp` passed all three tests on the DX12 software adapter. The maximum across the 60 comparisons was `7.6293945e-6` Lab units.
- The registered mask test checked 11,139 samples through `dt_masks_calc_detail_blend` and `dt_gaussian_fast_blur` in the shipped `libdarktable.dll`, using the specified threshold and sigma on three settings. The results matched bit for bit after scaling to preview Lab units. This check covers the sigmoid and blur on supplied Scharr values. RAW-stage Scharr generation and geometric registration are pending.
- `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --lib stride_test -- --nocapture` passed the existing portrait-stride and display regression. The USM twin had zero maximum error on the odd-width portrait.

All Cargo commands used `CARGO_BUILD_JOBS=4`. Darktable was used only as an oracle or benchmark. Tests and benchmarks ran without a GUI.

## Full-frame speed

5976 × 3984 at Amount 50 and Radius 2. Darktable times are its reported sharpen module times on the Leica M10 source. Native evaluator times include host preparation, GPU transfers where applicable, and production of the caller-visible image on synthetic Lab input. The resident USM entry measures only GPU work between the stage's timestamps. Each entry is the median of three timed runs after one warm-up.

| Path | Detail | Masking | Median ms |
|---|---:|---:|---:|
| Shipped darktable CPU, 8 workers | USM | 0 | 233 |
| Shipped darktable OpenCL, RTX 4090 | USM | 0 | 57 |
| Native CPU evaluator, 8 workers | 0 | 0 | 175.48 |
| Native CPU evaluator, 8 workers | 50 | 65 | 1,756.08 |
| Native CPU evaluator, 8 workers | 100 | 0 | 1,056.56 |
| Native GPU evaluator, RTX 4090 Vulkan | 0 | 0 | 972.16 |
| Native GPU evaluator, RTX 4090 Vulkan | 50 | 65 | 1,750.16 |
| Native GPU evaluator, RTX 4090 Vulkan | 100 | 0 | 537.54 |
| Resident native USM, RTX 4090 Vulkan | 0 | 0 | 1.46 |

Native benchmark command was `cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example sharpening_bench` with `LX_THREADS=8`. The 24 MP speed gate remains open.

The first fresh OpenCL invocation was terminated by the harness after 120 seconds while initializing a fresh cache. The rerun used the existing compiled kernels copied into workspace-local cache. All OpenCL measurements reported the RTX 4090 with 33 of 33 successful events. The Leica DNG and the sharpen sidecar were read from a workspace copy. SHA-256 for both originals matched before and after each benchmark attempt.

## Remaining

- **Full-frame speed and GPU residency.** The current capture evaluator uses batch-scoped global scratch for the four separable sweeps per iteration. Its CPU Lab adaptation, edge mask and composition also require host-visible frames. A device-resident stage and tiled shared-memory passes are needed to compare the full stage against the darktable OpenCL gate on equivalent timing boundaries.
- **Perceived monotonicity and Loupe review.** A 128 × 128 one-pixel checkerboard at `L*` 45 and 55 gave a mean adjacent contrast of 18.998, 16.753, 14.509, 12.264 and 10.019 at Detail 0, 25, 50, 75 and 100 (Amount 100, Radius 1, Masking 0, scale 1, interior samples). Radius 0.5 went in the other direction, from 15.703 to 23.776. With the current Radius mapping, exact endpoint selection requires that contrast drop on the Radius 1 case, regardless of the interpolation law. The capture radius mapping and perceived sharpness need calibration against the real corpus at 100%. The interactive Develop and Loupe consumers are pending the owner's UI review.
- **Editor integration and local scheduling.** The engine accepts a registered Scharr plane and a layer can composite its image output. Propagating that plane from the RAW stage through transforms and scheduling the blend in the resident edit graph require pipeline integration. The four-control semantic mapping needs a native settings path after that integration.
