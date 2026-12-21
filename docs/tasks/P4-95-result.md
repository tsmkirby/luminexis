# P4-95 sharpening engine result

The four-control stage now runs on resident GPU Lab frames and at the native RAW graph's display-referred Lab boundary. USM, the Scharr mask and blur, capture deconvolution, composition and all four Alt outputs stay in device buffers. The offscreen evaluator uploads input once and reads the selected final output once. Changes are confined to the engine, verification tools, and review material.

Detail now adds a bounded capture-driven contribution in the direction of the input's four-neighbour high-pass. Part 1 crossfaded to a separate capture endpoint with less one-pixel contrast than USM at Radius 1. Retaining USM as the base makes the input-aligned fine-detail response monotonic. Amount 0 is bitwise identity. With Masking 0, Detail 0 matches the darktable USM base exactly. Positive Masking weights both contributions. The composite stage uses a narrow, three-tap PSF, two GreyCard Richardson-Lucy iterations and one stop block per shared-memory tile. The standalone GreyCard and darktable oracle paths retain their original settings. See [SHARPENING.md](../design/SHARPENING.md).

## Verification

All Cargo runs used `--offline --release` and `CARGO_BUILD_JOBS=4`. GPU evaluation ran offscreen.

- `cargo test --offline --release --manifest-path ports/lx-op-sharpen/Cargo.toml -- --nocapture`, at `LX_THREADS=1` and `8`. Nine tests passed each time. All 36 shipped darktable fixture cases matched bit for bit on channels 0-2 at both worker counts. All 108 upstream fixture file hashes matched before and after. The existing independent GreyCard capture oracle also passed at both worker counts.
- `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test sharpening_twin -- --nocapture`, at `LX_THREADS=1` and `8` on Vulkan. Six tests at each count cover original endpoints, the shipped-mask oracle, the CPU/GPU twins, the Detail regression and both resident graph entry points. The checkerboard and one-pixel stripe sweep covers 11 Radii from 0.5 to 3, six Amounts from 0 to 150, three mask settings and seven Detail values, for 2,772 renders. The 60 synthetic CPU/GPU comparisons at each worker count had zero error. Three registered mask settings exercised 11,139 samples against the shipped `libdarktable.dll` bit-pattern hash `403e1542c3945e76` on CPU and the original `1e-5` twin limit on GPU.
- The same sharpening suite at `LX_GPU_ADAPTER=warp` and `LX_THREADS=8` passed five tests, including all 60 Lab CPU/GPU comparisons with zero maximum error. The sixth test stopped before sharpening because FXC could not compile the native RCD border shader (X3500/X3511). The initial WARP workgroup-memory attempts timed out in wgpu polling or were terminated when superseded. The final storage-backed fallback completed.
- `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --lib stride_test -- --nocapture` passed the existing portrait-stride and display regression with zero error on the USM portrait.
- `cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example sharpening_review -- target/p495/review-input bench/work/sharpen-review verify` compared 44 full-frame image and Alt outputs on Vulkan against the CPU twin. Maximum error was zero. Renders use the same example without the final `verify` argument. The corpus preparation was `C:/msys64/ucrt64/bin/python.exe target/p495/review-input.py`. It used the shipped darktable 5.6.2 CLI as the offscreen reference RAW developer on workspace copies, with stock sharpening absent from its trace. All four source SHA-256 hashes matched before and after.

## Speed

5976 x 3984, Amount 50 and Radius 2. The native medians use three runs after one warm-up. Resident entries are timestamp spans from the input stage's first GPU pass through final device output. The shipped timings are the Part 1 module medians on the Leica M10 RAW. The host-visible rows include transfers and final readback for the GPU, or full CPU evaluation.

| Path | Detail | Masking | Median ms |
|---|---:|---:|---:|
| Shipped darktable CPU, 8 workers | USM | 0 | 233 |
| Shipped darktable OpenCL, RTX 4090 | USM | 0 | 57 |
| Part 1 GPU with host-side mask and composition, RTX 4090 Vulkan | 50 | 65 | 1,750.16 |
| Resident legacy native USM, RTX 4090 Vulkan | USM | 0 | 1.46 |
| Resident four-control stage, RTX 4090 Vulkan | 0 | 0 | 2.63 |
| Resident four-control stage, RTX 4090 Vulkan | 50 | 65 | 5.57 |
| Resident four-control stage, RTX 4090 Vulkan | 100 | 0 | 4.88 |
| Host-visible native CPU, 8 workers | 50 | 65 | 920.61 |
| Host-visible GPU evaluator, RTX 4090 Vulkan | 50 | 65 | 946.12 |

Measured with `LX_THREADS=8 cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example sharpening_bench`. The resident Lab blend meets the 57 ms gate and the desired 10 ms target. The benchmark excludes the RAW graph's surrounding colour-space conversion and replay. The blend samples were 4.94, 5.57 and 5.99 ms. Single-sample offscreen corpus runs had outliers above 57 ms. The resident target is a measured median.

## Corpus review

`bench/work/sharpen-review/` contains 48 full-resolution JPEGs, 96 matched 100% PNG crops, four thumbnails, an index and the source hash manifest. The variants include Amount 0, the starting point, USM alone, Detail 100, Masking 0, the two Radius endpoints, Amount 150 and all four Alt modes.

The default controls are Amount 0, Radius 1, Detail 25 and Masking 55. The original ranges are retained. With Amount at 45, the 99th-percentile absolute luminance change was 1.84 on the Leica M10, 0.18 on the Nikon D750, 3.96 on the Nikon Z6 II, and 0.27 on the Canon. The Leica glass and Z6 branches show the fine-detail adjustment most clearly. Masking keeps most of the blurred railing dark in the preview. Radius 3 and Amount 150 make the texture much stronger on the Z6 frame, reaching 9.14 and 13.21 Lab units respectively at the same percentile. These are available for deliberate edits. The D750 and Canon results support a lighter default Radius and a mask that limits the effect to supported edges.

## Remaining

- RAW-stage registered Scharr. The native RAW graph uses the stage-local Lab fallback. A resident registered plane needs to be emitted upstream and transported through lens, flip and crop before the same mask kernel can consume it.
- DX12 WARP verification. The existing RCD border pipeline fails FXC compilation with X3500 and X3511 before native Bayer sharpening. The Lab blend uses bounded storage-backed tiles and explicit rounding on WARP. The target RTX 4090 Vulkan path passed native Bayer as well as the Lab checks.
- Editor scheduling. The resident native RAW graph currently replays its prefix on a sharpening edit. Independent prefix caching and the editor's local layer, semantic controls and Loupe consumers are outside this stage and need a native scheduling and settings integration.
