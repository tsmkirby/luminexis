# P8-68 — Zoomed slider edits

## Changes

- Presence keyed camera RGB on the entire base history. Each Exposure step therefore repeated RAW processing and demosaic. In the P8-67 offscreen trace the warm bilat stage, including upload and readback, took about 13 ms of a roughly 230 ms Fit step. After reusing camera RGB, warm Fit render lines were around 29 ms, about 11 ms in bilat. These are sandbox diagnostics. GPU timings and graphics memory — integrator measures.
- An Exposure change now invalidates the Lab input but retains camera RGB. Other parameter, order, form, source, bounds or window changes still invalidate the camera. Fit and scaled detail have separate checkpoints. Clarity shares its immutable Lab plane with the upload cache. The GPU kernels were already cached. CPU colour stages, blend, sharpening and transfer costs remain.
- Zoom and Loupe use global pixel centres and full aspect for radial, linear, brush, colour and luminance masks, including combinations and groups on the overlay route. Feather is analytic, with zero extra halo. All ranges sample the unedited guide before any local Exposure. Fixed shapes keep coverage until the window or mask changes. Exposure and blend run in parallel strips of up to 1,024 pixels. Vulkan renders the base and reads only the published rectangle for CPU compositing.
- Texture has at most eight five-tap levels. Their radii sum to 2 × (1 + 2 + ... + 128) = 510 pixels per axis. Reconstruction is pointwise. Add 510 to the demosaic, capture and Mixer margins. Keep the full route below 1,024 working pixels on either axis so the window cannot reduce the band count. Keep the full photo dimensions for curve sampling.
- During a zoomed control or Mixer drag, the detail worker finishes one request and takes the newest queued value. Fit runs on release, zoom-out or a 300 ms pause after presentation. Before, split and simultaneous Loupe keep normal scheduling. Fit keys still identify actual Fit frames. Instruments wait for Fit. No export algorithm, shader, platform dependency or bridge change.

## D850 offscreen speed

CPU input to painted frame, median (p95) ms, 32 workers, 1920×1080. Eight measured steps per cell. One fresh run of all four edits, then a fresh mask-only run after coverage reuse. The harness was invoked directly in PowerShell with the environment from `bench/p844/zoom_drag.sh` because that script writes to P8-67. Used `LX_GPU=off LX_PIPELINE=native-cpu LX_ADVICE_PROFILE=1 lx-app.exe --bench-zoom-drag <D850>`. Peak working set 6.66 GB combined and 3.16 GB mask-only. No paired darktable comparison.

| Edit | Fit | 1.2× Fit | 2× Fit | 100% |
|---|---:|---:|---:|---:|
| Plain | 16.7 (17.3) | 18.5 (22.2) | 34.8 (39.5) | 38.4 (41.9) |
| Mixer | 51.5 (55.5) | 74.1 (79.1) | 175.7 (196.0) | 202.4 (212.0) |
| Clarity | 32.5 (35.0) | 37.5 (50.1) | 82.1 (98.3) | 1019.3 (1034.8) |
| Mask | 31.0 (32.3) | 32.8 (40.2) | 72.0 (74.0) | 42.1 (43.8) |

Fit 1174×782, scaled 1408×938 and 2348×1563. At unity, plain and mask work on 2228×1768, Mixer on 2320×1860. These windows publish 1840×999. Clarity uses 8288×5520.

## Verification

- `cargo build --offline --release -p lx-app` passed. Offscreen Clarity profile used `LX_PIPE_STAGE_MS=1 LX_ADVICE_PROFILE=1 LX_TEST_RENDER_ENGINE=native-vulkan LX_ZOOM_EDITS=clarity` on the supplied baseline and the checkpoint build.
- `cargo test --offline --release -p lx-app --lib -- --test-threads=1 --nocapture` with focused filters and LX_THREADS=1 and 8. Warm versus cold GPU replay after Exposure matched by hash for Clarity, Texture and Dehaze. D750 Texture windows matched full CPU and Vulkan at top left, centre and bottom right, max absolute error 0. Synthetic overlay comparisons covered five mask kinds and a group at three positions. The first colour fixture used a fraction of a degree and selected no pixels. Changed the fixture to degrees and kept the nonempty assertion.
- `cargo test --offline --release -p lx-app --test zoom` passed both tests on CPU and Vulkan. It checks release with coalesced inputs, instrument freshness, zoom-out mid-drag and equality to the same committed Fit edit.
- At each worker count, the Presence and Texture pair passed 2/2. The mask, radial and Loupe set passed 5/5. All 18 synthetic mask comparisons and six D750 radial comparisons had max absolute error 0. The first combined run measured 48.4 ms for masks at unity before the coverage cache.
- D750 and D850 source hashes matched before and after. One release target on D, 3,055,492,907 bytes. Scratch catalogues and settings removed. PowerShell `Remove-Item` reported access denied removing the empty `D:\Dev-temp\luminexis\P8-68\target\tmp\Intel` directory during cleanup. Builds and tests completed.

## Remaining

- 13 of 16 CPU medians are below 150 ms. Mixer at 2× Fit and unity still spends about 176 and 202 ms on detail alone. Exposure changes its guided input. At unity RCD and capture phase alignment still require 4.32 MP for 1.84 MP published. A smaller colour pass would need a separately cropped, block-aligned camera checkpoint.
- Clarity at unity still costs about a second. The coarsest pyramid, padding and sampling phase depend on the full extent. Exposure changes the remaps at every level. Dehaze estimates ambient light from changed RGB before guided filtering. Both retain the full route. Texture and Dehaze drag timings were not measured by the four-edit harness.
- Guided mask refinement uses a full-size-dependent radius and guide. Local sharpening, defringe, extended local history, native drawn groups, paths, circles, ellipses, AI, details, reuse and parametric RGB have no window proof here. These keep full rendering. Range masks still allocate coverage when the guide changes.
- No GPU speed claim. The existing Presence replay still uploads and reads back the spatial stage. Overlay windows also cross the device boundary. Lost-device replay uses the existing worker fallback. Device loss was not injected.

## PERFORMANCE.md section 9

- [ ] Seven distinct focused library tests passed at both 1 and 8 workers with unchanged tolerances. Full before/after suites remain with the integrator.
- [x] Existing Exposure, blend and wavelet arithmetic. No new SIMD kernel or scalar approximation.
- [x] No new AVX2 function requiring an assembly check.
- [ ] Camera, Lab, fixed coverage and retired output reused. Scratch for local Exposure is 16 KiB per parallel band. Range coverage and existing Presence transfers still allocate.
- [ ] No new serial frame scan. Existing coverage composition remains. Correctness at 1 and 8, app timings at 32. No 1-worker speed comparison.
- [x] Neutral controls skip the added work.
- [x] Mask Exposure uses strips. Texture adds 510 pixels. Centre and edges tested.
- [x] Checkpoints include source, geometry, order, forms, bounds and window. Exposure invalidates Lab. Cold replay and panning tests above.
- [ ] D750 parity and D850 drags checked. X-Trans, crop, rotation, Loupe and export matrix pending.
- [ ] Existing GPU twins and pools. No new pipeline. Mask compositing and Presence still use host memory.
- [ ] GPU time and memory — integrator measures. No equal-work darktable run.

Proposed guide addition — compare the sum of stage lines with the whole render. Time before the first logged stage can be a camera cache miss even if a later spatial shader looks expensive.

## Proposed STATUS row

P8-68 | Camera reuse across Exposure changes with Presence. Exact D750 Texture and radial windows on CPU and Vulkan. D850 CPU mask at 100% 42.1 ms. Mixer at 2× and 100% and Clarity at 100% remain above target. GPU timing pending.

## Proposed README text

Zoomed slider edits update the picture first. Fit and the instruments catch up on pause or release. At 100%, supported RAW photos can use the visible area plus filter margins for Texture and for local Exposure with radial, linear, brush, colour and luminance masks.

## Integrator additions

Two changes to the drag scheduling. Fit and the instruments follow a long zoomed drag about every 250 ms instead of standing still until a pause.
A drag that starts while an older Fit is still rendering no longer waits for every later pointer sample. New test:
`long_zoom_drag_keeps_picture_and_instruments_live`.

One Exposure step after these changes, median of eight, ms, CPU / GPU, GPU outside the sandbox:

| D850 | Fit | 1.2x Fit | 2x Fit | 100 % |
|---|---:|---:|---:|---:|
| No other edit | 18 / 5 | 23 / 5 | 37 / 8 | 43 / 8 |
| Mixer edit | 56 / 19 | 72 / 19 | 228 / 41 | 260 / 53 |
| Clarity | 34 / 34 | 43 / 44 | 100 / 104 | 1,385 / 1,268 |
| Radial mask | 35 / 29 | 37 / 20 | 82 / 44 | 49 / 18 |

GPU, Fit / 1.2x / 2x / 100 %: X-T5 plain 5 / 5 / 9 / 5, Mixer 19 / 19 / 39 / 33, Clarity 34 / 46 / 103 / 1,043, mask 21 / 23 / 45 / 15.
D750 plain 5 / 6 / 8 / 8, Mixer 21 / 21 / 43 / 50, Clarity 36 / 45 / 97 / 650, mask 22 / 23 / 63 / 19.
Graphics memory of these runs was not recorded.

Suites: lx-pipe 173, lx-library 40, lx-app 203 passed (the crash-report test prints one deliberate FAILED line).
