# P4-96 Masks engine, part 1

P4-96 delivers the RAW blend and mask-opacity phase. The full source dossier and phased checklist are in [blend-masks.md](../ports/blend-masks.md).

The new `ports/lx-blend` CPU crate provides checked ROI registration, borrowed mask planes, RAW mask complement and opacity, and every mode accepted by darktable's single-channel RAW selector. It handles the reverse bit, mode aliases and fallback, and the CPU display-mask output. The RAW normal path dispatches the direction outside the row loop. The vivid light port uses the repository's frozen Intel reciprocal table for the shipped vector lowering.

`lx-pipe` exposes offscreen-capable, resident WGSL primitives for `blendop_mask_RAW`, `blendop_RAW` and `blendop_RAW4`. The CPU and GPU implementations follow their respective shipped RAW branches, including the different Difference and Vivid Light rules. The mask API lets multiple callers borrow one registered plane. Layer compilation, ownership of cached masks and render-graph scheduling remain pending.

## Verification

The ignored build directories were absent in this worktree. The C driver linked the existing installed DLL under `C:/Dev/LUMINEXIS/spikes/s4_dt_build` and used its installed OpenCL kernels. The build and installed copies of `libdarktable.dll` both had SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. All inputs were synthetic. All generated captures, caches, executables and GCC scratch files were under ignored `target` directories. Cargo ran offline with `CARGO_BUILD_JOBS=4`. OpenCL and Vulkan ran offscreen. No command exceeded ten minutes.

- CPU capture files from the DLL at one and eight workers both had SHA-256 `63739b08ec54e6decff7619188b66769e0224ddfffcd551117578ad1d93799c7`. Rust matched each capture at the corresponding worker count. At each count, 10,752 blend cases covered 16,313,856 output samples, 336 mask cases covered 509,808 samples, and 21 display cases covered 31,863 samples. All were bit-exact. The captures exercise the full 256-value mode byte, both directions, cropped ROIs, vector and scalar tails, and an endpoint grid with signed zeros, subnormals, and out-of-range finite samples.
- The two Rust unit tests passed. They exercise invalid lengths, mismatched registration, scale changes and an empty output.
- Vulkan versus RTX 4090 OpenCL passed the fixed `1e-5` gate for both layouts. The RAW and RAW4 captures each included two mask cases and 512 blend cases. Each mask capture had 5,226 bit-exact samples. RAW blending matched 1,006,124 of 1,337,856 bit patterns. RAW4 matched 3,955,585 of 5,351,424. The maximum absolute error in each layout was `2.3841858e-7`.

Run from the worktree root in PowerShell.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$work = 'target/p496'
& C:/msys64/ucrt64/bin/python.exe ports/lx-blend/oracle/build.py $dt $work
$env:Path = "$dt/install/bin;C:/msys64/ucrt64/bin;$env:Path"
foreach ($workers in 1,8) {
  & "$work/capture-raw.exe" $workers "$work/raw-$workers.bin"
  $env:LX_THREADS = "$workers"
  cargo run --offline --release --manifest-path ports/lx-blend/Cargo.toml --example raw_oracle -- "$work/raw-$workers.bin"
}
cargo test --offline --release --manifest-path ports/lx-blend/Cargo.toml
New-Item -ItemType Directory -Force "$work/cl-config","$work/cl-cache" | Out-Null
foreach ($layout in 'raw1','raw4') {
  & "$work/capture-raw.exe" opencl "$work/$layout-cl.bin" "$dt/install/share/darktable" "$work/cl-config" "$work/cl-cache" $layout
  cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example raw_blend_oracle -- "$work/$layout-cl.bin"
}
```

## Speed

2048 × 1536 single-channel ROI, inverted mask at 73.759% opacity, then Normal. Each round used five warm-ups and 21 timed iterations. The table gives the median of three round medians, with the range of round medians in parentheses. GPU measurements include encoding or enqueue, submission and finish with resident buffers. CPU measurements exclude the harness reset copies and include allocations by the implementation.

| Path | Median ms |
|---|---:|
| Shipped CPU, 1 worker | 5.231 (5.029–6.887) |
| Shipped CPU, 8 workers | 3.326 (3.110–3.501) |
| Shipped OpenCL, RTX 4090 | 0.062 (0.061–0.063) |
| Rust CPU, 1 worker | 2.434 (2.205–2.749) |
| Rust CPU, 8 workers | 1.041 (1.031–1.062) |
| WGSL/Vulkan, RTX 4090 | 0.167 (0.106–1.349) |

An initial OpenCL run measured 0.107 ms and a WGSL run measured 0.091 ms. The repeated runs put the shipped OpenCL path ahead. The CPU port improved on the shipped CPU path at both worker counts. The OpenCL speed gate remains open.

```powershell
& "$work/capture-raw.exe" opencl "$work/raw-bench.bin" "$dt/install/share/darktable" "$work/cl-config" "$work/cl-cache" bench
foreach ($workers in 1,8) {
  $env:LX_THREADS = "$workers"
  cargo run --offline --release --manifest-path ports/lx-blend/Cargo.toml --example raw_oracle -- "$work/raw-bench.bin" bench
}
cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example raw_blend_oracle -- "$work/raw-bench.bin" bench
```

## Remaining

- **Display RGB, scene RGB and Lab blending.** The exported row entry points still need per-mode four-lane fixtures for HDR, negative Lab, alpha, reverse and display behavior. Their work-profile and HSL, HSV, LCh and JzCzhz conversions need separate verification.
- **Parametric masks.** The remaining work needs shipped captures of prepared coefficients and each input/output channel, including channel boosts, open endpoints, polarities, and the profile-dependent gray and scene channels.
- **Drawn forms and group composition.** Brush, circle, ellipse, gradient and path need reference captures for both area and ROI callbacks. Group captures need mixed operation flags, order, inversion and missing children. Transformed fixtures require the original stage order and ROI/scale metadata.
- **Refinement.** Guided feather, Gaussian blur, mask contrast/brightness and detail refinement need independent intermediate-plane captures. Detail also needs an upstream Scharr plane registered through native distortion stages.
- **Raster reuse and pipeline orchestration.** A render-generation cache and the native distortion chain are needed to carry the publisher's plane to later module instances and reproduce missing-raster behavior. Legacy blend and form settings need version-specific fixtures before serialized settings can be supported.
- **GPU completion and speed.** The remaining color, parametric, details and filter kernels need CPU/OpenCL fixture pairs. The current RAW submit-to-finish medians are above OpenCL in the repeated benchmark. Device timestamps and reusable bind groups are needed to isolate dispatch overhead from kernel time before tuning.
- **Independent review.** The Opus review required by the porting guide remains outstanding. The dossier and recorded captures provide the inputs for that review.

## Proposed STATUS row

| P4-96 | Masks engine, RAW phase | Single-channel CPU RAW blend and mask opacity are bit-exact against darktable 5.6.2 at 1 and 8 workers. RAW and RAW4 WGSL match shipped OpenCL within 2.39e-7 on RTX 4090. The OpenCL speed gate and remaining mask phases are open. |

## Proposed README text

The native masks engine includes darktable-compatible RAW blend operators, mask opacity and inversion. Its registered weight planes can be shared across multiple module instances. Drawn masks, parametric ranges, refinement, raster reuse and editor layers are planned.
