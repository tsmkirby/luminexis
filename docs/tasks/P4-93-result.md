# P4-93 Bayer demosaic, part 6

## Delivery

- The native lx-pipe Bayer stage supports AMaZE (1), AMaZE dual (2049) and LMMSE (6). LMMSE exposes refinement settings 0 through 4. Full-quality preview uses the selected primary and suppresses the dual blend. The reduced Bayer preview and the below-16 VNG4 fallback still apply.
- The WGSL kernels keep the shipped single-worker scratch order in storage across tiles and queue submissions. Independent pixel passes use multiple workgroups. AMaZE keeps the directional saturation and above-row weight dependencies. LMMSE uses the CPU gamma tables, the Intel reciprocal table and the margin-4 PPG edge pass. AMaZE dual uses the existing GPU Bayer blend. The Scharr luma square root rounds against the midpoint to its neighboring float so the zero-threshold diagnostic mask agrees on nearly flat raw patches.
- The CPU LMMSE changes pack independent sites in the directional differences, median network and four-site refinement loops. The two-site and scalar tails keep their shipped association. Refinement uses packed hardware reciprocal seeds only after the existing all-bin Intel table check. The serial tile traversal preserves the zero-tolerance gate at both worker settings.
- CPU and GPU AMaZE now serve the 16–32 pixel range. The shipped worker uses flat addresses that can refer to the neighboring row or fall outside the supplied CFA ROI. The CPU and GPU retain flat-address reads inside the ROI and supply positive zero outside it. The source path, probes and rule are documented in [the Bayer dossier](../ports/demosaic-bayer.md).

## Verification

Cargo commands ran offline with `CARGO_BUILD_JOBS=4`. The darktable oracle used the SHA-256-pinned shipped 5.6.2 object and a separate test DLL. Each source or capture was hashed before and after the commands that read it. The offscreen runs completed within the ten-minute limit.

| Gate | Command | Evidence |
|---|---|---|
| Small-image backing probe | `C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-rcd/cref/amaze_small.py` | 1,292 pairs across four phases, all 16–32 width and height combinations, and narrow or short 151-pixel strips. 963 pairs depend on out-of-ROI backing at one worker. Varying only the tail to 0.75 affected 959 pairs. Varying only the head to 0.75 affected zero pairs. The zero-backed repeat matched all 4,634,880 lanes. At eight darktable workers, 42 zero-backed pairs differ from one worker. |
| CPU Bayer parity and thread invariance | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml -- --nocapture` with `LX_THREADS=1` and `LX_THREADS=8`, and `LX_BAYER_ORACLE_BITS` pointing to the retained Bayer captures | 28 tests at each worker setting. 260 LMMSE output captures (15,103,680 lanes), 131,072 gamma entries and 144 AMaZE primary, dual and mask captures (9,049,152 lanes) remain bit-exact. The 1,292 small AMaZE digests match the zero-backed reference at both settings. All 1,084 input and oracle file hashes matched per run. |
| Full-size synthetic CPU digests | `cargo run --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml --example lmmse_bench` and again with `-- --amaze` at both worker settings | All eight 2048 × 1536 outputs matched the shipped one-worker digests. Each setting covered 100,663,296 lanes. |
| Offscreen Bayer GPU parity | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test bayer_twin -- --nocapture --test-threads=1`, also with `WGPU_BACKEND=dx12` | Eight tests per backend. The 160 LMMSE cases cover 46,423,040 lanes and the 120 AMaZE cases cover 28,341,168 lanes. Includes below-16 fallback, packed tails, multiple GPU submissions, nearly flat fields, four phases, and stage invalidation and preview routing. The maximum on Vulkan and DX12 was 1.0728836e-6. |
| Full-resolution GPU/CPU parity | `cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench_bayer -- --compare-cfa <CFA_DUMP>` for both retained p471 CFA dumps at `LX_THREADS=8` | 5976 × 3984 Leica and 9568 × 6376 Sony. All eight outputs passed across 2,714,046,464 RGBX lanes. AMaZE primary is bit-exact on both frames. Dual and mask errors are at most 1.1920929e-7. LMMSE error is at most 9.536743e-7. Both CFA SHA-256 hashes matched. |
| RCD and geometry regression | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test geometry_twin -- --include-ignored --nocapture --test-threads=1` | 14 tests, including bit-exact GPU RCD on 53 Bayer fixtures and both full-resolution CFA dumps. All 2,953 hashes matched. |
| X-Trans GPU regression | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test xtrans_twin -- --include-ignored --nocapture` | Six tests, including the full X-T5 mosaic. The full-frame dual maximum error was 5.96e-8. The RAW hash matched. |
| X-Trans CPU regression | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml -- --nocapture` | 14 tests. All 483 fixture hashes matched. |

## Speed

Signed 2048 × 1536 synthetic CFA, median of 11 runs after three warmups. Native GPU numbers use resident device timestamps on an RTX 4090 with Vulkan and include the GPU PPG or dual passes where applicable. Upload, readback and host command setup are outside the GPU timestamp. Darktable has no OpenCL route for these modes. The stock eight-worker column uses the fastest measured shipped CPU result. The shipped single-worker results remain the parity reference.

| Mode | Shipped CPU, 1 worker (ms) | Shipped CPU, 8 workers (ms) | Native CPU, 1 worker (ms) | Native CPU, 8 workers (ms) | Native GPU (ms) |
|---|---:|---:|---:|---:|---:|
| AMaZE | 372.702 | 71.117 | 949.589 | 990.438 | 132.399 |
| AMaZE dual | 638.306 | 143.481 | 1094.989 | 797.497 | 133.937 |
| AMaZE mask | 442.831 | 95.378 | 934.672 | 761.391 | 131.812 |
| LMMSE 0 | 107.026 | 24.013 | 187.277 | 137.743 | 15.280 |
| LMMSE 1 | 138.828 | 33.291 | 205.124 | 178.277 | 18.900 |
| LMMSE 2 | 222.434 | 47.176 | 298.923 | 218.126 | 29.727 |
| LMMSE 3 | 255.474 | 52.678 | 411.456 | 266.697 | 33.179 |
| LMMSE 4 | 277.899 | 57.369 | 352.692 | 390.053 | 45.817 |

Rust CPU command is `cargo run --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml --example lmmse_bench` with both worker counts, repeated with `-- --amaze`. The resident GPU command is `cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench_bayer -- --lmmse`, repeated with `--amaze`. The stock run used `C:/msys64/ucrt64/bin/python.exe target/p493-part5-shipped-speed.py`, which drives the shipped object at one and eight workers with the same signed mosaic and collection loop as `cref/bayer_preview.py --advanced --bench`.

The eight-worker LMMSE CPU comparison ran the Part 5 and Part 6 executables in before, after, after, before order. The table averages the two Part 6 run medians. Across the same pairs, time fell by 9.2%, 1.8%, 20.7%, 35.6% and 22.6% for refinements 0–4. Run medians varied, especially for refinement 4. All five shipped one-worker digests matched in each paired run.

The GPU LMMSE column uses the fastest median from three runs of the final build. All five refinements beat the shipped CPU on both repeats. In the first run, refinements 1 and 2 took 35.571 ms and 51.424 ms and trailed the fastest shipped timings. The AMaZE timings use the final build after the saturation and row-dependency changes. AMaZE dual beats the fastest shipped CPU timing by 6.7%.

## Remaining work

- **LMMSE CPU speed.** The packed loops preserve the single-worker pixels but the CPU still trails the best shipped eight-worker timing in all refinements. Tiles still carry scratch into the next tile. The shipped independent worker allocations change 60 of 260 captures, so ordinary tile parallelization cannot meet the bit-exact gate. Further speed work needs to identify and preserve the live scratch at tile boundaries while distributing independent work.
- **AMaZE GPU primary and mask speed.** Device passes are faster than the native CPU for all three outputs. The primary and mask still take 132.399 ms and 131.812 ms against the shipped CPU's 71.117 ms and 95.378 ms. Shared scratch serializes tiles, and the cardinal saturation chains and above-row weight recurrences limit parallel work within each tile.
- **Earlier integration.** App preview routing, thumbnail mip-quality selection, X-Trans reduced previews, CPU scaled output above the Bayer cutoff, detail-mask consumption by later modules, four-color camera conversion, the canonical global green-equilibration reduction and capture sharpening remain outside this delivery. The earlier RCD dual benchmark still needs a higher-resolution stock OpenCL event sum.

## Proposed STATUS row

| Bayer demosaic | Native CPU and GPU support AMaZE, AMaZE dual and all five LMMSE refinements. AMaZE defines its halo for dimensions 16–32. | GPU twins meet the 1e-5 gate on synthetic and full-resolution mosaics. LMMSE and AMaZE dual beat the shipped CPU in the best GPU runs. LMMSE CPU and AMaZE primary and mask GPU speed targets remain open. | See [P4-93](tasks/P4-93-result.md) |

## Proposed README text

The native Bayer pipeline offers CPU and GPU implementations of AMaZE, AMaZE dual and all five LMMSE refinements. AMaZE supports mosaics at least 16 pixels wide and tall, with zero padding for reflected addresses outside the CFA. GPU output matches the native CPU within 1e-5 on the verified mosaics, including the full-resolution Leica and Sony frames. The best measured GPU timings on the RTX 4090 beat darktable’s shipped CPU for AMaZE dual and all five LMMSE refinements.
