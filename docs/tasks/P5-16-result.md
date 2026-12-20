# P5-16 ? Fine strip instruments

## Implementation

- The baseline measured roughly 8,192 strided pixels into 96 bins, rasterized a 96x64 image and stretched it across the strip.
- The new measurement covers every pixel of the active linear full-fit frame. Tone uses `tone_position(luma(rgb))`. Colour uses the existing `has_colour` gate, `sample_ucs` chroma weight and `HueAxis` with the current hue shift. The 1,024 bins are reduced from fixed 32,768-pixel bands in index order through lx-par. Double-precision accumulation makes the result repeatable regardless of band scheduling.
- The original grey fill colours, tone gradient and square-root height scaling are retained. The plot is rasterized to the Slint plot rectangle in device pixels, with a four-sample horizontal interpolation and fractional vertical alpha coverage. The five-tap Gaussian has sigma approximately one bin. Hue wraps at the seam and the two tone clipping bins are isolated from smoothing and carried into the edge columns.
- The bounded analysis queue measures and rasterizes on its background worker. It retains the 24 ms presentation head start and coalesces edits without resetting the first pending deadline. Layout-only updates reuse the measurement. Obsolete frame, hue-shift and layout results are rejected. The original Harmony wheel remains sampled separately.
- Cached the red axis origin in HueAxis, preserving the original arithmetic for every hue shift and removing per-pixel recomputation.

## Performance

Release, offline, CARGO_BUILD_JOBS=8, LX_THREADS=8, LX_QUIET_CRASH=1. Nikon D750 copied from the read-only corpus into the target directory before the final benchmarks. Slint software offscreen, no OS window. For the pinned runtime the photo route was `bridge` (the oriented pre-exposure/pre-sigmoid split failed qualification). The fit and full-resolution measurements therefore use the deterministic lx-par CPU path.

The preferred resident-frame wgpu compute histogram is still outstanding. GPU-rendered PhotoFrames currently use their worker-side lazily materialized linear CPU twin for the instruments. The final linear GPU plane is a private pipeline scratch buffer and is released after identity-grade frames. The current change preserves exact shared axis arithmetic and avoids adding work to the shared GPU presentation queue. The 249 ms full-resolution CPU cost remains a performance gap against a GPU implementation.

| Active frame | Pixel count | Measurement (both) | Raster (both) | Device plots |
| --- | ---: | ---: | ---: | --- |
| Fit, 1217x814 | 990,638 | 11.079 ms | 0.111 ms | 681x36 / 681x30 |
| 2x DPI Fit, 2435x1628 | 3,964,180 | 44.256 ms | 0.244 ms | 1362x72 / 1362x60 |
| Full, 6016x4021 | 24,190,336 | 249.427 ms | 0.086 ms | 681x36 / 681x30 |
| Same full frame at 2x DPI | cached | 0.000 ms | 0.223 ms | 1362x72 / 1362x60 |

Times are wall-clock measurement and raster times recorded in the app latency log, excluding the presentation head start and separate Harmony analysis, and include both strips. The full-resolution run sets LX_FIT_PX=6016. The displayed size is verified from the actual image buffers at 1x and 2x, with resize and current-frame checks. No UI-thread pixel scan or rasterization. The earlier release integration run measured software presentation during dragging at median 4.93 ms, p95 5.18 ms, max 5.37 ms across 20 frames.

Repeat with the release executable and `--bench-strips <raw>`, with LX_FIT_PX unset for Fit and set to 6016 for full resolution. Use a copied RAW in the target directory.

## Screenshots

Both 1920x1080 captures are from the normal Slint offscreen `--screenshot-v2` route with the same D750 photo, exposure +0.35 and vibrance +12. The baseline was captured with the pre-change executable. The after image shows the 1024-bin fractional-coverage plots. The zoom image contains the two actual strip areas at 2x nearest-neighbour magnification, before on top and after below.

- [Before](../readme/strips-before.png)
- [After](../readme/strips-after.png)
- [Zoomed comparison](../readme/strips-zoom.png)

## Verification

- Offline release lx-app test suite passed, with 29 unit tests and 12 integration tests passing and 8 existing ignored tests. No existing tests removed, weakened or enabled beyond their normal selection.
- Added tests for tone and hue axis bin positions, all-pixel accounting, repeatable weighted reduction, physical raster dimensions, fractional alpha and clipping spikes.
- Existing offscreen v2 screenshot run passed at 1920x1080, 2560x1080 and 3440x1440 before and after. The 2x DPI benchmark confirmed native 1362x72 and 1362x60 buffers.
- All commands used one target directory, `luminexis/target`, and Cargo offline. No GUI window, git command or GPU fault occurred.
- Strengthened the existing v2 layout integration test to wait for the actual Tone and Colour image dimensions to match their resized plot rectangles. The strengthened test passed on a targeted offline rerun. The first build attempt for this test exited from rustc with STATUS_ACCESS_VIOLATION (0xc0000005), with no filesystem Access is denied diagnostic. A single unchanged retry compiled and passed.

## Live wheel regression

- Reproduced through the normal software-offscreen Slint presentation with an eight-patch PNG chart. `lx-chroma` measured 6,912 chromatic samples and the Live image contained 18 distinct cloud raster pixels. Their maximum distance from the wheel centre was only 24.08 px on the 100 px dial. Auto and the six relationship scores were 88%, 45%, 15%, 76%, 50%, 70%, 88%, confirming that the colour analysis was populated.
- `lx-app/src/instruments.rs` multiplied raw OKLab chroma by the dial radius. P5-05 documents the earlier relative-chroma gain, while P5-09 explicitly records a hard 0–1 chroma range (outer ring = 1.0). This documents the return to the compressed scaling by P5-09. P5-04 also records plotting raw chroma. The exact source change cannot be established from the task results alone. The prototype uses `min(1, relative_chroma * 1.7)` in `develop-v2.html`; its relative RGB chroma is in different units from the OKLab chroma in `CloudPoint`.
- The shared Live and advice-preview rasterizer now uses `min(1, chroma / 0.25) * 100`. The full-scale value comes from ChromaScope `chromascope/ui/harmony_wheel.py:710`, which normalizes the cursor probe by 0.25 OKLab chroma. The scatter uses this normalized term with its centre at zero; ChromaScope's separate cursor-marker inset is specific to that overlay. The existing standard-wheel angle, sample membership, source pixel index, RGB blending and histogram weights are preserved. `lx-chroma::analysis` retains raw OKLab chroma, including its independent 0.32 vectorscope histogram range.
- The same chart after the fix reaches 97.19 px, with the same 6,912 chromatic samples, 18 raster pixels and seven identical fit scores. The new `tests/live_cloud.rs` checks every painted position against the normalized mapping, reconstructs each pixel's RGB blend from the actual displayed photo samples, verifies non-trivial fit scores against `lx-chroma` with measured skin candidates, checks both strip buffers and checks the clipping mask against each encoded photo pixel.

### Consumer checks

- Harmony verdict and advice: the new chart checks all seven scores; the existing V2 integration test passes its D750 and synthetic relationship cases, verified advice Preview/Apply pixel identity, minimum fit gain and undo. The worker also uses the shared `wheel_image` function for the advice preview.
- Skin: the fixed-candidate protection unit test passes and the ChromaScope harmony oracle, including skin cases, passes. The additional normally ignored `portrait_harmony_preserves_face_skin` test fails for selection 3 (Split-complementary). The face stays `on_line` with OK saturation, but deviation increases from 1.8821085995974727° to 2.0419960967460327°. A controlled headless rerun with only the original raw-radius expression restored reproduces the exact same failure and metrics; the fixed radius expression was then restored. The pre-existing face-region protection gap is recorded separately from the wheel regression.
- Clipping overlay: the new chart checks the complete mask pixel-for-pixel, including marked and transparent pixels, on the normal clipping callback path.
- Colour touch: `colour_touch_uses_the_full_fit_preview`, photo interaction and patch sampling tests pass. The wheel's change is local to the raster radius; the encoded sample stream and linear photo sampling remain independent of it.
- Tone and Colour strips: new chart buffer checks, existing axis/bin/accounting/repeatability/fractional alpha and clipping-edge tests, and V2 physical size/resize checks pass.

### Verification and capture

- Offline release suite passed with 29 app unit tests and 13 app integration tests (8 existing ignored), plus 6 ChromaScope oracle tests (2 existing ignored). This includes the standalone rotated GPU test and bridge fallback check with the normal GPU routing. No GPU fault occurred. The initial CPU-only full-suite attempt failed the GPU-hybrid test's expected prefix-tap count; rerunning with `LX_GPU` unset passed the full suite. No existing tests were changed or weakened.
- Fresh `luminexis/target` only. Standard release compilation of `lx-app` twice exited with rustc `STATUS_ACCESS_VIOLATION` (0xc0000005); no filesystem Access is denied diagnostic occurred. The run succeeded with the command-line override `--config 'profile.release.package.lx-app.opt-level=1'` for `lx-app`; other crates retain their release optimization. No repository profile change was needed. All Cargo commands were offline with `CARGO_BUILD_JOBS=8`, `LX_THREADS=8`, and `LX_QUIET_CRASH=1`. The supplied MSYS Python lacks NumPy, so angle, raw chroma, membership, harmony and skin oracle verification used the existing Rust differential fixture tests against the recorded Python oracle data.
- [Fixed wheel](../readme/wheel-fixed.png) is the 1920x1080 D750 Slint software-offscreen `--screenshot-v2` capture at exposure +0.35 and vibrance +12. The complete screenshot route passed at 1920x1080, 2560x1080 and 3440x1440. The original RAW SHA-256 matched before and after using a staged copy. No GUI window or git command was used.
