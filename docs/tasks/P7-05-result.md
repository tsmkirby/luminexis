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

## Part 13 — Native route coverage and Export references

Native Develop now accepts origin-aligned scaled X-Trans ROIs by running the shipped algorithm's native counterpart at sensor scale before camera RGB resampling. The Bayer CPU pipeline passes the committed demosaic method through to the existing port, including the ported PPG, VNG4, LMMSE, and AMaZE cases. Filterless linear RAW Fit negotiates the sensor rectangle with Opposed Highlights and resamples after recovery. The port notes record the remaining X-Trans ROI and postprocessing restrictions.

JPEG, TIFF, PNG, and WebP use the Native source entry point shared by the app and diagnostic probe. JPEG pixels come from `lx-jpeg`. WebP uses the portable `image-webp` decoder through the locked `image` package. In Native mode the Library controller dispatches JPEG and TIFF fallback thumbnails through the worker, as it does for RAW thumbnails. Rendered thumbnails use the same linear Rec.2020-to-encoded-sRGB conversion in both renderer modes. Edited thumbnails keep the saved semantic state. Native Fit readback, sharpening, mask composition, and Loupe sharpening can use CPU processing after a GPU processing error. Loupe presentation still requires the offscreen or app presentation device.

The worker coverage test sends load, Library fallback thumbnail, edited Fit, edited thumbnail, before view, Loupe, and Export requests. It edits exposure, tone, colour, and rendering character through the real worker and checks that before view reproduces the baseline frame. It hashes each original and sidecar before and after dispatch. The `LX_TEST_FORBID_DTBRIDGE` switch terminates the isolated process on an attempted bridge setup or request, including calls that would otherwise return a recoverable error. The current gate selects Native explicitly. `LX_NATIVE_ROUTE_MANIFEST` takes a newline-delimited file of additional paths for corpus sweeps. Oracle code runs in separate processes with the tripwire unset.

The four-package release build's negative control exited with code **86** when `LX_TEST_FORBID_DTBRIDGE=1` and `LX_PIPELINE=bridge` intentionally requested Bridge initialization. Its worker test passed on the Nikon D750, Fujifilm X-T5, and four generated rasters. It also rendered all four comparison tiles on each source, for **66** render results across the six files. The Library controller test verified that Native JPEG and TIFF thumbnails dispatch through the worker. A local inventory found 159 RAW files in the shared corpus.

The packed Develop probe compared dimensions and RGBA hashes against the existing S4 test shim with `P705_THREADS` reporting `1/1/1`. At both one and eight Native workers, the Nikon D750 stock, Fujifilm X-T5 stock, and D750 with explicit PPG and LMMSE v6 histories matched exactly at Fit and full size. The Canon EOS 50D mRAW returned matching dimensions and history fields at both sizes, with different pixel hashes from the oracle. Its Native hashes were identical at one and eight workers.

The first raster probe matched all five full frames and exposed five mismatched Fit frames. Native now carries Lab through the raster prelude when no active operation needs RGB. The rebuilt app matched all **10** packed raster frames at both worker counts for JPEG, PNG, TIFF, lossless WebP and lossy WebP. The RAW and raster probes hashed originals and inputs before and after each comparison. Evidence is in `develop-parity.jsonl` and `develop-raster-final.jsonl` under the Part 13 target directory.

### Export replay

`bench/p705_export_replay.py` regenerated all **262** missing P6-07 references with the S4 darktable 5.6.2 CLI, explicit `--threads 1`, and OpenCL disabled. The replay ran all **100** source cases. Native reproduced the **10** historical loader rejections and generated **630** outputs from the remaining 90 sources. The proof contains source, reference and Native SHA-256 values for the output pairs. The runner also checked the original sidecar and both explicit XMPs before and after each case. The historic archive stayed read-only.

| Format | Compared | Regenerated | Within existing ceiling | Exact RGB | Peak error | Existing ceiling |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| JPEG | 90 | 0 | 90 | 90 | 0 | 14 codes |
| PNG8 | 90 | 0 | 90 | 90 | 0 | 1 code |
| PNG16 | 90 | 0 | 90 | 90 | 0 | 1 code |
| TIFF8 | 90 | 89 | 86 | 68 | 67 codes | 1 code |
| TIFF16 | 90 | 0 | 90 | 89 | 1 code | 1 code |
| TIFF32 | 90 | 83 | 74 | 51 | `0.25962645` | `2.0862e-6` |
| TIFF32, 2048 px | 90 | 90 | 63 | 48 | `0.49395752` | `7.7486e-7` |

All **368** historical archive pairs passed. **215 of 262** regenerated pairs passed at the same ceilings. The largest TIFF8 and full-float errors were on the Pentax K-5 II s, which matched every available historical pair. Its maker-note bytes are `1 0 0 0` under Exiv2. Native Export's P6-07 compatibility parser reads the first byte as a +1 EV bias. The shipped CLI links Exiv2 0.28 and darktable reads the tag through `dataArea()` in that branch. The actual exposure commits still need a paired trace. The Sinarback eVolution 75 matched all six full-resolution comparisons and differed at 9,414,152 RGB samples in its resized float TIFF. Its first divergent ROI still needs to be located through orientation and Finalscale. The Canon A640 also failed both fresh float comparisons. P6-07 isolated nondeterminism on the A640 to Opposed Highlights in the eight-worker reference. Native Export still simulates that eight-worker reduction.

The replay retained all 90 regenerated 2048 px TIFFs, 3,113,379,490 bytes, at `D:/Dev-temp/luminexis/P7-05/target/part13/export/dt/tiff32-2048`. It compared the other 172 regenerated TIFFs one case at a time and removed them after hashing and comparison to stay within the output budget. `comparison.jsonl` records all 700 outcomes and `--case NNN` reproduces individual references. The linked S4 and staged `libdarktable.dll` hashes matched at `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The initial two-case pilot exposed Windows backslashes in the CLI output argument. The complete rerun used slash-separated paths and generated all references successfully.

```powershell
$evidence = 'D:/Dev-temp/luminexis/P7-05/target/part13'
$env:PATH = 'C:/msys64/ucrt64/bin;' + $env:PATH
& C:/msys64/ucrt64/bin/python.exe -B bench/p705_export_replay.py `
  --darktable-cli C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/darktable-cli.exe `
  --examples D:/Dev-temp/luminexis/P7-05/target/release/examples `
  --archive C:/Dev/LUMINEXIS_data/export-oracle-p607 `
  --corpus C:/Dev/LUMINEXIS_data/corpus --output "$evidence/export" --jobs 2
```

### Remaining non-test compile-time dependencies and replacements

- `lx-app/Cargo.toml` still links `lx-dtbridge`. `worker.rs` retains runtime preparation, the optional `Engine` session, Bridge load and semantic history operations, Bridge Fit and Loupe, thumbnail and slideshow requests, and export dispatch. Their replacements are the Native worker session, `native::Document`, `lx_history::History`, Native CPU rendering with Vulkan where admitted, and the Native Export renderer. `worker/hybrid.rs` retains the Bridge prefix tap, swap hooks, and ungraded/graded source paths. Replace them with Native history admission, native checkpoints and direct Lab grading. `worker/pipeline_probe.rs` retains its explicit `LX_PIPELINE=bridge` diagnostic backend, which belongs in an oracle-only tool.
- `lx-app/src/export/render.rs` and the export module's public Bridge render entry point retain `Engine`, `ImageId`, `ExportSize`, and a Color Output swap. Replace the runtime entry point with `render_native_export` and Native metadata and export-local exposure bias. `lx-app/examples/export_fixture.rs` can retain the Bridge checks in the oracle harness. `lx-app/examples/xtrans_develop.rs` can use the Native pipeline probe and history operations for its Develop replay.
- `lx-library/Cargo.toml` and `src/thumbnails.rs` retain `ThumbnailRenderer for lx_dtbridge::Engine`. Remove the Bridge implementation in WP6. The app already provides the renderer request used by `ThumbnailCache`. Supply any Bridge-specific renderer implementation from the library test harness.
- `lx-pipe/Cargo.toml` and `src/lib.rs` retain the production swap adapters built on `Engine`, `ProcessArgs`, and `ProcessOutcome`. Native CPU stages and GPU dispatch replace the app's callers. `examples/gpu_bench.rs` and `examples/gpu_bench_rawside.rs` can use Native timing and checkpoints with an isolated Bridge oracle for the reference measurement.
- The workspace still lists `lx-dtbridge` as a member. Its `bench_slider` and `bench_preview` examples and the standalone `bench/bridge_bench` crate own Bridge benchmark binaries. Keep those with the oracle tooling or migrate their app-facing timing to the Native probe. `lx-semantic` and `lx-chroma` use `lx-dtbridge` only as a development dependency. `worker/calibration.rs` and `worker/advice_audit.rs` compile only in app tests. `lx-grade` has no direct manifest dependency on the bridge.

### Speed

The forced-Native offscreen suite measured these app-level timings. Capture sharpening and slideshow used their existing performance gates. The cold and seeded darktable OpenCL timings in this result come from Part 11.

| Workload | Samples | Median | p95 | Existing p95 ceiling |
| --- | ---: | ---: | ---: | ---: |
| GreyCard defringe Fit, 1024 × 640 | 20 | 103.11 ms | 114.84 ms | Timing reported |
| Capture sharpening Fit | 20 | 6.35 ms | 7.58 ms | 150 ms |
| Slideshow crossfade, 1920 × 1080 | 145 | 0.521 ms | 0.953 ms | 16.67 ms |

Packed Develop probe render-entry times in milliseconds. The full render followed Fit in the same process. Native used eight workers and the shipped CPU reference used one. These are individual samples from the shared test host.

| Source and history | Shipped CPU Fit / full | Native CPU Fit / full |
| --- | ---: | ---: |
| Nikon D750 stock | 1,325 / 4,187 | 631 / 975 |
| Fujifilm X-T5 stock | 4,559 / 8,528 | 1,044 / 1,884 |
| Nikon D750 PPG | 1,915 / 4,858 | 660 / 1,118 |
| Nikon D750 LMMSE | 1,937 / 4,903 | 1,370 / 1,815 |

### Release verification

The four-package release build completed in 3m 56s. The four package suites ran 68 binaries with one test thread and eight render workers. The app harness selected Native and the explicit Bridge oracle tests kept their own renderer selection.

| Package | Passed | Failed | Existing ignores |
| --- | ---: | ---: | ---: |
| lx-app | 98 | 0 | 17 |
| lx-library | 31 | 0 | 0 |
| lx-pipe | 115 | 0 | 22 |
| lx-semantic | 34 | 0 | 0 |

```powershell
$env:CARGO_TARGET_DIR = 'D:/Dev-temp/luminexis/P7-05/target'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
$env:QT_QPA_PLATFORM = 'offscreen'
$evidence = "$env:CARGO_TARGET_DIR/part13"
$py = 'C:/msys64/ucrt64/bin/python.exe'
cargo test --offline --locked --release -p lx-app -p lx-library -p lx-pipe -p lx-semantic `
  --no-run --message-format=json > "$evidence/final-build.jsonl"
& $py -B "$evidence/suite.py" native
& $py -B ../tools/p705_source_audit.py
```

These commands ran from `luminexis/`. The suite driver runs every executable with `--test-threads=1` and limits each invocation to 590 seconds. All four Cargo doctest commands succeeded with the same release, offline and single-thread options. The build and doctests used temporary GCC directories on D. The suite verified 7,844 protected SHA-256 hashes before and after execution. The shared `dtbridge.dll` retained SHA-256 `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`. The source audit passed across 12 files.

The four-package run preceded the last raster Fit colour-space correction. After that correction, the app and pipe rebuilt in 3m 23s. The raster oracle probe passed and a focused rerun passed **67 app tests** across six binaries with seven existing ignores and 7,844 protected hashes. This included the worker gate, Library, edit sync, Loupe, rendering comparison and read-only controls. The final code also passed the read-only controls test on Native Vulkan in 2.29 s, with the bridge tripwire on and `LX_RUNTIME` pointing at an unavailable location. That test asserts a GPU-produced Bayer Fit frame before rendering thumbnails and Export.

```powershell
cargo test --offline --locked --release -p lx-app -p lx-pipe --tests `
  --no-run --message-format=json > "$evidence/final-build.jsonl"
& $py -B "$evidence/develop_raster_probe.py"
& $py -B "$evidence/suite.py" native lx_app library edit_sync rendering loupe masks_native_controls
```

### Promotion blockers

- The Native worker gate needs the full corpus and audit route matrix, including actual GPU error injection, native hybrid admission and checkpoints, harmony, and Native Mixer Auto. The current smoke gate exercises dispatch and checks for Bridge calls. The packed-frame differential comparisons remain separate.
- Exact raster parity still needs a wider oracle matrix with embedded profiles, scaled inputs, orientation, alternate lossy and lossless WebP samples, and higher bit depths. Native defaults currently classify decoded rasters as LDR and do not derive PNG cICP or EXIF color-space defaults.
- Native still rejects X3F before reading its history. The audit requires the shipped loader's import/history outcome even for files without a full buffer. Other known CPU gaps include DNG embedded GainMap, Bayer full-image green equilibration, four-colour Bayer conversion, crop and rotated lens combinations, and X-Trans demosaic capture sharpening and color smoothing.
- Canon EOS 50D mRAW needs packed stage comparisons through linear Opposed Highlights and the subsequent resampler. The first mismatch was not localized by the frame-and-history probe.
- Keep the Bridge default until the full route gate and unchanged Export comparisons pass. The Windows bridge crate still has a non-Windows compile error. The macOS/Metal build needs the WP6 dependency split and a macOS validation environment. Part 13 adds no Windows-only dependency.

### Evidence and cleanup

Evidence is under `D:/Dev-temp/luminexis/P7-05/target/part13`. `cargo clean --offline --release` removed 7,828 generated files totaling 7.6 GiB. Temporary Export outputs and the duplicate X-T5 reference were removed. PowerShell's `[System.IO.Directory]::Delete` reported “Access is denied” for the empty directory `D:/Dev-temp/luminexis/P7-05/target/part13/gcc-tmp/Intel`. The redirected `target/` finished at **3,570,600,609 bytes (3.33 GiB)**, including all 90 retained TIFFs. The checkout's root `target/` measured **5,914,802,331 bytes (5.51 GiB)** and `luminexis/target/` measured **456,633,284 bytes (0.43 GiB)**.

### Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Six smoke sources passed 66 bridge-forbidden worker renders. Selected X-Trans, nonstandard Bayer and raster frames matched the packed oracle. All 262 missing Export references were regenerated, with 47 comparisons still over the existing ceilings. |

### Proposed README text

The Native renderer supports Develop Fit and full-resolution Loupe for supported Bayer and X-Trans RAWs, JPEG, TIFF, PNG and WebP. Bridge is the default renderer while the remaining corpus comparisons are validated.
