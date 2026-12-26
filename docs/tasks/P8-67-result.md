# P8-67 — slider drags while zoomed

Below 100%, Zoom uses the Fit graph at the displayed physical bounds. It takes a 1:1 window when that needs at least 20% fewer working pixels. A scaled frame records the original extent and the requested bounds. Position is snapped and the returned texture is drawn pixel for pixel, including when Fit floors a dimension. Full frames still serve any wheel step. Before, split and full-resolution sampling require a true full frame.

Fit and Zoom retain separate CPU stages and recyclers. A changed window origin resets the detail stages. GPU rendering shares the mosaic and scratch and swaps one camera checkpoint. Fit continues to update for instruments and committed edits. No new dependency, platform code or shader.

The default Mixer at scale 1 has two guided filters with two Gaussian passes each (sigma 0.75 and 0.5), saturation and Scharr smoothing (sigma 1), and a local gradient. Recursive Gaussian support is infinite. The interactive path adds 64 pixels per Mixer to the demosaic and capture margin. Grade is pointwise. Full rendering and export keep the original band eligibility.

## Offscreen speed

CPU input to painted frame in ms, p50 (p95), 1920×1080, 32 workers. One fresh run per camera, eight measured steps per cell. GPU timings and GPU memory — integrator measures.

| Camera and edit | Fit | 1.2× Fit | 2× Fit | 100% | Peak working set |
|---|---:|---:|---:|---:|---:|
| D850 plain | 15.4 (16.6) | 32.5 (35.8) | 47.7 (51.8) | 49.1 (53.6) | 2.93 GB per run |
| D850 Mixer | 48.5 (50.4) | 113.7 (119.3) | 213.9 (216.8) | 242.8 (244.6) | same run |
| X-T5 plain | 16.2 (17.7) | 32.4 (34.2) | 45.2 (50.8) | 34.5 (38.6) | 2.05 GB per run |
| X-T5 Mixer | 47.1 (48.6) | 115.0 (123.5) | 212.8 (226.4) | 163.3 (170.4) | same run |

The original harness reads Fit before the first zoom. Slint used 20% until the first detail arrived. Publishing the known extent on load makes the unchanged harness use the actual Fit. D850 now renders 1408×938 and 2348×1563 at the two intermediate stops. X-T5 renders 1407×938 and 2346×1563. The supplied baseline used different bounds at these stops.

With the original provisional scale and the new renderer, CPU medians at the two intermediate stops were 41.0 / 63.1 ms plain and 168.3 / 373.1 ms Mixer on D850, 37.4 / 59.9 and 153.8 / 332.1 ms on X-T5. At 100% the supplied Mixer baselines were 3021 and about 2820 ms.

## Verification

- `cargo build --offline --release -p lx-app` passed after A, C, B and the initial extent change. One test compilation ended with rustc STATUS_ACCESS_VIOLATION. The same command passed on retry.
- `cargo test --offline --release -p lx-app --lib --no-run`, then the release test executable with `--test-threads=1 --nocapture zoom_tests controller::loupe:: published_detail detail_margin` and LX_THREADS=1 and 8. **9 passed at each count**. D750 scaled CPU pixels equalled Fit bit for bit. Mixer with live Grade and sharpening matched each backend's full image at top left, centre and bottom right, max absolute difference **0** on CPU and Vulkan. Two Exposure settings across Fit and window required two camera renders total on each backend. Wheel and picker tests cover the frame selection predicates.
- `LX_ADVICE_PROFILE=1 bash bench/p844/zoom_drag.sh <release/lx-app.exe> <d850|xt5> cpu` passed offscreen. Source hashes matched before and after every run. Final target size 2,955,204,608 bytes on D. Empty temporary build directory removed.

## Remaining

- Plain CPU and 1.2× Mixer meet the median targets. Mixer misses 120 ms at 2× and 100%. At 2× the whole scaled graph takes about 160 ms plus 40–44 ms for Fit. There is no scaled window planner preserving resampling phase and filter context. At 100% D850 processes 2320×1860 for a published 1840×999 because RCD and capture origins must align. The detail render alone takes about 185 ms. Exposure changes the Mixer input, so the guided work must run again.
- Masks need global coordinates, defringe needs its threshold-sensitive neighbourhood, Presence needs multiscale context and geometry needs inverse ROI planning. These retain the full route at unity. Larger Mixer radii lack a verified margin and downsampling phase. Simultaneous Zoom and Loupe require a full source.
- Integrator runs full suites, GPU timings, D750 graphics memory check and broader X-Trans pixel parity. No paired darktable comparison or claim of equal work against the provisional-scale baseline.

## PERFORMANCE.md section 9

- [ ] Focused parity passed at 1 and 8 workers. Full before/after suites pending.
- [x] No new CPU arithmetic kernel. Existing lanes and scalar tails unchanged.
- [x] No new AVX2 code requiring an assembly check.
- [x] Detail checkpoints, sharpening storage and retired frames reused. GPU scratch uses the existing pool. No second retained sensor plane.
- [x] Existing parallel graph and row copies. No new serial picture pass. One-worker correctness and 32-worker app timings above. No separate kernel to time.
- [x] Neutral Mixer adds zero halo.
- [x] Existing point operations and tiled sharpening. Mixer overlap tested against full pixels.
- [x] Existing history hashes plus window invalidation. Exposure changes pixels and reuses both cameras.
- [ ] Bayer parity and Bayer/X-Trans drag runs passed. Full Loupe, export, crop and rotation matrix pending.
- [x] Existing prewarmed GPU graph and resident presentation. No new readback path.
- [ ] CPU times and working sets above. GPU and matched darktable comparison pending.

Proposed guide addition — record actual rendered dimensions at every relative zoom stop. The provisional 20% scale made a D850 1.2× Fit request 1989 pixels wide instead of 1408.

## Proposed STATUS row

P8-67 | Zoom uses display-scale rendering and separate camera checkpoints. D750 Mixer + Grade window max error 0 on CPU and Vulkan. D850 / X-T5 100% CPU 49 / 35 ms plain, 243 / 163 ms with Mixer. Mixer at 2× and 100% remains above target. GPU timing pending.

## Proposed README text

Zoomed edits render at the displayed size below 100%. At 100% and above, supported RAW photos can show Mixer and Grade changes using just the visible area and its filter margin.

## Integrator additions

Changes after the review: the previous picture stays until the next one is ready, the render has headroom while the wheel turns, Before and split use
windows again, and the timing tool also covers Clarity and masks. The grade guard no longer takes a driver's shader compile at the first submission
(107 ms of waiting, 0.04 ms of GPU time) for a stuck GPU. Measured GPU time and all later waits are checked as before. The full-size render tests
and the edit-storage speed gate take turns; all limits are unchanged. Tests that need the full-size picture now wait for it, because the photo's size
is known earlier than before.

GPU rows, run outside the sandbox. One Exposure step in the app at 1920x1080, median, ms, before → now:

| D850 | CPU | GPU |
|---|---:|---:|
| 1.2x Fit | 526 → 33 | 228 → 8 |
| 2x Fit | 282 → 46 | 121 → 10 |
| 100 % | 87 → 49 | 58 → 10 |
| 1.2x Fit, with a Mixer edit | 3,049 → 111 | 856 → 32 |
| 2x Fit, with a Mixer edit | 3,015 → 214 | 1,185 → 57 |
| 100 %, with a Mixer edit | 3,021 → 233 | 1,177 → 68 |

X-T5 now: plain 31 / 47 / 37 CPU and 16 / 10 / 8 GPU, with a Mixer edit 115 / 214 / 166 and 38 / 54 / 46. Wheel near Fit 1.6 ms per step; its first step
462 → 203 ms on the CPU and 514 → 68 on the GPU.

Left for P8-68, D850 at Fit / 1.2x / 2x / 100 %: Clarity GPU 219 / 470 / 518 / 2,031 ms, CPU 30 / 61 / 109 / 1,293. Mask GPU 22 / 38 / 59 / 677,
CPU 31 / 61 / 100 / 1,114.

Suites: lx-pipe 173, lx-library 40, lx-app 197 passed (the crash-report test prints one deliberate FAILED line).
