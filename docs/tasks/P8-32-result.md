# P8-32 result — verification of Build D

Runtime verification of the Build D code review fixes. Everything below was measured in this run on the owner's machine
from the committed tree; nothing is carried over from an earlier task. No product code, test or tolerance was changed and
nothing was committed.

Worktree `C:\Dev\LUMINEXIS-ourpipe`, branch `p821-our-pipeline`, HEAD `318a537` (the review-fix commit). Shared target
`D:\Dev-temp\luminexis\P8-32\target`, `--offline`, `CARGO_TARGET_DIR`, `CARGO_BUILD_JOBS=32` and `LX_THREADS=32` as set by
the owner; no thread limit was lowered. All rendering and benchmarking was offscreen (software Headless, or the shared
Vulkan device rendered into an offscreen texture); no window was ever created. The shared `luminexis/runtime/dtbridge.dll`
was not rebuilt or restaged. Adapter for every GPU row: NVIDIA GeForce RTX 4090, Vulkan, `shader_f64=true`.

Host: Intel Core i9-13900K, 24 cores / 32 logical processors, 32-bit logical CPUs reported to `dt_get_num_procs`.
Measured binary: `D:\Dev-temp\luminexis\P8-32\target\release\lx-app.exe`, 70,365,696 bytes, 2026-12-23 19:17:11 (built from
`318a537` at the start of this run, before any measurement).

Originals, hashed before and after every run that read them, unchanged:

| File | SHA-256 |
| --- | --- |
| `corpus\d750.NEF` | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |
| `corpus\d850.NEF` | `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2` |

## 1. Test suites

All four suites plus the own tests of both `ports/` crates that changed since `9e459aa`
(`lx-op-colorbalancergb`, `lx-op-colorequal`). Run one at a time, `--test-threads=1`, release, offscreen.

~~~powershell
$env:P534_ORACLE_DIR='D:\Dev-temp\luminexis\P5-34\target\oracle'
$env:LX_ROTATEPIXELS_CAPTURES='D:\Dev-temp\luminexis\P8-32\p704'   # rotatepixels fixture set
$env:LX_TEST_RENDER_ENGINE='native-vulkan'
$env:LX_QUIET_CRASH='1'
$env:LX_DATA=<fresh task folder>                                    # isolated per run
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-app -p lx-pipe -p lx-library -p lx-semantic --tests --bins
cargo test  --offline --release --manifest-path luminexis/Cargo.toml -p lx-app      --tests --lib --no-fail-fast -- --test-threads=1
cargo test  --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe     --tests --lib --no-fail-fast -- --test-threads=1
cargo test  --offline --release --manifest-path luminexis/Cargo.toml -p lx-library  --tests --lib --no-fail-fast -- --test-threads=1
cargo test  --offline --release --manifest-path luminexis/Cargo.toml -p lx-semantic --tests --lib --no-fail-fast -- --test-threads=1
cargo test  --offline --release --manifest-path ports/lx-op-colorbalancergb/Cargo.toml --no-fail-fast -- --test-threads=1
cargo test  --offline --release --manifest-path ports/lx-op-colorequal/Cargo.toml      --no-fail-fast -- --test-threads=1
~~~

| Suite | Targets | Passed | Failed | Ignored | Exit |
| --- | ---: | ---: | ---: | ---: | ---: |
| lx-app | 62 | 144 | 0 | 18 | 0 |
| lx-pipe | 30 | 136 | 0 | 22 | 0 |
| lx-library | 6 | 36 | 0 | 0 | 0 |
| lx-semantic | 5 | 48 | 0 | 0 | 0 |
| ports/lx-op-colorbalancergb | 4 | 5 | 0 | 0 | 0 |
| ports/lx-op-colorequal | 5 | 3 | 0 | 0 | 0 |

Build: exit 0, 2 min 04 s, warnings only (dead-code in `lx-app`). Logs: `suites\p832\build-all.log`,
`lx-app.log`, `lx-pipe-rerun.log`, `lx-library.log`, `lx-semantic.log`, `port-colorbalancergb.log`,
`port-colorequal.log`.

**The one `FAILED` line in `lx-app.log` is the expected child.** `panic_writes_a_local_crash_report`
(`crates\lx-app\tests\robustness.rs:23`, panic text `p802 deliberate panic`) panics on purpose in a nested process; its
parent target `robustness` reported `ok. 6 passed; 0 failed` and the suite exited 0. Judged by exit code, as the handoff
instructed.

**First lx-pipe attempt (kept for the record).** Without `LX_ROTATEPIXELS_CAPTURES` set, `rotatepixels_twin` failed 2 of 3
tests with `os error 3` on `target/p704/finepix-s2pro-lanczos3.in` and `target/p704/full-bilinear.in`: the capture fixture
directory is not in the worktree and the test falls back to `<workspace>/target/p704`. With the fixture env var pointing at
`D:\Dev-temp\luminexis\P8-32\p704` (80 files, 0.63 GiB) the whole suite passes 136/0/22. Not a code defect; a fixture
prerequisite that the review's command list omits.

Review items specifically checked and green (module-qualified names as they appear in the logs):

| Review item | Test | Where |
| --- | --- | --- |
| per-worker generations, scoped guard | `cancel::supersession_is_local_to_one_worker_and_one_walk` | lx-pipe:130 |
| checkpoint retirement keeps held frames | `raw_prefix::cache::retiring_checkpoints_releases_only_obsolete_frames` | lx-pipe:156 |
| frame-owned buffer, out-of-order resident read | `worker::hybrid::tests::resident_frames_materialize_their_own_pixels_once_in_any_order` | lx-app:235 |
| serial blur prefix order across partial strips | `worker::colour_blur_keeps_serial_prefix_order_across_partial_strips` | lx-app:223 |
| Library default = all logical CPUs | `parallel::library_defaults_to_all_logical_cpus` | lx-library:52 |
| zoom region tracks pan and scale | `controller::loupe::zoom_region_preserves_the_panned_photo_position` | lx-app:173 |
| raster edge sizing | `controller::library::native_raster_thumbnails_preserve_small_dimensions` | lx-app:171 |
| display hash = packed display | `gpu::pipe::tests::display_texture_matches_packed_pixels` | lx-pipe:148 |
| odd widths / rotated frames | `gpu::stride_test::odd_widths_and_rotated_frames_match_the_suffix` | lx-pipe:154 |
| GPU route vs native CPU | `corpus_histories_match_native_cpu_on_the_gpu_route` | lx-pipe:264 |
| GPU camera reuse + CPU match | `contrast_edit_reuses_gpu_camera_and_matches_cpu` | lx-pipe:272 |
| stock cache vs uncached | `stock_cache_matches_uncached_and_survives_exposure` | lx-pipe:563 |
| Export uses saved edit, cancels queue row | `export_workspace_uses_saved_edit_and_cancels_pending_photos` | lx-app:396 |
| last edit survives restart | `saved_edit_river_survives_restart` | lx-app:325 |
| drag keeps prefix/uploads at minimum | `exposure_drag_keeps_prefix_and_uploads_at_the_minimum` | lx-app:418 |
| masked Fit drag stays resident | `fit_drag_keeps_mask_and_unchanged_exposure_resident` | lx-app:541 |
| Loupe updates and reuses before | `full_resolution_loupe_updates_and_reuses_before` | lx-app:486 |
| zoom inputs, overlays, restore | `zoom_inputs_mapping_overlays_and_session_restore` | lx-app:884 |
| 10k preview cancels cleanly | `ten_thousand_preview_keeps_offscreen_input_responsive_and_cancels` | lx-app:459 |
| mixer auto refreshes on release only | `mixer_auto_refreshes_on_release_without_applying_an_edit` | lx-app:574 |

The existing 1/8-worker correctness runs were left untouched and ran inside those targets (the `p704` `.1.out`/`.8.out`
captures and the thread-invariance cases); no tolerance, ceiling or `#[ignore]` was edited.

## 2. Safety and stress checks (run before any speed table)

A small harness (`D:\Dev-temp\luminexis\P8-32\stress`, its own crate, its own target under that folder) drove the real
`lx_app` library offscreen. It is not part of the product and is not in the worktree.

### 2.1 Overlapping live input faster than rendering, 10 s per camera

1,000+ live edits with a 2 ms sleep and a pump, no wait for a frame, then release at the last live value.

| Camera | Inputs applied | Duration | Distinct shown hashes during drag | Cancelled | Dropped stale | Settled pixels vs isolated render |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| D750 | 3,144 | 10.6 s | 10 | 5,981 | 136 | **MATCH** |
| D850 | 3,176 | 10.8 s | 19 | 6,031 | 127 | **MATCH** |

Revisions kept increasing during the drag (10 and 19 distinct displayed hashes), the settled final frame is bit-identical
to a separate process that renders only the final state (`render` mode, FNV-64 over every float bit), and the reply never
blocked. Release at the last live value happened both before and after its own frame had arrived across the two runs.

### 2.2 Export while editing

Saved a committed edit, exported it as a control with no other input, then exported the same saved state again while
throttled live contrast edits ran for the whole job. CPU and GPU path, both cameras.

| Camera | Path | Live inputs during export | Racing status | Bytes | Differing bytes | Differing decoded pixels |
| --- | --- | ---: | --- | ---: | ---: | --- |
| D750 | CPU | 233 | Saved | 5,597,446 | 2 | 0 (sampled every 7 px) |
| D850 | CPU | 423 | Saved | 20,352,991 | 2 | 0 (sampled every 7 px) |
| D750 | GPU | 120 | Saved | 5,597,446 | 2 | — |
| D850 | GPU | 418 | Saved | 20,352,991 | 2 | — |

Both byte differences are metadata: the `darktable 5.6.2 <timestamp>` software string at offset 304 and one byte inside
the embedded lcms profile at offset 45298. Pixel data is identical. Develop input did not cancel the job; a user queue
cancellation still leaves no partial output (`export_workspace_uses_saved_edit_and_cancels_pending_photos`, green).

### 2.3 Last edit always shown: Fit A → full B → Fit A

| Camera | Fit A | Full B | Fit A again | Same dims | A vs A2 | After a same-size edit |
| --- | --- | --- | --- | --- | --- | --- |
| D750 | 1169×782 | 6032×4032 | 1169×782 | yes | **0 of 3,656,632 samples differ, max abs 0** | 2,742,474 samples change |
| D850 | 1174×782 | 8288×5520 | 1174×782 | yes | **0 of 3,672,272 samples differ, max abs 0** | 2,754,204 samples change |

Returning to Fit reproduces the exact earlier frame, and a same-dimension state change does produce new pixels, so the
Fit frame is not being served from a stale key.

### 2.4 Resize, undo, photo switch, held old frame

| Check | Result |
| --- | --- |
| Fit follows resize 1920×1080 → 1600×900 → 1280×720 | 1169×782 → 900×602 → 633×422 |
| Undo returns to the resized state | true |
| Frame held across Fit/Loupe/Export changes and resizes | unchanged, same length (3,656,632) |
| Photo switch while a Fit frame is in flight | new Fit 633×422, new hash |

### 2.5 Memory over repeated edits and zoom cycles

100 distinct edits, then 10 zoom/close cycles, working set after idle:

| Camera | Baseline | Per 20 edits | After 100 edits | After 10 zoom/close |
| --- | ---: | --- | ---: | ---: |
| D750 | 1,174 MB | 1,178 / 1,179 / 1,175 / 1,175 / 1,177 MB | 1,181 MB | 1,181 MB |
| D850 | 1,216 MB | 1,210 / 1,211 / 1,213 / 1,213 / 1,213 MB | 1,269 MB | 1,985 MB |

The 10-cycle D850 figure is one-time allocation, not a leak. Over 100 zoom/close cycles the working set rises and then
falls back:

| Camera | 100 zoom/close cycles (working set per cycle, MB) |
| --- | --- |
| D750 | starts 1,127, peaks 1,706 at cycle 40, settles at 1,296 from cycle 61 to 100 |
| D850 | starts 1,879, peaks 2,940 at cycle 47, falls to 1,442–1,485 by cycle 100 |

No sustained per-edit or per-cycle rise. No cache-dependent pixels: the same state produced identical bits across
processes and across the A→B→A return.

### 2.6 Forced device failure

Destroyed the shared device under a live Fit edit and then committed a further edit.

| Camera | Before | After | Waits | Panic | Deadlock | CPU recovery |
| --- | --- | --- | --- | --- | --- | --- |
| D750 | gpu=true | gpu=true | `wgpu Validation Error: Buffer with 'rcd border params' label is invalid` | none | none | **not taken** |
| D850 | gpu=true | gpu=true | `wgpu Validation Error: Buffer with 'rcd tile params' label is invalid` | none | none | **not taken** |

No crash and no hang, but the frame kept reporting `gpu=true` with `readback=0` after the device was destroyed, and the
CPU recovery in `worker/native.rs:653-663` never ran. `Device::destroy()` is a harsher fault than the "forced device read
failure" the review asked to probe: it invalidates every buffer, so the error surfaces earlier in the walk as a wgpu
validation error rather than as a failed sampling read. The sampling-time CPU recovery path is therefore **not proven** by
this run; the underlying `panic_writes_a_local_crash_report` robustness target is green and the process survived.

## 3. Fit drags, CPU (`LX_GPU=off`)

`--bench-fit-drag RAW`, 20 samples per control, 20 controls per window. `LX_BENCH_W`/`LX_BENCH_H`/`LX_BENCH_SCALE` for the
larger windows (offscreen; no OS window). Threads: ours `LX_THREADS=32`, darktable `--threads 32`.

Darktable 5.6.2 CPU is `darktable-cli RAW OUT.tif --width W --height H --hq false --core --disable-opencl --threads 32
-d perf`, `pixel pipeline processing` from `-d perf`, **median of runs 2–4** at each actual Fit size. Darktable OpenCL is
the same command without `--disable-opencl`; every run processed 9 ops on GPU and 1 on CPU, so OpenCL really was in use.

### 3.1 Exposure, both paths

| Window | Fit | ours CPU p50 / p95 | dt CPU | dt OpenCL | vs dt CPU | vs dt OpenCL |
| --- | --- | --- | ---: | ---: | --- | --- |
| 1920×1080 @100% | 1169×782 | 50.3 / 52.8 ms | 138 ms | 101 ms | 36% | 50% — pass |
| 2560×1440 @100% | 1708×1142 | 95.7 / 98.3 ms | 153 ms | 111 ms | 63% | 86% — pass |
| 2560×1440 @150% | 2562×1713 | 196.2 / 205.9 ms | 189 ms | 133 ms | **104% — miss** | **148% — miss** |
| 3840×2160 @100% | 2785×1862 | 228.7 / 230.2 ms | 202 ms | 141 ms | **113% — miss** | **162% — miss** |
| 3840×2160 @150% | 4178×2793 | 485.6 / 494.8 ms | 278 ms | 190 ms | **175% — miss** | **256% — miss** |
| 1920×1080 @100% | 1174×782 | 51.1 / 55.4 ms | 262 ms | 166 ms | 20% | 31% — pass |
| 2560×1440 @100% | 1714×1142 | 97.2 / 99.6 ms | 266 ms | 172 ms | 37% | 57% — pass |
| 2560×1440 @150% | 2571×1713 | 202.5 / 206.1 ms | 284 ms | 196 ms | 71% — pass | **103% — miss** |
| 3840×2160 @100% | 2795×1861 | 232.5 / 236.9 ms | 293 ms | 203 ms | 79% — pass | **115% — miss** |
| 3840×2160 @150% | 4193×2793 | 500.8 / 512.2 ms | 377 ms | 254 ms | **133% — miss** | **197% — miss** |

All five controls, ours CPU p50 / p95 (ms):

| Window | D750 exposure | contrast | saturation | highlights | sharpen | D850 exposure | contrast | saturation | highlights | sharpen |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1920×1080 | 50/53 | 52/57 | 53/55 | 37/39 | 24/26 | 51/55 | 53/56 | 53/56 | 35/38 | 25/26 |
| 2560×100% | 96/98 | 101/105 | 99/105 | 67/74 | 44/47 | 97/100 | 102/111 | 101/112 | 66/69 | 45/47 |
| 2560×150% | 196/206 | 219/227 | 213/217 | 133/137 | 91/95 | 203/206 | 222/230 | 218/221 | 137/139 | 94/98 |
| 3840×100% | 229/230 | 257/263 | 247/250 | 155/158 | 105/108 | 233/237 | 257/267 | 256/263 | 158/163 | 108/110 |
| 3840×150% | 486/495 | 552/563 | 539/544 | 327/332 | 221/223 | 501/512 | 565/573 | 555/565 | 338/343 | 227/230 |

The owner CPU gate ("match or beat darktable 5.6.2's CPU on the real app path") is met at 1920×1080 and 2560×1440@100% on
both cameras, met on the remaining D850 windows except 3840×150%, and **missed on all four large D750 windows and on
D850 3840×150%**. Against darktable's best backend (OpenCL) the CPU path loses five of ten windows.

### 3.2 Stage timing beside every slower CPU row

`LX_PIPE_STAGE_MS=1` on the same bench. Instrumented runs carry per-frame `eprintln!` cost, so their absolute numbers are
not comparable to §3.1 (for example D850 3840×150% exposure reads 721 ms instrumented vs 501 ms measured); the shares
below are what the stage timers attribute, and the row label is the measured un-instrumented p50.

| Slower row | Measured p50 | Stage sum attributed (ms, per-control median) | Largest stage |
| --- | ---: | --- | --- |
| D750 2560×150% exposure | 196 ms | render 259: stock 182, sharpen 71, encode 2 (no colourbalance in this control) | `stock` (camera + prefix replay) |
| D750 3840×100% exposure | 229 ms | render 213: stock 122, sharpen 84, sigmoid 26, colorout 21, channelmixer 34, exposure 16, colorin 11 | `stock` |
| D750 3840×150% exposure | 486 ms | render 457: stock 263, sharpen 178, sigmoid 58, colorout 48, channelmixer 73, exposure 36, colorin 22, working→lab 13, lab→working 8 | `stock` |
| D750 3840×150% contrast | 552 ms | render 517: **colorbalancergb 204**, stock 322, sharpen 177, sigmoid 57, colorout 46, channelmixer 75, exposure 37, colorin 23 | `stock`, then `colorbalancergb` |
| D750 3840×150% saturation | 539 ms | render 516: **colorbalancergb 196**, stock 317, sharpen 181, sigmoid 59, colorout 46 | `stock`, then `colorbalancergb` |
| D750 3840×150% highlights | 327 ms | render 298: **colorbalancergb 195**, stock 100, sharpen 182, shadhi 61, sigmoid 56, colorout 33 | `sharpen` + `colorbalancergb` |
| D750 3840×150% sharpen | 221 ms | render 199: sharpen 180, stock 0, shadhi 61, colorout 33 | `sharpen` |
| D850 3840×150% exposure | 501 ms | render 677: stock 480, sharpen 182, sigmoid 58, colorout 49, channelmixer 73, exposure 36, colorin 26 | `stock` |
| D850 3840×150% contrast | 565 ms | render 533: **colorbalancergb 206**, stock 330, sharpen 183, sigmoid 58, colorout 49, channelmixer 74 | `stock`, then `colorbalancergb` |
| D850 3840×150% highlights | 338 ms | render 304: **colorbalancergb 198**, stock 105, sharpen 182, shadhi 66, sigmoid 58, colorout 33 | `sharpen` + `colorbalancergb` |
| D850 3840×150% sharpen | 227 ms | render 201: sharpen 183, stock 0, shadhi 66, colorout 35 | `sharpen` |
| D850 2560×150% exposure | 203 ms | render 186: stock 107, sharpen 73, sigmoid 23, colorout 20, channelmixer 29, exposure 14, colorin 10 | `stock` |
| D850 3840×100% exposure | 233 ms | render 217: stock 124, sharpen 86, sigmoid 26, colorout 23, channelmixer 33, exposure 17, colorin 12 | `stock` |

The two dominant costs on every slower row are the cached-stock render (`gap stock`, which carries camera RGB and the
colour-in replay) and the capture-sharpening pass (`gap sharpen`, 71–183 ms depending on size). Colour Balance RGB adds
196–206 ms on the contrast, saturation and highlights rows at 4178×2793 / 4193×2793. Darktable's whole CPU pipe at that
size is 278 ms (D750) and 377 ms (D850).

## 4. Fit drags, GPU (shared Vulkan device, resident presentation)

`--bench-fit-drag-gpu RAW`. Every row reports `gpu=true`, `readback=0`, `hash_readback_bytes=8`. `linear_snapshot_bytes`
is the frame's own 4-lane linear snapshot (14.6 MB at 1169×782 up to 186.7 MB at 4178×2793) and is not a display readback.
Gate: p95 ≤ 150 ms on every drag.

| Window | Fit | D750 exposure p50/p95 | worst p95 (control) | D850 exposure p50/p95 | worst p95 (control) | Gate |
| --- | --- | --- | --- | --- | --- | --- |
| 1920×1080 @100% | 1169×782 / 1174×782 | 6.5 / 8.1 | 8.5 (saturation) | 12.7 / 14.5 | 14.5 (exposure) | pass |
| 2560×1440 @100% | 1708×1142 / 1714×1142 | 8.6 / 10.0 | 11.3 (contrast) | 8.6 / 11.4 | 11.4 (exposure) | pass |
| 2560×1440 @150% | 2562×1713 / 2571×1713 | 15.9 / 27.6 | 27.6 (exposure) | 15.5 / 16.6 | 16.6 (exposure) | pass |
| 3840×2160 @100% | 2785×1862 / 2795×1861 | 23.8 / 30.1 | 30.1 (exposure) | 16.6 / 18.4 | 18.4 (exposure) | pass |
| 3840×2160 @150% | 4178×2793 / 4193×2793 | 51.2 / 54.8 | 54.8 (exposure) | 52.3 / 53.8 | 53.8 (exposure) | pass |

**Ten of ten GPU rows pass p95 ≤ 150 ms**, including 3840×2160 @150% which missed in P8-31 (193.0 ms). Against darktable's
best backend the GPU path is 3–27% of the OpenCL pipeline time on every window, i.e. 4–30× faster. Presentation (`paint`)
is 1.4–3.5 ms p50 per row.

## 5. First zoom, zoomed edits, Loupe, latency, colour touch, strips

`--bench-zoom`, `--bench-loupe`, `--bench-latency`, `--bench-interaction`, `--bench-strips` at the default 1920×1080
window. Median of 3 fresh processes for the single-shot rows.

| Row | D750 CPU | D750 GPU | D850 CPU | D850 GPU |
| --- | ---: | ---: | ---: | ---: |
| first 100% zoom | 1,002 ms | 304 ms | 2,088 ms | 568 ms |
| zoomed exposure edit | 1,354 ms | 337 ms | 2,403 ms | 644 ms |
| first Loupe (first Z) | 1,001 ms | 303 ms | 2,037 ms | 571 ms |
| cached Loupe reopen | 2.4 ms | 3.1 ms | 3.4 ms | 3.4 ms |
| Loupe pointer → presented p50 / p95 | 2.8 / 3.3 ms | 4.6 / 18.3 ms | 3.6 / 5.3 ms | 6.2 / 23.9 ms |
| wheel to presented, 100% (n=60) | 2.7 ms p50 | 4.4 ms p50 | 2.5 ms p50 | 5.3 ms p50 |
| pan to presented (n=60) | 2.4 ms p50 | 3.3 ms p50 | 2.1 ms p50 | 3.2 ms p50 |
| slider drag p50 / p95 | 55.3 / 57.6 ms | 19.6 / 21.2 ms | 55.8 / 58.3 ms | 19.3 / 21.5 ms |
| colour-touch p95 | 166.5 ms | 31.4 ms | 167.4 ms | 32.6 ms |
| exposure-slider via interaction bench | 53.1 / 55.7 ms | 14.9 / 16.1 ms | 51.6 / 54.0 ms | 14.6 / 14.9 ms |
| tone-strip drag | 51.3 / 55.0 ms | 14.9 / 15.4 ms | 52.3 / 54.5 ms | 15.4 / 16.7 ms |
| release → committed visible frame | 0.2 ms | 0.2–0.3 ms | 0.2 ms | 0.2 ms |

`--bench-strips` (geometry only) reports Fit 1169×782 (D750) and 1174×782 (D850) and 2× device plots 1362×72, 1362×60 on
both paths. It still does not time a tone-strip pointer drag; the `tone-strip` row of `--bench-interaction` above is the
closest measured equivalent and it does include the strip redraw (14–17 ms p50 on its own).

No darktable row exists for these. `darktable-cli` has no pointer gesture: it has no Fit→100% zoom transition, no Loupe,
no live slider and no colour touch. The only comparable darktable figure is the CLI pixel pipeline for a full-size render,
which is §6.

## 6. Full export

`--bench-export RAW OUTPUT-FOLDER`: decode, pipeline, encode, write through the real offscreen worker, queue and atomic
publisher. JPEG quality 95, sRGB, original dimensions (6032×4032 and 8288×5520 confirmed on disk). Inner timer is the
queue-to-publication figure the bench prints; external wall is the whole process, which is what darktable's wall time is.

darktable: `darktable-cli RAW OUT.jpg --hq true --core --disable-opencl --threads 32
--conf plugins/imageio/format/jpeg/quality=95 -d perf`, same photos, same size, JPEG q95. Median of runs 2–4. The OpenCL
variant is identical without `--disable-opencl` (9 ops on GPU, 1 on CPU; `finalscale` reported a 1:1 copy/crop of
6032×4032 and 8288×5520).

| Camera | Path | ours inner | ours external wall | dt CPU pipe | dt CPU wall | dt OpenCL pipe | dt OpenCL wall |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| D750 | ours CPU | 1,539 ms | **1,616 ms** | 378 ms | **1,471 ms** | 274 ms | **1,652 ms** |
| D750 | ours GPU | 1,041 ms | **1,314 ms** | | | | |
| D850 | ours CPU | 2,892 ms | **2,975 ms** | 691 ms | **2,225 ms** | 509 ms | **2,310 ms** |
| D850 | ours GPU | 1,726 ms | **2,008 ms** | | | | |

Verdicts on external wall, which is the like-for-like comparison:

| Row | vs dt CPU | vs dt OpenCL |
| --- | --- | --- |
| D750 CPU | 1,616 vs 1,471 ms — **10% slower, miss** | 1,616 vs 1,652 ms — 2% faster, pass |
| D850 CPU | 2,975 vs 2,225 ms — **34% slower, miss** | 2,975 vs 2,310 ms — **29% slower, miss** |
| D750 GPU | — | 1,314 vs 1,652 ms — 20% faster, pass |
| D850 GPU | — | 2,008 vs 2,310 ms — 13% faster, pass |

Stage timing for the slower CPU exports (`LX_PIPE_STAGE_MS=1`, instrumented):

| Camera | exposure | colorin | lab→work | channelmixer | sigmoid | work→lab | colorout | gap stock (full) | stage total | export_ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| D750 | 77 | 46 | 17 | 149 | 118 | 26 | 95 | 622 | 1,150 | 1,520 |
| D850 | 141 | 99 | 31 | 277 | 231 | 64 | 192 | 1,113 | 2,148 | 2,973 |

The unaccounted remainder (D750 ~370 ms, D850 ~825 ms) is RAW decode, JPEG encode and the write. Channel mixer RGB is the
largest single module at full size (149 / 277 ms); the stock render is the largest single block (622 / 1,113 ms).
darktable's whole pipe is 378 / 691 ms.

Warm masked regression, `--self-test corpus OUT` (import, develop, mask, export), CPU and GPU:

| Photo | Load | Mask | Export CPU | Export GPU | JPEG | Luma mean / spread |
| --- | ---: | ---: | ---: | ---: | --- | --- |
| d750.NEF | 407 / 430 ms | 116 / 146 ms | 1,960 ms | 1,185 ms | 6032×4032 · 5059 KiB | 40.5 / 37.8 (identical on both paths) |
| d850.NEF | 574 / 567 ms | 113 / 132 ms | 4,041 ms | 2,426 ms | 8288×5520 · 19019 KiB | 71.7 / 50.6 (identical on both paths) |

Both runs report `originals unchanged: 2/2` and `sidecars written beside sources: 0`.

## 7. Parity

Perceptual parity, measured with the project's own metric (`compare_display`: 8-bit code distance and Oklab ΔE ×100):

| Comparison | max code (8-bit) | p99.9 code | max ΔE Oklab | p99.9 ΔE | Verdict |
| --- | ---: | ---: | ---: | ---: | --- |
| Export CPU vs GPU, D750 | 4 | 0 | 0.0212 | 0.0000 | pass |
| Export CPU vs GPU, D850 | 9 | 0 | 0.0181 | 0.0000 | pass |
| Self-test (masked) CPU vs GPU, D750 | 5 | 0 | 0.0180 | 0.0000 | pass |
| Self-test (masked) CPU vs GPU, D850 | 15 | 0 | 0.0259 | 0.0000 | pass |

Repeatability: the same export run twice on the same path is byte-identical in pixels (0 differing samples, CPU and GPU),
so the differences above are CPU-vs-GPU, not run noise.

GPU route vs native CPU, `gpu_route_parity --nocapture` (`suites\p832\gpu-route-parity-nocapture.log`):

| Route | max abs (linear) | max code16 | ΔE Oklab |
| --- | ---: | ---: | ---: |
| d750-default | 1.55e-6 | 1 | 0.0106 |
| d750-colorequal | 4.29e-6 | 1 | 0.0049 |
| d750-colorbalancergb | 4.50e-6 | 1 | 0.0046 |
| d750-rgbcurve | 3.12e-5 | 2 | 0.0041 |
| d750-sharpen | 1.43e-6 | 1 | 0.0106 |
| d750-filmicrgb / agx / basecurve | 4.77e-6 | 1 | 0.0031 |
| d750-crop-full | 8.09e-2 | 5301 | 0.0456 |

Every route is inside the owner's perceptual gate (max abs ≤ 1e-5, **or** ≤ 1 code at 16-bit, **or** ΔE2000 < 0.5).
`d750-crop-full` has a large linear max abs but a ΔE of 0.046, so it is perceptually a pass and was not investigated
further, as the owner's 2026-12-22 rule requires. `rgbcurve` at 3.12e-5 with 2 codes of 16-bit and ΔE 0.0041 also passes
on the code-value and ΔE limbs.

## 8. Threads

| Setting | Value | Evidence |
| --- | --- | --- |
| ours, `LX_THREADS` | 32 | `--bench-export` prints `threads=32` |
| ours, `CARGO_BUILD_JOBS` | 32 | build completed in 2 min 04 s with all cores |
| ours, `LX_THREADS` unset | 32 (identical) | see below |
| darktable, `--threads` | 32 of 32, **static** | `[dt_init --threads] using 32 threads of 32 for openmp parallel sections (static)` |

**darktable really uses the team it reports.** `OMP_DYNAMIC` was already `FALSE` in the inherited environment, and
`darktable.c:1599` also calls `omp_set_dynamic(FALSE)` after `omp_set_num_threads(...)` at line 1598, so the team is static
and pinned at 32. Sampling the process's own CPU time against wall time during a 4193×2793 render gives a peak effective
parallelism of **24.8 threads** and the `-d perf` `(N CPU)` column gives a CPU/wall ratio of 11.3–16.9× across the Fit
rows (for example D850 3840×150%: wall 0.354 s, CPU 5.969 s = 16.9×). The process peaks at 43 OS threads, which includes
the GTK/GLib pool and is not the OpenMP team. The team is therefore genuinely 32-wide, static, and only partly occupied by
this pipeline — not a hidden 1-thread run.

**`LX_THREADS` removed: a user gets the same 32.** In a fresh process with the variable unset, `--bench-export` reports
`threads=32` and the Fit rows match the 32-thread run within run-to-run variation:

| Row (D750 CPU) | `LX_THREADS=32` | `LX_THREADS` unset (2 runs) |
| --- | --- | --- |
| exposure p50 / p95 | 50.3 / 52.8 ms | 53.6 / 56.5, 53.9 / 57.4 ms |
| contrast | 52.3 / 57.1 ms | 56.2 / 59.5, 55.7 / 58.3 ms |
| saturation | 53.0 / 54.9 ms | 54.4 / 57.6, 54.9 / 56.3 ms |
| highlights | 36.6 / 38.5 ms | 37.6 / 40.0, 37.7 / 40.3 ms |
| sharpen | 24.2 / 25.5 ms | 27.2 / 28.3, 26.9 / 29.1 ms |
| export inner | 1,526 ms | 1,510 ms |
| 3840×150% exposure p50 | 485.6 ms | 499.0 ms |

The small systematic difference (3–4 ms on the default window) is the difference between the `--bench-fit-drag` process and
the larger Windows session, not a thread count change; the large-window row is 2.8% apart. For contrast, forcing
`LX_THREADS=8` on the same export gives 2,149 ms, so the thread setting is real and 32 is what an unconfigured user gets.

## 9. What failed, and why

1. **`rotatepixels_twin` needs a fixture directory that is not in the worktree.** First lx-pipe run exited 101 with 2
   failures (`os error 3` on `target/p704/*.in`). Setting `LX_ROTATEPIXELS_CAPTURES` to the P8-32 fixture copy makes the
   target and the whole suite pass. The review's command list does not mention it. No code change needed; the integrator
   should add the variable to the standard suite command.
2. **CPU large-window Fit still loses to darktable.** Four D750 windows and D850 3840×150% are slower than darktable CPU;
   five of ten windows are slower than darktable OpenCL. Stages in §3.2.
3. **CPU export loses on external wall.** D750 CPU 10% behind darktable CPU, D850 CPU 34% behind; D850 CPU also 29% behind
   darktable OpenCL. Stages in §6.
4. **First zoom and first Loupe still wait on a full-resolution frame.** CPU 1.0 s / 2.1 s (first 100%), 1.0 s / 2.0 s
   (first Z); GPU 0.30 s / 0.57 s. The first frame after load is not the cost — the full-resolution graph is.
5. **Forced device destruction does not reach the CPU recovery path.** §2.6: no crash and no hang, but the frame kept
   reporting `gpu=true` after `Device::destroy()` and the recovery branch in `worker/native.rs:653-663` never ran. The
   error surfaced as a wgpu validation error on `Queue::write_buffer` during the next walk instead of as a failed
   sampling read, so this run does not prove the recovery path.
6. **`LX_EXPORT_TRACE_STAGES` is a dead end for measurement.** Setting it only makes the GPU export path return
   `"stage trace uses the CPU export graph"`; no trace is printed. The export stage numbers in §6 come from
   `LX_PIPE_STAGE_MS=1`, which does work.
7. **Stage-instrumented rows are slower than the real ones.** `LX_PIPE_STAGE_MS=1` costs up to 44% on a row (D850
   3840×150% exposure 721 ms instrumented vs 501 ms measured), because it prints several lines per frame. All speed
   verdicts in this file use the un-instrumented numbers; the stage tables are for shares only.

## 10. Remaining gaps, largest first, with the responsible stage

1. **CPU export, D850: 2,975 ms external vs darktable 2,225 ms CPU / 2,310 ms OpenCL.** Responsible: the full-size stock
   render (`gap stock` 1,113 ms) and channel mixer RGB (277 ms), then decode/encode in the unaccounted 825 ms.
2. **CPU Fit at 3840×2160 @150%: D750 486 ms, D850 501 ms vs darktable 278 / 377 ms CPU and 190 / 254 ms OpenCL.**
   Responsible: `gap stock` 263 / 480 ms, `gap sharpen` 178 / 182 ms, colourbalancergb 204 / 206 ms on three of the five
   controls.
3. **CPU Fit at 3840×2160 @100% and 2560×1440 @150%: 229–257 ms vs darktable 141–203 ms OpenCL.** Responsible: the same
   `stock` + `sharpen` pair, at 122–147 / 84–86 ms.
4. **First 100% zoom on the CPU: 1.0 s D750, 2.1 s D850** (GPU 0.30 / 0.57 s). Responsible: the cold full-resolution graph;
   the prefetched full frame is not yet what the first zoom waits on.
5. **First Loupe: 1.0 s / 2.0 s CPU, 0.30 / 0.57 s GPU.** Same cause as item 4.
6. **CPU export, D750: 1,616 ms vs darktable 1,471 ms CPU.** Responsible: stock render 622 ms and channel mixer 149 ms.
7. **Colour touch on the CPU: 166.5 / 167.4 ms p95** (GPU 31.4 / 32.6 ms). Responsible: one full Fit render plus the strip
   redraw; the GPU path is already inside 35 ms.
8. **CPU slider drag p50 55 ms** (GPU 19.6 ms) at the default window, where darktable CPU Fit export is 138 ms — already
   ahead, but the CPU path is the one that has to carry the large windows too.
9. **Forced device destruction does not demonstrate CPU recovery** (§9.5). Needs a fault injected at the sampling read
   rather than at the whole device.
10. **`--bench-strips` still does not time a tone-strip pointer drag.** The interaction bench's `tone-strip` row covers it.

## 11. Checks not run

- **No real OS window** was opened, per the host rule. Every row is the real `lx-app` binary driven offscreen through the
  software Headless path or the shared Vulkan device rendered to an offscreen texture at the requested logical size and
  scale. A visible window's compositor cost is not in these numbers.
- **No darktable row for zoom, Loupe, colour touch, strips or live sliders.** `darktable-cli` has no equivalent pointer
  gesture, so those rows are ours only.
- **CPU recovery after a device read failure was not demonstrated** (only a full device destruction, §2.6).
- **A 4K-display DPI change on real hardware** was not exercised; `LX_BENCH_SCALE` reproduces the logical size and scale
  factor offscreen.
- **No separate hardware utilisation counter** was recorded for our pipeline. Thread counts are from the binaries'
  own reporting (`threads=32`) and, for darktable, from its `-d perf` team line plus sampled CPU/wall.

## 12. Disk

`D:\Dev-temp\luminexis\P8-32\target` is **10.61 GiB (11,396,212,943 bytes)** after deleting `debug`, `test-tmp`, `tmp` and
the scratch harness target. The P8-32 folder total is 12.16 GiB, including the 0.63 GiB `p704` rotatepixels fixture set
and the 0.14 GiB `presence-cpu-ref` reference. Export JPEGs, darktable TIFF/JPEG renders, the 100-cycle memory dumps and
all intermediate scratch were deleted after the hashes in this file were recorded; `measure\p832` keeps only the logs and
text results. The shared `dtbridge.dll` was neither rebuilt nor restaged. Drive C was not written to.

## Proposed STATUS row

| P8-32 | Verify Build D, measure it, write the results | Done | All suites green on `318a537`: lx-app 144, lx-pipe 136, lx-library 36, lx-semantic 48, colorbalancergb 5, colorequal 3. GPU Fit drags pass p95 ≤ 150 ms on all ten rows (worst 54.8 ms at 3840×150%), 4–30× faster than darktable OpenCL. CPU Fit beats darktable 5.6.2 CPU at 1920×1080 and 2560×100% on both cameras; 3840×150% still loses (D750 486 ms vs 278 ms). Export: GPU beats darktable OpenCL on external wall both cameras; D750 CPU is 10% behind darktable CPU and D850 CPU 34% behind. GPU vs CPU export within 9 codes and ΔE 0.021, p99.9 zero. Export while editing produces identical pixels; 100 edits and 100 zoom cycles show no per-edit or per-cycle memory growth. [P8-32](tasks/P8-32-result.md) |

## Proposed README text

Develop's speed was re-measured end to end. On the GPU, a Fit slider drag now answers in 6–55 ms at every window size up
to 3840×2160 at 150% display scaling, well inside a tenth of a second, and 4–30 times faster than darktable's OpenCL
pipeline. On the CPU, a default-size drag is 50 ms, about a third of darktable's 138 ms, and stays ahead up to a
2560×1440 window at 100%; very large high-DPI windows are still slower than darktable.

Export improved a lot: a full 24 MP or 45 MP JPEG takes 1.3–2.0 s on the GPU and 1.6–3.0 s on the CPU. That beats
darktable's OpenCL export on wall time for both cameras on the GPU and matches it on the CPU for the 24 MP file; the 45 MP
CPU export is still about a third slower than darktable. Editing while an export runs does not disturb the export: it
produces the same pixels as an export of the untouched state.

The first zoom to 100% and the first Loupe still wait for a full-resolution frame (about 0.3 s on the GPU, 1–2 s on the
CPU); after that, panning, the wheel and Loupe tracking stay in single-digit milliseconds. GPU and CPU pictures agree
within one to a few 8-bit code values, with no visible colour difference.
