# P8-106: CPU Defringe during a zoomed drag

The old CPU path needed the entire sharpened Rec.2020 photo to measure one mean squared chroma deviation M. A single 8288 x 5520 RGBA float plane is 732 MB.

## Accuracy experiment before optimisation

Fresh CPU documents, 1920 x 1080 centre, Exposure relative to baseline. Each cell gives absolute M error in percent and pixels above unrounded ΔE2000 0.5. The ratio uses the exact and unsharpened means at 0 EV.

| Photo | EV | No sharpening | With starting ratio | With sharpening |
|---|---:|---:|---:|---:|
| D850 | 0 | 0.989092 / 3899 | 0 / 0 | 0 / 0 |
| D850 | -1 | 0.841171 / 3016 | 0.149398 / 509 | 0 / 0 |
| D850 | +1 | 0.311508 / 1269 | 0.684353 / 2788 | 0 / 0 |
| Leica | 0 | 0.180569 / 184 | 0 / 0 | 0 / 0 |
| Leica | -1 | 0.105764 / 119 | 0.074669 / 82 | 0 / 0 |
| Leica | +1 | 0.128888 / 106 | 0.051587 / 50 | 0 / 0 |

The D850 fails both limits even with the ratio. Capture sharpening stays in the measurement. No sampling or substitution of colour conversions.

## Routes

- Live CPU detail at unity or above, through 50 MP, with an interior view. The stock camera prefix supplies corrected pixels. The point stages and colorout run on rows of 256-pixel column strips in 128-row bands. Each job owns up to 1024 rows. One extra 32-pixel capture block on each internal side preserves the early-stop grid and feeds the blur. Sharpening reads another 8 or 16 pixels. A rolling chroma buffer only sums the interior. Each job also copies its part of the visible rectangle plus correction halo. The ordered f64 reduction gives M. Detection and correction use the same window code as the GPU. No estimated picture or M is cached for later use.
- Dehaze measures ambient light on the corrected camera input and filters the whole crop before Exposure. The ordinary window path can promote a repeated key on the second request. The strip path already needs every pixel and promotes the first full result. Changing the upstream key still costs a full filter. The trace alone does not uniquely identify the original 809 ms outliers.
- Mixer and Shadows/Highlights keep whole stock output and stream the sharpening and mean only. Direct Mixer input would need a row interface for the recursive scans and their flat-column fallback.
- Clarity needs its pyramid, Texture and Noise need wider multiscale support, and straightening needs inverse sampling. These, masks, repairs, sharpening previews, nonidentity live grades and unsupported histories keep the prior path. Unchanged plain pictures can still serve Defringe slider edits. Fit, scaled views, Loupe, release, print, exports and the GPU keep their existing picture routes.

## Live accuracy

Offscreen D850, 1920 x 1080 centre and corner against fresh CPU documents. The 25 settings follow P8-102. Short runs use 0, ±0.5 and ±1 EV plus Shadows -100. Errors are maxima at the harness precision. The release checks compare float bits every sixth setting starting at the third.

| CPU run | Estimated | M error within 1 EV | M error other | Pixels >0.5 near / other | Pixels >2 | Releases |
|---|---:|---:|---:|---:|---:|---:|
| Defringe | 50/50 | 0.00000% | 0.00000% | 0 / 0 | 0 | 4/4 |
| Crop + Dehaze, short | 12/12 | 0.00000% | 0.00000% | 0 / 0 | 0 | 1/1 |
| Mixer, short | 12/12 | 0.00000% | 0.00000% | 0 / 0 | 0 | 1/1 |

The first short runs caught a silent fallback on Shadows -100 (10/12). Streaming from stock brought both to 12/12. The GPU tests still require every live frame to be estimated.

## Verification

Release, offline. Each camera harness received fresh LX_DATA and LX_LIBRARY_STORE directories.

- `cargo test --offline --release --manifest-path ../ports/lx-gc-defringe/Cargo.toml` from luminexis, LX_THREADS and RAYON_NUM_THREADS set together to 1, 8 and 32. 23 passed each. Includes partial strips, tiny sizes, NaN and infinity.
- `strip_picture_and_mean_follow_capture_blocks` in lx-pipe passed at 1, 8 and 32 (0.17, 0.11 and 0.09 s for the test). Includes 525 x 1031, the bottom and right edges, Amount 0 and 40.
- lx-app lib with `--ignored --nocapture`, LX_TEST_RENDER_ENGINE=native-cpu. `fringe_sharpening_accuracy` passed on D850 and Leica. `defringe_drags` as above. `defringe_drags_follow_changed_views` passed on D850 with Nikon 24-70 LCP and D850 Standard DCP and on Leica followed by X100T. Each photo estimated 14 frames through crop, turn, radius, threshold and Dehaze. Noise and subsequent cumulative changes including lens, repairs and profiles used the exact route. Profile changes on the strip route remain unmeasured. `zoomed_defringe_drag_cpu_ends_on_the_exact_picture` passed with and without Dehaze.
- OnePlus One, `crop_moves_under_every_edit`, LX_CA_CASE set to `defringe changes`, `defringe mixer changes`, `defringe noise changes`. All three passed (96 comparisons each). The known GPU Dehaze case was unchanged.
- `cargo test --offline --release -p lx-pipe -p lx-app --no-fail-fast`. Counting parent results, lx-app 299 passed, 3 failed, 77 ignored. Storage reopen p95 was 134.5 ms against 20 ms and passed alone at 8.33 ms after other work ended. Two failures remain. `p842_auto_wb_shots` and `workspace_tabs` cannot write their hard-coded JPEG and PNG destinations outside the workspace. lx-pipe 237 passed, 7 failed, 31 ignored. All seven passed on rerun. Four CR3 cases needed CARGO_TARGET_TMPDIR, two Presence cases needed P534_ORACLE_DIR and the reused-mosaic GPU mask test exceeded the 100 ms RCD batch limit under load. Net 300 app and 244 pipe passes. No tolerance changed.
- SHA-256 unchanged across 188 corpus files, individual camera runs and 55 Presence fixture files. Scratch removed. Release target 12,581,692,790 logical bytes.

## Offscreen speed

D850, `lx-app.exe --bench-zoom-drag`, LX_ZOOM_DRAG=exposure, LX_ZOOM_STEPS=9, LX_BENCH_W=1920, LX_BENCH_H=1080, LX_BENCH_SCALE=1, LX_GPU=off, LX_PIPELINE=native-cpu, LX_PIPE_STAGE_MS=1. One fresh process per LX_ZOOM_EDITS value. Eight painted steps per zoom. Main figures supplied by the owner, then final median (p95) in ms. Peak process working set in decimal GB.

| Edit | Fit | 1.2x | 2x | 100% | Target | Peak |
|---|---:|---:|---:|---:|---:|---:|
| Defringe | 30 -> 28.5 (29.2) | 37 -> 38.0 (135.7) | 72 -> 73.7 (75.9) | 534 (548) -> 404.9 (417.6) | 180 | 3.90 |
| + Dehaze | 33 -> 34.3 (36.5) | 44 -> 45.6 (165.6) | 100 -> 106.1 (164.0) | 455 (1059) -> 400.2 (417.3) | 200 | 6.73 |
| Crop + both | 35 -> 35.2 (42.2) | 37 (988) -> 34.7 (36.8) | 68 -> 69.7 (183.4) | 1035 (1042) -> 292.1 (310.8) | 200 | 3.70 |
| Defringe + Mixer | 44 -> 42.3 (43.4) | 56 -> 53.8 (130.1) | 108 -> 116.1 (119.0) | 936 (968) -> 785.8 (807.1) | 300 | 8.50 |
| Dehaze alone | 22 -> 20.8 (23.2) | 27 -> 27.3 (147.4) | 47 -> 49.3 (140.2) | 45 -> 46.1 (55.0) | | 3.89 |
| Exposure alone | 19.0 (20.8) | 22.0 (115.6) | 39.3 (46.5) | 41.7 (43.7) | | 3.07 |

Every 100% Defringe p95 is below 1.07x median. All four medians miss target. The strip walk alone took 350-375 ms. At an interior job the 256 x 1024 core requires 320 x 1088 sharpened pixels, 33% extra, plus sharpening support. Mixer alone took 309-323 ms on measured steps and its sharpening and mean another 213-226 ms. Reducing overlap and passing Mixer rows directly remain open. The lower zoom medians differ by up to +8.1 ms. A single run against supplied numbers cannot establish non-regression. No paired peak memory or GPU timing baseline was available.

Performance guide finding. Check the reported zoom state and the difference between input and render times. The cropped 1.2x request returned to Fit. The next step took 997 ms including only 213 ms of Fit work. A speculative 7127 x 4250 render displaced Fit. Suppressing idle full-photo prefetch for CPU Defringe with geometry took p95 from 1002.8 to 36.8 ms. First actual Loupe use may now have to wait for its render.

## PERFORMANCE.md section 9

- [ ] Parity before and after. Real-photo experiment before, unchanged tolerances after, 1/8/32 worker checks above. Two screenshot tests blocked.
- [x] CPU lanes. Existing lx-vmath kernels and lane tests retained. New rolling rows tested with NaN and infinity. No new intrinsic kernel.
- [ ] Assembly not rechecked. No changes to AVX2 kernels.
- [ ] No full output plane in the point walk. Worker scratch reused within a render. Camera, cold Dehaze and spatial stock still need picture-sized storage.
- [x] No serial pixel traversal. Fixed job order for final sums. Synthetic 1 and 32 worker timings above.
- [x] Neutral Defringe bypasses the walk.
- [x] Point stages share the strip. Capture block boundaries, blur support and partial ends tested.
- [x] No new cached edit result. Existing camera and Dehaze keys retained. Changed-view and release checks above.
- [ ] Fit, unity, Loupe, crop and turn covered. Bayer and X-Trans changed views tested. No separate paired export, print or resized export benchmark.
- [x] Existing GPU twin unchanged. The visible pixels and tile sums still return to the host. No platform-specific addition. Metal untested.
- [ ] No equivalent darktable Defringe algorithm for an equal-work comparison.

## Integration checks

Repeated independently, old and new version in turn, fresh process and empty data folder per run, three pairs on the D850. The figures in STATUS are medians of these runs.

- D850 at 100 %: Defringe 563 -> 397 ms, with Dehaze 456 -> 401, cropped with Dehaze 1,034 -> 279, with the Mixer 949 -> 783. X100T 270 -> 176, with Dehaze 194 -> 178. Leica level without Dehaze (233), 265 -> 228 with it. Fit, 1.2x and 2x, plain Exposure, Dehaze alone and every GPU row are level. The 95th percentile at 100 % is at most 1.07 times the median.
- `defringe_drags` on the CPU: 11 runs on five cameras, also with Remaining fringes, Mixer with Dehaze and a lens profile. All frames estimated, no pixel above 0.5.
- With Blacks and Whites or AgX only 2 of 12 frames use the strips, with Clarity and Texture or a straightened photo none. The test counts estimated frames and therefore stops there on the CPU. The pictures are correct, they come from the exact route. Blacks and Whites and AgX were missing in the list above.
- `defringe_drags_follow_changed_views` passes on the CPU for D850 then X100T with a lens profile and for Leica then D850, and on the GPU. The zoomed controller test passes on both engines.
- `crop_moves_under_every_edit`: 6 runs of 96 comparisons, `repair_moves_under_every_edit`: 2 runs of 52. All pass.
- Suites: lx-gc-defringe 23 at 1, 8 and 32 threads, lx-pipe 243, lx-app 301 and the one deliberate failure, smaller parts 196, both gates. 24 of 24 exports identical to the version before.
