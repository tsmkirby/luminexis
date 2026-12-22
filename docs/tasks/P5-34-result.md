# P5-34 result

## Part 1 — CPU ports and OpenCL oracle

The following implementation, verification and timing notes describe Part 1. Part 2 results follow the original verification record.

## Implemented

- Develop shows Texture, Clarity and Dehaze in a Presence group after Blacks. The controls use the existing Light slider widget and persist as sparse semantic values. The mask panel has the same controls in its Presence group.
- Presence generates native history instances. Texture uses Atrous with a Lab L-channel blend, Clarity uses the existing Local Laplacian port, and Dehaze uses Haze Removal. A neutral state generates no Presence instance. Fit, edited thumbnails, detail loupe and export consume the native history. Native drawn adjustments use the same parameter mapping and mask instance API.
- The Native document renderer builds Presence instances on a per-render history copy. The Bridge worker uses that renderer for Presence changes, and cached pre-sharpening inputs include all three Presence values. GreyCard defringe remains available on the same edited frame.
- The two Rust modules have history decoding and independent shipped CPU gates. The Vulkan operators follow the shipped OpenCL paths. Dehaze computes the full-input ambient model on CPU and applies the transition, guided filter and recovery on GPU. Ambient estimation uses every pixel at the current pipeline resolution.
- The exact slider parameters are in [Controls](../ui/CONTROLS.md), with oracles and source details in the [Atrous dossier](../ports/atrous.md) and [Haze Removal dossier](../ports/hazeremoval.md).

## Verification

The installed s4 plugins have these SHA-256 values.

- `libatrous.dll` — `CAA9162C287CE98B3201C17280710181609FAB5AC65C76BB8FCAE166DA86902D`
- `libhazeremoval.dll` — `3B127D3AE240416E9FC09042A0FB117F0FDF9978C7B74E481D39EC5DF398D464`

The original p448 harness left pipe iscale unset and its CPU haze run raised `0xc0000374` or `0xc0000005`. The task-local oracle DLL sets both pipe and piece scale and uses the same installed process callbacks. It was built as `target/oracle/p534_oracle.dll` on D:. The captures used the original shared runtime and task-local adapter. The synthetic input DNG SHA-256 was `26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E` before and after the captures.

```powershell
$oracle = 'D:/Dev-temp/luminexis/P5-34/target/oracle'
$py = 'C:/msys64/ucrt64/bin/python.exe'
& $py tools/module_oracle/p534_build_oracle.py C:/Dev/LUMINEXIS $oracle
& $py tools/module_oracle/p534_capture.py C:/Dev/LUMINEXIS $oracle --bridge "$oracle/p534_oracle.dll"
& $py tools/module_oracle/p534_capture.py C:/Dev/LUMINEXIS $oracle --bridge "$oracle/p534_oracle.dll" --opencl
$env:P534_ORACLE_DIR = $oracle
$env:CARGO_BUILD_JOBS = '3'
foreach ($workers in 1, 6) {
    $env:LX_THREADS = "$workers"
    cargo test --offline --release --manifest-path ports/lx-op-atrous/Cargo.toml -- --test-threads=1
    cargo test --offline --release --manifest-path ports/lx-op-hazeremoval/Cargo.toml -- --test-threads=1
}
cargo test --offline --release -p lx-pipe --manifest-path luminexis/Cargo.toml --test presence_twin -- --nocapture --test-threads=1
cargo test --offline --release -p lx-semantic --manifest-path luminexis/Cargo.toml --test presence -- --test-threads=1
```

- **Atrous CPU.** Three captured cases, 20,732 lanes per case set, matched shipped darktable at both 1 and 8 OpenMP workers. The Rust gate passed with `LX_THREADS=1` and `6` in the resumed run, and previously passed at eight workers.
- **Dehaze CPU.** The strict shipped gate and history-version test each passed with `LX_THREADS=1` and `6`. All 115,164 lanes across the adaptive, legacy and tiled fixtures matched the shipped single-worker reference. The fix reproduced the guided-filter coefficient grouping and the packed green-plus-blue versus scalar red-plus-green sums from the shipped build. The legacy and tiled darktable captures at eight workers differ from the single-worker captures in 8,898/14,204 and 60,708/86,756 lanes. The resumed run used the six-worker machine limit.
- **Semantic.** All three mapping, neutral and round-trip tests passed.
- **Offscreen app.** The release integration test passed global endpoints, neutral frame hashes, undo and redo, all three drawn-mask controls, decoding of the persisted catalogue edit, and PNG export. It uses the default Nikon D750 corpus original with matching before and after SHA-256 `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`.
- **Integrated release suite.** The final build passed 96 tests across 38 targets, with 17 pre-existing ignored tests. Both `masks_native_controls` tests passed, including `drawn_layer_adjustments_render_and_reopen`. The read-only-original, import, and AI-mask tests also passed. The wrapper compared SHA-256 manifests for 103 input files before and after. See `D:/Dev-temp/luminexis/P5-34/target/resume-suite-final.log`.
- **Native PNG.** With the Native renderer selected, each global Presence control changed the generated PNG, and each reset restored its neutral Fit hash. A drawn Dehaze layer changed the image as well. The PNG hash was unchanged after the run.
- **Vulkan Atrous.** Three OpenCL fixture comparisons matched bit for bit across 20,732 lanes. The NVIDIA OpenCL build uses a range-reduced exponential with separate multiply and add instructions for the tap sums. Recovering those choices from the installed OpenCL cache removed the initial 1.91e-5 residual.
- **Vulkan Dehaze.** Three OpenCL fixture comparisons passed with a max abs of `5.9604645e-8` across 115,164 lanes.
- **Review set.** Nine 1920 × 1080 offscreen screenshots under `D:/Dev-temp/luminexis/P5-34/review/` show the complete Presence group. Texture and Clarity use the D750 interior detail, and Dehaze uses the Z6 II woodland image from the corpus. The Z6 II original SHA-256 is `1B67D15817DBD4143A1F1089E2F09E319A2A2327C124E2643284509DD7621030`.

```powershell
$env:LX_RUNTIME = 'C:/Dev/LUMINEXIS/luminexis/runtime/darktable'
$env:LX_DATA = 'D:/Dev-temp/luminexis/P5-34/target/resume-app-suite-final-data'
$env:LX_LIBRARY_STORE = 'D:/Dev-temp/luminexis/P5-34/target/resume-app-suite-final-library'
$env:LX_TEST_SCRATCH = 'D:/Dev-temp/luminexis/P5-34/target/resume-scratch'
$env:CARGO_PROFILE_RELEASE_DEBUG = '0'
$env:LX_THREADS = '6'
$env:OMP_THREAD_LIMIT = '6'
$env:OMP_NUM_THREADS = '6'
$env:RAYON_NUM_THREADS = '6'
$env:LX_TEST_ARTIFACTS = 'D:/Dev-temp/luminexis/P5-34/target/artifacts'
cargo test --offline --release -p lx-app --manifest-path luminexis/Cargo.toml --no-fail-fast -- --nocapture --test-threads=1
```

## Speed

The table reports five-sample medians after warmup. The `--repeats 5` oracle times include the adapter and exclude fixture writes. Vulkan times cover upload, compute and readback on an NVIDIA GeForce RTX 4090. The shared machine was under load. For example, warm Atrous Vulkan samples for the 67 × 53 case ranged from 0.61 to 20.08 ms. Treat these as small-input command-overhead observations. Photo-resolution throughput remains open.

| Case | Shipped CPU, 1 worker | Shipped CPU, 8 workers | Shipped OpenCL | Vulkan |
| --- | ---: | ---: | ---: | ---: |
| Atrous curve, 67 × 53 | 1.203 ms | 17.992 ms | 1.521 ms | 1.235 ms |
| Atrous Fit, 49 × 33 | 7.292 ms | 6.090 ms | 1.993 ms | 0.631 ms |
| Dehaze adaptive, 67 × 53 | 58.461 ms | 67.110 ms | 5.191 ms | 14.026 ms |
| Dehaze legacy, 67 × 53 | 129.545 ms | 20.083 ms | 5.659 ms | 2.599 ms |
| Dehaze tiled, 529 × 41 | 23.409 ms | 120.062 ms | 11.595 ms | 5.791 ms |

Five release live changes per slider were timed from callback to completed offscreen paint on the D750 at 1169 × 782 after integration. Texture took 868–1,002 ms, median 952 ms. Clarity took 696–847 ms, median 795 ms. Dehaze took 758–870 ms, median 794 ms. These samples include the repeated RAW prefix and rendering under shared machine load. The final single-sample Vulkan rerun reported 0.399 and 0.292 ms for the two nontrivial Atrous fixtures and 1.263, 1.070 and 1.742 ms for Dehaze adaptive, legacy and tiled. Keep the repeated benchmark above as the comparison with OpenCL.

## Remaining

- Validate the corrected Dehaze CPU gate at eight workers when the shared-machine limit permits it.
- Full-photo CPU and OpenCL speed comparisons remain open. The Vulkan Dehaze shader binds four moment planes in one storage buffer, and the current extent guard rejects frames whose planes exceed the device binding limit. The small-input timings above include different fixed overheads.
- Develop still runs Presence on the CPU. The stock Native Vulkan graph cannot schedule the Presence history instances and their per-instance blends. Fit reruns the RAW prefix and the spatial operators for each changed value.
- Corpus endpoints are first-pass mappings. Calibration still needs Lightroom reference edits for matched textured, midtone-edge and hazy RAW scenes.
- Additional oracle fixtures remain for malformed input, exceptional floats, tiling and Octaves boundary cases. Non-RAW format coverage beyond the synthetic PNG remains open.

## Workspace

All nine conflict files were resolved in the working tree. The merge remains for the integrator to record. The shared darktable runtime was used as installed. Build and test output stayed on D:.

`cargo clean --offline --manifest-path luminexis/Cargo.toml --target-dir D:/Dev-temp/luminexis/P5-34/target --profile dev` removed 7,289 stale build files. The final target contains 10,825,107,004 bytes (10.08 GiB). The command policy rejected recursive removal of the older non-Cargo scratch directories. The release cache, oracle captures, test logs and nine review PNGs are available for integration.

## Portability

The integration adds no platform-specific dependencies or APIs. The Windows test run used an offscreen host and the installed darktable oracle. Metal still needs the macOS test host.

## Part 2 — Interactive Presence

- The Native GPU worker and the hybrid worker replay global Presence instances at their existing positions in the native history for Fit and Loupe. The existing CPU blend, grading, defringe and capture-sharpening order is preserved. Export, edited thumbnails and drawn Presence instances retain the CPU implementation.
- The document keeps a camera-RGB checkpoint for each of Fit and Loupe. It keys the checkpoint by the original history and bounds, so strength-only edits bypass source preparation, highlights reconstruction and demosaic. The GPU kernels keep separate Fit and Loupe inputs and share compute pipelines and scratch storage.
- Texture retains the detail bands and the final coarse image when the input and decomposition parameters match. Its Develop shader uses the CPU weight approximation and adds the bands in CPU order. The original OpenCL twin continues to serve the OpenCL oracle comparison.
- Clarity reuses the Lab input upload and submits the Local Laplacian passes together. Dehaze retains the ambient color and depth while the incoming pixels, extent, dark-channel radius and compatibility mode match. As in darktable's preview and HQ full pipe, the estimate covers the available image at the current sampling resolution and remains independent of the strength. The CPU-compatible Vulkan guided-filter path reuses tile scratch across the frame, starting each 512-pixel tile's box scans with the CPU's halo and arithmetic.
- A single-control edit reads back that spatial result for the native CPU suffix. An edit with several active Presence stages can still read back at each spatial stage, and the current Loupe presenter uploads the finished linear image. Unsupported GPU extents and degenerate ambient models use the CPU stage.

### Develop drag latency

Five warm live changes per slider on the Nikon D750 at 1169 × 782, timed from the control callback through completed offscreen paint. The test committed a starting strength of +100, then measured +80, +60, +40, +20 and -20. Both workers used the same source and Fit extent. The Lab checkpoint added since the initial Part 2 measurement lowered the Native Vulkan Clarity median from 170 ms to 91.1 ms.

| Control | Part 1 CPU median | Native Vulkan median (range) | Hybrid median (range) |
| --- | ---: | ---: | ---: |
| Texture | 952 ms | 108.2 ms (97.3–112.8) | 105.2 ms (92.9–109.0) |
| Clarity | 795 ms | 91.1 ms (79.8–102.3) | 79.9 ms (69.7–82.8) |
| Dehaze | 794 ms | 131.5 ms (122.6–142.3) | 118.6 ms (117.8–138.0) |

All 30 warm samples met the 150 ms target. The D750 SHA-256 before and after was `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`. The test waited for baseline Loupe prefetch before measuring. Initial activation includes cache construction and pipeline compilation.

### Matched photo-sized module benchmark

Five-sample medians after one warmup on the RTX 4090. Fit uses 1169 × 782 at a scale of 1169/6016. Full uses 6016 × 4016. Both executables use the same synthetic pixels, parameters and ROI. The shipped adapter measures `process_cl` with upload and download. Vulkan fresh-input samples include resetting the resident data before each timed run. The resident samples reuse the input upload, including Texture's cached decomposition or Dehaze's ambient estimate, and include readback.

| Module | Extent | Shipped OpenCL (ms) | Vulkan fresh input (ms) | Vulkan resident input (ms) |
| --- | --- | ---: | ---: | ---: |
| Texture | Fit | 11.192 | 12.697 | 9.925 |
| Clarity | Fit | 16.142 | 10.539 | 6.602 |
| Dehaze | Fit | 26.906 | 19.642 | 11.855 |
| Texture | Full | 337.676 | 311.679 | 150.803 |
| Clarity | Full | 406.196 | 276.762 | 153.770 |
| Dehaze | Full | 433.232 | 538.048 | 242.785 |

Resident Vulkan was faster than the OpenCL adapter in all six cases. Fresh-input Vulkan was slower for Fit Texture and full Dehaze. The latter includes a full-image CPU ambient estimate and upload. These are spatial module timings. Develop latency also includes replay, sharpening, encoding and paint.

```powershell
$env:CARGO_BUILD_JOBS = '3'
$env:LX_THREADS = '6'
$env:OMP_NUM_THREADS = '6'
$env:OMP_THREAD_LIMIT = '6'
$env:RAYON_NUM_THREADS = '6'
$env:CARGO_PROFILE_RELEASE_DEBUG = '0'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$target = 'D:/Dev-temp/luminexis/P5-34/target'
cargo build --offline --release -p lx-pipe --manifest-path luminexis/Cargo.toml --example presence_bench
foreach ($size in 'fit', 'full') {
    foreach ($module in 'atrous', 'bilat', 'hazeremoval') {
        & "$target/release/examples/presence_bench.exe" $module $size
        Start-Sleep -Seconds 3
        & $py tools/module_oracle/p534_capture.py C:/Dev/LUMINEXIS "$target/part2-opencl" --bridge "$target/oracle/p534_oracle.dll" --opencl --bench-size $size --module $module --repeats 5
        Start-Sleep -Seconds 3
    }
}
```

The benchmark verified the synthetic host DNG SHA-256 before and after all six shipped OpenCL runs. Its SHA-256 is `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e`. The Rust benchmark generated its data in memory. Neither benchmark wrote pixel dumps.

### Part 2 verification

- The offscreen Presence regression passes with both `P534_GPU_ENGINE=native-vulkan` and `P534_GPU_ENGINE=bridge`. Each run asserts a GPU-backed Fit frame on all three sliders, neutral frame restoration, and an updated Loupe image after Dehaze changes. The saved run's Loupe timeout came from invoking the menu with the pointer outside the photo. The test now moves the pointer onto the image and asserts that Loupe is active before waiting for its frame.
- The final offscreen release `lx-app` suite passed 97 tests across 38 targets, with 17 pre-existing ignored tests. It included all three Presence tests. The suite wrapper hashed 190 inputs before and after and verified the manifests were identical.
- The saved release `lx-pipe` suite passed 117 tests across 25 targets, with 22 pre-existing ignored tests. Its executed tests include both Presence twin gates. Develop Texture matched the CPU exactly on the tested strength and input changes. Develop Dehaze reached a maximum absolute difference of `5.9604645e-7`. Develop Clarity passed the same `1e-5` ceiling in both directions, and the Local Laplacian border and dispatch fixtures were bit-exact. The shipped OpenCL twin fixtures still matched exactly for Atrous and within `5.9604645e-8` for Dehaze.
- The corrected Dehaze CPU oracle passed at 1 and 6 workers in Part 1, so both runs matched all 115,164 lanes of the same strict reference. The archived eight-worker run predates that correction. Its maximum difference from the shipped single-worker reference was `2.3841858e-7`, within perceptual parity. The earlier one-worker run reported the same maximum differences and counts. Those summaries provide a perceptual comparison against a common reference. A direct bitwise 1-versus-8 check on the corrected build remains open under the six-thread cap.

The suite commands used the following environment. The combined command is from the saved run. The test-only Loupe fix leaves its pipe results applicable.

```powershell
$target = 'D:/Dev-temp/luminexis/P5-34/target'
$env:CARGO_BUILD_JOBS = '3'
$env:CARGO_PROFILE_RELEASE_DEBUG = '0'
$env:LX_THREADS = '6'
$env:OMP_NUM_THREADS = '6'
$env:OMP_THREAD_LIMIT = '6'
$env:RAYON_NUM_THREADS = '6'
$env:LX_QUIET_CRASH = '1'
$env:LX_RUNTIME = 'C:/Dev/LUMINEXIS/luminexis/runtime/darktable'
$env:P534_ORACLE_DIR = "$target/oracle"
$env:LX_DATA = "$target/resumed-part2-app-data"
$env:LX_LIBRARY_STORE = "$target/resumed-part2-library"
$env:LX_TEST_SCRATCH = "$target/resumed-part2-scratch"
$env:LX_TEST_ARTIFACTS = "$target/resumed-part2-artifacts"
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe -p lx-app --no-fail-fast -- --nocapture --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --no-fail-fast -- --nocapture --test-threads=1
foreach ($engine in 'native-vulkan', 'bridge') {
    $env:P534_GPU_ENGINE = $engine
    cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test presence presence_gpu_fit_and_loupe -- --nocapture --test-threads=1
}
```

For the RAW timings, set `P534_DRAG_RAW` to the corpus D750 NEF and `LX_PIPELINE_PROBE_GPU_TIMINGS=1`. Run the same focused test once for each engine and record the original's SHA-256 before and after each run. The synthetic run also checks its source file hash internally.

Logs and SHA-256 manifests are under `D:/Dev-temp/luminexis/P5-34/target`. The saved combined suite is `part2-suite.log`. The final app suite is `resumed-part2-app-['full'].log`. The D750 measurements are `resumed-part2-drag-['d750'].log` and `resumed-part2-drag-['hybrid-d750'].log`.

### Part 2 remaining

- **Fresh input throughput.** Fit Texture takes 12.697 ms against 11.192 ms in OpenCL. Full Dehaze takes 538.048 ms against 433.232 ms. The fresh cases include uploading the input, rebuilding the wavelets or recomputing the full-image CPU ambient estimate, and reading back the result. Cache hits beat OpenCL at both resolutions for all three controls.
- **Transfers with several active controls.** The history replay still returns each spatial result to CPU for the ordered blends and color stages. Loupe also uploads the finished image to the display device. Removing those transfers requires joining the spatial stages, blends and suffix in a GPU history replay.
- **Eight-worker Dehaze verification.** The active machine limit allows six test/render workers. When eight are available, rerun the existing strict Dehaze oracle gate with `LX_THREADS=8` against the same single-worker captures.
- **Metal.** The Windows offscreen validation used Vulkan. The WGSL path adds no Windows-only dependency. The explicit Native Vulkan harness needs a Metal-capable harness on macOS.

### Part 2 workspace

The shared darktable runtime was used as installed. The target on D: contains 11,969,253,024 bytes (11.15 GiB). Command policy rejected PowerShell's recursive `Remove-Item` for the verified stale `part2-scratch` and `resume-scratch` paths, so those folders remain.

## Part 3 — Merge resolution

`git merge main` was already in progress on `p534-presence`. Main now includes WP6 (P7-12, Bridge runtime removed), P8-01 crop/rotate/flip with a geometry-keyed Fit cache, Native as the default renderer with CPU fallback, the P7-09 Fit cache, P6-26 mask groups, P7-14 four-colour Bayer and P7-11 colour GPU parity. The remaining conflicts were in `lx-app/src/worker.rs` and `lx-app/src/worker/hybrid.rs`. Auto-merged files already kept both main's cache/geometry path and the GPU Presence replay.

- `lx-pipe/src/raw_prefix.rs` exports `PresencePreview` together with the cached stock and export-lab entry points.
- `lx-pipe/src/raw_prefix/stock.rs` keeps `StockCache`, export planning, raster Lab handling and crop/flip geometry, and still substitutes the GPU twins at Atrous, Local Laplacian and Haze Removal during a Presence replay.
- `lx-app/src/worker/native.rs` keeps the stock cache, stamps cache counts on Fit frames, applies geometry in the render history, and uses the GPU document pipe for global Presence when that pipe is present.
- `lx-app/src/worker.rs` keeps Native as the only runtime engine. Loupe uses the open Native document: GPU capture-sharpening when Presence and masks are idle, otherwise `develop_full`, which replays global Presence on the Vulkan document pipe. The earlier hybrid `native_full` Loupe route opened an unset path after WP6 and timed out.
- `lx-app/src/worker/hybrid.rs` keeps Presence GPU helpers used by the test hybrid renderer, and main's test-only `native_document`. Bridge calls remain behind `cfg(test)`.
- `tests/presence.rs` keeps main's forced-CPU reference equality and route assertions, plus the Part 2 GPU Fit and Loupe test. The expected GPU route is unchanged: global Presence on Native still reports a GPU frame, and drawn masks stay on the CPU compositor.

### Part 3 verification

```powershell
$target = 'D:/Dev-temp/luminexis/P5-34/target'
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_PROFILE_RELEASE_DEBUG = '0'
$env:LX_THREADS = '6'
$env:OMP_NUM_THREADS = '6'
$env:OMP_THREAD_LIMIT = '6'
$env:RAYON_NUM_THREADS = '6'
$env:LX_QUIET_CRASH = '1'
$env:LX_RUNTIME = 'C:/Dev/LUMINEXIS-presence/luminexis/runtime/darktable'
$env:P534_ORACLE_DIR = "$target/oracle"
$env:LX_DATA = "$target/part3b-app-data2"
$env:LX_LIBRARY_STORE = "$target/part3b-library2"
$env:LX_TEST_SCRATCH = "$target/part3b-scratch2"
$env:LX_TEST_ARTIFACTS = "$target/part3b-artifacts2"
$env:QT_QPA_PLATFORM = 'offscreen'
$env:LX_ROTATEPIXELS_CAPTURES = 'C:/Dev/LUMINEXIS-presence/target/p704'
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-app -p lx-pipe
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --tests --lib --no-fail-fast -- --test-threads=1 --nocapture
$env:LX_TEST_RENDER_ENGINE = 'native'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1 --nocapture
$env:P534_DRAG_RAW = 'C:/Dev/LUMINEXIS_data/corpus/nikon/Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF'
$env:P534_GPU_ENGINE = 'native-vulkan'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test presence presence_gpu_fit_and_loupe -- --nocapture --test-threads=1
```

- Release build of `lx-app` and `lx-pipe` succeeded.
- `lx-pipe`: **121 passed**, 0 failed, 22 ignored. `presence_twin` matched Develop Texture to the CPU exactly; Develop Dehaze peaked at `5.9604645e-7`. Shipped OpenCL twins matched exactly for Atrous and within `5.9604645e-8` for Dehaze. `stock_cache`, `four_bayer` and `geometry_twin` passed. Native RAW loader: **77 exact, 10 both rejected, 0 differences across 87 inputs**.
- `lx-app` Native: **131 passed**, 0 failed, 17 ignored. `presence_global_local_and_export` kept the forced-CPU reference and matched it. `presence_gpu_fit_and_loupe`, `presence_on_native_raster`, `crop_geometry` and `release_binary_has_no_darktable_dll_import` passed.
- Worktree corpus SHA-256 values matched before and after. D750 `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`. Shared `dtbridge.dll` remained `64027131A7195C32577FBD98E676FA54F66A4C0ED915A15A40016F47354C5B4D`.

Logs: `D:/Dev-temp/luminexis/P5-34/target/part3b-lx-pipe-suite.log`, `part3b-lx-app-suite2.log`, `part3b-drag-d750-native-vulkan.log`.

### Part 3 speed

Five warm live changes per slider on the Nikon D750 at 1169 × 782, Native Vulkan, callback to completed offscreen paint.

| Control | Native Vulkan median (range) |
| --- | ---: |
| Texture | 111.3 ms (101.0–126.0) |
| Clarity | 93.6 ms (80.2–95.7) |
| Dehaze | 121.2 ms (107.6–142.0) |

All 15 warm samples stayed at or below 142 ms.

### Part 3 remaining

- Fresh-input Fit Texture and full Dehaze module timings from Part 2 remain slower than OpenCL. Blocker: those cases still upload, rebuild wavelets or recompute the CPU ambient estimate, and read back.
- History replay still returns each spatial Presence result to the CPU for ordered blends. Blocker: joining the spatial stages, blends and suffix in one GPU history replay.
- Eight-worker Dehaze verification remains open under the six-thread cap.
- GPU crop and non-identity flip remain on the CPU stock path. Blocker: the Native Vulkan graph still rejects those stages.

### Part 3 workspace

The merge of `main` into `p534-presence` is committed on this branch and was not pushed. Generated outputs stayed on D:. Scratch folders from this merge run were removed after the suites. The cargo target on D: contains 21,056,759,016 bytes (19.61 GiB).

## Proposed STATUS row

| P5-34 | Presence | Partial | Texture, Clarity and Dehaze in Develop and drawn masks. After merging main, Native remains the default renderer, Bridge stays out of the runtime, and global Presence still uses the GPU path on Fit and Loupe. Warm D750 Fit drag medians on Native Vulkan are 111 ms Texture, 94 ms Clarity and 121 ms Dehaze. |

## Proposed README text

Develop groups Texture, Clarity and Dehaze under Presence directly after Tone. The same adjustments are available inside drawn mask layers. Texture adjusts medium-scale lightness detail, Clarity uses Local Laplacian contrast, and Dehaze adjusts atmospheric contrast. Each slider runs from -100 to +100 and defaults to zero. Global Presence previews use GPU acceleration where supported. Texture reuses wavelet detail and Dehaze retains the ambient estimate as you drag. Crop, rotate and flip remain available on the Native renderer.
