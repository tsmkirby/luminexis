# P7-05 Native pipeline, part 10

## Merge and masks

- The frame path reports `Bridge` or `Native`. GPU composition is a separate property. Bridge remains the default and the offscreen harness accepts `LX_TEST_RENDER_ENGINE=native`.
- Develop, Loupe, edited thumbnails, Export and Slideshow all route advanced drawn-mask adjustments through `native::Document` and the public `History::add_masked_instance` interface. The document applies global edits and clones its history before appending instances, so repeated renders and undo cannot accumulate duplicate layers. The CPU reference is shared across both engine selections. Brush, range and AI coverage retain their existing compositor for exposure and sharpening.
- The `masks_ai` failure reproduced when the test driver supplied `LX_LIBRARY_STORE`. Both subprocesses used the same catalogue and the same synthetic photo. The recorded edit sequence was an empty layer 1, an empty layer 2, then a subject component on layer 2. The assertion inspected layer 1. The test now assigns each subprocess its own catalogue. The installed subject model and ONNX Runtime remained unchanged, and both engines returned a 384 × 256 mask in the focused rerun.

## Vulkan changes

- Opposed Highlights shares one lazily created WGSL module across its entry points. The Native path queues the existing bounded dispatches and preserves their parameter write order. Synchronized per-pass profiling is available with `LX_PIPELINE_PROBE_STAGE_TIMINGS=1`.
- The ordered reducer skips empty candidate blocks before broadcasting the next block to its workgroup. Native selects the compact-only entry point when both buffers can hold the working set. Large or differently configured images retain the existing reducer. The accumulator keeps the same sensor order and rounding points.
- RCD's border pass shares the PPG green seeds and halo within a workgroup. Interior workgroups skip the border pass. The ordinary PPG route uses the same seed calculation.

## Verification

Both offscreen runs exercised all 34 `lx-app` test binaries with their existing ignores. The final app build includes the Vulkan changes. The complete app runs cover the merged app routes, with focused retests for initial failures.

| Run | Passed | Failed | Existing ignores |
| --- | ---: | ---: | ---: |
| Default Bridge, first complete run | 86 | 3 | 17 |
| Bridge, full run plus focused retests | 89 | 0 | 17 |
| Forced Native, complete run | 87 | 2 | 17 |
| Forced Native, full run plus focused retest | 88 | 1 | 17 |
| Forced Native with unavailable Bridge runtime, startup and Export | 2 | 0 | 0 |

- `gpu_hybrid::pinned_runtime_preserves_bridge_previews_when_the_split_is_incompatible` is the sole engine-specific failure. It passed on Bridge. Forced Native reports `Native` for the same RAW.
- Bridge `masks_ai` passed after catalogue isolation. Bridge `slideshow_workspace` first exceeded its 60 fps p95 budget, and Bridge `v2_shell` first hit the 100 ms GPU grading tile guard and later its 480 s application wait. Both passed their focused runs with their original assertions. Forced Native `loupe` initially exited with `0xc0000005` and passed on the focused rerun. Native `masks_ai`, `masks_fit_gpu` and `masks_native_controls` passed in the full run.
- CPU stock Fit and full matched all eight archived pinned oracle hashes and were invariant at one and eight workers. Vulkan stock Fit and full were invariant in all eight cases at one and eight workers. Three final Vulkan eight-worker series also matched all 120 archived Part 9 Vulkan hash and dimension records across empty and seeded caches. The five Vulkan regression suites passed 32 tests with three existing ignores, including the Native exposure mask and Highlights modes cases.
- Each full app run protected 7,693 inputs before and after. The managed model and runtime hashes matched across the AI reruns. The shared `dtbridge.dll` retained SHA-256 `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`. The private OpenCL oracle DLL and timing inputs also retained their hashes. App doctests exited successfully with zero cases. Final-build focused `masks_ai` and `mixer_auto_release` also passed under both engines.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_BUILD_BUILD_DIR = (Resolve-Path target/p705/build).Path
$env:QT_QPA_PLATFORM = 'offscreen'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$flags = @('--offline', '--locked', '--manifest-path', 'luminexis/Cargo.toml',
    '--config', 'target/p705/p7-opt.toml')
cargo test @flags --target-dir target/p705/build -p lx-app --no-run --message-format=json
& $py -B target/p705/p10/suite.py bridge-full app-build.jsonl
& $py -B target/p705/p10/suite.py native-merged app-gpu-build.jsonl
& $py -B target/p705/p10/retry.py bridge-merged-retry app-gpu-build.jsonl masks_ai slideshow_workspace v2_shell
& $py -B target/p705/p10/retry.py native-loupe-retry app-gpu-build.jsonl loupe
& $py -B target/p705/p10/retry.py native-no-bridge-suite app-gpu-build.jsonl advice_startup export_workflow
cargo test @flags --target-dir target/p705/build/final-bin -p lx-app --no-run --message-format=json
cargo test @flags --target-dir target/p705/build/final-bin -p lx-app --doc
cargo test @flags --target-dir target/p705/build/final-bin -p lx-pipe --test gpu_twin --test xtrans_twin --test denoiseprofile_twin --test native_mask_layers --test highlights_modes_twin --no-run --message-format=json
& $py -B target/p705/p10/suite.py twins-final twins-final-build.jsonl
& $py -B target/p705/p10/cpu-smoke.py
& $py -B target/p705/p10/timing-late.py empty
& $py -B target/p705/p10/timing-late.py hit
& $py -B target/p705/p10/opencl-late.py hit
& $py -B target/p705/p10/gpu-workers.py
```

The runners preserve the original ignores. Cargo artifact lists and per-binary logs are under `target/p705/p10`. When existing test or probe processes held an executable open, `link.exe` returned `LNK1104` for `target/p705/build/debug/build/lx-app/71f1ab3ccfdbf7de/out/v2_shell-71f1ab3ccfdbf7de.exe`, and Cargo reported Windows error 5 for `target/p705/build/debug/lx-app.exe`. The final artifact directory was redirected inside the workspace while retaining the one Cargo intermediate directory. A redundant early Native invocation was stopped while the dedicated Native suite was in progress. The dedicated suite ran all 34 binaries and verified the protected inputs afterward.

## Speed

Median milliseconds across Canon CR3, Nikon D750, Leica DNG and Nikon Z6 II with eight workers and 1600 ? 1600 Fit bounds. The first Fit and first full use separate processes. Startup includes first decode and backend setup. Render entry ends on the returned linear frame before hashing.

| Engine and cache state | Fit entry | Full-first entry | Fit startup | Full-first startup | Repeat Fit | Repeat full |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Native Vulkan, quiet Part 10 disk hit | 225.909 | 457.205 | 566.603 | 753.048 | 0.220 | 365.264 |
| Native Vulkan, quiet Part 10 empty app cache | 331.738 | 571.560 | 611.145 | 841.480 | 0.207 | 356.251 |
| Darktable 5.6.2 OpenCL, quiet Part 10 seeded kernel cache | 255.280 | 737.068 | 5,671.474 | 6,600.195 | 14.015 | 509.693 |
| Darktable 5.6.2 OpenCL, archived empty kernel cache | 417.763 | 725.359 | 75,347.465 | 52,967.408 | ? | ? |

With a disk hit, Native won the quiet Fit render-entry comparison by 29.371 ms and full-first by 279.863 ms. Its Fit also beat the 272.455 ms OpenCL reference cited in Part 9. Against archived empty-kernel-cache OpenCL, Native's empty-app-cache Fit and full-first won at render entry by 86.025 ms and 153.800 ms, respectively, and also returned earlier from startup. The quiet Vulkan and OpenCL disk-hit series ran consecutively after the local app and twin suites. The empty OpenCL row comes from the Part 9 reference on the same corpus and hardware.

The compact-only Highlights reducer and shared-seed RCD border compiled in 28.1 and 123.8 ms on the quiet empty-cache D750 run. In a separate, busier Part 10 series, Native took 591.752 ms Fit and 849.539 ms full-first at render entry with an empty app cache. During heavier contention those medians rose to 2,982.524 and 8,901.097 ms. An intermediate probe exited on the existing GPU poll timeout. The load-sensitive series and a quiet rerun are retained in `target/p705/p10`.

## Remaining promotion items

- Recheck the integrated build against all 48 P7-06 GPU references after these kernel changes. The recorded P7-06 build passed all 48 at 1 and 8 workers and peaked at `6.765127e-6`.
- Finish the archived P6-07 export replay with its original format thresholds. The remaining matrix covers export sizing, metadata, embedded ICC, HDR and loader rejection.
- Wire the qualified full Vulkan Develop graph into the Native app worker, repeat the paired empty-cache OpenCL comparison and audit the default runtime route. The app currently uses the CPU reference for core Develop and optional GPU compositors. The stock timings use the standalone Vulkan probe and the archived same-machine empty-cache OpenCL baseline.
- Finish Native mask registration for lens correction, Rotate Pixels and crop, and extend native per-instance coverage to the broader mask sources and combine modes. The current adapter translates circle, ellipse and path forms with optional subtraction.
- Flip the default after the remaining gates pass, then remove the Bridge selection, staging and production dependencies in WP6.

## Disk cleanup

Removed 40 stale generated `.f32` oracle dumps totaling 7,970,081,600 bytes. The archived frame digests and timing metadata remain available. Removed the Cargo build and redirected artifacts, the generated review PNGs, and the writable Part 10 test caches. Windows retained a read-only staged copy at `target/p705/p10/bridge-full/masks_native_controls-data/cache/lx-imports/1/Native local adjustments.rw2`. The pinned corpus source retained SHA-256 `c24a103e579089ef845c347e08b7e969f574a1c9efdfde54af51f2e1a4fc0900`. Final `target/` size was **5,914,802,331 bytes (5.51 GiB)**.

## Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Native Develop and Export share the CPU reference for drawn-mask adjustments. Stock Vulkan beat the OpenCL references in quiet runs. App Vulkan integration and full promotion remain open. |

## Proposed README text

Bridge is the default render engine. The offscreen Native engine supports RAW and supported raster sources through Develop and Export. Advanced drawn-mask adjustments use Native per-instance history with either engine selected.
