# P4-92 — Rust RAW decode and pipeline inputs

**Partial.** The lossy DNG port and the native RAW input adapter are complete. The app still obtains RAW frames from the existing bridge render pipeline.

## Delivered

- Moved the existing in-progress lossy DNG decoder into `ports/lx-rawspeed/src/decoders/dng/jpeg.rs`. It uses `lx-jpeg` with default libjpeg output conversion, reads all rows of each JPEG slice, and clips the copy to the uncropped RAW buffer. The decoder registry, metadata handling and opcodes retain their existing behavior.
- Added `lx_pipe::raw_input::decode`, using the bundled RawSpeed camera database. It provides tightly packed integer or float mosaics or linear RGBA plus crop margins, black and white levels, Bayer/X-Trans CFA and WB. The adapter has no bridge calls.
- Added `lx-pipe/tests/rawspeed_inputs.rs` and extended the existing shipped DLL probe to expose separate black levels and the X-Trans pattern. The test compares decoded sample bits and metadata and hashes the input files before and after each batch.
- Changed the bridge's two stock-render oracle tests to invoke the pinned darktable CLI directly and read its float TIFF with Rust. The same linear Rec.2020, HQ, OpenCL-off parameters and exact comparison apply. This removes the test harness's dependency on a ChromaScope Python virtual environment that points to a missing Python 3.12 executable.

## Verification

- `cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml --all-targets` passed 49 tests.
- `C:/msys64/ucrt64/bin/python.exe -B ports/lx-jpeg/oracle/dng.py --corpus bench/work/corpus C:/Dev/LUMINEXIS_data/corpus` found **0 lossy DNGs among 11 DNGs**. It passed all 24 synthetic strip or tiled cases and one OpcodeList2 case at one and eight workers. It compared complete Rust and archive dumps and verified each corpus DNG's before/after SHA-256.
- `ports/lx-rawspeed/oracle/build-dll.ps1` built the probe against the shipped DLL, SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The bundled camera XML matches the shipped XML after CRLF normalization.
- `cargo test --offline --release --manifest-path target/p492/rawprobe/Cargo.toml --test rawspeed_inputs -- --nocapture` ran the same checked-in adapter and test through a small workspace-local harness. With `OMP_NUM_THREADS` and `OMP_THREAD_LIMIT` set to one and then eight, each run had **77 bit-exact successes and 10 matching rejection decisions across 87 files**. The inputs came from `bench/work/corpus` and `bench/work/fullcorpus/rawspeed`. Both runs checked the photos' SHA-256 before and after.
- To reproduce the gate from the app workspace after building the probe, run `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test rawspeed_inputs -- --nocapture` at the same two worker counts.
- The workspace test with overflow checks enabled ran all 87 inputs at one and eight workers. Each run recorded 75 exact matches, 10 matching rejections and two compressed RAF decoder panics (`Fujifilm X-E5` and `X-T4`).
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --no-fail-fast -- --test-threads=1` completed with 73 passed, one failed and 16 pre-existing ignored tests. The edit-storage reopen timing measured 20.90 ms against the existing 20 ms limit, then 39.95 ms under concurrent test load. The isolated `-p lx-app --lib edit_storage_timings_and_full_state -- --nocapture` retry passed at 10.27 ms after the GPU suite finished. The `lx-app` run verified all 113 corpus input hashes before and after.
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-dtbridge --no-fail-fast -- --test-threads=1` completed with 13 passed. The two stock full renders (Leica M10 and Nikon D750) had zero RGB difference against the pinned CLI. All 113 corpus input hashes matched before and after.
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --no-fail-fast -- --test-threads=1` hit the 590-second watchdog during `gpu_twin`. The remaining targets were rerun with `-p lx-pipe --test gpu_twin` and `-p lx-pipe --test <target>` selections under the same test profile. The combined result was 84 passed, one failed and 21 pre-existing ignored tests. The only failure was the new RAW input gate on the two debug RAF panics. All 113 corpus hashes matched across the suite runs.

All Cargo invocations set `CARGO_BUILD_JOBS=4`. The workspace tests used `profile.test.package.lx-rawspeed.opt-level=3` and `profile.test.package.sha2.opt-level=3`, with debug overflow checks still enabled. GCC used the probe build script's workspace-local temporary directory. The app and bridge tests use offscreen or headless entry points. Logs and hash snapshots are under `target/p492`. The final SHA-256 check after all suite processes stopped matched all 113 original corpus files.

## Speed

These are aggregate decode wall times for the 77 matching inputs, including packing and metadata. Oracle timing is from the shipped loader in the probe. These runs overlapped other test and build work and give an indicative comparison. They do not measure Develop, Export, GPU processing, or a tuned speed gate.

| Workers | Shipped RawSpeed loader | Rust release adapter | Rust / shipped |
|---:|---:|---:|---:|
| 1 | 14.239 s | 21.059 s | 1.48× |
| 8 | 8.389 s | 18.025 s | 2.15× |

## Remaining work and blockers

- **App runtime decode and final Develop parity.** Import, preview, Develop and Export still ask the bridge for image IDs or renders. Darktable's `src/common/mipmap_cache.c:1003` internally calls `dt_imageio_open` on a full cache miss. The shipped bridge has no supported entry point to supply a decoded native image and its metadata to that cache. The native GPU graph accepts pixel buffers and explicit module state, but the app still obtains default history, presets and prefix renders from darktable. A native image record and render handoff covering those call sites is required before comparing final renders from the two decoders.
- **Reject-only fallback.** Canon CR3 and Sigma X3F need the LibRaw port. The fallback cannot be restricted until successful native loads serve the app render paths.
- **Debug-profile corpus parity.** The existing compressed Fujifilm decoder subtracts `1` from a zero `usize` column in `ports/lx-rawspeed/src/decoders/fuji_decompressor.rs:270`. Overflow checking panics before the intended wrapping index arithmetic. The corpus test treats this as a failure. The release run passed. The fix belongs in the separately owned RawSpeed decoder internals.
- **Real lossy DNG coverage.** The available corpora have no such camera files. The archive gate covers the synthetic cases only.
- **Speed and GPU gate.** The measured Rust release adapter is slower than the shipped CPU loader in both runs. App-level and GPU render timing depend on the native render handoff.
