# P4-86 Lens correction speed and native GPU pipeline

## CPU baseline

P4-84 recorded 822 ms Rust versus 396 ms shipped CPU for the 24 MP Nikon Z 6II Lensfun case at eight threads. The 40 MP Fujifilm X-T5 embedded case took 1,471 ms versus 712 ms. Both used full-resolution linear input, bicubic interpolation and RGBA mask sampling.

The eight-thread correction-flag ablation put Nikon copy, vignette-only, TCA warp and distortion warp at 44, 144, 981 and 1,258 ms respectively. ROI planning took at most 1.1 ms. The X-T5 enters the warp for any active correction bit, including vignette-only, so its ablation measures whole paths. The profiler sweep overlapped a build and is useful for relative costs, not CPU parity.

Specialized the dominant interior RGBA bicubic path with shared tap generation and vectorizable four-channel accumulation. Kept the shipped reduction order, explicit denormal flushing and the original border sampler. Embedded warps now locate one radial segment per pixel and reuse its precomputed slopes. The shipped-object gate and 1–32 thread word gate passed after these changes. Eight-thread medians on the existing PPMs were 428 ms for the Nikon and 659 ms for the X-T5.

## Done

- Added a headless native GPU lens stage between demosaic and flip, with the port's image defaults and versioned module parameters. Native callers can use the RAW metadata reader or provide their decoded metadata and Lensfun database. The versioned parameter setter handles explicit overrides, enable/disable and legacy migration.
- Added Lensfun maps with bounded row uploads, device radial corrections from embedded knots and per-channel slopes, and device manual vignette from the 512-entry LUT. Vulkan uses the precise SPIR-V path. The WGSL fallback stages host metadata maps on devices without the Vulkan f64 path.
- Added all four interpolation kernels with the CPU port's border rules and operation order. Synthetic gates exercise correction and reverse modes, offset ROIs, all three methods, mask display and passthrough, and tile seams.
- Cached the device's static coefficient buffers by their float words. The cache gate checks reuse and invalidation. Lensfun still streams coordinate and gain bands in the stock OpenCL style. Warp submissions use at most 768 Ki pixels and up to 18 MiB of mapped coordinates per band.
- Regenerated `ports/lx-op-lens/target/bench/run-darktable.ps1` for this worktree. It now hashes selected RAWs before and after the runs.

## Measured

- CPU figures are median Rust / shipped-object milliseconds at 1, 6, 16 and 32 threads. Input was the same full-resolution linear PPM in both executables. All 16 timed configurations had matching full-frame float-word sums.
  - Nikon Z 6II Lensfun, 6064 × 4040 → 3368 / 2604, 533 / 695, 302 / 323, 247 / 255.
  - Fujifilm X-T5 embedded, 7752 × 5178 → 4133 / 4532, 825 / 944, 489 / 685, 406 / 563.
  - Sony α7R V embedded, 9564 × 6376 → 8316 / 9034, 1671 / 2253, 1132 / 1180, 755 / 881.
  - Nikon Z 6II manual vignette, 6064 × 4040 → 269 / 452, 108 / 150, 74 / 99, 68 / 94.
- The full-frame GPU gate on the RTX 4090 was bit-exact on both embedded cases and the manual vignette case. Nikon Lensfun had a maximum absolute error of `4.77e-7` across 97,994,240 words. Its forward optical map stores rounded gains, while the CPU divides by the original falloff.
- Warm GPU timestamps / wall time including map generation and uploads, in milliseconds. Device and wall medians exclude source upload and output readback. Nikon Lensfun 4.60 / 145.86, X-T5 10.55 / 25.40, Sony 14.79 / 31.76, Nikon manual vignette 1.09 / 3.64. Run these cases with `cargo --offline run --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench -- --lens` after generating the PPMs with the CPU benchmark.
- The native RAW graph rendered all three sources from their full decoded mosaics through display at 1/8 scale. A matched render using the shipped-gated CPU lens port differed by one 8-bit display byte on the Nikon, one on the X-T5, and zero on the Sony. The native graph used the image-default method for each camera.
- With only the lens stage swapped in an otherwise stock darktable export, output RGB was bit-exact on the X-T5, Sony and manual vignette cases. Nikon Lensfun's maximum difference was `2.74e-6`. This exercised the darktable module history and full export ROIs, including the X-T5's shifted input rectangle.
- The Lensfun 56-file darktable database sweep passed, including 18,998 ordered, scored and exact lookups and all modifier-oracle tests.
- The regular `lx-pipe` and headless `lx-app` suites passed 83 and 64 tests respectively. The existing app runtime emitted a Lensfun database warning. The darktable export probe used a separate copy with the 56-file database under `target/p486-dt-bridge/runtime`. The WGSL fallback passed the method, interpolation and ROI gate on Direct3D 12 WARP.

## Open

- The owner-run darktable-cli CPU/OpenCL timings remain pending. Select each matching `*-native` XMP with its RAW filter. For example, run `powershell -NoProfile -File ports/lx-op-lens/target/bench/run-darktable.ps1 -Filter '*X-T5*' -Modes fuji-xt5-native -OpenCL both`.
