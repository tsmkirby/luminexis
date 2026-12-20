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
