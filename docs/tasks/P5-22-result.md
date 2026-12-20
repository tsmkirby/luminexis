# P5-22 — First-photo colour advice latency

## Baseline and method

Read P5-18/19/20/21 results before changes. P5-20 recorded D750 pinned Square, 1217x814 Fit, RTX 4090 Vulkan, software offscreen presentation. First open 1305 ms (336 ms engine init, Fit 1054 ms, advice 251 ms after Fit); warm 864/875 ms (Fit 698/702 ms, after Fit 166/173 ms). Verified fit 36.539% → 37.379%.

This worktree has no prebuilt target. Building the unmodified release audit offline with eight jobs before measuring. The stipulated read-only corpus junction contains D750, Z 6 II, Leica M10 and Canon; Z 5 and Z 9 are absent. No external corpus paths will be accessed. The source corpus SHA-256 before work:

- canon.cr3: 4775DF76433B1E5844BC7A42B95D93EFC8438C0A4CD9681E120E23FE3E3007E8
- d750.nef: F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665
- leica.dng: 26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E
- z62.nef: 1B67D15817DBD4143A1F1089E2F09E319A2A2327C124E2643284509DD7621030

## Source inspection

Worker::spawn currently creates its thread at Controller construction, after window/backend creation. Engine::start and apply_swap are deferred until the first Load or LibraryThumbnail request. Hybrid::prepare_grade is already asynchronous on Load, but GpuPipe stage pipelines are lazy and may compile on the first advice render. The first bridge Fit is retained as the mapped grade source. Advice is verified against actual rendered pixels and must retain the existing protection gates and search order.

## Fresh baseline and first optimizations

The baseline audit includes launch-to-presentation when immediate (timer starts before Headless construction); the delayed case repaints the empty window and pumps for 1000 ms before starting the open timer. Three distinct copied paths are loaded per process. Timing stops after an actual software offscreen repaint, and the audit records exact baseline and verified fit bits and SHA-256 of candidate preview pixels.

D750 baseline immediate Fit 1172 ms, advice 1383 ms; warm 719/740 ms to Fit and 891/923 ms to advice. Delayed open Fit 1055 ms, advice 1271 ms; warm 729/721 and 884/876 ms. First bridge import copied in 7 ms, import in 14 ms, semantic preparation 94 ms, whole Fit render 623 ms. Within Fit, persistent preview initialization/decode was 39 ms and actual preview render 187 ms, leaving ~397 ms for the two filtered exports and remaining frame work. The pinned RAW pipeline puts exposure before colorin/CAT (ADR-002), and the existing pre:exposure and pre:sigmoid qualification always failed on these RAWs. The earlier app nevertheless rendered both intermediate exports. The structural rejection now occurs at the prefix-key qualification step, retaining counts of qualification attempts on every relevant input change and using the same authoritative bridge Fit and mapped grade. Non-RAW paths retain their old measured qualification and display gates.

Engine startup now starts before backend/window construction. GPU preparation starts independently once the shared device is available (immediately in the software offscreen path). The native grade, display and presentation compute pipelines and shared-device loupe/zoom render pipelines are compiled without image dispatch in the background. Vulkan cache uses wgpu PipelineCache with a bounded disk envelope, driver+adapter info, executable BLAKE3 fingerprint, version and checksum. Missing/corrupt/mismatched entries fall back; writes use a temporary sibling then rename. No driver data is loaded from unverified disk bytes. Loupe/zoom wait for the prepared renderer through normal pumping instead of compiling on the UI thread.

Intermediate D750 run with only the second split export removed was 1101 ms immediate, 662/747 ms warm. Removing the structurally unusable first export at the same prefix qualification brought cold (missing pipeline cache) to **911 ms** including launch, Fit 747 ms; warm **457/471 ms** with Fit 297/311 ms. First engine startup 349 ms, import 28 ms, prepare 97 ms, Fit render 229 ms (34.5 ms preview open + 177.5 ms bridge render). GPU startup/precompile 692 ms in parallel. Exact baseline fit bits 4630339281724187283 and verified bits 4630457511017330068 matched all baseline and optimized loads; preview SHA-256 7637b17547e6b86318591389bad306815cf4577b26c9a881584439e7ac196e7c on every load. Verified action: tint shadows toward green, gentler adjustment, same seven scores.

M10 baseline pinned Square resolves with no safe recommendation: immediate Fit 1232 ms, resolution 3036 ms; warm Fit 896/866 ms, resolution 2696/2713 ms. It spends around 1.8 s rejecting Mixer candidates, each 150–180 ms. The native tint trials take around 6–9 ms warm. No speculative candidate rejection has been introduced; a failed quick candidate may still provide refinement evidence, so skipping it on a heuristic can change the recommended edit. The baseline score bits are 4627870060231089336.

The first compile attempt caught an accidental Windows PowerShell text decoding of an existing Unicode test literal. Restored the original UTF-8 text and reran without changing the assertion. Recreated 68 ignored synthetic active inputs for the highlights GPU tests using the exact existing replay.py --active float transformation, only under this worktree's ports/lx-op-highlights/cref. Updated the live pipe test's hardcoded external Nikon input to this worktree's hash-identical corpus D750. Tiny Vulkan grade gate passed (identity error zero, active max 3.5762787e-7). Full app/grade test suite is running.

Both ordinary release suites passed before the next startup refinement: 54 lx-app tests plus three panel subprocess phases, 8 lx-grade tests, and 66 lx-pipe tests; 11 app and 11 pipe ignores at that revision. Logs `p522-app-grade-suite.log` and `p522-pipe-suite.log` in the worktree target. The cache envelope missing/corrupt/mismatch test passed. No GPU fault occurred.

The additional shared-device GPU launch harness exposed a cold Slint first-presentation cost hidden by the software audit. Waiting until Fit before its first paint produced a 482 ms GPU render/submit, 1363 ms to Fit and 1519 ms to advice. The actual app already shows its loading window while the worker renders; the harness was corrected to paint that window immediately after open. Starting advice from the first authoritative bridge Fit on the worker now overlaps verification with this presentation and the independent histogram job, using the same HarmonySearch and protection gates. The Load request carries the selected relationship and cancellation revision; result registration is tied to that revision and Fit bounds. Photos with restored edit histories and zero-copy baselines use the existing UI-measurement route. This reduced shared-device launch-to-advice to 1207 ms (Fit 1166 ms), and warm 523/503 ms. Verified exact fit bits and preview SHA-256 remained identical. Investigating device startup next; the real shared-device launch target is still open at this point.

### Latest launch and corpus measurements

Vulkan-only adapter selection on systems with a discrete Vulkan adapter avoids initializing DX12; non-discrete/unavailable Vulkan retains the original combined selection. RTX 4090 driver 610.88, adapter selection 157 ms and request_device 67 ms, while darktable initialized in 329 ms. Shared-device launch (loading window presented in parallel with Fit and advice) measured **934 ms** first with missing app cache, Fit 899 ms, then **910 ms** on a separately fresh data directory, Fit 870 ms. Warm GPU presentation 482/428 ms and 487/470 ms respectively. A delayed open 1000 ms after the empty window presentation reached Fit 348 ms, advice **519 ms**, warm advice 468/439 ms. The final Fit and advice paints after startup were approximately 5–10 ms and 2–5 ms respectively, including GPU completion; exact verified bits and pixels matched the baseline. No OS window was opened. Logs `p522-vulkan-gpu.log`, `p522-gpu-D750-6-{0,1000}-fresh.log`.

The comparison below uses the same **software offscreen** measurement as P5-20, including a finished bitmap repaint. Immediate timer includes headless app construction; delayed opens after the window has repainted and pumped for 1000 ms. Warm values are the two subsequent loads in the immediate process. Pipeline cache directories are initially empty for both delayed and immediate measurements. Values in milliseconds, rounded from the profile logs. The table uses the final loader-order revision and the preserved original measurement-only audit.

| Photo and relationship | Mode | Before Fit | Before advice (after Fit) | Final Fit | Final advice (after Fit) |
|---|---|---:|---:|---:|---:|
| D750 Square | Cold immediate | 1215 | 1430 (215) | 660 | **740 (80)** |
| D750 Square | Cold after window | 1144 | 1356 (212) | 305 | **405 (101)** |
| D750 Square | Warm | 683 / 733 | 837 / 891 (154 / 158) | 282 / 274 | **372 / 363 (90 / 89)** |
| Z 5 Square | Cold immediate / after window / warm | ? | ? | ? | ? |
| Z 9 Complementary | Cold immediate / after window / warm | ? | ? | ? | ? |
| Leica M10 Auto | Cold immediate | 1296 | 1332 (35) | 712 | **735 (23)** |
| Leica M10 Auto | Cold after window | 978 | 1020 (42) | 348 | **388 (40)** |
| Leica M10 Auto | Warm | 841 / 859 | 895 / 913 (54 / 54) | 334 / 333 | **375 / 378 (41 / 45)** |
| Leica M10 Square | Cold immediate | 1297 | 3116 (1819) | 695 | 2056 (1361) |
| Leica M10 Square | Cold after window | 1190 | 2975 (1785) | 348 | 1735 (1387) |
| Leica M10 Square | Warm | 833 / 862 | 2654 / 2652 (1821 / 1791) | 343 / 347 | 1719 / 1757 (1377 / 1411) |

M10 timing is to an explicit no-recommendation resolution. Auto has zero ranked actions at 98.491% Analogous fit, while Square runs a protected search. The final table incorporates the loader-order startup safety refinement described below. Z 5 and Z 9 were missing from the permitted corpus; requested them staged inside this worktree. No other worktree or external corpus path was used. Previous P5-18 data (not directly comparable) records Z 5 Square 52.382% → 53.294% and Z 9 Complementary 90.278% → 91.212%.

Other available corpus inputs, same software method and immediate mode:

- Z 6 II Square, Fit 1337 → 821 ms, resolution 3895 → 3275 ms. Warm 3358/3479 → 2943/2985 ms. Identical no-recommendation outcome and exact baseline fit bits 4631477004636454195.
- Canon Complementary, Fit 998 → 664 ms, advice 2066 → 1617 ms. Warm 1930/1910 → 1534/1577 ms. Identical action (shift red toward orange, gentler adjustment), exact fit bits 4631848741586143018 → 4631940237811793390, preview SHA-256 dcbaa181fdea16564867f8b03faa6f0086b2b53ddabc6706773388be4dfc9980.
- All four primary comparisons recorded the same seven Fit chips, advice action/detail and exact selected fit bits on each load. For the two with qualifying advice the actual preview pixel hashes also matched. Logs `p522-{before,after-safe}-{D750,M10,Z62,Canon}-*-fresh.log`.

### Fine-grained D750 Fit profile

The optional darktable per-module trace (`LX_ADVICE_MODULE_TRACE=1`, `p522-after-D750-6-0-trace.log`) measures adjacent process-start timestamps, inclusive of intervening conversion/setup. First D750 trace, 1217x814 at 0.202 scale:

| Stage | After time |
|---|---:|
| Engine startup, overlapped | 358 ms |
| File copy and import | 27 ms |
| Semantic/develop preparation | 123 ms |
| Persistent preview open (RAW decode + pipe setup combined) | 40 ms |
| rawprepare | 5.3 ms |
| temperature | 4.6 ms |
| highlights | 23.9 ms |
| demosaic, full input to Fit | 107.6 ms |
| exposure + colorin + channelmixerrgb + sigmoid + colorout | 14.0 ms |
| Preview render total including synchronization and output copy | 172 ms |
| Whole Fit rendering/encoding | 229 ms |
| First native advice trial, including mapped upload, GPU execution and readback | 13.7 ms |
| GPU Fit presentation including bitmap upload (separate shared-device run) | 5–10 ms |

The bridge exposes decode and preview initialization as one preview_open call; separate RAW decode and module setup timings cannot be isolated without modifying the pinned runtime. Slint's paint timing similarly aggregates bitmap upload with render/submit. The two eliminated filtered exports formerly repeated the heavy RAW stages; baseline Fit rendering was ~620 ms including both exports, preview open and the actual final render. The ordinary worker/instrument timings are kept separate from completed presentation.

### Cache robustness

Fresh missing cache created a file; a subsequent process logged `hit`, corrupt test replaced it with invalid bytes and logged `miss`, adapter/build key mismatch (one key byte changed on a valid envelope) also logged `miss`, and the following run logged `hit` after regeneration. D750 advice visible 915/902/909/904 ms respectively, with identical actual Fit scores and pixel hashes on all runs. Logs `p522-after-D750-6-0-{hit,corrupt,mismatch,trace}.log`. The explicit disk-envelope unit test independently checks missing, truncated, checksum-corrupt, and key-mismatched entries. These are app-cache tests on a fresh process; the driver may have its own warm cache. Added the copy checkpoint pipeline to the same cached/precompiled advice group and a regression for changing Square to Auto during the first photo load; final app/grade suite rerun is in progress.

The added cancellation regression passed, but putting it in the existing v2_shell integration-test binary left a second ordinary test in a process that already owned Slint's once-per-process platform and the darktable singleton. Interrupted that waiting test process after identifying the harness conflict (well below the ten-minute limit). Moved the new test into its own integration-test binary and kept software platform selection before worker construction so an attempted duplicate platform setup fails before a worker is created. No existing test was altered or removed. Rerunning the complete app/grade suite in a new data directory.

### Final shared-device and edit measurements

After adding the copy pipeline and separating the cancellation regression, the final GPU executable repeated the first-photo tests with the production shared renderer:

| Case (D750 Square, 1217x814) | Fit | Advice visible |
|---|---:|---:|
| Cold immediate, missing cache | 888 ms | **935 ms** |
| Cold immediate, saved cache hit | 913 ms | **956 ms** |
| Cold process, open 1 ms after empty window present | 353 ms | **482 ms** |
| Cold process, open 1000 ms after empty window present | 392 ms | **555 ms** |
| Warm loads in immediate missing-cache process | 343 / 323 ms | **462 / 472 ms** |

Actual shared-device startup in the missing-cache run was 163 ms adapter selection + 76 ms device creation; background advice/loupe/zoom pipeline preparation took 133 ms. The first loading-window Slint paint had 555 ms render/submit time, overlapped with RAW Fit and advice on the worker. Afterward the Fit and advice paints took ~8.4 ms and ~4.3 ms including completion. Cache hit is confirmed but not a speedup in this small sample, as Slint's independent loading-window paint dominates and varies across runs. All twelve actual candidate preview hashes and exact fit scores matched the unmodified baseline. Logs `p522-gpu-final-D750-6-{0,1,1000}-fresh.log` plus `p522-gpu-final-D750-6-0-hit.log`.

Actual GPU texture verification on the synthetic chart passed independently, with 85.486% → 86.626% Analogous fit, real immutable texture pixel comparison, zero ordinary frame readback, and exact preview/Apply pixels (`p522-final-actual-gpu.log`). The final software offscreen `--bench-latency` D750 exposure drag at the same Fit measured 20 bridge renders p50 45.17 ms (min 37.32, max 52.02); worker render including encoding/hash p50 62.25 ms, handoff 64.4 ms, complete visible software frame p50 74.6 ms (p95 81.6 ms). Release handoff p50 0.1 ms. A separate repeat gave visible p50 74.2 ms. Thus the underlying Fit bridge latency remains approximately 45 ms; the full software offscreen UI measurement includes additional CPU work and is above 45 ms. Logs `p522-fit-bench.log`, `p522-fit-bench-trace.log`.

Final release app/grade suite passed 55 app tests plus three panel subprocess phases, and eight grade tests, with 12 app ignores (including the two explicit profiling harnesses). The new cancellation regression passed in its separate process and the existing v2 shell, GPU loupe, zoom, strength and all numerical assertions passed. `p522-verified-app-grade-suite.log`. The final pipe suite is rerunning after adding the cached copy stage, with the same release/offline settings and temp directories under the worktree target.

### Exhaustive corpus parity and startup safety follow-up

The preserved unoptimized audit executable and the optimized test executable were run in separate fresh processes for each of Auto and the six pinned relationships on all four available corpus RAWs. Each process loaded three independently copied paths. All **84/84** per-load comparisons matched exactly, including selected fit bits, seven displayed scores, action/detail and SHA-256 of each actual qualifying preview. D750 Square, Canon Complementary and Canon Triadic had qualifying proposals; their preview hashes were identical. Other outcomes matched the baseline. Logs `p522-parity-{D750,M10,Z62,Canon}.log`, and the per-photo `p522-{before,after-final}-<photo>-<selection>-0-fresh.log` logs. M10 Square rendered 19 candidates both before and after (nine native tints and ten bridge hue shifts). No safe cheap rejection bound was established for the Mixer proposals; the ranked search remains intact. M10 Auto chooses Analogous at 98.491% and generated zero ranked actions, resolving in 854 ms cold and 471/483 ms warm in the software offscreen audit. The shared-device immediate Auto run also resolved in 792 ms (Fit 753 ms) and 384/391 ms warm.

The extra M10 shared-device delayed-open test then exited with native exception 0xC0000005 (Magick's exception handler), during initial empty-window paint before RAW import, with engine and pipeline startup completed. No Access-denied build path or wgpu device-lost diagnostic was reported. The exact fault site is unknown. Reviewed startup ordering and found Windows process-global DLL directory/default loader/PATH mutation in Engine::start, which had previously run only when UI construction was complete. Separated validated runtime loader configuration from starting the actual engine, so the former now runs before the parallel GPU/engine startup, and moved shared-device advice/lens preparation after the renderer/component construction. The costly engine and pipeline work remains background. The small GPU numerical gate passed immediately after the change, active max 3.5762787e-7 and identity error zero. Rechecking the delayed GPU path and final suite/timings before declaring completion.

### Post-mitigation final measurements

The delayed Leica retry passed at 387 ms after the empty window, then a second fresh delayed process passed at 381 ms. Nine shared-device profile processes completed after the loader/renderer ordering change without a recurrence of the native exception. The exact fault site was never captured, so this is evidence for the mitigation rather than a confirmed diagnosis of the earlier native exception.

| Final shared-device mode | D750 Square Fit / advice | M10 Auto Fit / resolution |
|---|---:|---:|
| Cold immediate, missing cache | 771 / **807 ms** | 762 / **802 ms** |
| Cold open 1 ms after empty window present | 294 / **391 ms** | 344 / **381 ms** |
| Warm from immediate process | 280 / 365 and 289 / 372 ms | 342 / 380 and 351 / 386 ms |
| Cold immediate, cache hit | 772 / **807 ms** | — |

Final shared-device cache corruption and key-mismatch restarts both logged `miss` and safely regenerated data, then the following process logged `hit`. D750 advice 812 / 806 / 790 ms respectively, with exact verified preview hash and fit bits matching the original audit. Logs `p522-gpu-safe-D750-6-0-{fresh,hit,corrupt,mismatch}.log`, `p522-gpu-safe-D750-6-1-fresh.log`, `p522-gpu-safe-M10-0-{0,1}-fresh.log`. The post-mitigation shared GPU actual texture advice test and the D750/Canon corpus Apply audits passed. Actual D750 fit 36.539% → 37.379%, Canon Complementary 47.265% → 47.915%, and synthetic shared texture Analogous 85.486% → 86.626%. Preview/Apply pixels and grade destinations were asserted by existing tests. Logs `p522-safe-actual-gpu.log` and `p522-safe-audit.log`.

All available primary corpus signatures were rechecked after the loader-order change and matched before, with final software timings in the comparison table above. The earlier complete corpus relationship sweep established 84 exact comparisons before the startup safety refinement. The final three package suites are running serially after the safety refinement; the tiny GPU gate and all subsequent actual shared-device launches passed.

Warm native Live-wheel software presentation was 7.34–9.71 ms before and 8.67–10.14 ms after (five drags each); actual shared zero-copy presentation was 2.44–8.34 ms, median 2.94 ms, one prefix upload and zero readback. Logs `p522-grade-drag-{before,after,gpu}.log`. The whole software-window exposure timing above is higher than the 45 ms bridge stage and is reported separately rather than claiming 45 ms end to end.

### Reproduction

From `C:\Dev\LUMINEXIS-advice` use the existing target directory. Stage a disposable worktree-owned photo path (the audit also takes a copy and hashes its source before and after). The selection index is 0 for Auto, 1 for Complementary and 6 for Square. The software audit matches the previous P5-20 presentation method, while the GPU audit explicitly renders and waits for the shared-device Slint texture. A zero delay includes launch before the headless window/backend is constructed; delay 1 is immediately after the first empty-window paint and delay 1000 allows a second of window-up time. Each invocation uses three distinct copies.

```powershell
$env:CARGO_BUILD_JOBS='8'
$env:LX_THREADS='8'
$env:LX_QUIET_CRASH='1'
$env:CARGO_TARGET_DIR='C:\Dev\LUMINEXIS-advice\luminexis\target'
$env:LX_DATA="$env:CARGO_TARGET_DIR\p522-profile-data"
$env:LX_DEFAULT_RAW="$env:CARGO_TARGET_DIR\p522-inputs\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF"
$env:LX_PROFILE_RAW=$env:LX_DEFAULT_RAW
$env:LX_PROFILE_SELECTION='6'
$env:LX_PROFILE_WINDOW_DELAY_MS='0'
$env:LX_ADVICE_PROFILE='1'
$env:LX_HARMONY_TRACE='1'
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --test v2_shell advice_launch_profile -- --ignored --nocapture --test-threads=1
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --test v2_shell advice_gpu_launch_profile -- --ignored --nocapture --test-threads=1
```

Set `LX_ADVICE_MODULE_TRACE=1` only for the optional detailed bridge stage trace, as it adds logging. Use separate `LX_DATA` directories for missing-cache cold processes, and reuse the directory for hit tests. The measurement-only baseline executable is preserved as `luminexis/target/p522-baseline-audit.exe`; it takes the same software profile environment and test filter. The helper scripts `p522-profile.py`/`p522-parity.py` in the same target automate sequential fresh-process comparisons and the ten-minute test timeout. Z 5 and Z 9 can be measured with the preserved baseline by staging them within this worktree and setting `LX_PROFILE_RAW` accordingly.

## Done

- Start the engine on its worker at launch, before backend/window construction. Prepare Windows DLL search configuration ahead of parallel work. Compile the native grade, copy, display, presentation, loupe and zoom pipelines on a background thread and retain the prepared shared-device renderers.
- Persist the Vulkan pipeline cache in `LX_DATA` with the adapter/driver information, executable fingerprint, format version and checksum. Missing, corrupt and mismatched disk data is safely ignored and the file is regenerated using an atomic rename. The final-process hit/corrupt/mismatch/hit tests passed.
- Avoid both unusable filtered RAW prefix exports based on the pinned camera-space module order. Keep the real darktable Fit and its exact linear source for native grading. Queue the existing protected advice search directly from the first bridge Fit and use revision/Fit cancellation. The normal verification route remains for GPU-only baselines and restored histories. No acceptance threshold, oracle, fit size or candidate ranking was changed.
- Final ordinary offline release suites passed 55 lx-app tests plus three panel subprocess phases, 66 lx-pipe tests and eight lx-grade tests, with 12 app and 11 pipe ignores. The added cancellation and disk-cache tests passed. The small Vulkan grade gate, mapped gate (before the loader-order safety refinement), actual shared-device texture advice verification and real D750/Canon hover/Apply audits passed. Final suite logs `p522-safe-app-grade-suite.log` and `p522-safe-pipe-suite.log`. No numerical tolerance or original assertion was relaxed. The live Nikon test now uses the hash-identical source inside the permitted corpus junction.

## Measured

- Final D750 Square shared-device release, RTX 4090 Vulkan, completed 1920x1080 offscreen presentations at 1217x814 Fit. Cold immediate advice **807 ms** with missing cache and **807 ms** with a saved cache hit. Opening directly after the window's first offscreen presentation took **391 ms**. Warm loads took **365–372 ms**. Final software audit in the comparison table measured 740 ms immediate, 405 ms after window, and 372/363 ms warm. Actual verified fit 36.539% → 37.379% and identical preview pixels.
- Leica M10 Auto resolved at **802 ms** immediate, **381 ms** after window, and 380/386 ms warm with the shared GPU. It reports no further grading because the 98.491% Analogous baseline generates zero ranked actions. The pinned Square stress case took 2056 ms immediate, 1735 ms after window and 1719/1757 ms warm (software offscreen).
- Repeated the complete final corpus parity audit **after** the loader-order safety refinement. All 84/84 comparisons matched the preserved baseline (four photos × seven selections × three independent loads per process). The signed result strings, seven score labels, exact selected fit bits and actual verified preview SHA-256 matched. `p522-parity-safe-{D750,M10,Z62,Canon}.log`. All final ordinary suites and corpus comparisons passed without a further native exception or GPU device fault.
- Final D750 exposure edit benchmark (`p522-safe-fit-bench.log`) measured 20 full Fit live drags: direct bridge p50 30.42 ms, worker render plus encode/hash 41.8 ms, input-to-image handoff 43.6 ms, completed software-window frame **49.8 ms p50 / 54.4 ms p95**. Release p50 0.1 ms. The previous trace had direct bridge p50 45.17 ms and visible p50 74.6 ms, indicating timing variation across runs. Cached actual GPU wheel presentation p50 2.94 ms with zero readbacks. No new synchronous engine calls or pipeline compilation were placed on the UI input path.
- Original SHA-256 after the last test matched the before values for all four permitted RAWs and the staged long-name D750 copy. The corpus still contains exactly four RAWs and no new files. No writes to the runtime, fixtures or corpus junctions, no git commands, no GUI windows, no external corpus access, one worktree target, all Cargo invocations offline. No Access-denied build-path error or ten-minute timeout occurred. The one interrupted duplicate-platform harness and the one earlier native access violation are documented above, including the subsequent startup mitigation and retests.

## Open

- Z 5 and Z 9 are absent from the permitted corpus and were not provided during the run. Their direct before/after cold immediate, cold after-window and warm measurements remain unverified. The measurement-only baseline executable is preserved for when those inputs are staged in this worktree.
- The under-one-second target is met in the measured D750 pinned Square and Leica default Auto scenarios, including shared-device cold immediate launch. Leica pinned Square and other unsuccessful or bridge-intensive Mixer searches can exceed one second. Cheap speculative candidate rejection was investigated, but no provably safe precheck was established for those rejected Mixer trials. Preserving their actual-render protection and refinement decisions is necessary for correctness.
- The root address of the single native access violation during the earlier delayed empty-window paint was not captured. Moving process-global loader configuration ahead of concurrent subsystem startup and moving pipeline warmup after renderer construction was followed by nine successful shared-device profile processes, final package suites, safety gate, and final corpus parity. A recurrence was not observed in these retests.
- The pinned bridge reports RAW decode and persistent-preview pipe allocation together, and Slint aggregates bitmap upload with its paint. The stage trace therefore records the exposed combined timings and module process intervals rather than claiming separate decoder or bitmap-transfer timings.
