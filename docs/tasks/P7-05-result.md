# P7-05 Native pipeline, part 11

## Read-only source regression

The Windows failure occurred in `lx_dtbridge::engine::copy_into_cache` at `fs::copy(src, &dst)`. The destination was an existing `cache/lx-imports/1/Native local adjustments.rw2`. Windows preserved the read-only attribute when the previous Bridge session staged the RAW. The next session reset the import counter and tried to overwrite that cache file. The load failure displayed the original pathname.

A standalone Rust trace read the 3,298,304-byte source successfully, copied it into a fresh cache slot, and reproduced error 5 on both a second copy and a direct create at the occupied destination. The archived pre-fix Bridge executable loaded the Panasonic RAW on its first process run and reported error 5 on its second run using the same cache. The corpus RAW retained SHA-256 `c24a103e579089ef845c347e08b7e969f574a1c9efdfde54af51f2e1a4fc0900`.

Bridge now opens originals with `File::open` and streams into a newly created file in an exclusive temporary cache directory. The engine retains successful imports through shutdown. Embedded-thumbnail extraction also streams the source into a disposable copy before invoking Exiv2 extraction. The Native decoder and Export metadata readers continue to use read-only source handles.

The regression holds a Windows read-sharing handle during Develop load, library thumbnails, edited thumbnails, embedded previews and Export frame reads. It covers unmasked and masked edits, seeds the stale cache slot, and checks hashes, read-only attributes and the source directory afterward. The drawn-mask workflow holds the sharing handle through export publication. Each Bridge test owns a process. The first combined run exposed darktable's existing GLib signal-registration conflict during a second engine initialization in the same process, which the test now avoids using the existing subprocess helper. The exact release command passed both tests with the stale slot present.

The source audit covers 12 load and export files. It flags unaudited write-mode opens, mutations and process launch sites in those files. The Bridge-specific preview regression keeps its Bridge assertions even when invoked within the forced Native suite.

## Vulkan Develop and parity

`LX_TEST_RENDER_ENGINE=native-vulkan` selects the Vulkan device and runs eligible Bayer Fit, before and full-resolution Loupe frames through the native GPU graph. Upload and Fit caches belong to the decoded document. Native CPU rendering covers unsupported histories and operations that require the earlier Lab grading, sharpening or mask boundaries. Export remains on its qualified CPU graph.

- The archived P7-06 replay passed **48/48** frames at each of one and eight workers. CPU output matched every packed reference bit for bit. Vulkan peaked at **`6.765127e-6`** against the original `1e-5` ceiling. Each backend was invariant across worker counts for all 48 hashes.
- The integrated Develop replay compared stock, exposure and undo Fit frames for four cameras at each worker count. All **24/24** CPU/Vulkan comparisons passed at `1e-5`. The peak was **`1.3113022e-6`**, and both backends produced the same hashes at one and eight workers. The Vulkan run required a GPU-produced frame and used an unavailable Bridge runtime path.
- The offscreen Export workflow, Loupe interaction and both read-only source tests passed under Native Vulkan with the Bridge runtime unavailable. A separate full-resolution Loupe trace observed Vulkan graph renders for both stock and edited Nikon D750 frames at **6032 × 4032**, including the offscreen texture update.

## Release suite evidence

| Engine | Package | Passed | Failed | Existing ignores |
| --- | --- | ---: | ---: | ---: |
| Bridge | lx-app | 90 | 0 | 17 |
| Bridge | lx-pipe | 113 | 0 | 22 |
| Bridge | lx-library | 25 | 0 | 0 |
| Bridge | lx-semantic | 30 | 0 | 0 |
| Bridge | lx-history | 8 | 0 | 0 |
| Forced Native, measured-load rerun | lx-app | 90 | 0 | 17 |
| Native Vulkan, targeted | lx-app | 4 | 0 | 0 |

The five Bridge doctest commands and the forced Native app doctest exited successfully. Each complete suite verified 7,681 protected SHA-256 hashes. The two RAW loader tests used existing, hash-verified oracle executables copied into the location those tests expect. The shared `dtbridge.dll` retained SHA-256 `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

The first Native run passed 89 tests. Slideshow cross-fade measured 19.124 ms p95 against the existing 16.67 ms budget, and an immediate focused run measured 33.163 ms. An attempt to use the existing load-control hook reached its wait limit with sustained host CPU saturation. The final full Native rerun acknowledged the slideshow measurement window at 21.1% CPU and 14% GPU load and passed with the original assertions.

Commands ran from `luminexis/` with `CARGO_BUILD_JOBS=4`, `CARGO_INCREMENTAL=0`, the Cargo target and intermediate build paths on D, and offscreen rendering. The evidence directory below contains the test driver and per-binary logs. The driver runs Cargo's release test executables with `--test-threads=1` and preserves all existing ignores.

```powershell
$env:CARGO_TARGET_DIR = 'D:/Dev-temp/luminexis/P7-05/target'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
$env:QT_QPA_PLATFORM = 'offscreen'
$evidence = "$env:CARGO_TARGET_DIR/part11"
$py = 'C:/msys64/ucrt64/bin/python.exe'
cargo test --offline --release -p lx-app --test masks_native_controls -- --test-threads=1
cargo test --offline --locked --release -p lx-app -p lx-pipe -p lx-library -p lx-semantic -p lx-history --tests --no-run --message-format=json > "$evidence/final-build.jsonl"
& $py -B ../tools/p705_source_audit.py
& $py -B "$evidence/suite.py" bridge
& $py -B "$evidence/quiet_native.py"
& $py -B "$evidence/suite.py" native-vulkan masks_native_controls loupe export_workflow
& $py -B "$evidence/develop_parity.py"
& $py -B "$evidence/parity.py" parity
cargo build --offline --locked --release -p lx-app --example export_fixture --example export_compare
& $py -B "$evidence/export_replay.py"
& $py -B "$evidence/export_focused.py"
& $py -B "$evidence/parity.py" timing
& $py -B "$evidence/speed_seeded.py" timing
```

## Integrated Export replay

All 100 P6-07 source cases ran with the existing format ceilings. Native produced seven outputs for each of 90 sources and reproduced the ten historical loader rejections. All **368 available archive comparisons** passed. The fixture runner hashed each source and sidecar before and after rendering, and the replay verified the archived reference before and after comparison.

| Format | Native outputs | Archived pairs | Exact pairs | Peak error | Original ceiling |
| --- | ---: | ---: | ---: | ---: | ---: |
| JPEG | 90 | 90 | 90 | 0 | 14 codes |
| PNG8 | 90 | 90 | 90 | 0 | 1 code |
| PNG16 | 90 | 90 | 90 | 0 | 1 code |
| TIFF8 | 90 | 1 | 1 | 0 | 1 code |
| TIFF16 | 90 | 90 | 89 | 1 code | 1 code |
| TIFF32 | 90 | 7 | 6 | `5.960465e-7` | `2.0862e-6` |
| TIFF32, 2048 px | 90 | 0 | 0 | — | `7.7486e-7` |

Four RGB samples differed by one TIFF16 code on the Olympus E-10. Forty-eight TIFF32 samples differed on the Canon EOS 50D mRAW. The focused Panasonic LX7 replay matched fresh Bridge renders exactly in TIFF8, TIFF16, TIFF32 and the 2048 px float output. All three JPEG metadata modes embedded ICC, and the source-derived XMP field appeared only in the All mode. The export unit suite also verified metadata, ICC, and float TIFF readback of values below zero and above one. The focused loader case reproduced the Nikon Z8 8-bit NEF decoder rejection before publication.

## Speed

Median milliseconds across Canon R6 CR3, Nikon D750 NEF, Leica M10 DNG and Nikon Z6 II NEF. The probe used eight workers and 1600 × 1600 Fit bounds. The first Fit and full-first values use separate processes. Entry timing ends at the returned linear frame. Startup timing includes decode and setup.

| Engine and cache | Fit entry | Full-first entry | Fit startup | Full-first startup | Repeat Fit | Repeat full |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Native Vulkan, empty app cache | 327.435 | 547.258 | 539.319 | 751.775 | 0.120 | 316.955 |
| Native Vulkan, seeded app cache | 145.977 | 400.947 | 370.222 | 646.022 | 0.104 | 320.416 |
| Darktable 5.6.2 OpenCL, empty kernel cache | 496.627 | 765.447 | 60,509.216 | 71,247.195 | 19.575 | 434.237 |
| Darktable 5.6.2 OpenCL, verified seeded kernel cache | 506.591 | 680.264 | 9,096.208 | 8,463.916 | 27.892 | 476.499 |

The inherited OpenCL seed directory contained no kernel files. The OpenCL rows initially labelled seeded in `speed.log` therefore measured empty caches. The verified seeded run copied the 42 kernel files per device generated by the empty-cache run. Both OpenCL series used the existing private oracle and confirmed NVIDIA device execution. Host load varied between the series. Seeded Native also beat the archived quiet Part 10 OpenCL medians of 255.280 ms Fit and 737.068 ms full-first.

In the integrated Develop worker at eight threads, median stock load-to-Fit was 1,629.980 ms on Native CPU and 1,387.758 ms on Native Vulkan. The corresponding worker render medians were 1,143.188 ms and 764.055 ms. This run used the offscreen viewport's Fit size.

## Remaining promotion items

- Full Vulkan coverage in Develop still needs graph support and parity for X-Trans and raster sources, nonstandard Bayer histories, and Lab grading, sharpening and general per-instance masks. Drawn-mask registration through lens correction, Rotate Pixels and crop remains open.
- The archived Export matrix is missing 262 of the 630 historical reference outputs, including all 90 2048 px float TIFFs. Full archived equivalence needs those references restored or regenerated with the shipped oracle. The ten historical decoder rejects also remain without pipeline output.
- Production promotion and Bridge removal depend on closing the unsupported render routes and completing the remaining oracle comparisons. Bridge remains the default engine.

## Evidence and cleanup

Logs, SHA-256 snapshots, replay scripts and the Export comparison CSV are in `D:/Dev-temp/luminexis/P7-05/target/part11`. Full-frame comparison dumps and temporary encoded outputs were removed during replay. `cargo clean --offline --release --target-dir D:/Dev-temp/luminexis/P7-05/target` removed 8,006 generated build files. Automatic approval review rejected the filesystem commands for the remaining diagnostic binaries and cache folders with `blocked by policy`. The redirected `target/` finished at **428,107,827 bytes (0.40 GiB)**. The checkout's `target/` finished at **5,914,802,331 bytes (5.51 GiB)**.

## Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Read-only originals pass the Bridge and Native release suites. Eligible Bayer Develop Fit and Loupe frames use Vulkan offscreen. Vulkan passed all 48 archived frames at both worker counts, and Native Export passed all 368 available archived comparisons. |

## Proposed README text

LUMINEXIS reads original photos without write access. The offscreen Native Vulkan renderer supports eligible Bayer RAWs in Develop Fit and full-resolution Loupe. Native CPU rendering covers additional edit histories and Export. Bridge remains the default renderer.

## Part 12 - Merge resolution

The five source conflicts were resolved. The worker continues to route Native renders and per-instance masks through the existing Native document. Bridge and Native apply GreyCard defringe in Develop, Loupe, edited thumbnails, and exports. The Native hue picker samples the image before defringe. Bridge Fit keeps its GPU mask path when defringe is inactive. The AI consent and inference children use separate catalogues and retain their assertions. Main's sharpening amount of 40 and the existing legacy-edit regression remain in place.

Test scratch uses `LX_TEST_SCRATCH` when set, followed by `CARGO_TARGET_DIR/test-tmp` and the workspace fallback. Windows normalizes the scratch root before shell file operations. `run_isolated_with` still configures isolated child processes. The drawn-mask test retains its `LX_DATA` fallback.

On Windows, the tests still hold read-sharing handles that deny write and delete access. On macOS the portable checks use read-only permissions and SHA-256 comparisons. The Exiv2 test defaults to `exiv2` on the macOS PATH, and AI inference uses the configured model store and the platform ONNX Runtime library, `libonnxruntime.dylib` on macOS.

### Verification

| Mode | Package | Passed | Failed | Existing ignores |
| --- | --- | ---: | ---: | ---: |
| Bridge, final app rerun | lx-app | 92 | 0 | 17 |
| Forced Native, final app rerun | lx-app | 92 | 0 | 17 |
| Bridge and native pipeline fixtures | lx-pipe | 115 | 0 | 22 |
| Semantic and Bridge engine controls | lx-semantic | 32 | 0 | 0 |

The initial forced Native run passed 89 tests and failed three exact-pixel assertions in photo interaction, rendering comparison, and advice strength. Preview readback used CPU sharpening while the committed canvas used GPU sharpening at the new default amount. Native comparison tiles, advice verification, and advice strength now share the canvas sharpening stage. The three focused regressions and both full app reruns passed with the original assertions. The read-only regressions and AI consent and inference test passed in both app modes. The four defringe GPU twin cases passed with a worst residual of `4.7683716e-7` against the existing `1e-5` ceiling.

The source-path audit passed across 12 files. The doctest commands succeeded for the three packages and for the Native app run. Each suite verified 7,844 protected SHA-256 hashes before and after execution, including the original RAWs and the shared `dtbridge.dll`. The bridge SHA-256 remained `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

Commands ran from `luminexis/` unless otherwise noted. Both Cargo build paths used `D:/Dev-temp/luminexis/P7-05/target`. The offscreen harness used one test thread and eight render workers. `TMP`, `TEMP`, and `TMPDIR` pointed at `target/part12/gcc-tmp` for the release builds. The cold build took 10m 54s. Its wrapper reached the 590-second cap and Windows denied the `taskkill` request. The compiler stayed active and finished. The rebuild after the readback fix took 3m 32s.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_TARGET_DIR = 'D:/Dev-temp/luminexis/P7-05/target'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
$env:QT_QPA_PLATFORM = 'offscreen'
$evidence = "$env:CARGO_TARGET_DIR/part12"
$py = 'C:/msys64/ucrt64/bin/python.exe'
cargo test --offline --locked --release -p lx-app -p lx-pipe -p lx-semantic --tests --no-run --message-format=json > "$evidence/final-build.jsonl"
& $py -B ../tools/p705_source_audit.py
& $py -B "$evidence/suite.py" bridge
& $py -B "$evidence/suite.py" native
$env:LX_SUITE_RUN_SUFFIX = '-readback'
& $py -B "$evidence/suite.py" native photo rendering strength
& $py -B "$evidence/suite.py" native
& $py -B "$evidence/suite.py" bridge-app
```

The same build command was used for both builds. The harness reads Cargo's executable list, runs each binary with `--test-threads=1 --nocapture`, sets `LX_TEST_RENDER_ENGINE=native` for Native runs, and uses `cargo test --offline --locked --release -p <package> --doc -- --test-threads=1` for doctests. It isolates test catalogues, data, and scratch on D. Logs and protected-input manifests are under `D:/Dev-temp/luminexis/P7-05/target/part12`.

### Speed

Milliseconds from the final offscreen app runs. The Part 11 section contains the seeded darktable 5.6.2 OpenCL replay and the one- and eight-worker Vulkan parity evidence.

| Workload | Samples | Bridge median / p95 | Forced Native median / p95 | Existing ceiling |
| --- | ---: | ---: | ---: | ---: |
| GreyCard defringe Fit, 1024 × 640 | 20 | 43.87 / 48.36 | 93.64 / 113.89 | Timing reported |
| Capture sharpening Fit | 20 | 5.29 / 6.46 | 4.39 / 6.28 | 150 ms p95 |
| Slideshow crossfade, 1920 × 1080 | 145 | 0.527 / 2.062 | 0.395 / 1.357 | 16.67 ms p95 |
| Native local adjustment drag | 5 | 1175.28 median | 1086.99 median | Timing reported |

The pipeline defringe twin measured 18.53 ms CPU median and 27.31 ms GPU median across five warm samples at 1600 × 1000. In the app, Native defringe renders a fresh base for live edits. Bridge Fit reuses its base when the edit permits.

### Evidence and cleanup

The Part 12 logs, commands, and hash manifests are under `D:/Dev-temp/luminexis/P7-05/target/part12`. Release cleanup removed 7,205 generated files (6.1 GiB). The GCC temporary directory and the three retained failure scratch directories were removed after verification. The redirected `target/` finished at **443,798,959 bytes (0.41 GiB)**. The checkout's pre-existing `target/` measured **5,914,802,331 bytes (5.51 GiB)**.

### Remaining items

- The merge index and commit are pending. The no-git rule forbids staging and committing. Suggested merge title is `Merge main into p705-native-pipeline and preserve Native rendering`.
- The separate macOS/Metal build needs a macOS toolchain and the platform test fixtures.

### Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Resolved the source merge. Windows Bridge and Native each passed 92 app tests. Read-only imports, GreyCard defringe, AI masks, and default sharpening passed the integration checks. macOS/Metal validation is pending. |

### Proposed README text

LUMINEXIS reads original photos without write access. Develop supports GreyCard defringe with Native rendering and the Bridge renderer. New edits default to a sharpening amount of 40.
