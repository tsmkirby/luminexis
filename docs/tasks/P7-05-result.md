# P7-05 Native pipeline, part 9

Bridge remains the default. Settings > Advanced shows a disabled Render engine selector. The offscreen app harness accepts `LX_TEST_RENDER_ENGINE=native` and starts a native worker without preparing or initializing the bridge runtime.

## Implementation

- The Native worker owns each decoded document and its history. Develop, Before, variants, Loupe, Library fallback and edited thumbnails, Export, and Slideshow use the native source. Harmony and Mixer Auto use native frame data. The GPU Fit mask and sharpening compositors accept frames from the Native worker. The worker surfaces native errors on these paths.
- The app reads JPEG, PNG and TIFF sources into the Native graph with orientation and embedded ICC. The shipped V50 JPEG order places Color Input ahead of Flip, Exposure and Tone Equalizer. Those operations now receive linear working RGB. This fixes the raster load and order failures found in the app suite. Raster format and ICC parity beyond the exercised cases still needs oracle coverage.
- Native Vulkan reuses the app's wgpu PipelineCache persistence with a dedicated file. The cache checks the executable, adapter and driver, size and payload checksum. Adapter startup and executable identity hashing can overlap. Background tasks prepare stock Bayer pipelines while decode and the first upload proceed. The app starts GPU preparation for Native Mixer Auto at worker startup and on image open if it has no preparation task or ready pipe. The Develop graph in the Native app suite uses the CPU path. The offscreen probe exercises the full Vulkan graph.
- The Bayer GPU session keeps one packed mosaic resident across Fit, full and edits. The first transfer is submitted before the remainder of the graph is committed. Repeat Fit shares the immutable frame allocation. CR3 metadata can overlap unpacking inside the requested worker budget. RAW decode, device and cache setup, WGSL or SPIR-V module creation, compute pipeline creation, staging and readback have separate timings.

## Speed

Median milliseconds across Canon CR3, Nikon D750, Leica DNG and Nikon Z6 II on RTX 4090 Vulkan or the shipped darktable 5.6.2 OpenCL runtime. All timing runs used eight workers and 1600 × 1600 Fit bounds. Each first-Fit and full-first measurement used a fresh process. Render entry ends at the returned linear frame before hashing. Startup includes initialization and first decode. The empty Native cache rows use isolated app cache directories. These runs shared the workstation with other work.

| Renderer and cache state | Fit from render entry | Full first from render entry | Fit from startup | Full first from startup |
| --- | ---: | ---: | ---: | ---: |
| Part 9 initial probe, serial startup with no disk cache | 1,788.972 | 2,027.401 | — | — |
| Native Vulkan, background compile, empty disk cache | 671.429 | 852.955 | 990.141 | 1,110.723 |
| Native Vulkan, fresh process with a disk hit | 303.649 | 551.765 | 666.921 | 838.977 |
| Shipped OpenCL, paired Part 9 render-entry capture | 342.273 | 864.759 | — | — |
| Shipped OpenCL, fresh process with an empty on-disk kernel cache | 417.763 | 725.359 | 75,347.465 | 52,967.408 |
| Shipped OpenCL, fresh process with its on-disk kernel cache | 371.860 | 770.913 | 6,798.013 | 7,872.972 |
| Shipped OpenCL, prior Part 8 capture | 272.455 | 857.320 | — | — |

With the disk hit, first decode medians ranged from 271 to 308 ms, device startup from 196 to 228 ms, and cache setup from 1.2 to 1.3 ms after overlapping the executable hash. Background compilation took 101–103 ms of wall time versus 518–602 ms with an empty app cache. Across instrumented kernels, cumulative pipeline creation fell from 1.71–1.96 s to 118–120 ms. Shader module work still took 253–270 ms cumulatively on disk hits. These cumulative values include concurrent work and do not add to wall time. RAW upload staging took 5.0–5.5 ms with one upload per source process. The ordered opposed highlights reduction still takes about 100 ms on the Leica.

Native first-frame startup was faster for both workloads in the paired disk-hit comparison, and a Native disk hit also clears the fastest OpenCL full-first render-entry median. The fastest recorded Fit median remains ahead of Native by 31.194 ms in the final series. An earlier cache-hit run measured 281.164 ms Fit at render entry. The OpenCL Fit gap and the Native empty-cache render-entry times still gate promotion.

## Verification

All Cargo builds used offline mode, four jobs, one intermediate build directory, disabled incremental compilation and disabled dev debug info. All app and oracle runs were offscreen. The shipped bridge DLL retained SHA-256 `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

| Check | Result |
| --- | --- |
| Full `lx-app` suite with Native forced, first complete run | 79 passed, 9 failed, 17 existing ignores across 33 binaries |
| Full `lx-app` rerun after raster import and GPU compositor changes, before the V50 JPEG order fix | 80 passed, 8 failed, 17 existing ignores across 33 binaries |
| Focused reruns after the V50 JPEG order fix | Color workspace, GPU Fit masks, Masks panel, menu dispatch, Slideshow and V2 passed. AI mask inference still failed. Across the full rerun and follow-up retests, 86 passed, 2 failed and 17 retained their existing ignores. |
| Native app startup advice and Export with a missing runtime directory | 2/2 passed |
| CPU stock Fit and full at one and eight workers | 8/8 cases worker invariant and 8/8 match the archived pinned-reference dimensions and packed frame hashes |
| Vulkan stock replays | 40/40 packed frame hashes match the initial probe across the final empty-cache and disk-hit series. Each series covers repeat Fit, full after Fit, repeat full and fresh-process full-first. |
| Native Vulkan regression suites | 24 passed, 2 existing ignores across `gpu_twin`, `xtrans_twin` and `denoiseprofile_twin` |
| App doctests | 0 tests, successful run |

### App failure inventory

| Test binary | Failure and disposition |
| --- | --- |
| `color_workspace` | JPEG load initially went through the RAW decoder. The first raster implementation also rejected Flip after Color Input. The corrected V50 JPEG order passes. |
| `gpu_hybrid` | The test requires a Bridge Fit on an incompatible hybrid split. Forced Native correctly reports Native. The explicit Bridge rerun passes. |
| `masks_ai` | PNG import and the consent phase now pass. The installed subject-model case reaches inference, then fails at `masks_ai.rs:102` with an empty status and no subject component. The Bridge rerun fails at the same assertion. |
| `masks_fit_gpu` | The PNG import and order fixes and the shared Fit mask compositor restore the residency and dirty-pixel checks. |
| `masks_panel` | PNG import and the V50 JPEG order fix restore the local mask history, overlay and export case. |
| `menu_bar` | JPEG import and the V50 JPEG order fix restore the menu dispatch case. |
| `sharpening_panel` | The first Native run used CPU presentation where the existing test requires the GPU Fit path. The Native source now feeds the shared sharpening compositor. The full rerun passed. |
| `slideshow_workspace` | Raster source import and ordering prevented the first slide from rendering. The corrected raster route passes. |
| `v2_shell` | The first two full runs failed loading a synthetic PNG harmony chart. The corrected raster route passes the enabled V2 layout and history case. |

Build and run commands are reproduced below. `suite.py` executes every test binary recorded in Cargo's JSON artifact list with `--test-threads=1`. It keeps the original ignores. It also accepts specific test binary names for focused reruns. The logs, per-photo hashes and timing captures are under `target/p705/p9` and `target/p705/oracle`.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
New-Item -ItemType Directory -Force target/p705/build | Out-Null
$env:CARGO_BUILD_BUILD_DIR = (Resolve-Path target/p705/build).Path
$env:QT_QPA_PLATFORM = 'offscreen'
$env:WGPU_BACKEND = 'vulkan'
$env:LX_QUIET_CRASH = '1'
$env:LX_TEST_RENDER_ENGINE = 'native'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$build = @('--offline', '--locked', '--manifest-path', 'luminexis/Cargo.toml',
    '--config', 'target/p705/p7-opt.toml', '--target-dir', 'target/p705/build/p9-final')
cargo test @build -p lx-app --no-run --message-format=json > target/p705/p9/final-redirect-build.jsonl
& $py -B target/p705/p9/suite.py native-final-suite final-redirect-build.jsonl
& $py -B target/p705/p9/suite.py native-no-bridge-suite final-redirect-build.jsonl advice_startup export_workflow
& $py -B target/p705/p9/suite.py bridge-check-suite final-redirect-build.jsonl gpu_hybrid masks_ai
cargo test @build -p lx-app --doc
cargo test @build -p lx-pipe --test gpu_twin --test xtrans_twin --test denoiseprofile_twin --no-run --message-format=json > target/p705/p9/twins-build.jsonl
& $py -B target/p705/p9/suite.py twins-suite twins-build.jsonl
Copy-Item -LiteralPath target/p705/build/p9-final/debug/lx-app.exe -Destination target/p705/p9/paired-oracle-probe.exe
& $py -B target/p705/p9/cpu-smoke.py
& $py -B target/p705/p9/timing.py shared-seed
& $py -B target/p705/p9/timing.py shared-seeded
& $py -B target/p705/p9/opencl.py warm
& $py -B target/p705/p9/opencl.py full
& $py -B target/p705/p9/opencl-resident.py
```

Use new OpenCL output directories on replay and seed the reference kernel cache before measuring its disk-hit series.

The first full app run checked 7,637 unchanged inputs. The second finished all test binaries before its post-run guard encountered a disappearing `.X3F.part` transfer file from the shared corpus directory. A recheck against its pre-run inventory matched all 7,650 stable inputs. The Vulkan regression suites checked 7,691 unchanged inputs.

An overlapping OpenCL probe held `C:\Dev\LUMINEXIS-bf5\target\p705\build\debug\lx-app.exe` open. Cargo's final artifact replacement returned Windows error 5. The build succeeded after redirecting final artifacts to `target/p705/build/p9-final` while retaining the same Cargo intermediate directory. No test or probe hit its 590-second watchdog.

## Remaining gates

- Empty-cache compilation and the opposed highlights pass keep the fastest OpenCL Fit threshold open. The full GPU graph still needs wiring into the Native Develop worker after GPU parity. The current app gate uses the CPU graph and existing GPU compositors.
- P7-06 owns the 48/48 GPU parity gate, including Color Equalizer, AgX and Color Balance RGB.
- The app suite remains gated by the AI subject-mask failure that also reproduces on Bridge. The Bridge-specific hybrid test still requires an explicit reference run when the suite is forced to Native.
- Part 7 and Part 8 recorded 315 and 53 passing archived encoded pairs. This part reran the app Export workflow. The encoded archive, HDR and broader raster ICC coverage and remaining Native geometry cases still need a promotion run.

## Disk cleanup

Removed the Cargo build and redirected artifacts, the private probe executable, generated app test data, and the Part 9 runtime, compiler and pipeline cache scratch directories. Logs and digests remain under ignored paths. Final `target/` size was **13,863,939,475 bytes (12.91 GiB)**.

## Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Offscreen Native Develop and Export, a persistent Vulkan pipeline cache, and resident Bayer uploads are available for qualification. Fit throughput and the full promotion gates remain open. |

## Proposed README text

Bridge is the default render engine. The offscreen Native path supports RAW and supported raster sources through Develop and Export. On Vulkan, compiled pipelines can be reused across launches.
