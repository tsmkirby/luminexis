# P7-11 Colour and tone GPU residuals

## Done

Color Balance RGB, Color Equalizer, base curve and exposure fusion, local Laplacian, local bilateral, shadows and highlights, Live Grade, and X-Trans Markesteijn 3-pass now have GPU twins that meet the recorded parity gates on RTX 4090 Vulkan and RTX 4090 DX12. The CPU ports stay bit-exact against the shipped darktable 5.6.2 objects. No tolerance was raised. Color Equalizer keeps the decided native-Rust divergence and the LUT ceilings 2.5e-6 / 6.0e-6 / 1.2e-6.

The remaining DX12 failures in the full `lx-pipe` suite sit outside this module list. They are the existing `SHADER_F64` refusals and other backend residuals recorded in P5-29.

App routing gates were left unchanged.

## Causes and shader changes

DX12 on this adapter has `shader_f64=false` and no SPIR-V passthrough, so naga WGSL is compiled by DXC and fused multiply-add can contract. Vulkan keeps the precise path: `SHADER_F64` plus passthrough, with `NoContraction`.

| Module | Cause | Change |
| --- | --- | --- |
| Local Laplacian, Gaussian, shadhi Gaussian | DXC contraction of IIR and neighbourhood sums | Workgroup `pin()` barriers; `native_rounding = false` |
| Shadhi chroma | DX12 `1.0 / d` is a coarse reciprocal | Two Newton residual refinements after the reciprocal |
| Local bilateral | Same bilateral-grid contraction; pin made Fit slower than darktable OpenCL | Local contrast uses `bilateral_grid_local.wgsl` with `native_rounding = true`. Unpinned DX12 worst error is `7.629e-6`, under `1e-5`. Shadhi still uses the pinned grid. |
| Color Balance RGB | Native WGSL `pow`/`exp`/`hypot` missed UCRT; JzAzBz amplifies 1-ulp UCS error; DX12 has no f64 UCS | UCRT `powf`/`expf` replicas, `ucs_hypot`, residual-corrected division, pin. Vulkan uses f64 UCS. DX12 uses software IEEE f64 (`sf64.wgsl`, `ucs_math_sf64.wgsl`, `ucrt_pow_sf64.wgsl`). |
| Color Equalizer | DXC contraction of the UCS finish and bilinear | Pin, including per-channel bilinear pin. Same UCS split as Color Balance RGB. |
| Base curve | Native `pow` missed UCRT `powf`; GPU `/` is not `divss`; GPU `sqrt` is not `sqrtss` | UCRT pow, `fusion_div`, `sqrt_cpu` (`f32(sqrt(f64(x)))` on Vulkan, software-f64 sqrt on DX12), pin |
| Exposure fusion | 32-way OpenMP association and GPU sqrt | CPU packed-group association; `sqrt_cpu` |
| Live Grade | Association, chroma sqrt, DXC contraction | CPU association, bit-safe chroma sqrt, pin |
| X-Trans 3-pass | P4-80 recorded 506 Fit lanes versus stock. P4-81 later recorded an exact Fit regression. | This worktree's shared runtime already exports `dtb_swap_xtrans`. Vulkan `markesteijn_3pass_fit_matches_stock` passed with 0 differing Fit lanes. GPU Markesteijn 3-pass matches the CPU port on all 163,611,648 X-T5 lanes. |

`device.rs` now builds the wgpu instance with `.with_env()` so `WGPU_BACKEND` and `WGPU_DX12_COMPILER=dxc` select the adapter and compiler.

The GPU twin gates in `gpu_twin.rs` are now `1e-5` for Color Balance RGB and base curve, `6.0e-6` for Color Equalizer, and `1e-5` for fusion.

Oracle tests for Color Balance RGB, Color Equalizer and base curve now read `ports/fixtures` from this worktree. `gpu_bench.rs` loads the four worktree corpus files and still includes the Sony A7R V path under `C:\Dev\LUMINEXIS_data`.

## Parity

Release, offscreen, `--offline`. Adapter: NVIDIA GeForce RTX 4090, driver 610.88. DX12 runs set `WGPU_DX12_COMPILER=dxc` and prepended `D:\Dev-temp\luminexis\P7-11\dxc` to `PATH`.

| Gate | Vulkan | DX12 |
| --- | --- | --- |
| Color Balance RGB aggregate vs CPU | `9.208918e-6` | `9.208918e-6` |
| Color Equalizer aggregate vs CPU | `2.145767e-6` | `2.145767e-6` |
| Color Equalizer native-vs-C LUT | sat `2.294779e-6`, hue `5.602837e-6`, bright `1.072884e-6` | same |
| Base curve pointwise aggregate | `0` | `0` |
| Exposure fusion, 32 fixtures | `3.814697266e-6` at `synthetic__norm-6-fusion-2` | same |
| Local Laplacian, including full Leica | 0 differing lanes | 0 differing lanes |
| Local bilateral, including full Leica | 0 differing lanes | full Leica 491,433 differing lanes, worst `7.629e-6` |
| Shadhi Gaussian and bilateral, including full Leica | 0 differing lanes | 0 differing lanes |
| Grade Fit / full | `1.6093254e-6` / `1.9073486e-6` | `1.5497208e-6` / `4.3809414e-6` |
| X-Trans Markesteijn 1/3, VNG, FDC hybrid/pure, full X-T5 | `different=0/163611648` | same |
| X-Trans dual, full X-T5 | max `6.0e-8` | same |
| X-Trans 3-pass Fit vs stock | 0 differing lanes, 6,822,400 | 0 differing lanes when the GPU pipe is created before the darktable engine |

P5-29 recorded DX12 fusion `8.797645569e-5`, Color Balance RGB ΔE×100 `0.6434344`, Color Equalizer hue `1.766682e-4`, and full-frame shadhi Gaussian `0.0057678223`. The starting DX12 run in this worktree failed local Laplacian at `1.525e-5`, shadhi bilateral at `2.288e-5`, and shadhi Gaussian at `3.166e-4`.

CPU oracle gates for the six listed ports passed at `LX_THREADS=1` and `LX_THREADS=6`. Color Balance RGB p462 gate 1 and gate 2 reported `differing_lanes=0`. Color Equalizer gate 2 was bit-exact on the 18 fixtures. Base curve `pixel_oracle_is_bit_exact` passed. X-Trans shipped pixels were bit-exact, including 3-pass. The X-Trans thread-invariance test still compares one worker with eight workers internally and reported identical lanes.

## Speed

Darktable 5.6.2 `-d perf` module clock, one warmup and five timed runs. Fit is `--hq false` at 1600 long edge. Full is `--hq true`. Fastest darktable backend is the minimum of OpenCL and CPU. GPU times are timestamp p50 after warmup on Leica Lab taps, except X-Trans, which times the X-T5 mosaic. Darktable Fit for X-Trans 3-pass still demosaics the near-full CFA 7728×5148.

Times are milliseconds, ours versus darktable fastest.

| Module | Before (CORE-AUDIT full) | DT Fit / full | Vulkan Fit / full | DX12 Fit / full |
| --- | --- | --- | --- | --- |
| Color Balance RGB | 0.8 vs 18 | 3 / 18 OpenCL | 1.492 / 18.521 | 12.057 / 146.115 |
| Color Equalizer | 87.6 vs 297 | 33 / 299 OpenCL | 12.810 / 104.539 | 12.778 / 120.029 |
| Base curve fusion 0 | 0.7 vs 18 | 1 CPU / 18 OpenCL | 0.032 / 0.807 | 1.154 / 1.116 |
| Base curve fusion 2 | 19.7 vs 152 | 17 / 150 OpenCL | 1.486 / 19.503 | 16.270 / 42.874 |
| Local Laplacian | 6.1 vs 82 | 14 / 82 OpenCL | 0.533 / 6.272 | 0.808 / 8.391 |
| Local bilateral | 30 vs 34 | 5 / 34 OpenCL | 3.542 / 27.893 | 3.458 / 28.749 |
| Shadhi Gaussian | 49 vs 73 | 7 / 68 OpenCL | 1.459 / 47.601 | 1.442 / 45.402 |
| Shadhi bilateral | 21 vs 56 | 6 / 51 OpenCL | 6.193 / 20.999 | 11.662 / 31.027 |
| X-Trans 3-pass | 350.311 vs 356; later 300.723 | 302 / 297 OpenCL | 269.699 / 285.914 | 289.376 / 299.090 |
| Live Grade | — | no darktable equivalent | 0.112 / 1.585 | 0.426 / 5.820 |

Vulkan Color Balance RGB without pin still passed `9.208918e-6` but full time rose to 19.777 ms, so pin stayed.

## Verification

```powershell
$env:CARGO_BUILD_JOBS = '3'
$env:LX_THREADS = '1'   # then '6'
cargo test --offline --release --manifest-path ports/lx-op-colorbalancergb/Cargo.toml
cargo test --offline --release --manifest-path ports/lx-op-colorequal/Cargo.toml
cargo test --offline --release --manifest-path ports/lx-op-basecurve/Cargo.toml
cargo test --offline --release --manifest-path ports/lx-op-bilat/Cargo.toml
cargo test --offline --release --manifest-path ports/lx-op-shadhi/Cargo.toml
cargo test --offline --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml

$env:WGPU_BACKEND = 'vulkan'
$env:LX_DATA = 'D:\Dev-temp\luminexis\P7-11\lx-data'
$env:P534_ORACLE_DIR = 'D:\Dev-temp\luminexis\P5-34\target\oracle'
$env:LX_ROTATEPIXELS_CAPTURES = 'C:\Dev\LUMINEXIS\target\p704'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe -- --test-threads=1 --nocapture

$env:WGPU_BACKEND = 'dx12'
$env:WGPU_DX12_COMPILER = 'dxc'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --no-fail-fast -- --test-threads=1 --nocapture
```

Vulkan `lx-pipe` passed 119 tests at one worker and again at six workers. DX12 `lx-pipe` failed 11 targets at each worker count. The listed colour and tone twins passed on both backends. DX12 `xtrans_twin` still fails `native_xtrans_raw_prefix_uses_the_decoded_cfa` because `rawprepare` requires `SHADER_F64`.

The ignored full-resolution gates were run separately: local contrast, shadhi, Grade Fit and full, and `xtrans_full_xt5`. Logs are under `D:\Dev-temp\luminexis\P7-11\logs\`.

Corpus SHA-256 values matched before and after: Canon `4775df76…`, D750 `f90deb28…`, Leica `26be5e06…`, Z6 II `1b67d158…`, X-T5 RAF `b2a067e7…`, Leica Lab capture `a8e4cb29…`. Shared `dtbridge.dll` remained `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

The suite needed worktree-local highlights active-input dumps, RawSpeed stream probes built into `ports/lx-rawspeed/target/p532`, `P534_ORACLE_DIR`, and `LX_ROTATEPIXELS_CAPTURES`. Those suite prerequisites are not part of the colour-module change.

Bounds capped workers at 6. The spec asked for 8. X-Trans CPU thread invariance still compares 1 with 8 internally.

## Remaining

- **Color Balance RGB speed.** Vulkan full is 18.521 ms against darktable OpenCL 18 ms. DX12 Fit is 12.057 ms against 3 ms and full is 146.115 ms against 18 ms. Blocker: DX12 has no `SHADER_F64`, and the software IEEE f64 UCS/UCRT path is required to stay inside `1e-5`. A Dekker f32 UCS twin compiled faster and missed the gate at `3.019571e-4` on Nikon Z6 II JzAzBz. Removing Vulkan pin kept parity and made full slower.
- **Base curve DX12 Fit, fusion 0.** 1.154 ms against darktable CPU 1 ms. Blocker: darktable's `-d perf` clock is 1 ms resolution, and the DX12 pin plus UCRT pow path is already near that floor.
- **Shadhi bilateral Fit.** Vulkan 6.193 ms against 6 ms; DX12 11.662 ms against 6 ms. Blocker: DX12 needs the pinned bilateral grid to stay bit-exact. Unpinning raised the error to `3.8e-5`.
- **X-Trans 3-pass DX12 full.** 299.090 ms against darktable OpenCL 297 ms. Blocker: the remaining 2 ms is inside the current Markesteijn 3-pass dispatch; Fit already beats 302 ms.
- **DX12 `lx-app` `xtrans_fit`.** The official test starts the darktable engine before `GpuPipe::new()` and then returns `GpuError::NoAdapter`. Creating the GPU pipe first matched stock with 0 differing Fit lanes. Blocker: this task does not change app routing or `lx-app` tests.
- **DX12 full `lx-pipe` suite.** Filmic, AgX, channel mixer, highlights modes other than clip, tone equalizer, soft proof, and rawprepare still refuse the adapter without `SHADER_F64`. AMaZE, LMMSE, sharpening, presence, and the sigmoid pow probe also fail on DX12. Blocker: those stages are outside this task's module list.
- **Eight-worker suite.** Spec item 5 asked for 8 workers. Blocker: the task bounds cap threads at 6.

## Disk

`D:\Dev-temp\luminexis\P7-11\target` is 4.48 GiB. Scratch examples, unused Dekker shader drafts, and generated highlights active-input dumps were deleted. Port oracle dumps remain under ignored `ports/*/target` paths.

## Proposed STATUS row

| P7-11 | Colour and tone GPU residuals | Color Balance RGB, Color Equalizer, base curve / exposure fusion, local contrast, shadows and highlights, Live Grade, and X-Trans 3-pass GPU twins meet the recorded gates on RTX 4090 Vulkan and DX12. Color Balance RGB aggregate `9.208918e-6`, Color Equalizer `2.145767e-6` inside the LUT ceilings, base curve pointwise bit-exact, fusion `3.814697e-6`. CPU ports remain bit-exact against darktable 5.6.2. X-Trans 3-pass Fit matches stock with 0 differing lanes. Several GPU twins are at or faster than darktable's fastest backend; Color Balance RGB DX12, shadhi bilateral Fit, and a few 1 ms-scale Fit/full rows remain slower. [P7-11](tasks/P7-11-result.md) |

## Proposed README text

Color Balance RGB, Color Equalizer, base curve and exposure fusion, local contrast, shadows and highlights, Live Grade, and Fujifilm X-Trans Markesteijn 3-pass now produce GPU results that stay inside the recorded CPU comparison limits on both Vulkan and DirectX 12. The CPU modules still match darktable 5.6.2. X-Trans 3-pass Fit output matches the stock darktable render. Color Equalizer keeps its documented native-Rust difference from the compiled C oracle, and the GPU twin stays inside those LUT ceilings.
