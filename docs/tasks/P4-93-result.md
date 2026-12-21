# P4-93 Bayer demosaic

**Partial delivery.** The native Rust CPU dispatcher now supports LMMSE refinement settings 0 through 4. All 260 synthetic Bayer captures match the shipped darktable 5.6.2 one-worker output bit for bit at both Rust worker settings. These cases cover all four Bayer phases, signed and nonnegative mosaics, multiple processed maxima, small and even-sized inputs, and partial tiles. LMMSE preserves darktable's one-worker tile order and scratch reuse. PPG still uses the normal Rust worker configuration.

The AMaZE CPU work covers tile initialization and cardinal gradients. Its test compares the CFA, green, squared-gradient and directional-weight planes, including at partial tiles. Full RGB reconstruction, AMaZE dual and the advanced WGSL paths remain pending. The [Bayer dossier](../ports/demosaic-bayer.md) records the shipped arithmetic, scratch layout and canonical scheduling rule.

The expanded oracle captured 404 stable one-worker references and 24,152,832 lanes. Its diagnostic eight-worker run differed on 30 of 144 AMaZE-family outputs and 60 of 260 LMMSE outputs. The AMaZE divergence includes differences near rows 127 and 255 on the 289 × 257 captures. The Rust parity reference is the shipped one-worker output.

## Verification

Run from the worktree root with `CARGO_BUILD_JOBS=4`. Cargo runs used `--offline`. GPU tests ran offscreen. The Rust pixel suite used `LX_BAYER_ORACLE_BITS` set to the absolute `ports/lx-op-demosaic-rcd/target/bayer-preview` directory.

| Gate | Command | Evidence |
|---|---|---|
| Advanced shipped oracle and benchmark | `C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-rcd/cref/bayer_preview.py --advanced --bench` with `OMP_NUM_THREADS=1` for capture | 404 one-worker captures repeated exactly. The 72 existing Bayer captures also agreed at one and eight OpenMP workers |
| AMaZE scratch oracle | `C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-rcd/cref/amaze_prefix.py` | 673,628 written lanes across ten tiles from 33 × 35 and 289 × 257 mosaics |
| RCD, Bayer CPU and advanced CPU parity | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml -- --nocapture` with `LX_THREADS=1` and again with `LX_THREADS=8` | 25 tests passed per run. Each run checked 15,103,680 LMMSE output lanes, 131,072 LMMSE gamma entries, 673,628 AMaZE scratch lanes and 88 existing Bayer dispatches |
| Full-size LMMSE CPU digests | `cargo run --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml --example lmmse_bench` with `LX_THREADS=1` and again with `LX_THREADS=8` | All five 2048 × 1536 RGBX outputs had the same word-wise FNV digests as the shipped one-worker output at both Rust worker counts, covering 62,914,560 lanes per run |
| Bayer GPU | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test bayer_twin -- --nocapture` | Five passed, including the RCD dual band boundary and native preview replay |
| Geometry and full-size RCD GPU | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test geometry_twin -- --include-ignored --nocapture --test-threads=1` | 14 passed. The Leica 5976 × 3984 and Sony 9568 × 6376 mosaics matched CPU RCD bit for bit |
| X-Trans CPU | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml -- --nocapture` | 14 passed |
| X-Trans GPU | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test xtrans_twin -- --include-ignored --nocapture` | Six passed, including the full 40 MP X-T5 mosaic. The maximum dual-mode error was 8.9e-8 |

The CPU suite verifies lane bits with the generated oracle captures and checks pinned digests even without the binaries. The shipped object and DLL SHA-256 pins remain in the test scripts. The AMaZE scratch probe runs the pinned shipped worker, reads the scratch at a verified instruction address and compares the lanes written by the tested stages.

Pre- and post-run SHA-256 matched for all 611 fixture files used by each Bayer CPU run, 2,953 geometry files, 483 X-Trans CPU fixtures and the X-T5 RAW. The benchmark used synthetic input. No command reached the ten-minute hang limit.

## Speed

i9-13900K and RTX 4090. Timings are milliseconds for a 2048 × 1536 synthetic Bayer mosaic. The current CPU and resident WGSL values are medians of 11 runs after three warmups, with eight CPU workers configured. The LMMSE tile body runs in one-worker order. The shipped OpenCL comparison for RCD dual is the previous fastest stock CLI event sum, rounded by darktable per event.

| Mode | Rust CPU | Rust WGSL | Shipped darktable CPU | Shipped darktable OpenCL |
|---|---:|---:|---:|---:|
| AMaZE | Pending | Pending | 74.891 | Unavailable |
| AMaZE dual | Pending | Pending | 143.481 | Unavailable |
| AMaZE dual mask | Pending | Pending | 97.544 | Unavailable |
| LMMSE 0 | 143.939 | Pending | 24.049 | Unavailable |
| LMMSE 1 | 189.400 | Pending | 34.759 | Unavailable |
| LMMSE 2 | 311.466 | Pending | 55.668 | Unavailable |
| LMMSE 3 | 378.319 | Pending | 70.867 | Unavailable |
| LMMSE 4 | 552.088 | Pending | 76.655 | Unavailable |
| RCD dual | 85.382 | 1.468 | 91.686 | 1.5 |

RCD dual used `cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench_bayer`. The 1.468 ms measurement at 256 rows ranged from 1.460 to 1.508 ms. The other 256-row medians were 8.016, 6.335 and 7.145 ms. A 64-row trial measured 6.430 ms and two 128-row trials measured 4.011 and 2.502 ms. The 64- and 128-row trials were reverted. The stock 1.5 ms sum is still unverified as a repeatable speed target for the Rust path.

## Remaining work

- **Full AMaZE CPU.** Translate and bit-gate the color-difference, Nyquist, diagonal and RGB output passes against the shipped one-worker result. The C++ worker's scalar and packed operation order and scratch aliasing remain relevant after the verified gradients. Inputs with a dimension of 16 through 32 also need a defined border policy because the shipped corner reads reach coordinate 32.
- **AMaZE dual and mask.** Complete the AMaZE primary before reusing the existing dual blend. Verify the blend and mask through the dispatcher against their one-worker captures.
- **Advanced Bayer WGSL and speed.** Implement a GPU schedule that carries the canonical scratch dependencies across LMMSE tiles and verify every refinement within 1e-5. AMaZE and its dual twin need an exact CPU reference first. The Rust LMMSE CPU currently trails darktable's best CPU time at every refinement.
- **RCD dual speed.** The 256-row run can meet the rounded stock event sum. Large timing spread across runs and stock's per-event rounding prevent closing the speed gate. A repeatable matched-device comparison with higher-resolution OpenCL timing remains needed.
- **Earlier Bayer scope.** App preview still uses its existing render route. Thumbnail mip-quality selection, X-Trans reduced previews, the CPU scaled-output route above the Bayer cutoff, downstream detail-mask consumption, four-color camera conversion, a canonical global green-equilibration reduction, and capture sharpening remain separate from these gates.

## Proposed STATUS row

| Bayer LMMSE | All five CPU refinements bit-exact against shipped single-worker darktable on 260 synthetic captures at one and eight Rust workers | WGSL and speed targets open | See [P4-93](tasks/P4-93-result.md) |
| Bayer AMaZE and AMaZE dual | Tile initialization and cardinal gradients verified against the shipped single-worker output | Full CPU reconstruction and WGSL open | See [P4-93](tasks/P4-93-result.md) |

## Proposed README text

The native Bayer CPU dispatcher supports LMMSE with all five refinement settings and reproduces darktable 5.6.2's single-worker output on the verified captures. AMaZE and AMaZE dual are in development. The LMMSE GPU path and speed target are pending.
