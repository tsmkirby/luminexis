# P5-32 result

## Changes

- **App test process and folders.** The offscreen cases start the exact test in a child process with a private `LX_DATA` and `LX_LIBRARY_STORE`. This isolates Slint platform state, bridge initialization and its environment changes, settings, catalogues, pipeline caches, latency logs, generated fixtures, and default screenshots. The history, export, panel, and sharpening cases keep their existing phase boundaries and use private roots for state they intentionally carry between phases. A failed isolated test retains its scratch folder for inspection.
- **Library, pipe, and semantic test state.** Library fixtures and catalogues live under `luminexis/target/test-tmp`. Semantic bridge cases and live pipe oracle swap cases have separate processes and private config and cache directories. The large GPU twin tests serialize GPU allocations and reuse the physical device, with a new graph and mutable buffers for every case. The corpus taps are immutable after capture in a private oracle session. The RAW loader helpers own their config, cache, and temporary folders. The RAW and LibRaw probes stream a framed header and the same pixel bytes directly to the test, keeping only one image payload in memory at a time. SPIR-V validator files use private scratch folders.
- **Completion waits and Windows capture writes.** Correctness waits in the app tests pump the original conditions for up to 480 seconds. Offscreen load errors now report the source and the app error, and wait expirations report the current render state. PNG tests capture the frame once and retry its file write only for Windows sharing or lock violations, using 10, 20, 40, 80, 160 and 320 ms delays. The same helper covers selected fixture and oracle writes and cleanup. Other I/O errors and image encoder errors still fail immediately. One raster test now detects channel disconnection directly, removing an ordering-dependent one-second observer.
- **Race fixes.** Library regrouping acquires the SQLite writer slot before reading the frames, avoiding an invalidated WAL read snapshot if a thumbnail writer commits between the read and update. Its regression test holds a second connection's writer slot and verifies that regrouping waits for it. The app validates thumbnail hashes as well as edit epochs when accepting completed work, so an edited thumbnail from before a reimport cannot replace the new photo's tile. A regression test covers the same photo ID with a changed hash and an advanced edit epoch. The app also discards a completed Before frame while a different photo is loading.
- **Timing and load.** The four latency gates keep their existing sample counts, timing boundaries, statistics, and comparisons. The stress runner pauses its CPU workers and drains its GPU worker for the timed windows, then waits for three observations below 70% host CPU and 55% GPU utilization before admitting a measurement. It logs CPU and GPU utilization in the admission window and during longer measurements. Correctness work outside those windows runs with CPU workers and a separate offscreen compute workload. The runner checks before and after SHA-256 hashes and watches for test commands that go ten minutes without output.

## Verification

Worktree `C:\Dev\LUMINEXIS-testiso`, branch `p532-test-isolation`. Commands use Cargo offline with `CARGO_BUILD_JOBS=4`, MSYS2 UCRT64 Python, and the existing staged darktable runtime and oracle executables.

```powershell
$env:CARGO_BUILD_JOBS = '4'
& ./ports/lx-rawspeed/oracle/build-dll.ps1 -Stream
& ./ports/lx-rawspeed/oracle/build-dll.ps1 -Stream -LibRaw
$env:CARGO_PROFILE_TEST_OPT_LEVEL = '2'
& C:/msys64/ucrt64/bin/python.exe tools/p532_stress.py --runs 5 --output target/p532/proof-stream
```

The runner invokes `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app -p lx-library -p lx-pipe -p lx-semantic --no-fail-fast -- --test-threads=4 --nocapture` at eight CPU workers. The optimized test profile retains debug assertions, including the RAW overflow gate. The Rust test harness reports the existing explicit ignores.

The exploratory run passed the colour-touch screenshot, edit-history restart, and menu tests. It caught a string-encoding change in the export test introduced during editing. The original exact expected string was restored. The run was stopped while the pipe Filmic tests were still producing output so the revised stress workload could take over. All 266 corpus and DLL hashes matched when the run stopped. The first build ran out of disk space writing Cargo artifacts under `luminexis/target/debug/build`. A workspace-scoped Cargo clean and a rebuild without debug symbols recovered it. The volume reached zero free bytes again during post-fix run 3. Removing 2.82 GB of this task?s unused unoptimized test executables restored space while the optimized tests continued.

The unoptimized test binaries compiled successfully. Three focused regressions passed from that build: stale edited thumbnails after reimport, malformed raster fallback, and regrouping with a second SQLite writer. The unoptimized sustained attempt was stopped while Cargo waited for the optimized build lock. Its source and DLL hashes matched.

Four focused app cases passed concurrently while the optimized build was running. The colour-touch screenshot, saved-history restart, menu, and export workflow all exited zero. All 266 source and DLL hashes matched around the group. Their logs are under `target/p532/*-focused.log`.

The unoptimized RAW integration binary ran `--exact native_raw_input_matches_shipped_loader --nocapture --test-threads=1` with both `LX_THREADS=OMP_NUM_THREADS=1` and `8`. Each invocation reported 77 exact decodes, 10 matching rejections, and zero differences across all 87 inputs. Both invocations checked 266 source and DLL paths before and after. The staged darktable 5.6.2 library SHA-256 was `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The bridge SHA-256 was `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

The first optimized load round passed 247 tests, with one failure and 39 existing ignores across the four crates. CPU utilization samples ranged from 85% to 100%, GPU utilization from 5% to 92%, and the load worker completed 90,411 synthetic GPU dispatches. All 266 source and DLL hashes matched. The single failure was the native RAW oracle's exit code 4 for four Canon files: PowerShot A610 CRW, PowerShot ELPH 180 CRW, EOS 50D sRAW1 CR2, and EOS 5D Mark III sRAW1 CR2. The old wrapper used that exit code for file I/O errors and for an unexpected missing pixel buffer, so the log does not establish which condition occurred. The test recorded 74 exact, 9 matching rejections, and four comparisons interrupted by the probe exit. The file-based and streaming wrappers subsequently agreed on all four outcomes, every compared metadata field, and 294,319,104 payload bytes from the three accepted inputs. Each of the four source hashes matched.

The two streaming executables are separate test artifacts under oracle target folders and use the same pinned library. Their build script directs GCC's TMP, TEMP, and TMPDIR to its workspace build directory. The sustained proof restarted after the transport fix. Two focused streaming runs used one and eight workers while the loaded suite was running. Both produced 77 exact decodes, 10 matching rejections, and zero differences. All 268 source, DLL, and probe hashes matched before and after each focused run.

Five consecutive post-fix runs exited zero with 1,240 passing test executions. Each run passed 248 tests: 83 app, 24 Library, 111 pipe, and 30 semantic. The harness reports 39 existing ignores per run. Each run reproduced 77 exact RAW decodes and 10 matching rejections, plus 12 exact CR3 and two expected X3F rejections at both worker counts. The debug assertion check completed all 87 RAW inputs.

All 268 hashes also agreed across runs. The load worker completed 633,425 GPU dispatches across the five runs. Host utilization samples cover the correctness workload. Logs and hash snapshots are under `target/p532/proof-stream`.

| Post-fix run | Passed | Failed | Existing ignores | Matching hashes | CPU | GPU | Synthetic GPU dispatches |
| --- | --- | --- | --- | --- | --- | --- | --- |
| [run-1](../../target/p532/proof-stream/run-1/cargo.log) | 248 | 0 | 39 | 268 | 84-100% | 5-99% | 103,733 |
| [run-2](../../target/p532/proof-stream/run-2/cargo.log) | 248 | 0 | 39 | 268 | 69-100% | 7-71% | 143,170 |
| [run-3](../../target/p532/proof-stream/run-3/cargo.log) | 248 | 0 | 39 | 268 | 55-100% | 8-52% | 124,284 |
| [run-4](../../target/p532/proof-stream/run-4/cargo.log) | 248 | 0 | 39 | 268 | 63-100% | 8-98% | 138,511 |
| [run-5](../../target/p532/proof-stream/run-5/cargo.log) | 248 | 0 | 39 | 268 | 67-100% | 6-48% | 123,727 |

## Speed table

Offscreen test p95 times in milliseconds on the RTX 4090. The test runner paused its load generators during each timing window.

| Gate | Threshold | run-1 | run-2 | run-3 | run-4 | run-5 |
| --- | --- | --- | --- | --- | --- | --- |
| Edit-history UI enqueue, 500 steps | <1 | 0.0079 | 0.0065 | 0.0032 | 0.0086 | 0.0070 |
| Reopen saved history, 501 states | <20 | 3.3702 | 2.9297 | 2.9118 | 5.1484 | 2.8760 |
| Sharpening Fit input through offscreen presentation, 20 changes | <=150 | 19.21 | 10.39 | 15.34 | 17.58 | 6.24 |
| Slideshow 1920x1080 cross-fade, 145 frames | <=1000/60 | 0.567 | 1.667 | 1.465 | 1.085 | 0.658 |

## Remaining items

- Windows Recycle Bin preflight returned `Access is denied. (0x80070005)` in this environment. The existing test verified the refusal and intact file and catalogue entry. Verifying successful recycle requires a session with access to the volume’s Recycle Bin.

No suite command reached the ten-minute stall watchdog.

## Proposed STATUS row

| P5-32 | App suite isolation and load resilience | Offscreen state and RAW oracle files are isolated. Catalogue regrouping and edited-thumbnail acceptance account for concurrent writes and source changes. Five consecutive default-suite runs passed under concurrent CPU and GPU load with the existing parity and latency thresholds. |

## Proposed README text

Offscreen tests use private catalogues, caches, and screenshot folders. The stress runner exercises the app and pipeline suites with concurrent CPU and GPU work, measures latency in quiet windows, and verifies source and oracle hashes after each run.

