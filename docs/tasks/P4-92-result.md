# P4-92 — Native RAW decode and app inputs

**Partial.** The native adapter passes the packed RAW input gate. The app’s render entry points still need a native input handoff.

## Delivered

- The Fuji even-sample interpolation index is evaluated as `2 * col`. This is the signed C++ expression `1 + 2 * (col - 1) + 1`, including the left-border sample at column zero. The worktree already contained the simplified expression. The port now documents the equivalence and uses a checked subtraction in the compressed RAF header validation to reproduce the signed C++ width comparison, followed by the existing block-count checks. The malformed-header regression covers a rounded width smaller than the source width.
- Added a DLL-independent debug corpus test. It trips on any decoder panic, including a worker panic, and checks the SHA-256 of each source before and after decoding. The two compressed RAFs both decode successfully and match the shipped loader bit for bit.
- `lx_pipe::raw_input::decode` now reuses decoded mosaic storage. Unpadded rows need no copy. Padded rows compact in their existing allocation. Four-channel float input reuses that allocation while clearing alpha to the shipped value. Integer linear RAW keeps the shipped reciprocal multiplication. The existing process-wide `OnceLock` loads the camera XML once.
- Part 1 delivered lossy JPEG DNG and the packed adapter oracle. All 24 synthetic JPEG strip/tile cases plus one OpcodeList2 case passed at one and eight workers. The 11 local DNGs contained zero lossy cases.

## Verification

The decoder oracle is the darktable 5.6.2 DLL from the shipped S4 build. Its SHA-256 is `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The RAW gate reads four files in `bench/work/corpus` and the RAW files in `bench/work/fullcorpus/rawspeed`. Suite and benchmark runs also snapshot the external corpus. Source files are read-only and SHA-256 snapshots are stored with the logs under `target/p492`.

- `cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml --lib` passed 51 tests in debug and 51 with `--release`.
- `cargo test --offline --manifest-path target/p492/rawprobe/Cargo.toml --test rawspeed_inputs -- --nocapture --test-threads=1` passed 2 tests in debug and 1 with `--release`, at both one and eight workers. Each oracle run had 77 exact decodes, 10 matching rejections and zero differences. Each debug-only test checked all 87 files with overflow checks enabled. The eight-worker run of `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --test rawspeed_inputs -- --nocapture --test-threads=1` reproduced those counts in debug and with `--release`. All 113 source hashes matched before and after each invocation.
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-dtbridge --no-fail-fast -- --test-threads=1` passed all 13 tests in debug and all 13 with `--release`, including the two stock full renders against the pinned CLI.
- The same command for `lx-app` passed 75 tests with 16 existing ignored in release and on the full debug rerun. The first debug run recorded 74 passed and one failure because edit-storage reopen p95 reached 20.82 ms against the unchanged 20 ms threshold. The isolated selection recorded 21.78 ms during the release build and passed at 15.60 ms after the build finished.
- The same command for `lx-pipe` passed 88 tests in release, with 21 existing ignored tests. The single-command debug run reached the 590-second watchdog during `gpu_twin`. The first termination attempt left Cargo descendants running. They were stopped through PowerShell and all 113 source hashes matched after confirming exit. Completed tests plus focused `--test` runs covered the entire debug suite with 89 passed and 21 existing ignored. The focused runs covered the ten GPU cases still pending at the deadline, the RAW gate, `lens_bridge`, and eleven other targets.

All Cargo commands used `CARGO_BUILD_JOBS=4`. RAW worker counts set `LX_THREADS`, `OMP_NUM_THREADS` and `OMP_THREAD_LIMIT` to the same value. The debug workspace tests optimized `lx-rawspeed` and `sha2` at level 3 with debug overflow checks enabled. App tests ran offscreen.

## Speed

Paired release profiling used the same decoder for both adapters and alternated the order of the two adapters per image. The timed adaptation phase covers decoded metadata normalization and packed pixel construction. File reads and decoder work were timed separately. The rows sum the 77 successful decodes.

| Workers | Adaptation before | Adaptation after | File read before / after | Decoder before / after |
|---:|---:|---:|---:|---:|
| 1 | 843.17 ms | 161.40 ms | 854.12 / 864.26 ms | 10.364 / 10.352 s |
| 8 | 794.97 ms | 134.77 ms | 784.24 / 787.26 ms | 7.533 / 7.450 s |

The eight-worker adaptation phase took 17% of its previous time. Camera XML initialization remains once per process. The profile harness is under `target/p492/rawprobe` and the release profiler logs are under `target/p492`.

| Workers | Shipped loader, previous run | Rust adapter, previous run | Shipped loader, current run | Rust adapter, current run | Current Rust / shipped |
|---:|---:|---:|---:|---:|---:|
| 1 | 14.239 s | 21.059 s | 14.494 s | 15.800 s | 1.09× |
| 8 | 8.389 s | 18.025 s | 9.469 s | 10.908 s | 1.15× |

These are whole-loader wall times from the release parity gate. The two runs used different worktree states and overlapped other builds or tests. The eight-worker workspace release gate measured 8.483 s native and 6.973 s shipped (1.22×). The paired adaptation profile isolates the change more directly. Full app render and GPU speed gates remain open.

## Remaining work and blockers

- **Production decode and the reject-only fallback.** The app's existing image IDs come from `Engine::load` and `dtb_load`. The pinned darktable library's `src/common/mipmap_cache.c:1003` calls `dt_imageio_open` itself on a full-cache miss. There is no image-source injection entry point in the shipped bridge API. The worker's open and edited thumbnails, harmony, calibration and Export use those IDs. The Library's render fallback does too. Ordinary Library catalog metadata and embedded previews come from Exiv2 independently of RAW pixel decode. A native image and render-source contract must carry the decoded pixels plus geometry, camera/profile data and history across those paths before bridge decode can be restricted to one reject-only function. Canon CR3 and Sigma X3F still need LibRaw.
- **Final Fit and full Develop parity.** The app's Fit path uses bridge prefix renders and defaults before the native GPU suffix. Full render and Export consume the darktable full cache. The native GPU RAW graph takes explicit module state, which the app currently gets from the bridge and does not yet construct for native images. The 87-file gate compares packed RAW buffers and decode metadata. A corpus comparison of final Fit and full renders requires both decoder sources to drive the app pipeline.
- **Speed gate.** The current eight-worker release gate still measured 1.15× the shipped CPU loader's wall time. Decoder work dominates the paired profile at 7.45 s out of 8.37 s and belongs to the separate decoder speed pass. An end-to-end comparison with darktable's OpenCL path requires the app render handoff.
- **Real lossy DNG coverage.** A camera sample using JPEG compression `0x884c` is needed for a real-file gate.
