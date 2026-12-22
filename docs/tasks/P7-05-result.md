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

## Part 14 — Promotion blockers

The Canon EOS 50D mRAW Develop Fit (1600 × 1065) and full-resolution (3272 × 2178) frames match the shipped darktable 5.6.2 probe bit for bit with one and eight Native workers. The packed Highlights output matches directly at full size and after the early resampler for Fit. Exposure, Color Input, the working-space transforms, Channel Mixer, Sigmoid and Color Output match in the paired stage traces. Native uses the Windows UCRT cube root and the accumulation order of the shipped linear Opposed kernel. Export partitions the linear reduction into eight fixed reference bands independently of the number of Native workers. On non-Windows builds the CPU path uses the portable cube root in the highlights port. Its macOS parity remains unverified.

The replay can regenerate missing TIFFs with the private stock S4 oracle and the application's P6-07 Export policy. That policy selects an eight-worker OpenMP team and the compatibility interpretation of Fujifilm and Pentax exposure metadata. The Part 13 CLI used one worker and Exiv2 0.28's default interpretation. The new mode confirms the oracle's effective team and applies the same explicit sharpen XMP. The shipped stock modules supply independent pixels, and both sides use the app's TIFF writer. The archived files still provide independent encoding references at the unchanged ceilings.

The Sinarback eVolution 75 trace requested a 4992 × 6665 input for its scaled 1533 × 2047 output and back-propagated an odd sensor-row origin through Flip. Native now phases the demosaic CFA at the requested input origin, after full-mosaic Highlights recovery. The GPU-capable pipeline probe reports the selected backend per frame and carries GPU setup or render errors into the CPU fallback record.

All seven Sinarback Export comparisons are RGB-exact after the CFA correction. The D750 probe selected Vulkan for Fit and full resolution. The Canon mRAW probe reported that the GPU graph requires a Bayer mosaic and returned the exact CPU frames. A second Canon run with `LX_GPU=off` returned the same two hashes and reported the disabled-GPU reason.

The Fujifilm X100T records automatic dynamic range 200. Darktable's current Exiv2 code applies +1 EV to that tag, and the P6-07 compatibility helper returned 0 EV. The Pentax K-5 II s records an Undefined maker-note value with bytes `1 0 0 0`. The compatibility helper returned +1 EV by reading the first formatted byte. The regenerated TIFF8 and both float TIFFs match exactly on both cameras under the app settings. This closes six failures attributable to the reference's exposure interpretation.

### Verification commands

```powershell
$out = 'D:/Dev-temp/luminexis/P7-05/target/part14'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_TARGET_DIR = 'D:/Dev-temp/luminexis/P7-05/target'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
$env:QT_QPA_PLATFORM = 'offscreen'
# From luminexis/, with TMP, TEMP and TMPDIR set to part14/gcc-tmp for the builds.
cargo build --offline --locked --release -p lx-app --bin lx-app --example export_fixture --example export_compare
cargo test --offline --locked --release -p lx-app -p lx-library -p lx-pipe -p lx-semantic --no-run --message-format=json
# From the checkout root.
& $py -B tools/p705_source_audit.py
& $py -B "$out/probe.py" mraw sinar gpu bias tripwire
& $py -B bench/p705_export_replay.py `
  --bridge-runtime C:/Dev/LUMINEXIS-bf5/target/p705/oracle/runtime-part4 `
  --examples "$env:CARGO_TARGET_DIR/release/examples" `
  --archive C:/Dev/LUMINEXIS_data/export-oracle-p607 `
  --corpus C:/Dev/LUMINEXIS_data/corpus --output "$out/export-audit" `
  --case 003 --case 008 --case 010 --case 014 --case 016 --case 019 --case 021 `
  --case 026 --case 028 --case 029 --case 040 --case 041 --case 047 --case 050 `
  --case 052 --case 053 --case 060 --case 062 --case 063 --case 064 --case 067 `
  --case 070 --case 071 --case 076 --case 077 --case 079 --case 086 --case 099
```

The cold build took 7m 01s and the four-package release test build took 4m 17s. The source audit passed across 12 files. The test build produced 71 test executables. The tripwire negative control deliberately selected Bridge and exited 86. The protected source, sidecar and DLL hashes matched before and after the focused probes. The private oracle's `libdarktable.dll` matched the shipped S4 SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`.

### Export comparison counts

The audit replayed the 27 sources with Part 13 failures plus the Canon 50D mRAW control. Of 196 comparisons, 195 passed and 189 were RGB-exact. All 114 available historical comparisons passed, with 113 exact. Of the 82 regenerated comparisons, 81 passed and 76 were exact.

- Cases 040 and 076 accounted for six failed TIFFs from the exposure metadata mismatch. The app-policy regeneration made all six exact.
- Case 062 accounted for one failed resized TIFF from the missing CFA phase adjustment. It is exact with the Native fix.
- The other 40 failed comparisons were on cases 003, 008, 010, 016, 019, 021, 026, 028, 029, 041, 047, 050, 052, 053, 060, 063, 064, 067, 070, 071, 077, 079, 086 and 099. With the app's eight-worker oracle, 37 were exact and two more passed at the existing ceilings. The Canon A640 resized TIFF peak was `5.96046447753906e-7`. The Olympus E-10 full-size float TIFF peak was `2.08616256713867e-6`.
- Nikon Z fc case 050 remained over the literal resized float ceiling. Its 542 differing samples had a peak of `7.748603820800781e-7` against `7.7486e-7`. The Olympus E-10 resized float TIFF was exact in the audit and had a peak of `1.549720764160156e-6` in the pilot at the same settings. Both observations are retained in the evidence.

The per-pair records and the complete old-to-new mapping are in `export-audit/comparison.jsonl` and `export-audit/part13-failures.tsv`. The audit did not replay the other 72 P6-07 cases.

Two additional stock-oracle repeats each on the E-10 and Z fc matched one another at both sizes in that run. Forcing just Highlights to one worker in the private diagnostic shim also produced exact repeats in both cases. A separate paired control disabled Highlights in the explicit test history and made both E-10 sizes and the full-size Z fc TIFF exact. The resized Z fc control hit Native's existing restriction on cropping a mosaic when Highlights is disabled. These controls were diagnostic and did not replace any reference. Results are in `e10-repeat.log`, `zfc-repeat.log` and `isolated-stages.log`.

### Remaining non-test Bridge dependencies for WP6

- `lx-app` links `lx-dtbridge`. Its worker and hybrid modules retain Bridge runtime preparation, source and history operations, preview and Loupe dispatch, thumbnail and slideshow rendering, and prefix taps and swaps. The explicit Bridge diagnostic in `worker/pipeline_probe.rs` should move with the oracle tools.
- Bridge Export remains callable from `lx-app/src/export/render.rs`. It uses Engine export, ExportSize and the Color Output swap. The bridge modes in `export_fixture` and `xtrans_develop` belong with reference tooling.
- `lx-library` links the Bridge `ThumbnailRenderer` implementation. `lx-pipe` links the process swap adapters, also used by its Bridge and GPU benchmark examples.
- `lx-dtbridge` is still a workspace member and its manifests are used by the Bridge benchmark tools. `lx-semantic` and `lx-chroma` link it as a development dependency. The calibration and advice audit worker modules compile only for tests.
- No new Windows-only dependency was added. The Windows UCRT cube-root import already existed and remains behind `cfg(windows)`. The portable CPU cube-root branch is available for macOS. The current Bridge crate's Windows compile restriction still blocks a macOS build before Metal validation.

### Speed

These are individual offscreen measurements on the shared host. Develop timings are render entry in milliseconds, and full followed Fit in each process. The mRAW stage traces include hashing inside the measured region. The Sinar resized measurement includes TIFF encoding for both renderers.

| Workload | Workers | Backend | Fit or full render | Full after Fit or resized TIFF |
| --- | ---: | --- | ---: | ---: |
| Canon EOS 50D mRAW Develop with traced stages | 1 | Shipped S4 CPU | 2,749.5 ms | 6,340.8 ms |
| Canon EOS 50D mRAW Develop with traced stages | 1 | Native CPU | 1,334.1 ms | 1,970.2 ms |
| Canon EOS 50D mRAW Develop with traced stages | 8 | Native CPU | 546.0 ms | 939.7 ms |
| Canon EOS 50D mRAW Develop after GPU admission failure | 8 | Native CPU | 287.3 ms | 326.8 ms |
| Nikon D750 Develop, cold app cache | 8 | Native Vulkan | 1,033.9 ms | 341.6 ms |
| Sinarback eVolution 75 Export | 8 | Shipped S4 CPU | 3,077 ms | 1,413 ms |
| Sinarback eVolution 75 Export | 8 | Native CPU | 1,678 ms | 2,204 ms |

The Sinar resized Export was slower than the corresponding S4 CPU run. Part 11 records the earlier seeded OpenCL comparison. Part 14 did not rerun that benchmark.

The D750 Vulkan twin matched the Native CPU frame within the existing `1e-5` ceiling. Its worst lane errors were `1.0728836e-6` in Fit and `1.1920929e-6` at full resolution, with zero samples outside the ceiling. Both packed dumps were removed after comparison.

### Worker route coverage

The release worker test ran with `LX_TEST_RENDER_ENGINE=native`, `LX_TEST_FORBID_DTBRIDGE=1`, an unavailable Bridge runtime, offscreen Vulkan presentation, and one test thread. It exercises Load, Library and edited thumbnails, edited Fit, Before, all four rendering comparison tiles, Loupe, and Export. `routes.py` feeds shards from the 159-path corpus inventory into `LX_NATIVE_ROUTE_MANIFEST` and hashes each source and sidecar before and after the subprocess. The worker test also hashes its inputs.

At eight render workers, the GFX100S and X-T5 completed in the first shard. The 570-second timeout terminated that subprocess during the Hasselblad X2D render, leaving the Hasselblad and Canon 250D incomplete. The same shard at one worker completed the smoke sources and reached the GFX100S before its own 570-second timeout. The four Canon CR3 inputs from the EOS R6, R6 Mark II, RP and EOS-1D X Mark III completed at both worker counts. Their shard, including the six smoke sources, took 182 seconds at eight workers and 460 seconds at one.

The bridge-forbidden import and history probe attempted all 159 corpus files at each worker count. At both counts it produced 134 stock histories and 25 decoder rejections. The rejections comprise the 10 historical P6-07 files, 10 Sigma X3F files, four Phase One IIQ RawFormat 5 files, and one unsupported Phase One H 25. The shipped Bridge probe produced stock histories for all 25 and reported a buffer or render error for each Fit and full request, for 50 route errors. This establishes the import/history mismatch even where neither renderer produced pixels. The import inventory does not certify the other render routes.

```powershell
$appTest = '<lx_app unit-test executable from part14/final-build.jsonl>'
& $py -B "$out/routes.py" $appTest --workers 8 --chunk 4 --batch 1 --batch 6
& $py -B "$out/routes.py" $appTest --workers 1 --chunk 4 --batch 1 --batch 6
& $py -B "$out/probe.py" disable-highlights gpu-parity inventory x3f-oracle reject-oracle
```

### Native-selected release verification

The initial Native-selected release run caught a Presence routing regression. Global Presence processing entered the GPU sharpening path even though the committed render required CPU processing. Fit, preview readback and Loupe now use the existing Native CPU route when Presence or a Native-only mask adjustment is active. The integration assertion that reported the error remains unchanged.

The initial run used `cargo test --offline --locked --release --no-run` for the four packages, then `suite.py native` to run the 71 resulting executables with `--test-threads=1`. It verified 7,844 protected hashes before and after the run. All four release doctest commands succeeded.

| Package | Passed | Failed | Existing ignores |
| --- | ---: | ---: | ---: |
| lx-app | 99 | 1 | 17 |
| lx-library | 31 | 0 | 0 |
| lx-pipe | 115 | 1 | 22 |
| lx-semantic | 37 | 0 | 0 |

The pipeline Presence twin had stopped before rendering because `P534_ORACLE_DIR` was unset. The original test passed on rerun with the existing P5-34 shipped OpenCL captures. All 18 fixture hashes were stable, and all six comparisons passed at the existing `1e-5` ceiling, with maximum error `5.9604645e-8`. The initial suite and this rerun selected Native explicitly where relevant. The Bridge default remains in effect.

The rebuild with the Presence routing fix passed all six focused app tests across `presence`, `rendering`, `loupe` and `masks_native_controls`. It again verified 7,844 protected hashes. The four-package run preceded this last app change. The focused rebuild and suites are recorded in `focused-build.jsonl` and `focused-native.log`.

```powershell
# From luminexis/, with CARGO_BUILD_JOBS=4 and the same redirected target and GCC scratch.
cargo test --offline --locked --release -p lx-app --test presence --test rendering --test loupe `
  --test masks_native_controls --no-run --message-format=json > "$out/focused-build.jsonl"
$env:LX_SUITE_BUILD_FILE = "$out/focused-build.jsonl"
$env:LX_SUITE_RUN_SUFFIX = '-presence-routing'
& $py -B "$out/suite.py" native presence rendering loupe masks_native_controls
& "$out/presence-twin.ps1"
```

### Evidence and cleanup

Evidence is in `D:/Dev-temp/luminexis/P7-05/target/part14`. `cargo clean --offline --release --target-dir D:/Dev-temp/luminexis/P7-05/target` removed 7,869 files totaling 7.7 GiB. The intermediate frame dumps, comparison exports and retained test scratch were removed. PowerShell `Remove-Item` reported access denied on `D:/Dev-temp/luminexis/P7-05/target/part14/gcc-tmp/Intel` during cleanup. The release builds completed using the redirected scratch path.

The redirected `target/` finished at **3,582,449,647 bytes (3.34 GiB)**, including the retained Part 13 references. The checkout's pre-existing root `target/` measured **5,914,802,331 bytes**, and its `luminexis/target/` measured **456,633,284 bytes**. The shared `dtbridge.dll` retained SHA-256 `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

### Remaining promotion items

- The Z fc resized float TIFF exceeds the unchanged ceiling. Localize the first mismatch with paired packed stages from the eight-worker Export pipe. The E-10 pilot also exceeded that ceiling and requires a reproducible reference policy before promotion.
- The full per-route corpus gate remains open. The high-resolution shard exceeded the 570-second cap at both worker counts. The 25 Native import failures also need route-specific outcomes against the shipped loader. The X3F fixtures first need a Native metadata-only import/history path or a full Foveon decode path to match the shipped app import behavior.
- Bridge remains the default. The promotion requires the corpus and Export gates, a GPU execution-error control in the real worker, and the four complete release suites under the new default. The macOS build follows the Bridge dependency split.

### Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Canon EOS 50D mRAW Fit and full frames match the shipped reference at one and eight workers. The targeted Export replay passed 46 of 47 previous failures at the existing ceilings. The corpus gate and Native default are pending. |

### Proposed README text

Native rendering matches the Canon EOS 50D mRAW reference at Fit and full resolution. Bridge remains the default renderer while Export and full-corpus route validation are completed.

## Part 15 — Bridge-free promotion

The worker now selects Native when no backend override is supplied. It records the selected render path and GPU use in frame information and logs Native CPU fallback with its reason when GPU initialization or execution fails. The explicit Vulkan path remains available. The conflict resolution retains the per-stage Fit cache, GPU capture sharpening for global Presence, and the mask-group Vulkan and CPU routes. Presence with Native mask history uses the appropriate mask compositor. Presence in Loupe stays on the CPU path pending a full-resolution GPU twin.

### Loader and history comparisons

The isolated oracle used the shipped darktable 5.6.2 library with SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. In `imageio/imageio.c`, the FOVb signature selects LibRaw and the IIQ signature selects RawSpeed. The shipped CMake cache has `ENABLE_X3FTOOLS=OFF`. The LibRaw image loader also requires a Bayer `raw_image`, while an X3F-enabled LibRaw supplies three-channel `color3_image`. Native opens the ten X3Fs with its LibRaw port and retains the interleaved sensor samples. The stock pixelpipe reports that it cannot provide pixels, consistent with the shipped reference.

RawSpeed returned unsupported feature for the four IIQ RawFormat 5 files and unsupported camera for the Phase One H 25. Those statuses do not enter the LibRaw fallback in the combined loader. Native retains the same RAW failures and makes the initial history available independently. The other ten historical rejects retain their original Native import errors.

The probe compared stock, tone, mixer, AgX and reset histories at one and eight workers. All 150 history snapshots for the ten X3Fs and five Phase One inputs matched, including row sequence, enable flags, and the recorded parameter bit patterns. Both backends rejected every stock and edited Fit and full pixel request for those 15 inputs. The ten historical files also produced no pixels in the oracle, which created a history before rejecting those render requests. Native retained the earlier rejection at import for those files. Each input and sidecar hash matched before and after each probe.

### Highlights diagnosis

The private Export shim logs the shipped stage hashes with the actual pixelpipe ROIs. The Z fc resized Export sends Highlights a `5600 × 3728` input and requests `5600 × 3727` from that stage. Raw Prepare and Temperature match between Native and all four oracle runs. The packed Temperature output begins with SHA-256 `6d415db913ddb588`. Highlights is the first mismatch. The oracle's two eight-worker runs produced `c8fe48c6a7250bda` and `aa8f2680615aa6ab` in that same ROI. Both one-worker runs produced `b65f4de8f0f0fbea`. Native produced `aa8f2680615aa6ab` with either physical worker count, and its packed Color Output matched the second eight-worker oracle.

The two eight-worker Z fc resized TIFFs differed at 542 RGB samples with a maximum error of `7.748603820800781e-7`. This is the same count and peak as the Part 14 residual. The two one-worker TIFFs matched bit for bit at both sizes. The regenerated resized reference is `serial-references/050-resized-f32.tif`, with the source, worker count and hashes next to it. Native output is bit-exact across its own worker counts. Against the regenerated one-worker reference, the Native resized output still has 953 differing RGB samples and a peak of `9.5367431640625e-7` at the unchanged `7.7486e-7` ceiling. The app still uses the fixed eight-band Export reduction retained for the other P6-07 references.

The E-10 also first diverges at Highlights after matching Raw Prepare and Temperature on the same `2256 × 1684` ROI. Its resized packed Highlights hash starts with `f1fd6ae340e1fa65` in both eight-worker oracle runs, `d55674909aeaccbf` in both one-worker oracle runs, and `f806f614b22c9c14` in both Native runs. The single-worker TIFFs matched each other bit for bit at both sizes. The Native resized peak reproduced the Part 14 pilot at `1.5497207641601563e-6` against the eight-worker oracle. It reached `0.0017837285995483398` against the regenerated one-worker reference at `serial-references/053-resized-f32.tif`. The E-10 Native original and resized TIFFs matched their Native twins bit for bit across worker counts. Both regenerated reference TIFFs remain in the verification directory. The archived P6-07 references and their ceilings are unchanged.

The Export replay regenerates missing resized float TIFF references for cases 050 and 053 with the one-worker oracle. Its generated reference rows record the worker count. It continues to use archived references where available and the eight-worker compatibility oracle for the other regenerated app-policy comparisons.

The standard replay passed 12 of 14 comparisons for these two cases. Both failures were the resized float TIFF comparisons. Each row records one reference worker and reproduces the peak measured in the paired stage run.

### Fit speed

The timings below came from the offscreen integration tests on the shared host. Exposure and sharpening drag report render time at 1169 × 782. Presence reports elapsed time from the live change through paint at the same Fit extent. The two timing boundaries differ. These are observed ranges, with no separate best-OpenCL benchmark in this run.

| Workload | Workers | Backend | Time |
| --- | ---: | --- | ---: |
| Nikon D750 exposure drag, sampled final steps | 8 | Native with Vulkan sharpening suffix | 87.7–91.5 ms |
| Nikon D750 sharpening-only drag, resident mapped input | 8 | Native with Vulkan sharpening suffix | 15.4–19.0 ms |
| Texture live change | 8 | Native CPU reference | 270.3–302.3 ms |
| Texture live change | 8 | Native with Vulkan sharpening suffix | 260.1–281.6 ms |
| Clarity live change | 8 | Native CPU reference | 108.1–120.3 ms |
| Clarity live change | 8 | Native with Vulkan sharpening suffix | 105.2–118.0 ms |
| Dehaze live change | 8 | Native CPU reference | 157.2–173.5 ms |
| Dehaze live change | 8 | Native with Vulkan sharpening suffix | 170.7–182.3 ms |
| Nikon D750 stock Fit / full probe | 8 | Native Vulkan | 940.7 / 320.8 ms |
| Canon 50D mRAW stock Fit / full probe | 8 | Native CPU fallback | 275.8 / 314.9 ms |

### Verification commands

The verification directory is `D:/Dev-temp/luminexis/P7-05/target/part15`. Each renderer and test executable ran offscreen. Cargo used four build jobs and the redirected target directory. The release runner used a single test thread, eight render workers, and the shipped OpenCL captures for the Presence twin.

```powershell
$out = 'D:/Dev-temp/luminexis/P7-05/target/part15'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$env:CARGO_TARGET_DIR = 'D:/Dev-temp/luminexis/P7-05/target'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
$env:QT_QPA_PLATFORM = 'offscreen'
# From luminexis/, with TMP, TEMP and TMPDIR scoped to $out/gcc-tmp for the builds.
cargo test --offline --locked --release -p lx-app -p lx-library -p lx-pipe -p lx-semantic --no-run --message-format=json > "$out/final-build.jsonl"
cargo build --offline --locked --release -p lx-app --bin lx-app --example export_fixture --example export_compare
# From the checkout root.
$env:P705_ORACLE_WORK = "$out/oracle"
& $py -B tools/p705_oracle.py build
& $py -B tools/p705_source_audit.py
& $py -B "$out/audit.py" imports
$env:P534_ORACLE_DIR = 'D:/Dev-temp/luminexis/P5-34/target/oracle'
& $py -B "$out/suite.py" default
& $py -B "$out/audit.py" export
& $py -B "$out/audit.py" gpu
& $py -B bench/p705_export_replay.py --examples "$env:CARGO_TARGET_DIR/release/examples" `
    --archive C:/Dev/LUMINEXIS_data/export-oracle-p607 --corpus C:/Dev/LUMINEXIS_data/corpus `
    --output "$out/replay" --bridge-runtime "$out/oracle/runtime" --case '050' --case '053'
```

### Release suites under the Native default

All 74 release test executables and the four release doctest commands passed. The runner left the renderer override unset. Tests specific to an explicit backend selected that backend themselves. Existing ignored tests retained their annotations. The before and after snapshots matched for all 7,989 protected inputs.

| Package | Passed | Failed | Existing ignores |
| --- | ---: | ---: | ---: |
| lx-app | 108 | 0 | 17 |
| lx-library | 31 | 0 | 0 |
| lx-pipe | 117 | 0 | 22 |
| lx-semantic | 37 | 0 | 0 |

The Fit cache test retained one RAW stage and one demosaic stage across the exposure drag. Its sharpening-only drag also retained the prefix and the existing GPU upload. The three mask group tests passed, including the shared GPU thumbnail path. The Presence integration test checked bit-exact global Fit against CPU and checked the CPU compositor for local and combined global-plus-local edits. The Presence pipeline twin passed all six comparisons against the P5-34 captures at the existing `1e-5` ceiling, with maximum error `5.9604645e-8`. The source audit passed across 12 files.

The GPU-capable app probe selected Vulkan for the D750 Fit and full requests. The same probe selected Native CPU for both Canon 50D mRAW requests and reported `native GPU render requires a Bayer mosaic`. Its two fallback frames matched the hashes from a separate run with GPU disabled. This exercised a GPU graph admission failure.

### Corpus route gate

The 159-file list is partitioned into 52 shards. The GFX100S and Hasselblad X2D ran as separate shards. Their eight-worker runs completed in 185.4 and 147.0 seconds. The X-T5 and three Canon CR3 files completed together in 125.0 seconds. The eight-worker priority run exercised 30 files across 12 shards, with 29 passing and one failing. The passes include the expected rejection routes for every Sigma X3F and the five Phase One files.

The rejection-only run exercised all 25 files at both worker counts. Each file returned the expected failure from Load, Library Thumbnail, Edited Thumbnail and Export. The gate checks and records these failures separately because Before, edited Fit, character comparisons and Loupe require a loaded document. The rejection runs passed all 200 request checks. An unavailable Bridge runtime and the bridge tripwire were active in the worker subprocesses. Every completed shard checked the source, sidecar and shared bridge hashes before and after execution.

The high-resolution gate also supports separate Fit, Loupe and Export phases. Each phase loads the document and renders the common edited Fit state. The ordinary release test still exercises all routes in one run. The one-worker GFX100S phases passed in 36.4 seconds for Fit and related routes, 163.1 seconds for Loupe, and 176.8 seconds for Export. The X2D passed in 33.8, 146.4 and 153.7 seconds respectively. Every shard subprocess had a 570-second cap.

The additional Canon, Nikon and Olympus shards passed at both worker counts. These include the Z fc, E-10, 50D mRAW and D810 small-RAW route controls. The final worker route matrix has 38 passing files at one worker and 50 at eight workers, with 38 passing at both. The counts include the 25 expected render rejections. Of the 159 files, 121 lack complete passing results at both counts. The per-file route outcomes and phase timings are in `route-results.json`.

The Nikon Coolpix E5700 failed at Load with `camera RGB checkpoint requires a Bayer or X-Trans mosaic`. A separate guarded probe established that the shipped reference renders both its 1599 × 1195 Fit and 2576 × 1924 full frame. Native rejected both with the same checkpoint error. The missing path is four-channel Bayer highlight clipping followed by VNG4 with four independent CFA planes and the demosaic module's CYGM-to-RGB matrix. In the shipped source, `demosaicing/vng.c:181–199,313–327` keeps the original four-channel filter word and leaves both middle and fourth color planes intact. `demosaic.c:859–865,1449–1451` converts the VNG4 output and processed maxima with the camera matrix from `common/colorspaces.c:2385–2461,2498–2513`. The existing Native VNG4 entry point combines two green phases for RGB Bayer, and the Native stock checkpoint rejects the four-color route before that stage.

```powershell
& $py -B "$out/routes.py" --workers 8 --batch 1 --batch 2 --batch 3 --batch 7 --batch 14 --batch 15 --batch 16 --batch 17 --batch 18 --batch 19 --batch 20 --batch 21
& $py -B "$out/audit.py" four-bayer
# From luminexis/, using the same scoped GCC scratch and redirected Cargo target.
cargo test --offline --locked --release -p lx-app -p lx-library -p lx-pipe -p lx-semantic --lib --no-run --message-format=json > "$out/phase-build.jsonl"
# From the checkout root.
& $py -B "$out/routes.py" --build-file "$out/phase-build.jsonl" --workers 1 --rejects-only
& $py -B "$out/routes.py" --build-file "$out/phase-build.jsonl" --workers 8 --rejects-only
foreach ($phase in @('export', 'loupe', 'fit')) {
    & $py -B "$out/routes.py" --build-file "$out/phase-build.jsonl" --workers 1 --phase $phase --batch 1 --batch 2
}
foreach ($workers in @(8, 1)) {
    & $py -B "$out/routes.py" --build-file "$out/phase-build.jsonl" --workers $workers --batch 25 --batch 35 --batch 37
}
& $py -B "$out/route_summary.py"
```

### WP6 dependencies

- `lx-app` still links `lx-dtbridge`. The explicit Bridge worker retains runtime preparation, source and history operations, thumbnails, Fit, Loupe, slideshow and export dispatch. The hybrid path still uses Bridge prefix taps, qualification and process swaps.
- The Bridge export implementation in `lx-app/src/export/render.rs` uses Engine Export and the Color Output swap. The Bridge modes of `export_fixture`, `xtrans_develop` and `worker/pipeline_probe.rs` belong with reference tools.
- `lx-library` links the Bridge thumbnail renderer. `lx-pipe` links the Bridge process-swap adapters and uses the crate in its Bridge and GPU benchmark examples. `lx-dtbridge` remains a workspace member. `lx-semantic` and `lx-chroma` link it as a development dependency.
- Part 15 adds no platform-specific application dependency. The private diagnostic shim targets the shipped Windows oracle. The existing Bridge crate still blocks a macOS build before Metal validation.

### Evidence and cleanup

The route, release, GPU fallback and packed-stage logs are under `D:/Dev-temp/luminexis/P7-05/target/part15`. The two regenerated one-worker TIFFs and their provenance records are in `serial-references`. The targeted Export replay records are in `replay/comparison.jsonl`.

Temporary test data and compiler scratch were removed. `cargo clean --offline --locked --release` removed 7,893 files totaling 7.9 GiB. The redirected `target/` finished at **4,003,995,597 bytes (3.729 GiB)**. The shared Bridge DLL retained SHA-256 `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

### Remaining promotion items

- The Z fc and E-10 resized Native float TIFFs exceed the existing ceiling against their regenerated single-worker references. Both trace pairs place the divergence in Highlights. Native Export's fixed eight-band reduction gives a thread-invariant result with a different accumulation order. A serial-reference policy needs validation against the historical P6-07 encoded matrix.
- The Nikon E5700 requires the exact four-color Bayer Highlights, VNG4 and CYGM conversion path before its stock Native Load can succeed. The shipped reference renders this file at both sizes. The route gate reports the Native failure.
- The remaining shards in `route-plan.log` need the worker route requests at both thread counts. The bridge-forbidden smoke and priority runs test Load, Fit, Before, thumbnails, four character tiles, Loupe and Export. The release suite separately exercises slideshow and Mixer Auto on its regular fixtures. Its results do not qualify those features across the entire RAW corpus.
- The GPU probe verifies CPU fallback after GPU graph admission fails. A device execution failure in the real worker and a fresh timed comparison to the best shipped OpenCL configuration remain unverified.
- The Windows Bridge build restriction blocks the macOS/Metal test build until the WP6 dependency split.

### Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Native is the default. Four release suites and their doctests passed. The shipped-oracle history matched for the Sigma X3F and Phase One files. Full-corpus route coverage and resized float TIFF parity remain open. |

### Proposed README text

Native is the default renderer for Develop and Export. Fit uses GPU acceleration where supported and falls back to the Native CPU renderer after GPU errors. The remaining parity work covers part of the RAW corpus and resized float TIFF exports.
