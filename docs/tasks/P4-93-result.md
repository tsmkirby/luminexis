# P4-93 Bayer demosaic

## Part 4 delivery

The AMaZE Rust scratch port now covers adaptive cardinal color differences, their Hamilton–Adams alternatives and direction fluctuations, saturation bounding, diagonal gradients, first-pass diagonal interpolation, combined red plus blue, and Nyquist scores, primary flags and majority flags. A probe linked to the pinned single-thread darktable 5.6.2 object verified these stages across 13 tiles from four synthetic mosaics. The cases cover all Bayer phases, three clipping points, and partial tiles. The earlier tile initialization and cardinal-gradient gate still passes.

The saturation pass uses captured values for the two-pixel strips outside the current write region. Those values come from the prior tile through the shipped worker's scratch aliases. The gate verifies the full written rectangle given those inputs. With no oracle captures, the crate verifies the first tile against a pinned digest for each case and continues checking the independent cardinal and diagonal passes across all 13 tiles. The AMaZE code remains test-only while the reconstruction is incomplete.

The Nyquist test reproduced a separate border effect. In the 289 × 257 capture, 16-row CFA halo fills on the tiles beginning at row 112 reach across the CFA padding and leave 25 nonzero primary flag bytes at score-negative sites. The port reproduces the raw bytes and includes them in the majority sums.

The LMMSE median pass now caches three rows of color differences and reuses them across overlapping 3 × 3 windows. All 260 synthetic LMMSE captures and the five full-size output digests still match darktable at one and eight configured workers. The timing goal remains open.

## Verification

Cargo commands used `--offline` and `CARGO_BUILD_JOBS=4`. GPU tests used offscreen devices. The Bayer CPU suite used `LX_BAYER_ORACLE_BITS` pointing to the absolute `ports/lx-op-demosaic-rcd/target/bayer-preview` directory.

| Gate | Command | Evidence |
|---|---|---|
| AMaZE scratch oracle | `C:/msys64/ucrt64/bin/python.exe ports/lx-op-demosaic-rcd/cref/amaze_prefix.py` with one OpenMP worker | Separate probe DLL linked to the SHA-256-pinned shipped AMaZE object. It captured 673,628 prefix lanes, 867,564 adaptive cardinal lanes, 289,188 bounded cardinal lanes, 269,296 diagonal gradient lanes, 185,700 diagonal interpolation lanes, 114,028 combined diagonal lanes, 66,994 Nyquist scores and primary bytes, and 158,080 majority bytes. The Rust tests compared the written regions bit for bit |
| RCD, Bayer CPU and advanced scratch parity | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml -- --nocapture` with `LX_THREADS=1` and `LX_THREADS=8` | 26 tests passed per worker setting. Each run also compared 15,103,680 LMMSE output lanes and 131,072 gamma entries |
| LMMSE full-size parity | `cargo run --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml --example lmmse_bench` with `LX_THREADS=1` and `LX_THREADS=8` | Five 2048 × 1536 RGBX outputs matched shipped one-worker digests at each worker setting, covering 62,914,560 lanes per run |
| Bayer GPU | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test bayer_twin -- --nocapture` | Five passed, including the RCD dual band boundary and native preview replay |
| Geometry and full-size RCD GPU | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test geometry_twin -- --include-ignored --nocapture --test-threads=1` | 14 passed. The Leica 5976 × 3984 and Sony 9568 × 6376 mosaics matched CPU RCD bit for bit |
| X-Trans CPU | `cargo test --offline --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml -- --nocapture` | 14 passed |
| X-Trans GPU | `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test xtrans_twin -- --include-ignored --nocapture` | Six passed, including the full 40 MP X-T5 mosaic. The maximum dual error was 8.9e-8 |

Pre- and post-run SHA-256 matched for 1,066 Bayer fixture and generated oracle files at each worker setting, 2,953 geometry files, 483 X-Trans CPU fixtures, and the X-T5 RAW. The AMaZE scratch captures and LMMSE benchmarks were synthetic. No command reached the ten-minute hang limit.

The existing advanced oracle captured 404 stable one-worker references. Its diagnostic darktable eight-worker run differed on 30 of 144 AMaZE-family outputs and 60 of 260 LMMSE outputs, including AMaZE differences near rows 127 and 255. The shipped one-worker output remains the reference for both Rust worker settings.

## Speed

Milliseconds for a synthetic 2048 × 1536 CFA on an i9-13900K and RTX 4090. Rust CPU values are medians of 11 runs after three warmups, with eight workers configured. LMMSE uses the canonical single-worker tile order. The two updated runs are shown as a range because the timings varied. The shipped timings and the RCD dual measurements are from the previous part.

| Mode | Rust CPU before | Rust CPU updated | Rust WGSL | Shipped darktable CPU | Shipped darktable OpenCL |
|---|---:|---:|---:|---:|---:|
| AMaZE | Pending | Pending | Pending | 74.891 | Unavailable |
| AMaZE dual | Pending | Pending | Pending | 143.481 | Unavailable |
| AMaZE dual mask | Pending | Pending | Pending | 97.544 | Unavailable |
| LMMSE 0 | 144.312 | 167.126–203.311 | Pending | 24.049 | Unavailable |
| LMMSE 1 | 194.257 | 166.230–210.880 | Pending | 34.759 | Unavailable |
| LMMSE 2 | 306.113 | 229.070–243.650 | Pending | 55.668 | Unavailable |
| LMMSE 3 | 440.471 | 330.519–384.899 | Pending | 70.867 | Unavailable |
| LMMSE 4 | 610.108 | 422.770–521.924 | Pending | 76.655 | Unavailable |
| RCD dual | 85.382 | — | 1.468 best run | 91.686 | 1.5 per-event rounded sum |

Refinements 2–4 improved in both updated runs. Refinement 0 bypasses the median pass and gives an indication of run-to-run variability. All LMMSE settings still trail the shipped CPU. The RCD dual 256-row resident WGSL medians ranged from 1.468 to 8.016 ms in the prior measurements. Those measurements leave the repeatable speed comparison open.

## Remaining work

- **AMaZE CPU.** The main reconstruction still needs the cardinal variance weights (`amaze.cc:637–688`), Nyquist area statistics and curvature refinement (`779–883`), and CA-aware cardinal green correction (`1052ff`). Their later writes must feed the next tile's aliased halo cells instead of the probe inputs. Chroma reconstruction, final RGB, clipping and tile borders then need output gates. Dimensions from 16 through 32 also need an explicit border policy because the shipped corner reads reach coordinate 32.
- **AMaZE dual and mask.** The existing RCD dual blend can be reused after a complete AMaZE primary can supply high-detail RGB. The 1- and 8-worker dispatcher gates for AMaZE, dual and mask depend on that primary.
- **LMMSE CPU speed.** The rolling median saves work in refined modes, while mode 0 already exceeds the shipped CPU target before the median stage. The serial directional estimation and the cross-tile scratch dependencies remain the main scheduling constraints.
- **Advanced Bayer WGSL and speed.** LMMSE needs to carry scratch dependencies across tile dispatches and match all CPU refinements within 1e-5. The AMaZE twins need the completed CPU reference and the pinned cross-tile behavior. None of these modes has an advanced WGSL timing yet.
- **RCD dual speed.** A repeatable matched-device timing still needs higher-resolution OpenCL measurements to resolve the rounded stock event sum.
- **Earlier Bayer scope.** App preview routing, thumbnail mip-quality selection, X-Trans reduced previews, CPU scaled output above the Bayer cutoff, detail-mask consumption, four-color camera conversion, canonical global green-equilibration reduction and capture sharpening remain separate integration items.

## Proposed STATUS row

| Bayer LMMSE | All five CPU modes match shipped single-worker darktable on 260 captures at one and eight configured workers | Median pass optimized. CPU speed target and WGSL open | See [P4-93](tasks/P4-93-result.md) |
| Bayer AMaZE and AMaZE dual | Cardinal and diagonal scratch stages and Nyquist masks match the shipped single-worker object on the verified tiles | CPU RGB reconstruction, dual blend and WGSL open | See [P4-93](tasks/P4-93-result.md) |

## Proposed README text

The native Bayer CPU dispatcher supports all five LMMSE refinement settings and matches darktable 5.6.2's single-worker output on the verified captures. AMaZE and AMaZE dual are in development. The LMMSE GPU path and CPU speed target are pending.
