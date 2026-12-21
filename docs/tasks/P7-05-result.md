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
