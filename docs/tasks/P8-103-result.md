# P8-103 · Large-window slider drags

## What changed

D850 trace before editing, 5760×3240. With LX_FIT_TIMELINE, LX_MASK_TIMING, LX_PIPE_STAGE_MS and LX_ADVICE_PROFILE, warm Fit took 108–109 ms on the worker, roughly 103,000 page faults. The global GPU result came back as linear RGBA. MaskFit already blended on the device, but uploaded 207,917,024 bytes every step even with cached coverage (67–68 ms in mask submission). At 1.2× the 5300×3529 and 4417×2942 pictures replaced each other’s coverage. Uploads grew to 374,074,000 and 259,896,280 bytes. At unity a warm 6321×3519 window took 100–128 ms including 14–16 ms of host blending, then 28–29 ms of upload. A second Fit could add another 110–117 ms.

- Live RAW Fit and scaled zoom with a shared native device, plus supported live detail windows, now blend Exposure in the private linear snapshot after capture sharpening and Grade, before grain. A prewarmed f32 pass per enabled layer uses the existing Exposure scale and mask order. Display and delayed sampling use the same snapshot. Fit still reads its eight-byte display hash. No full RGB transfer for normal display.
- Guide-independent radial, linear, brush, path, AI raster, circle and ellipse coverage uses the existing CPU rasterizer. Native mask histories are excluded. Windows also require the existing window selector, which excludes circles and ellipses. Coverage alone is retained per document and view, checked against device identity, region, extent, geometry and mask tree. Exposure scale is supplied afresh. No new stored RGB result cache. Device loss clears the planes. Unchanged global Fit with an editable base keeps the incremental compositor.
- Refined edges, colour and luminance selections, parametric ranges, detail masks, reuse, local sharpening, extended local controls, Defringe and unsupported combinations keep their prior routes. Existing native history, CPU and export processing remain in place. A committed masked Fit and settled zoom use the original paths. No change to render_stock or the batch ceiling.
- The previous periodic Fit occupied the foreground revision gate. Uncommitted Fit could also be rejected by refresh_instruments. For zoomed slider input with a shared device outside Loupe, Before and split view, a separate CPU document now renders the last painted edit inside 512×512 from the same decoded source, using the normal render pool. The Navigator has its own Slint input. The main canvas, zoom, Before and clipping overlay never receive a small picture. Each drag has its own bounded reply channel. The analysis document expires after three seconds of inactivity or on photo change. A refresh is requested after 225 ms for a GPU Fit or 150 ms otherwise, at the next painted edit. Release restores the normal Navigator source and full analysis.
- Intermediate checks, ms at Fit / 1.2× / 2× / unity. With only the overlay change, radial medians were 17.8 / 22.8 / 25.9 / 29.7 and p95 was 20.8 / 74.6 / 85.6 / 106.3. A 768 px overview on the foreground worker still gave 107.8 ms Clarity p95 at unity. A separate cold CPU document per gesture gave 42.6 ms radial p95 at 1.2×. The final version reuses the analysis document across nearby drags.

## Offscreen measurements

Release lx-app.exe --bench-zoom-drag, D850 8288×5520, 32 workers, scale 1, fresh LX_DATA and LX_LIBRARY_STORE per process, LX_ZOOM_DRAG=exposure and LX_ZOOM_STEPS=31. LX_ZOOM_EDITS per row. Vulkan used LX_TEST_RENDER_ENGINE=native-vulkan. CPU used LX_GPU=off and LX_PIPELINE=native-cpu. Same executable name, sandbox before → after, ms median (p95), 30 painted steps after warmup. One pair per case on RTX 4090. Seven alternating pairs remain untested. External confirmation remains open.

| Width / engine / edit | Fit | 1.2× | 2× | 100% |
|---|---:|---:|---:|---:|
| 5760 GPU exposure | 16.7 (18.2) → 17.0 (19.7) | 22.2 (72.0) → 22.3 (33.7) | 25.5 (78.1) → 25.1 (27.1) | 29.8 (105.8) → 28.8 (31.3) |
| 5760 GPU radial | 134.6 (139.8) → 17.5 (20.2) | 442.4 (456.2) → 22.6 (34.5) | 232.2 (240.7) → 25.3 (28.8) | 272.1 (277.6) → 29.2 (31.7) |
| 5760 GPU clarity | 23.6 (25.4) → 23.4 (24.5) | 35.4 (126.2) → 35.9 (78.9) | 57.4 (146.3) → 56.7 (59.9) | 60.8 (138.5) → 59.2 (62.0) |
| 5760 CPU exposure | 103.1 (110.4) → 104.7 (112.5) | 162.3 (289.3) → 166.6 (193.9) | 205.7 (343.4) → 208.9 (224.1) | 237.2 (375.3) → 244.7 (259.9) |
| 5760 CPU radial | 174.6 (203.3) → 171.2 (207.4) | 235.2 (509.0) → 242.9 (280.4) | 219.7 (414.0) → 221.7 (231.3) | 261.9 (443.4) → 263.3 (276.5) |
| 1920 GPU exposure | 5.4 (7.5) → 5.9 (7.7) | 5.4 (8.3) → 5.4 (7.3) | 7.6 (10.9) → 8.8 (25.9) | 7.7 (9.9) → 7.3 (9.8) |
| 1920 GPU radial | 14.4 (16.1) → 5.2 (7.3) | 16.6 (35.9) → 5.5 (7.3) | 32.0 (62.6) → 8.7 (29.1) | 19.8 (30.9) → 8.4 (11.2) |

All radial median goals passed. The 1920 radial medians also improved. The p95/median goal passed on CPU and at 2× and unity on the large GPU view. Misses at 1.2× were 1.51× plain, 1.53× radial and 2.20× Clarity. At 1920 the 2× ratios were 2.94× plain and 3.34× radial. Small plain Fit and 2× medians rose by 0.5 and 1.2 ms. Large CPU zoom medians rose 0.5–3.3%. The first overview still creates cold CPU caches and competes for workers. Its precise share of the remaining spikes is unmeasured. The no-regression and universal p95 goals remain open.

## Verification

- Built with `cargo build --offline --release -p lx-app --features gpu-memory-test`. For each of lx-pipe and lx-app ran `cargo test --offline --release -p PACKAGE --features gpu-memory-test --no-fail-fast -- --test-threads=1`. Pipe passed 243, 31 ignored. App passed 298, 4 failed, 75 ignored. All six tests across the three affected targets passed on rerun (302 distinct passes overall). Two long zoom tests exposed stale last_float during a drag. It now exposes the current analysis. The other two failures were unwritable screenshot destinations in p842_auto_wb_shots and workspace_tabs. Redirected only their outputs for this run and restored both files byte for byte. No full rerun after the accessor fix.
- App library test binary with `--ignored --nocapture --test-threads=1`, LX_CA_PHOTO=D850, LX_CA_SECOND=D750. With LX_TEST_POOL_NAN=1, overlay_drag_matches_fresh_camera passed 44 comparisons (peak linear 2.3841858e−6). Three Exposure steps per mask and zoom, radial, linear and brush, opacity change, crop and turn, straighten with Dehaze, Clarity with Noise, then D750 and back on the same device. Fresh CPU Fit or fresh settled GPU detail as reference.
- zoom_drag_refreshes_and_restores_instruments at 100%, 5760×3240. GPU painted 139 steps in 4.00 s with 17 histogram changes and 17 Navigator updates. CPU painted 18 in 4.12 s with 15 each. On release at +0.35 EV, detail floats, Navigator and tone, hue and wheel pixels matched the freshly opened document’s initial commit bit for bit. Cadence measured on plain Exposure only.
- D750 crop_moves_under_every_edit and repair_moves_under_every_edit passed for LX_CA_CASE radial, mixer radial, clarity radial and range. Eight runs, 592 comparisons, peak 8.583069e−6, before final controller and cache refinements. No tolerance changes. SHA-256 unchanged for both camera inputs and all 347 monitored inputs across each suite. No hung commands. No bridge changes.

## Performance guide §9

- [ ] Same thresholds. Full before and after suites at 1 and 8 workers were not run. Three tests passed at each count (mapped_mask_windows_follow_changed_crop, guided_window_and_fixed_cache, exposure_windows_match_full_masks).
- [x] No new CPU kernel. Existing scalar and lx-vmath implementations, including NaN and signed zero, unchanged.
- [x] No new SIMD code to disassemble.
- [ ] Snapshot and coverage buffers use the pool. Coverage rebuilds on a mask or region change. The small CPU render and instrument plots still allocate. No zero-allocation claim.
- [ ] No added serial full-frame pixel walk. Timings at 32 workers only.
- [x] Neutral layers bypass the pass.
- [x] Point blend in place on 16×16 groups. Unchanged window halos. Existing crop and Loupe comparisons above.
- [x] No new picture cache. Existing mask_base checks profiles::Chosen and same_edit. Coverage keys and changed-mask checks above.
- [ ] Bayer Fit, scaled views, unity, crop, turn, straightening and Loupe sampled. No exhaustive X-Trans, band or resized-export matrix.
- [x] Prewarmed GPU f32 overlay on pooled snapshots with deferred linear sampling. No change to the 100 ms limit.
- [ ] No equal-work darktable timing or Metal run. No new platform dependency. Separate five-step radial traces at 5760 with LX_PIPE_MEMORY=1 showed peak process working set 4.52 → 6.06 GB, GPU pool peak 4.76 → 5.15 GB. The second document and resident planes add storage. Total VRAM and worst batch duration were not measured.

Proposed guide change — measure the upload entering a GPU mask pass as well as the pass’s own readback. A reported zero-byte readback hid a 208 MB upload on every Fit step. Check actual histogram changes during zoom, since rendering a frame alone does not guarantee its analysis reaches the screen.

## Integration checks

Repeated independently outside the sandbox, old and new version in turn, fresh process and empty data folder per run. The figures in STATUS are from these runs: three pairs per edit on the GPU, two on the CPU.

- 5760x3240, GPU: radial 17 / 23 / 25 / 29 ms against 134 / 448 / 236 / 272. Plain Exposure and Clarity keep their medians, and the 95th percentile at 100 % falls from 123 to 31 and from 157 to 62. CPU: medians level, apart from one faster plain run of the old version at 1.2x. The 95th percentile at 100 % falls from 382 to 250 and from 436 to 268 (radial).
- 1920x1080: the other edits are level (Defringe with Dehaze, Clarity, Mixer, both, Dehaze, Noise, straightened with Dehaze). At 1.2x Fit the 95th percentile rises from 7 to 13 ms on the GPU and from 23 to 46 on the CPU, and the CPU median by up to 3 ms. Listed in STATUS.
- `overlay_drag_matches_fresh_camera` with NaN in reused buffers passes on four pairs: D850 and X100T, X100T and Leica, Leica and OnePlus, Samsung and D850.
- `crop_moves_under_every_edit`: 10 runs of 96 comparisons with radial and range masks, one of them with NaN. `repair_moves_under_every_edit`: 3 runs of 52. All pass.
- `zoom_drag_refreshes_and_restores_instruments` first failed on the Leica: the test repeated 30 slider values, and that cycle lined up with the refresh interval. It now never repeats a value, with the same limit. It passes on the D850, X100T, Leica and OnePlus on the GPU, and on the D850 and Leica on the CPU, with 15 to 17 updates in four seconds.
- Suites: lx-pipe 242, lx-app 301 and the one deliberate failure, smaller parts 196, both gates. 24 of 24 exports identical to the version before.
