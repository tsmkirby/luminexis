# P4-93 Bayer demosaic

## Part 5 delivery

AMaZE now runs in the native Bayer CPU dispatcher for frames at least 33 pixels in each dimension. The worker reuses its scratch in darktable 5.6.2's single-worker tile order. Cardinal saturation receives native halo values, including vertical interpolation slots previously written by diagonal interpolation and alternative vertical slots previously written by chroma. The border fills preserve the source's store order when a full 16-site strip wraps into the next scratch row or spills into the following plane.

The port reconstructs green, refines Nyquist regions, applies the diagonal correction and reconstructs red and blue. Output follows the shipped `_clampnan` behavior. Infinities are bounded, NaN is replaced with 0.5, and finite values retain their value. The dispatcher uses the processed RGB minimum for the primary and the existing Bayer VNG blend for AMaZE dual and its mask.

The first inherited-halo difference during reconstruction was on the signed 289 × 257 fixture at tile origin `(-16, 240)`, in the alternative vertical plane at local `(87, 29)`. Rust produced `0xbdbee627` and the oracle produced `0xbdbf42d8`. Cardinal-weight and refined-green probes localized the upstream error to chroma. The shipped object uses the SE sample for the NE estimate's vertical tap. Correcting that tap and verifying the packed reduction order resolved the difference across all 13 scratch tiles.

LMMSE now uses packed SSE low-pass filtering and directional estimation, with the existing scalar order for the row tails. It computes the directional loop variant once per column instead of at every row. For refinement, it uses hardware reciprocal estimates on CPUs whose SSE reciprocal bins match the pinned Intel table, with the existing table path as fallback. All five LMMSE output digests and the synthetic fixture captures still match.

## Verification

Cargo ran offline with `CARGO_BUILD_JOBS=4`. The reference uses the SHA-256-pinned shipped darktable 5.6.2 object and a separate test DLL. The real-frame captures use the retained read-only p471 CFA dumps. The Bayer crate tests use `LX_BAYER_ORACLE_BITS` set to the absolute `ports/lx-op-demosaic-rcd/target/bayer-preview` directory. All commands finished within the ten-minute limit.

| Gate | Command | Evidence |
|---|---|---|
| AMaZE scratch capture | `C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-rcd/cref/amaze_prefix.py` with one OpenMP worker | 858,389 prefix lanes across 14 tiles, including the 131 × 135 overlapping-halo fixture. The directional gate compared 21,624 inherited halo inputs, 867,564 adaptive cardinal lanes, 289,188 bounded cardinal lanes, 269,296 diagonal-gradient lanes, 185,700 diagonal-interpolation lanes, 114,028 combined diagonal lanes, 66,994 Nyquist scores and primary bytes, and 158,080 majority bytes. The new probes compared 66,994 cardinal weights, 123,800 refined-green and difference lanes, and 144,342 final green and chroma lanes |
| Bayer CPU and full-frame synthetic parity | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml -- --nocapture` with `LX_THREADS=1` and `LX_THREADS=8` | 27 tests per setting, including 144 AMaZE primary, dual and mask captures with 9,049,152 RGBX lanes. The four scratch images add 352,260 RGBX lanes and the overlapping-halo fixture adds 70,740. LMMSE still matches 260 captures with 15,103,680 lanes, plus 131,072 gamma entries |
| AMaZE real-frame parity | `C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-rcd/cref/amaze_corpus.py <CFA_DUMP> [amaze-dual\|amaze-mask]`, then `cargo run --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml --example amaze_corpus -- <CFA_DUMP> <ORACLE_RGBX> [amaze-dual\|amaze-mask]` | Primary matches on the 5976 × 3984 Leica and 9568 × 6376 Sony mosaics, covering 339,255,808 lanes per setting. Leica dual and mask add 190,467,072 lanes per setting. All comparisons were exact with `LX_THREADS=1` and `LX_THREADS=8` |
| Full-size synthetic digests and timings | `cargo run --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml --example lmmse_bench`, repeated with `-- --amaze` | Five LMMSE outputs and three AMaZE outputs at 2048 × 1536, 100,663,296 RGBX lanes hashed per Rust worker setting. The comparison uses the shipped one-worker digests |
| Existing Bayer GPU regression | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test bayer_twin -- --nocapture` | Five tests passed offscreen. The RCD dual band-boundary case had a maximum error of 1.7881393e-7 |
| Geometry and full-resolution RCD GPU regression | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test geometry_twin -- --include-ignored --nocapture --test-threads=1` | 14 tests passed offscreen, including bit-exact RCD on the Leica and Sony mosaics. All 2,953 input files retained their SHA-256 |
| X-Trans CPU regression | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml -- --nocapture` | 14 tests passed. All 483 fixtures retained their SHA-256 |
| X-Trans GPU regression | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test xtrans_twin -- --include-ignored --nocapture` | Six tests passed offscreen, including the full X-T5 mosaic. The maximum dual error on the full frame was 8.9e-8 and the RAW retained its SHA-256 |

The Bayer suite preserved pre- and post-run SHA-256 for 1,084 fixture and oracle files at each worker setting. Each full-resolution oracle capture preserved the CFA dump's hash, and each Rust corpus comparison preserved both the CFA and oracle hashes.

## Speed

The synthetic timings use a signed 2048 × 1536 mosaic. Each value is a median of 11 runs after three warmups. The Rust primary preserves the one-worker scratch order at either setting. For the stock comparison the fastest measured CPU run can use eight workers, which can produce different pixels.

| Mode | Previous Rust CPU, 8 workers (ms) | Part 5 Rust CPU, 1 worker (ms) | Part 5 Rust CPU, 8 workers (ms) | Best recorded shipped CPU (ms) | Shipped OpenCL |
|---|---:|---:|---:|---:|---|
| AMaZE | — | 688.379 | 972.042 | 74.891 | Unavailable |
| AMaZE dual | — | 1,403.439 | 976.040 | 143.481 | Unavailable |
| AMaZE dual mask | — | 613.119 | 915.165 | 97.544 | Unavailable |
| LMMSE 0 | 167.126–203.311 | 161.471 | 166.285 | 24.049 | Unavailable |
| LMMSE 1 | 166.230–210.880 | 200.318 | 203.802 | 34.759 | Unavailable |
| LMMSE 2 | 229.070–243.650 | 299.114 | 297.914 | 55.668 | Unavailable |
| LMMSE 3 | 330.519–384.899 | 462.053 | 475.370 | 70.867 | Unavailable |
| LMMSE 4 | 422.770–521.924 | 663.453 | 465.819 | 76.655 | Unavailable |

The stock best scores include the previous part's eight-worker measurements. Timing varied substantially between sessions. In the Part 5 session darktable ran LMMSE 0 in 42.500 ms at eight workers, compared with the earlier 24.049 ms.

A same-session LMMSE comparison used an isolated build with the Part 5 CPU optimizations disabled. It retained the previous rolling median and canonical tile order. Both builds ran with eight workers configured in scalar, optimized, optimized, scalar order. The table averages the two run medians for each build.

| LMMSE refinement | Scalar before (ms) | Optimized (ms) | Time reduction |
|---|---:|---:|---:|
| 0 | 290.367 | 217.730 | 25.0% |
| 1 | 307.477 | 272.912 | 11.2% |
| 2 | 401.175 | 322.810 | 19.5% |
| 3 | 607.462 | 480.396 | 20.9% |
| 4 | 739.662 | 653.945 | 11.6% |

Both builds produced all five shipped one-worker digests in every run. The two timing ranges overlapped for refinement 1.

## Remaining work

- **Advanced Bayer GPU twins.** AMaZE needs a device schedule that carries written scratch lanes into the next tile and retains in-place row dependencies during saturation and directional weighting. A separately initialized workgroup for each tile loses data such as the verified alternative-vertical dependency at `(-16, 240)`. The AMaZE worker allocation is about 1.45 MB and the six LMMSE planes total 443,904 bytes, so both need device storage across tile passes. LMMSE also needs the packed and scalar loop groupings and reciprocal-table refinement for modes 3 and 4. Banding must retain the canonical scratch state between bands. The 1e-5 gate is pending.
- **CPU speed.** LMMSE still trails the shipped CPU in all five modes. Its directional, reconstruction, median and refinement passes still execute in the canonical tile order. AMaZE also trails the shipped worker. Native GPU performance is unmeasured.
- **AMaZE dimensions 16 through 32.** The reference reads through coordinate 32 in the fixed upper and left corner fills. The native dispatcher returns a geometry error for these sizes until their border behavior has a defined reference. Below 16 it follows the existing VNG4 fallback.
- **RCD dual speed.** A repeatable matched-device timing still needs higher-resolution OpenCL measurements to resolve the rounded stock event sum.
- **Earlier Bayer scope.** App preview routing, thumbnail mip-quality selection, X-Trans reduced previews, CPU scaled output above the Bayer cutoff, detail-mask consumption, four-color camera conversion, canonical global green-equilibration reduction and capture sharpening remain separate integration work.

## Proposed STATUS row

| Bayer demosaic | Native CPU AMaZE, AMaZE dual and all five LMMSE modes match darktable 5.6.2's single-worker reference on the verified captures at one and eight configured Rust workers | Advanced GPU twins and CPU speed targets remain open | See [P4-93](tasks/P4-93-result.md) |

## Proposed README text

The native Bayer CPU dispatcher supports AMaZE, AMaZE dual and all five LMMSE refinement settings. The verified outputs match darktable 5.6.2's single-worker reference, including AMaZE on the full-resolution Leica and Sony mosaics. AMaZE supports inputs at least 33 pixels wide and tall. The AMaZE and LMMSE GPU paths and CPU speed targets remain open.

