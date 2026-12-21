# P5-29 DX12 shader compatibility and Loupe rim

## Changes

The RCD border shader uses a fixed 3 × 3 traversal and explicit channel writes. It visits neighboring samples in the same row-major order. The PPG renderer passes the shared-cache choice as a constant so FXC can eliminate unused seed reconstruction. The existing rounding and dispatch limits remain in effect.

The full suite exposed similar FXC failures in Bayer preview, X-Trans, finalscale, and analysis fit. Their shader changes use addressable arrays or explicit vector lanes. The bilateral-grid reload also uses explicit lanes. Bayer preview reuses the same rounded position for alignment and weight. Gaussian filtering selects the existing line recurrence on DX12 to avoid FXC's workgroup-barrier restriction. `WGPU_BACKEND=vulkan` or `WGPU_BACKEND=dx12` selects the hardware backend for headless tests. `LX_GPU_ADAPTER=warp` selects DX12 software rendering.

The Loupe uses a one-pixel neutral dark inner line and a one-pixel light outer line just beyond the sampled circle. Both lines are antialiased. The soft shadow sits behind the whole rim. The magnified image and crosshair retain their existing sampling and colors.

## Verification

Release builds used `CARGO_BUILD_JOBS=4`, `LX_QUIET_CRASH=1`, and `cargo --offline`. Tests and screenshots ran without a window. The RTX 4090 used driver 610.88. The WARP adapter identified itself as Microsoft Basic Render Driver.

The pre-change WARP run of `geometry_twin rcd_small_tile_gate` reproduced X3500 and X3511 in `rcd border`. A standalone WARP pipeline probe compiled all four RCD and PPG entry points with FXC. A second probe compiled both Gaussian line entry points and the hold-copy shader. The Bayer twin emits the FNV-1a hash of the little-endian `f32` bit patterns for 60 RCD and PPG renders, including four CFA phases, both PPG median settings, a small border-only mosaic, and multi-tile mosaics. The RTX 4090 Vulkan hash was `1dbc7d580cf1d4c1` before and after across 2,335,056 lanes. Set `LX_RCD_EXPECTED_HASH=1dbc7d580cf1d4c1` to assert that hash on this adapter. The test can also print a baseline on another adapter or driver.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:LX_QUIET_CRASH = '1'
$env:LX_THREADS = '8'
$env:WGPU_BACKEND = 'vulkan' # use 'dx12' for RTX 4090 DX12 or set LX_GPU_ADAPTER=warp for WARP
$env:LX_GRADE_GPU_SIZE = 'fit' # explicit grade probes formerly marked ignored
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --no-run
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --no-fail-fast -- --include-ignored --test-threads=1 --nocapture
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test bayer_twin rcd_and_ppg_output_bit_hash -- --nocapture
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --lib loupe::tests -- --nocapture
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test loupe_gpu -- --nocapture
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test loupe -- --nocapture
```

The test matrix uses the equivalent direct invocations of the release test executables built with `--no-run`. The runner made workspace copies of the executables for the final runs so Windows could relink the originals independently. Logs and source SHA-256 manifests are under `target/p529/`. The 87-input RAW loader oracle was built separately with `ports/lx-rawspeed/oracle/build-dll.ps1` against the shipped darktable library. It matched 77 decoded inputs and 10 rejections. Full-size RCD mosaics were prepared with the existing `examples/p471_raw_dump.c` helper and LibRaw. The shared bridge was read in place for the app runs, and only copied to an isolated runtime for the Lensfun oracle. The original RAWs and staged corpus images were hashed before and after use.

The Vulkan baseline passed all 98 enabled tests with 21 existing ignored tests. The inclusive matrix attempted all 119 tests per adapter, including those 21. Counts are passed/failed. A dagger indicates a completed result from the first inclusive run where a later run did not supply a completed result. The RCD small-tile, fixture, real-mosaic, and reciprocal-table tests were rerun against the delivered source. They passed 4/4 on Vulkan at one and eight workers and 4/4 on RTX 4090 DX12 at eight workers. All 53 fixtures and both real mosaics were bit-exact on the hardware paths.

| Suite | RTX 4090 Vulkan | RTX 4090 DX12 | WARP DX12 |
|---|---:|---:|---:|
| `bayer_twin` | 6/0 | 6/0 | 0/6 |
| `denoiseprofile_twin` | 1/0 | 1/0 | 0/1 |
| `filmic_twin` | 4/0 | 0/4 | 0/4 |
| `geometry_twin` | 14/0 | 13/1 | 8/6 |
| `gpu_twin` | 17/0 | 8/9 | 1/16 |
| `grade_graph` | 3/0 | 3/0 | 3/0 |
| `grade_twin` | 3/0 | 2/1 | 2/1 |
| `highlights_modes_twin` | 6/0 | 2/4 | 2/4 |
| `lens_bridge` | 1/0 | 1/0 | 0/1 |
| `lens_twin` | 5/0 | 3/2† | 2/3 |
| `live` | 2/0 | 2/0† | 2/0 |
| `local_contrast_twin` | 5/0 | 3/2 | 1/4 |
| `lx_pipe` | 28/0 | 28/0 | 28/0 |
| `rawspeed_inputs` | 1/0 | 1/0† | 1/0 |
| `shadhi_twin` | 5/0 | 1/4 | 0/5 |
| `sharpening_twin` | 6/0 | 3/3 | 5/1 |
| `soft_proof_preview` | 3/0 | 0/3 | 0/3 |
| `toneequal_twin` | 3/0 | 0/3 | 0/3 |
| `xtrans_twin` | 6/0 | 1/5† | 0/6† |
| **Total** | **119/0** | **78/41** | **55/64** |

The native Bayer sharpening test that originally reproduced the FXC error passes on RTX 4090 DX12. The other three failures in `sharpening_twin` on that adapter are endpoint or radius accuracy failures. On WARP, that native test reaches RCD dispatch and can hit the 100 ms tile-batch guard. All 139 files in each final corpus manifest matched their SHA-256 hashes after execution, including after stopping the duplicate runners.

## Loupe screenshots

`lx-app.exe --bench-loupe <workspace-copy-of-raw> <output-folder>` uses the existing offscreen Develop renderer. It captures the middle, right edge, and corner at the same pointer positions in each run. The before build was the existing release app with the original rim. The after build came from this worktree.

| Corpus photo | Before | After |
|---|---|---|
| Dark, Nikon D750 | [Middle](../../bench/work/loupe-review/before/dark/loupe-middle.png) | [Middle](../../bench/work/loupe-review/after/dark/loupe-middle.png) |
| Light, Leica M10 | [Middle](../../bench/work/loupe-review/before/light/loupe-middle.png) | [Middle](../../bench/work/loupe-review/after/light/loupe-middle.png) |
| Mid-tone and busy, Nikon Z 6II | [Middle](../../bench/work/loupe-review/before/mid/loupe-middle.png) | [Middle](../../bench/work/loupe-review/after/mid/loupe-middle.png) |

The comparison of 297,964 interior pixels in each middle capture found zero changed RGBA pixels. The three Loupe unit tests and both offscreen integration tests passed. They cover hold, latch and undo controls, and full-resolution updates while editing and toggling Before. The GPU readback test exercises the exact source sample near the rim, both neutral lines, and the existing out-of-image surround behavior.

## Speed

The RCD timing harness uses device timestamps, with a median of three samples after one warm-up. Darktable 5.6.2's published Leica M10 baseline is 43 ms on CPU and 51 ms on OpenCL. [P4-30 result](P4-30-result.md)

| Path | Input | 5976 × 3984 | 9568 × 6376 |
|---|---|---:|---:|
| Shipped darktable CPU | Leica M10 | 43 ms | — |
| Shipped darktable OpenCL | Leica M10 | 51 ms | — |
| RTX 4090 Vulkan before | Synthetic timing mosaics | 10.261 ms | 16.863 ms |
| RTX 4090 Vulkan after | Synthetic timing mosaics | 7.538 ms | 15.622 ms |
| RTX 4090 Vulkan after | Leica and Sony mosaics | 13.641 ms | 17.449 ms |
| RTX 4090 DX12 after | Leica and Sony mosaics | 9.018 ms | 22.905 ms |
| WARP DX12 | Leica and Sony mosaics | No completed timing | No completed timing |

The synthetic comparison used `geometry_twin full_resolution_twin_timing --ignored --nocapture --test-threads=1` without the generated real mosaics. The two Leica hardware medians are below the published darktable figures. Other GPU tests ran during some measurements, so the table records the observed timings without attributing the differences to the shader rewrite.

Loupe pointer-to-completed-frame latency includes the full offscreen Slint paint and GPU completion. Each capture run recorded 60 pointer moves. The before and after captures ran back-to-back during the backend tests.

| Photo | Before median / p95 | After median / p95 |
|---|---:|---:|
| Nikon D750 | 2.56 / 3.31 ms | 2.01 / 4.33 ms |
| Leica M10 | 2.47 / 3.56 ms | 2.35 / 2.95 ms |
| Nikon Z 6II | 3.87 / 11.04 ms | 2.04 / 2.75 ms |

## Remaining

- Full DX12 parity remains open. The wgpu 30 DX12 backend does not expose `SHADER_F64` on either test adapter. Filmic, rawprepare, AgX, channel mixer, some highlights modes, soft proof, and tone equalizer have double-precision shader paths that require that feature.
- Several RTX 4090 DX12 stages still exceed their numerical gates. Examples include `8.797645569e-5` for the basecurve fusion ceiling, `0.6434344` for colorbalance ΔE × 100, `1.766682e-4` for a colorequal hue-shift case, and `0.0057678223` for the full-frame shadows and highlights Gaussian case. The latest logs also record grade, local Laplacian, and sharpening residuals. These need backend-specific numerical investigation.
- WARP compiles the RCD entry points but timed out in the existing five-second device poll on the delivered `rcd_small_tile_gate` run. A first-iteration run completed the 7 × 7 dispatch and reported a two-ULP difference against the exact CPU gate. Other WARP RCD runs hit the existing 100 ms tile-batch guard. Shared border seeds, smaller batches, and a specialized software residual did not resolve the WARP poll timeout and were removed. The numerical and timing gates retain their original limits.
- X-Trans Markesteijn reached the ten-minute FXC watchdog. The standalone process emitted a successful pipeline creation result at the cutoff. The WARP suite reached dispatch, where the 100 ms X-Trans batch guard failed, and was terminated at its ten-minute limit with PowerShell `Stop-Process` after `taskkill` returned Access denied. On hardware DX12, the resident X-Trans method-edit test passed before the suite reached its ten-minute limit. The scalar-array probe and duplicate downstream runners were stopped after the compiler delay was reproduced. The hardware Lensfun rerun passed the full-resolution correction gate and reached the X-T5 native RAW case before it was stopped. The matrix shows the first complete DX12 X-Trans results.

## Proposed STATUS row

| Demosaic RCD and Develop Loupe | RCD's Vulkan output matched the CPU port bit for bit at one and eight workers | RCD compiles with FXC and is bit-exact on RTX 4090 DX12. WARP parity remains open. The Loupe has a dual-tone rim. | 13.641 ms Vulkan and 9.018 ms DX12 on the Leica M10 mosaic, vs 43 ms shipped CPU and 51 ms OpenCL. [P5-29 verification](tasks/P5-29-result.md) |

## Proposed README text

The Develop Loupe uses a thin light-and-dark rim and a soft shadow to stay visible over shadows, bright areas, and busy textures. It preserves the full-resolution image displayed inside the circle.
