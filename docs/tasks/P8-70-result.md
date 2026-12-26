# P8-70 — Zoomed drags

## Changes

The resident GPU display keeps one camera slot per view. The first Dehaze setting keeps the demosaic. A repeated setting replaces it with the complete, packed post-lens Dehaze picture. Subsequent Exposure steps read that picture. The key includes the source, mosaic, ROI, Fit bounds, history order, forms, camera stages, flip, crop and all Dehaze parameters. A change after promotion can require one new demosaic. Changing strength continuously then keeps camera RGB. Export and ordered replay do not promote.

A Dehaze drag keeps the 1,072-byte ambient model with that camera and radius. Distance updates the floor on the device. A non-promoting window runs the four transition extrema only over the required tiles plus their support. Each scan still starts at its original 512-pixel tile boundary with the original overlap. Only the scalar edge lanes need the extra divisions. A promoting frame always fills the complete picture. Later edits crop before Exposure when the remaining stages allow it.

Large GPU Clarity frames build all six remap pyramids in turn. Only the two contributing products per pixel in the window and its parent rectangles are stored. Each level includes two extra parent samples on each side. Level zero accounts for implicit padding. Reconstruction keeps global coordinates and writes packed Lab for sharpening. The whole Lab input remains available for Clarity-only changes. Small downsampling passes and small sets of remap terms share submissions within the four-million-point budget. Profiling keeps separate spans.

The GPU window starts on a 32-pixel sharpening block and has at least 48 pixels of support at internal edges. A first test with an unaligned origin differed at the centre. The aligned window matched exactly. Unsupported histories, masks and geometry keep their existing whole-frame or fallback paths.

The CPU detail path reads retained camera pixels directly into the existing 1,024-pixel strip walk through the last point stage before Mixer or Clarity. It reuses retired planes. Bayer Mixer keeps the same published rectangle and rounds only the cold demosaic back to the RCD tile grid. CPU Clarity uses the detail cache for the whole pyramid and crops before capture sharpening and upload. No new dependency or platform code.

`LX_ZOOM_DRAG=exposure|dehaze|clarity` selects the control for `bench/p844/zoom_drag.sh`. Exposure remains the default. Strength runs from 31 to 39 and restores the preset after each zoom.

## Speed

D850, 1920×1080, Exposure drag, milliseconds per painted step. Old Clarity and GPU rows are the supplied P8-69 numbers. CPU rows are diagnostic medians of eight steps in one run per build. The ranges below are step ranges. No seven-pair or darktable comparison.

| View | Mixer CPU old | Mixer CPU new | Clarity CPU old | Clarity CPU new |
|---|---:|---:|---:|---:|
| Fit, 1174×782 | 57.1 | 55.8 (49–61) | 34 | 34.1 (31–37) |
| 1.2×, 1408×938 | 76.8 | 65.9 (62–125) | 43 | 35.2 (33–71) |
| 2×, 2348×1563 | 233.7 | 215.6 (159–234) | 100 | 75.3 (66–102) |
| 100%, 1840×999 published | 259.9 | 181.8 (133–189) | 1385 | 539.9 (526–580) |

| GPU at 100% | Old | New |
|---|---:|---|
| Dehaze | 645 | integrator measures |
| Clarity | 314 | integrator measures |
| All three | 785 | integrator measures |

Used `lx-app.exe --bench-zoom-drag <D850>` with fresh data and catalogue directories, `LX_BENCH_W=1920 LX_BENCH_H=1080 LX_BENCH_SCALE=1 LX_THREADS=32 LX_PIPELINE=native-cpu LX_GPU=off LX_ADVICE_PROFILE=1 LX_PIPE_STAGE_MS=1`. P8-69 ran `LX_ZOOM_EDITS=mixer`. The new build ran `LX_ZOOM_EDITS="mixer clarity"`. The D850 SHA-256 matched before and after each run.

The Mixer filter alone took 119.7 → 117.7 ms at 2×. The four preceding stages took 4.4 ms together in the new build. At 100% the working area shrank from 2320×1860 to 2160×1316. The filter took 142.1 → 90.9 ms. At 100% Clarity the five stages through sigmoid took 86.8 ms together, the full 8288×5520 filter 272.9 ms, Color Out 59.6 ms and upload 7.1 ms. The first version still took 643 ms. The uniform Clarity blend kept the earlier colour stages out of the strip walk. Allowing those strips while leaving the blend in place brought the step to 540 ms.

## Checks

All runs were offscreen. Cargo ran from `luminexis` with one release target on D. The focused commands used `cargo test --offline --release -p lx-app --lib -- <filters> --test-threads=1 --nocapture`.

- Eight workers, `dehaze_display_checkpoint resident_presence` passed 4/4 after the slider work. Fit and the masked Mixer combination passed against ordered replay. Largest reported colour difference 0.0571.
- One worker, `resident_presence_full_and_window` passed 1/1 after windowed Clarity. Eight workers, `dehaze_display_checkpoint resident_presence_full_and_window` passed 2/2 after batching. Twenty warm vs cold Fit comparisons were identical on D750 and X-T5. They cover strength, Exposure, Contrast, Tint, orientation and disable. A planned crop requested fallback with both warm and cold pipes.
- The full D750 and X-T5 comparisons against replay had maximum linear difference 5.06e-6 for individual controls. All three together reached 2.47e-5 linear and 0.00423 Delta E 2000. Published 640×480 rows matched the full graph exactly, including centre and four corners for Dehaze and Clarity, and a separate cold centre. Full graph peak pool sizes stayed at 2.14 / 3.50 GB for Dehaze and 3.06 / 4.23 GB for Clarity. These are full renders, not process or drag peaks.
- Eight workers, `cpu_clarity_publishes mixer_window_cpu scaled_zoom_matches_fit` passed 3/3. Ten CPU Clarity windows matched full rows exactly. D750 Mixer max linear difference 0 at top left, centre and bottom right.
- Final one-worker run, `cpu_clarity_publishes mixer_window_cpu scaled_zoom_matches_fit dehaze_display_checkpoint resident_presence_fit presence_and_defringe_gpu_export` passed 6/6. D750 GPU vs CPU export maximum linear difference 5.06e-6, maximum 16-bit difference one code. The CPU export still uses its original in-place walk. A before and after CPU export bit hash was not measured.
- `cargo build --offline --release -p lx-app` passed. `cargo rustc --offline --release --lib -p lx-pipe -- --emit=asm=<target>/pipe.s -C codegen-units=1` passed. Zero calls matching `call.*__mm256_`. The assembly file and temporary benchmark catalogues and settings were removed. PowerShell `Remove-Item` was denied access to `D:\Dev-temp\luminexis\P8-70\tmp\Intel` during cleanup. The single target directory holds 3,452,084,993 bytes.

## Remaining work

- Mixer misses 120 ms. At 2× the filter alone uses nearly that budget. Exposure changes its input, so the existing kept guide is invalid. A smaller tiled guide needs a separate parity check for the recursive Gaussian edges.
- A strength change reuses ambient light. It still recalculates transition values and guided moments in the tiles it needs. The extrema order depends on the sign of strength. Keeping all guide products across overlapping tiles would exceed the plane budget. Full promotion still incurs one whole filter. No measured ranking of ambient, extrema and guide time is available in the sandbox.
- Clarity still builds every downsample level for all six remaps. Sharing two complete remaps would require another live pyramid. The new code shares submissions only. The 150 ms GPU target, the 5 ms Dehaze overhead target, longest submission, slider timings, process peaks and drag pool peaks need an outside-sandbox trace.
- Planned Dehaze crops still use ordered fallback. Live mask histories, simultaneous Loupe and zoom, device loss, Metal, resized export and every possible upstream edit were not exercised. The device limits and loss recovery path are unchanged. The integrator runs the full suites.

## PERFORMANCE.md section 9

- [ ] Focused checks at 1 and 8 workers. Full before and after suites pending. No tolerance changed.
- [x] No new CPU pixel math. The existing scalar and vector kernels still own the pixels and tails.
- [x] Assembly check recorded above.
- [ ] GPU scratch is pooled. CPU detail reuses retired planes. The existing full pyramid and cold or resized buffers still allocate.
- [ ] Strip and publication walks use lx-par. The cold demosaic trim uses the existing row copy. Timing at 32 workers only.
- [x] Neutral settings skip their filters.
- [x] Point stages use 1,024-pixel strips. Window and support checks above.
- [x] Source and stage keys plus all Dehaze parameters. Warm and cold comparisons above.
- [ ] Bayer and X-Trans Fit, 100% and window coverage. See exceptions above.
- [x] Existing prewarmed f32 device kernels and pooled buffers. No new image readback.
- [ ] Equal-work darktable timings and GPU measurements remain with the integrator.

Proposed guide addition — keep the sharpening block phase when cropping after a global stage. A larger halo alone failed the centre test. Keep the RCD alignment local to demosaic where possible. It saved 1.47 million Mixer pixels per step on D850.

## Proposed STATUS row

P8-70 | GPU Dehaze checkpoint and windowed Clarity reconstruction. D850 CPU Clarity at 100% measured 540 ms. Mixer measured 216 ms at 2× and 182 ms at 100%. GPU timings pending.

## Proposed README text

At 100%, Develop can reuse Dehaze while you adjust Exposure. Clarity reconstructs the visible area on the GPU, and CPU previews send only the visible Clarity window to the display.

## Integrator additions

The shared submissions of Clarity were off in the app, because its device always has timestamps. They now follow the same rule as the other native
stages. The effect is small (178 → 177 ms).

One Exposure step, D850, median of eight, ms, CPU / GPU, GPU outside the sandbox. Dashes were not measured. The rows without a new CPU or GPU figure in
this round (no edit on the CPU, Mixer and mask on the GPU, Texture on the GPU) are from P8-68 and P8-69:

| D850 | Fit | 1.2x Fit | 2x Fit | 100 % |
|---|---:|---:|---:|---:|
| No other edit | 18 / 5 | 23 / 5 | 37 / 7 | 43 / 8 |
| Mixer edit | 58 / 19 | 67 / 19 | 208 / 41 | 189 / 53 |
| Clarity | 34 / 7 | 41 / 7 | 79 / 9 | 541 / 177 |
| Texture | 89 / 6 | 208 / 5 | 469 / 10 | 1,086 / 18 |
| Dehaze | 125 / 5 | 280 / 5 | 542 / 7 | 5,565 / 6 |
| Clarity, Texture and Dehaze | – / 8 | – / 7 | – / 12 | – / 293 |
| Radial mask | 35 / 29 | 37 / 20 | 82 / 44 | 49 / 18 |

Exposure at 100 % on the GPU: X-T5 plain 6, Dehaze 5, Clarity 216, all three 260. D750 8, 6, 57, 86. D850 Clarity right after other edits 259.
Dragging Dehaze itself on the D850: 10 / 10 / 23 / 40. Dragging Clarity: 6 / 5 / 8 / 36.
Whole card peak during these runs, other programs included: D850 8.5 GB, X-T5 7.9, D750 5.3.

Dehaze and Texture on the CPU were timed for the first time. They were as slow before this round (P8-69 build: Dehaze 123 / 284 / 544 / 5,510,
Texture 93 / 213 / 460 / 1,100).

Suites: lx-pipe 173, lx-library 40, lx-app 208 passed (the crash-report test prints one deliberate FAILED line).
