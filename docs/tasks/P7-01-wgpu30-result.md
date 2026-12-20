# P7-01 wgpu 30 result

## Work in progress

- Read ADR-003, including the wgpu 30 amendment. The prior dependency migration pinned wgpu/naga 30.0.2. Existing Slint uses wgpu 30.
- Recovered the existing target directory after stale Cargo lock files denied access. No additional target directory was created.
- Migrated the lx-pipe device, adapter enumeration, polling, error scopes, mapped ranges, and Vulkan passthrough module API. The offline `cargo check -p lx-pipe --all-targets` passed. Numerical tests and tolerances are unchanged.
- wgpu 30 exposes passthrough on DX12 as well as Vulkan. SPIR-V passthrough is enabled only on Vulkan. Automatic timestamp normalization is disabled, preserving raw timestamp conversion.
- Shared device wiring started by passing the Slint/Library device and queue into the engine pipe. Headless construction remains available.
- Existing before measurements: P5-14 reports mapped graph plus software presentation medians of 11.117 ms Fit and 73.123 ms full (synthetic frames, no controller callback). P6-02 reports 50k river worker readiness 3.61–4.74 ms and software publication 22.21–23.82 ms. Actual physical present is not measured by those baselines.

## Shader and grade validation

The first tiny in-place graph gate failed numerical parity while the isolated grade twin passed. wgpu 30's Vulkan HAL packs descriptor binding numbers densely in ascending logical order (`wgpu-hal/src/vulkan/device.rs`, `wgpu-core/src/device/resource.rs`). Native SPIR-V bypasses the usual Naga remapping, so the sparse in-place grade layout (logical 1, 2) was mismatched. The precise emitter now supplies the same Naga binding map for each actual bind group layout. All three tiny graph gates then passed unchanged. Existing `precise_filmic_spirv_validates` passed with `LX_SPIRV_VAL=C:/msys64/ucrt64/bin/spirv-val.exe` before the binding-map fix; repeat validation pending.

The entire workspace's all-target check passed. An added tiny 17×5 GPU texture regression passed byte-for-byte against the original display buffer, including odd width. It creates a fresh storage/sampled RGBA8 texture on the same device and submits a GPU-only unpack pass. Only the test reads the texture back. The GUI photo canvas now passes this texture to Slint; software/headless paths retain CPU pixels. CPU-derived instrument pixels are prepared asynchronously from the retained linear frame when needed. GPU-only frames have no byte fingerprint (zero sentinel). Library's shared path records timestamp queries without reading back image pixels.

Grade twin tiny, Fit and full fixture tests passed. Fit maximum error 1.6093254e-6 and full 1.9073486e-6 (unchanged ceiling 1e-5); GPU sums 0.632 ms and 11.168 ms. Fit graph all three passed, resident warm readiness 2.400–3.513 ms with grade stage 0.100–0.102 ms and total GPU 0.125–0.173 ms. Full graph is running. These are engine timings, not physical presentation timings.

Full graph passed all three tests, including the fixture-resident latency probe. Warm full ready 21.389–25.825 ms, grade GPU 3.407–5.952 ms and total GPU 6.099–9.525 ms. Full graph measured slower than the historical optimized build; this run used Cargo's debug test profile. lx-pipe library 23/23 (including the added texture parity test and repeated external SPIR-V validation) and lx-grade 7/7 passed. No GPU device loss or driver fault was observed.

The full RAW-loading gates necessarily call `lx-dtbridge::Engine::load`, which makes a private RAW cache copy to prevent darktable from writing sidecars beside originals. lx-library also has an explicit corpus copy test. Asked the owner to clarify whether their test-managed private copies are permitted under the no-RAW-copies rule. Other gates proceed independently.

Filmic twin 3 passed, 1 existing timing test ignored. The full 197-fixture gate completed in 193 seconds (debug). The Slint API requires both texture-binding and render-attachment usages, so the photo output texture includes both. Added an explicit `GpuHeadless` harness using Slint's public FemtoVG wgpu renderer and a caller-owned render target, with no OS surface. It can exercise the engine and Library on the same device and wait for offscreen frame completion.

## Offscreen presentation measurements

The new GPU offscreen synthetic grade/canvas test passed tiny, Fit and full on the RTX 4090 Vulkan device, with zero image readback bytes on every frame. It uses actual Slint main-window rendering to a GPU texture and waits for device completion. Warm five-frame medians (debug build, no controller callback or queue):

- Fit 1600×1069: engine graph wall 2.408 ms, GPU stages 0.104 ms, grade GPU 0.059 ms, Slint paint 9.870 ms, request-to-completed offscreen frame 12.895 ms. Prior synthetic software median 11.117 ms.
- Full 6016×4021: engine graph wall 34.529 ms, GPU stages 23.081 ms, grade GPU 6.529 ms, Slint paint 7.339 ms, request-to-completed offscreen frame 43.330 ms. Prior synthetic software median 73.123 ms. GPU execution was highly variable; warm full totals ranged 19.558–60.578 ms.
- Image transfer and byte fingerprint costs are zero on these GPU texture frames. Slint paint includes submission and wait. The first render has shader/font/UI initialization costs. The display snapshot GPU pass is covered by the completed offscreen frame time; engine stage timestamps represent existing graph stages only.

The actual Live-wheel callback benchmark is implemented as a separate ignored test and requires RAW loading. The Library 50k shared GPU benchmark uses synthetic catalogue records.

Library 50k shared texture gate passed. 28 cards / 57 actual quads at 1562×864. Warm render GPU 0.003–0.005 ms; input to worker texture 0.833–2.473 ms; input to UI publication 1.568–3.833 ms; input through actual offscreen GPU paint 30.057–35.285 ms (median 31.063 ms). Cold first presentation 606.665 ms. Historical software publication was 22.21–23.82 ms, and full screenshot loop mean 271.7 ms; publication and completed render are different endpoints. No image copy was issued on the shared path.

A same-debug-build A/B also reran the unchanged mapped software presentation harness on wgpu 30. Warm Fit median 120.037 ms (GPU stages 0.116 ms, readback 20.393 ms, repaint 81.936 ms). Warm full median 504.601 ms (GPU stages 2.844 ms, readback 272.648 ms, repaint 173.585 ms). The shared GPU presentation medians above were 12.895 ms and 43.330 ms. Historical optimized wgpu 24 timings are recorded separately because build profiles differ.

## Other gates

- `lx-pipe`: highlights modes 5 passed / 1 existing ignored timing; tone equalizer 2 passed / 1 existing ignored timing; gpu_twin 7 synthetic/graph tests passed, 1 existing ignored timing and 9 RAW-corpus tests still pending. Base-curve fusion graph and rawside synthetic coverage passed. The full fixture/corpus gate remains pending.
- `lx-app` library: 24 passed, 3 ignored (two explicit presentation probes and calibration), 1 RAW-copy test filtered. The small Library offscreen GPU test passed both RGBA and texture-import paths. Full RAW-dependent integration suite pending.
- `lx-library`: 8 passed, 2 RAW-copy tests filtered. `lx-grade`: 7 passed.
- Final `cargo check --offline --workspace --all-targets` passed. Cargo.lock contains only one wgpu and one naga entry, both 30.0.2. The standalone historical `spikes/s1_raw_rs` crate (wgpu 31) is outside the engine workspace and was not changed.

Added a dedicated SPIR-V sparse-binding regression. Actual grade-in-place SPIR-V is validated by `spirv-val --target-env vulkan1.0`, and its emitted binding decorations are exactly 0 and 1. Missing binding maps now fail shader generation before submission. The texture parity test also verifies that the previous texture remains intact after a subsequent grade edit. lx-pipe library now passes 24/24, and toneequal plus the seven independent gpu_twin tests re-passed. Grade WGSL validation and the original app 50k model gate passed. All lx-pipe test binaries (including live) compile offline.

The GUI path performs the existing one-time split qualification readback against the bridge before enabling the early GPU suffix. Subsequent ordinary canvas/Live grade frames have zero image readback. Pixel-based variants, harmony search and software headless tests keep the original pixel path. The headless benchmark explicitly uses a shared GPU offscreen platform and reports completion of its texture, since no physical window is allowed.

Only `luminexis/target` was used for compilation. `target/p701-app-data` holds two small benchmark logs; the execution policy rejected removal of those files and their directory. No separate build target or RAW copy was created by this run. The read-only junctions were used only for reads.

Final Filmic fixture gate rerun after fail-closed binding-map validation passed all 3 tests (1 existing ignored timing; 162 s). All app test binaries, including the new ignored actual RAW callback benchmark, compile offline. At the latest disk check approximately 49.5 GiB remained free on C:. No rustc crash required a retry.

Final highlights modes rerun passed 5/5 ordinary gates (1 existing ignored full-resolution timing).

## Completion status

The source migration and shared GPU texture route compiled and were verified by the headless device, exact texture regression, GPU offscreen canvas and 50k Library tests in the previous run. Full merge qualification and performance acceptance remain pending. Opus has now clarified that test-managed private RAW copies are permitted, including the existing original-file hash checks. The implemented benchmark `live_wheel_gpu_presentation` uses `LX_GRADE_BENCH_RAW` and `LX_FIT_PX` (1600 and a value covering the full native dimensions) and asserts GPU routing, zero image readback and stable uploads. No numerical thresholds or existing test assertions were weakened.

## Continuation: qualification and timing audit

All requested offline Cargo invocations were attempted with `CARGO_BUILD_JOBS=8`, `LX_THREADS=8`, `LX_QUIET_CRASH=1` and serial test execution: `lx-pipe` (ordinary suite), `lx-app`, `lx-library`, `lx-grade`, `grade_twin` and `grade_graph` ignored at each of Fit and full, and the ignored RAW Live-wheel GPU presentation benchmark. Every invocation failed before compilation with Windows error 5 opening `luminexis/target/debug/.cargo-build-lock`. The previous target's `debug/deps` directory is absent. The release profile in the same target directory also failed with error 5 creating `target/release`. Automated approval policy rejected removal of the stale lock files. No GPU work, RAW loading or rustc crash occurred in this continuation. Two empty write-diagnostic files (`p701-write-probe` at the workspace root and in `luminexis/target`) were created; removal was rejected. The existing target needs its build-directory access restored before qualification can resume.

### Source-level timing attribution

- The prior Fit 12.895 ms sample includes 2.408 ms engine graph wall (0.104 ms measured GPU stages) and 9.870 ms Slint paint. The corresponding full 43.330 ms includes 34.529 ms engine wall (23.081 ms stages) and 7.339 ms paint. Independent medians need not sum exactly. Library 31.063 ms includes approximately 1.6–3.8 ms to UI publication. The remaining time is offscreen paint and completion. These figures cannot establish a speedup against the owner's historical readback results of 8.19 ms Fit, 40.14 ms full and 22–24 ms Library, especially with differing build profiles and endpoints.
- `GpuHeadless::repaint` renders into an existing GPU output texture and waits for queue completion. No capture or image readback occurs in this harness. The completion wait can include the engine's display snapshot and other shared-queue submissions. Actual window rendering and swapchain acquisition/presentation cadence require separate measurement; the explicit offscreen completion wait is harness-only.
- Slint 1.19.1 `i-slint-renderer-femtovg/images.rs` imports `ImageInner::WGPUTexture` through `create_image_from_native_texture`. FemtoVG 0.28.0 `renderer/wgpu.rs` wraps the texture handle as a non-owned image. This path contains no full-frame CPU image upload. The photo path still creates a fresh texture and runs a packed-buffer-to-texture compute pass per frame; the Library creates a fresh render target per generation. Imported frame identity must remain immutable because before/current images and in-flight UI frames can retain earlier textures. Texture reuse needs an explicit lifetime policy and validation of retained images before deployment.
- `GpuPipe::submit_batch` previously waited for all shared-device work and then issued a second poll when mapping timestamp queries. It now waits once for its own submission with the timestamp mapping already requested. Grade bands likewise wait for their own submission, preserving the original bounded band sizes, five-second poll timeout and 100 ms tile guard. The report wall time now includes timestamp retrieval. This removes a redundant synchronization point and avoids waiting on unrelated shared-device submissions. The code change is uncompiled due to the target-access failure.
- Added `GpuPaintTiming` to separate animation/timer work, Slint CPU render/submission time, and final completion wait in the existing synthetic, Library and RAW Live-wheel probes. `FrameInfo.texture_submit_ms` separately measures CPU time to allocate, bind, encode and submit the photo snapshot. Existing stage GPU timings, render wall, image handoff, UI timings and image readback counts remain available. No assertion was changed. These additions have not yet been compiled or run.

The performance target is still open. The source audit identifies remaining per-frame texture allocation/import and packed-display conversion costs, but their actual contribution and the optimized end-to-end latency must be measured once the build target is writable. No claim of beating the previous readback path is made.

## Continuation after target ownership reset

The existing `luminexis/target` is writable again. Offline compilation of all four requested package test binaries succeeded after updating the isolated `eval_grade_timed` call site to use the submission-scoped timestamp wait. That evaluator now reports submit, wait and timestamp retrieval together, retaining the 16,384-pixel tile size and 100 ms guard. The ordinary pipe unit suite passed 24/24, Filmic passed 3/3 (one existing ignored timing), GPU twin passed 16/16 (one existing ignored timing), and highlights modes passed 5/5 (one existing ignored timing). No test ceilings changed. The Live and remaining suites are still running or pending.

All requested ordinary offline suites passed, serially: `lx-pipe` 24 unit, 3 Filmic, 16 GPU twin, 1 grade shader, 5 highlights, 2 Live, 2 tone equalizer; `lx-app` 25 unit and 11 integration tests; `lx-library` 1 unit + 9 integration; `lx-grade` 7 unit. Existing ignored tests were retained. The tiny grade graph and tiny twin probes passed. An attempted tiny invocation of the fixture twin correctly rejected the unsupported size (it requires Fit or full); both requested Fit/full ignored suites subsequently passed (2 twin + 3 graph tests each). Grade twin Fit/full maximum errors were 1.6093254e-6 / 1.9073486e-6 vs 1e-5; longest isolated submission waits were 0.887 / 2.684 ms. Warm resident graph readiness was 1.414–2.433 ms Fit, 16.992–20.621 ms full. No GPU fault or directory access denial occurred.

### Instrumented debug measurements

Five warm synthetic shared GPU grades, excluding the first cold frame, at 1600x1069 and 6016x4021:

- Fit median end-to-end 10.222 ms; graph wall 1.782 ms; graph GPU 0.118 ms (grade 0.061 ms); texture allocation/encoding/submission 0.330 ms; worker render 2.798 ms; Slint render/submit 7.001 ms; offscreen completion wait 0.290 ms; timer work 0.019 ms.
- Full median end-to-end 29.657 ms; graph wall 20.128 ms; graph GPU 5.350 ms (grade 1.608 ms); texture submission 0.442 ms; worker render 21.997 ms; Slint render/submit 7.429 ms; completion wait 0.576 ms; timer work 0.024 ms.
- Library 50k, nine warm scrubs: median 35.034 ms through offscreen completion, 1.768 ms to publication, 32.904 ms Slint render/submit, 0.347 ms completion wait, 0.004 ms Library GPU execution. The instrumentation isolates the main cost in debug Slint CPU render/submission, with zero image capture/readback.

Actual RAW D750 wheel callback benchmark passed at both Fit 1600x1069 and full 6016x4021. All five samples in each size used the GPU, had zero image readback, retained one prefix upload, and passed the original-file hash check.

- Fit median publication 4.872 ms, completed offscreen frame 17.009 ms (14.325–22.239); graph wall 2.793 ms, GPU stages 0.415 ms, grade 0.291 ms, texture submission 0.366 ms, worker render 3.979 ms, Slint render/submit 11.336 ms, timer work 0.202 ms, final completion wait 0.578 ms, image handoff 0.017 ms, UI handling 0.055 ms.
- Full median publication 16.194 ms, completed frame 26.201 ms (25.419–28.460); graph wall 14.369 ms, GPU stages 3.593 ms, grade 2.144 ms, texture submission 0.388 ms, worker render 15.447 ms, Slint render/submit 9.271 ms, timer work 0.192 ms, completion wait 0.393 ms, image handoff 0.014 ms, UI handling 0.054 ms.
- Graph wall includes CPU encoding/queue synchronization as well as GPU execution; the difference from stage timestamps is not pure CPU time. Per-component medians are independent. Offscreen wait is harness-only, while Slint render/submission and timer work occur in a real window too. There is no capture or image readback in the shared GPU harness. Real swapchain/display cadence remains unmeasured because windows are prohibited.

The previously cited 8.19/40.14 ms baselines were release synthetic presentation timings, with no RAW callback or controller. An offline release benchmark build in the same target is now running to compare equivalents. Full debug already beats the historical full release synthetic median; Fit and Library debug do not.

### Release performance acceptance (RTX 4090, Vulkan)

The optimized build succeeded offline in the same target directory. The final scoped synchronization eliminates the redundant poll in the graph and isolated tile evaluator. All original safety bands and numerical ceilings remain in place. No additional texture reuse or asynchronous wait removal was needed to hit the requested latency targets.

Five warm frames for each synthetic canvas path and actual D750 wheel callback, nine warm 50k Library scrubs. All elapsed times below are milliseconds. The first GPU paint (shader, font and renderer initialization) is excluded from warm medians; its synthetic cost was about 425–430 ms, and the first Library completed frame was 431 ms.

| Release benchmark | Historical readback | Same-build readback | Shared GPU texture |
| --- | ---: | ---: | ---: |
| Synthetic canvas Fit | 8.190 | 8.327 | **2.190** |
| Synthetic canvas full | 40.141 | 48.051 | **7.165** |
| Actual RAW wheel Fit | — | 8.716 | **3.931** |
| Actual RAW wheel full | — | 42.128 | **12.870** |
| Library 50k (historical publication / shared completed offscreen) | 22.21–23.82 | — | **4.049** |

Synthetic shared texture wins by 73% Fit and 82% full against the historical release totals. Actual RAW shared texture reduces the same-build readback presentation median by 55% Fit and 69% full. Every warm release RAW shared sample was under the corresponding historical target (Fit 3.619–6.468 ms, full 10.434–16.818 ms). Both release RAW benchmark variants passed the GPU routing, stable prefix upload and RAW hash checks. Shared samples also passed the zero-image-readback assertion. The release synthetic same-build readback medians were measured with the existing unchanged software harness and matched the historical order of magnitude. Library's more inclusive completed-render endpoint is also below the historical publication-only baseline.

| Shared GPU release component (median ms) | Synthetic Fit | Synthetic full | RAW Fit | RAW full | Library |
| --- | ---: | ---: | ---: | ---: | ---: |
| Graph wall / Library GPU execution | 0.602 | 5.329 | 0.818 | 8.879 | 0.004 |
| Timestamped graph stages | 0.115 | 2.278 | 0.186 | 4.137 | — |
| Grade stage | 0.061 | 0.936 | 0.140 | 2.772 | — |
| Texture allocation, encode, submit CPU | 0.073 | 0.107 | 0.126 | 0.114 | — |
| Worker render wall | 0.889 | 5.776 | 1.384 | 9.747 | — |
| Input to worker texture (Library only) | — | — | — | — | 0.289 |
| Input to UI publication | — | — | 1.867 | 10.716 | 1.427 |
| Slint timer / animation work | 0.004 | 0.006 | 0.026 | 0.036 | 0.003 |
| Slint CPU render and submit | 0.967 | 1.132 | 1.773 | 1.972 | 2.322 |
| Offscreen completion wait | 0.284 | 0.220 | 0.424 | 0.511 | 0.256 |
| GPU image capture/readback and hash | 0 | 0 | 0 | 0 | 0 |
| Input/request to completed offscreen frame | **2.190** | **7.165** | **3.931** | **12.870** | **4.049** |

The RAW controller image handoff is 0.0024/0.0039 ms Fit/full, UI handling 0.0084/0.0137 ms. The timestamped graph stages are a subset of graph wall (CPU encoding, submission, GPU execution and synchronization). Their difference is approximately 0.63 ms Fit and 4.74 ms full on the actual callback; this remainder is mixed CPU and queue/wait overhead, not a direct measure of CPU utilization. Worker wall adds graph preparation, texture submission, and frame construction. The final completion wait includes queued GPU texture snapshot and Slint rendering work and is harness-only as a CPU blocking operation. A real window submits the same rendering work but also incurs swapchain acquisition and display cadence, neither measured here. GPU snapshot execution is included in the final frame endpoint, and has no standalone timestamp. No screenshot capture or host transfer occurs in either shared GPU probe. The software baseline uses its existing repaint buffer without exporting a screenshot. On the same-build RAW readback path median image transfer/CPU buffer creation was 1.805 ms Fit and 24.111 ms full, fingerprint 0.999/2.765 ms, with 6,841,600/96,761,344 bytes transferred per frame. The actual release CPU rendering cost is substantially lower than the debug renderer (roughly 1–2 ms photo, 2.3 ms Library instead of 7–11 ms and 33 ms). Thus debug Slint throughput was the principal apparent slowdown; the release path meets all specified performance targets with measurable margin.

**Final status:** all requested ordinary suites and both sizes of both ignored grade suites passed, plus the actual RAW Live-wheel and 50k Library shared presentation gates. Release timing acceptance passed at Fit, full and Library. No numerical tolerance/test alteration, GPU fault, rustc crash, access denial, new target directory, GUI window, or git commands. Physical swapchain presentation and long-duration frame pacing are outside these headless measurements.
