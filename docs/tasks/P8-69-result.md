# P8-69 — Resident Presence

## What changed

Global Dehaze runs on packed camera RGB after lens correction. Two radix selections find the dark-channel and brightness cutoffs on the device. A bit set selects pixels for the original raster-order f32 sum. The result goes straight to the existing tiled guided filter. No ambient model goes to the host.

Texture runs between camera colour mixing and the Colour Mixer. Its Lab L blend keeps the original chroma. Three scalar planes hold two successive coarse levels and the accumulated detail. Each submission covers at most two million wavelet pixels. Clarity uses the existing local Laplacian. Large frames build one remap at a time. Normal native dispatches no longer wait for each band. Develop prewarms the kernels.

Fit and scaled views use the existing native display and deferred linear snapshot. The existing display hash reads eight bytes. At 100% and in Loupe, Clarity and Dehaze use the whole picture. The graph crops after sharpening and returns a texture plus a deferred reader for the rectangle. Texture alone can use its existing halo. Export reads the final linear image. Overlay masks still compose on the host after the global graph. Unsupported history uses ordered replay or CPU rendering.

The graph retains camera RGB across Exposure changes. The pre-Texture checkpoint precedes wavelet processing. The Clarity checkpoint includes source, order, forms, bounds, region and all upstream settings. An Exposure edit drops that Lab plane. A Clarity-only edit can start there. The graph releases unused RGB checkpoints, Mixer scratch and finished pyramid levels. No device limits changed. No new dependencies or platform code.

## Speed

One Exposure step with Clarity +30, D850, 1920×1080, milliseconds. Old CPU and GPU medians come from P8-68. New GPU times and peak graphics memory — integrator measures.

| View | Working size | Old CPU | Old GPU | Target GPU | New GPU |
|---|---|---:|---:|---:|---|
| Fit | 1174×782 | 34 | 34 | <15 | integrator measures |
| 1.2× | 1408×938 | 43 | 44 | — | integrator measures |
| 2× | 2348×1563 | 100 | 104 | <60 | integrator measures |
| 100% | 8288×5520 | 1385 | 1268 | <200 | integrator measures |

Old GPU at 100% was 650 ms on D750 and 1043 ms on X-T5. New GPU rows — integrator measures.

Before editing, ran the P8-68 executable offscreen with `--bench-zoom-drag`, `LX_ZOOM_EDITS=clarity LX_PIPE_STAGE_MS=1 LX_ADVICE_PROFILE=1 LX_THREADS=32 LX_GPU=off LX_PIPELINE=native-cpu` and fresh data. The script writes into P8-67, so I used its environment in PowerShell with a separate output directory. CPU medians were 34.2, 42.0, 95.1 and 1406.7 ms.

Last eight full CPU renders, median ms per line. Exposure 37.4, Color In 49.0, Lab to RGB 34.9, camera colour mixing 71.1, sigmoid 44.1, RGB to Lab 35.0, Clarity 381.7, Lab to RGB 34.3, RGB to Lab 34.3, Color Out 58.6. Stock total 809.4, render 979.5, display upload 106.0. The action includes scheduling and Fit work. These are CPU diagnostics. The old GPU replay also ran host colour, blending and sharpening, moved the Lab input and output across the bus and uploaded the full display. An exact breakdown of the 1268 ms requires the integrator's GPU trace.

## Picture and memory

The new tests compare the resident graph with the existing ordered GPU replay. They check finite linear values and dimensions. Above 1e-5, they compute Delta E 2000 from linear Rec.2020 via XYZ D65 before display quantization. The real-photo limit is 0.5. No existing tolerance changed.

- Fit at 512×342 and 512×341, 24 comparisons. Each sequence uses Exposure 0.1, then 0.4, then changes the active controls from 30 to 45. One camera render per sequence. Largest linear difference 7.25e-5, largest Delta E 0.0118.
- Full at 6032×4032 and 7728×5152, eight comparisons. The eight 640×480 device windows matched the corresponding resident full-image rows bit for bit. Max linear error for each control alone 5.06e-6. Together, D750 2.47e-5 and X-T5 1.01e-5, Delta E 0.00423 and 0.00247.
- Radial Exposure with Mixer and all three controls at Fit, two comparisons. Largest linear difference 1.76e-4, Delta E 0.0571.

Peak pool allocation in decimal GB for full renders. The old route keeps colour images on the CPU. These counts exclude host memory, external textures and driver allocations. The pool budget evicts idle buffers and does not cap live buffers.

| Control | D750 old | D750 new | X-T5 old | X-T5 new |
|---|---:|---:|---:|---:|
| Texture | 4.28 | 3.11 | 7.01 | 4.78 |
| Clarity | 2.73 | 3.06 | 5.07 | 4.23 |
| Dehaze | 1.21 | 2.14 | 1.95 | 3.50 |
| All three | 6.66 | 3.06 | 11.48 | 4.23 |

## Verification

- `cargo build --offline --release -p lx-app` passed. One release target on D, 2,956,544,688 bytes. Temporary settings, catalogue and the failed test scratch directory were removed.
- `cargo test --offline --release -p lx-app --lib presence -- --test-threads=1 --nocapture` with LX_THREADS=1 passed 6/6. With LX_THREADS=8, 5/6 passed on the first run. I set LX_RUNTIME one directory too high. With LX_RUNTIME pointing to luminexis/runtime/darktable, the same command filtered to `grouped_presence_inherited` passed 1/1. Both grouped cases matched the shipped oracle on all 518,400 lanes at both worker counts.
- The existing D750 export test compared GPU with native CPU. Maximum linear errors were 1.97e-6 for Texture, 2.27e-6 for Clarity and 5.06e-6 for Dehaze. Maximum 16-bit difference was one code for each. Defringe also passed.
- The same cargo test command with `texture_windows_match_full` at eight workers passed 1/1. CPU and GPU matched their respective full frames exactly at the top left, centre and bottom right.
- The first Vulkan histogram compile rejected dynamically indexed atomics with the precise SPIR-V bounds policy. The two integer bin passes now use wgpu's standard bounds handling. The first linear-only diagnostic exceeded 1e-5 on some real-photo cases. The new parity test checks the owner’s Delta E criterion on those images. Existing test checks are unchanged.
- Source hashes matched before and after the runs. No GUI, oracle rebuild, or extra target directory.

## Remaining work

- The old peak is exceeded for Dehaze alone and D750 Clarity. Dehaze used to keep only the spatial pass on the GPU. The new graph also holds the camera, colour tail and sharpening planes. Dropping the prefix and pre-tail copies reduced Dehaze from 2.92 to 2.14 GB on D750 and 4.78 to 3.50 GB on X-T5. Further savings need a banded colour tail or different buffer ownership. Device binding and dispatch limits are checked. The pool has no free-VRAM query, so preflight cannot guarantee recovery from physical exhaustion.
- Host mask overlays, native local histories, geometry edits, history sharpening before Texture and unsupported blends still use existing composition or replay paths. Display and export share the same global graph. Simultaneous zoom and Loupe can request the whole frame. Live rotated views, crop, resize, simulated loss and slower devices were not exercised.
- The old GPU stage breakdown, new GPU times, longest submission, D850 peak and equal-work darktable comparison need an outside-sandbox run. The filter splits bound work per submit, not wall time. Full suites remain with the integrator.
- CPU code is unchanged. The global GPU path still has the memory and coverage gaps above. CPU profiling located the main cost in the full pyramid and repeated colour passes.

## PERFORMANCE.md section 9

- [ ] Focused real-photo parity at 1 and 8 workers. Full before and after suites pending.
- [x] No new CPU arithmetic. Existing SIMD and scalar reference unchanged.
- [x] No new AVX2 kernel for an assembly check.
- [ ] Pooled spatial scratch. Idle eviction can still force fresh allocations. The existing immutable display snapshot belongs to the UI.
- [ ] Percentile scans are parallel. Selected ambient pixels retain the reference sum order in bounded dispatches. CPU time measured at 32 workers only.
- [x] Neutral controls omit their work.
- [x] Texture uses its 510-pixel halo. Clarity and Dehaze require full extent. The guided filter retains the existing 512-pixel tiles and overlap.
- [x] Exposure and Presence changes tested against ordered replay. Camera render count checked.
- [ ] Bayer and X-Trans Fit, full and window comparisons passed. Remaining view and export cases listed above.
- [ ] Native f32 shaders prewarmed with pooled scratch. No intermediate image readback for supported global edits. Mask and presentation exceptions above.
- [ ] Pool comparison above. GPU and process peaks and equal-work timings — integrator measures.

Proposed guide addition — measure single controls as well as combinations. On X-T5 the combined pool peak fell by 7.25 GB while Dehaze alone grew by 1.55 GB. Include host and device totals when moving colour processing to the card.

## Proposed STATUS row

P8-69 | Global Texture, Clarity and Dehaze in the native GPU graph. D750 and X-T5 Fit, full and window parity passed. Dehaze and D750 Clarity pool peaks need more work. GPU timings pending.

## Proposed README text

Develop can keep global Texture, Clarity and Dehaze on the graphics card through display and full-size rendering. At 100%, Clarity and Dehaze use the whole photograph to calculate the effect and show the visible area.

## Integrator additions

`--bench-zoom-drag` now also takes the edits `texture`, `dehaze` and `presence` (all three). One Exposure step, GPU, outside the sandbox, median of
eight, ms:

| Edit | Camera | Fit | 1.2x Fit | 2x Fit | 100 % |
|---|---|---:|---:|---:|---:|
| Clarity | D850 | 6 | 6 | 8 | 314 |
| Clarity | X-T5 | 5 | 7 | 9 | 284 |
| Texture | D850 | 6 | 5 | 10 | 18 |
| Texture | X-T5 | 5 | 6 | 9 | 14 |
| Dehaze | D850 | 13 | 16 | 36 | 645 |
| Dehaze | X-T5 | 13 | 16 | 37 | 575 |
| All three | D850 | 17 | 16 | 42 | 785 |
| All three | X-T5 | 14 | 17 | 59 | 688 |

Clarity before: 34 / 44 / 104 / 1,268 on the D850. The Fit and 2x targets are met. The 200 ms target at 100 % is not.
Export times with these edits and process peaks were not measured.

Suites: lx-pipe 173, lx-library 40, lx-app 206 passed (the crash-report test prints one deliberate FAILED line). The batched Clarity preview now writes its own GPU timestamps, so the stage report is complete again.
