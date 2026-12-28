# P8-88 · Develop Effects

2026-12-28. The accepted GreyCard controls and effect definitions remain. [Source dossier](../ports/greycard-effects.md). All builds and tests here use Cargo offline in release mode. No application window, bridge changes, new platform dependencies or source edits to originals.

## Rendering

- The worker no longer redirects Fit and readback to a CPU render just because Grain is active. Shared native Fit, committed frames, resident Presence and detail use exclusive linear GPU snapshots. Hybrid sharpening applies Grain to the rebuilt working plane and masks to a copy of the composite. The GPU retains a pooled unit field keyed by crystal settings, phase, frame, origin and dimensions. Amount changes reuse it. The shader uses three channels with a fourth padding slot. Defringe, replay and masked detail routes that already materialize host pixels still finish on the host.
- JPEG can take the GPU row path with Grain enabled. Each host ICC block adds Grain at the global row and pixel before packing. Float exports add Grain after output sharpening and resize. These final export operations still run on the CPU. Colour profiles other than sRGB have no separately defined grain transfer.
- The CPU retains three f32 values per pixel in separate preview and detail fields through idle cleanup. Tint requires all three. AVX2 uses lx-vmath lanes and integer hashes, with scalar tails and a scalar path for other CPUs. The linear preview composite is vectorized. It still converts through encoded sRGB for the accepted tonal weighting and must copy a shared input. Above 16 million pixels the CPU uses uncached evaluation.
- Full, windowed, cropped and banded Glow use a 2048-square Fit bound on the uncropped scene, with pixel centres mapped into the model. Whole-frame Fit retains its own sampling. The CPU keeps a separate analysis cache and releases its sensor references. The GPU keeps the grid on the pipe and still shares the camera graph with display. A cold analysis still runs the tone tail.
- With a live BaseCurve the GPU can use the free ping buffer before the curve, preserving RGB Curve input across changes. Glow precedes Highlight priority, then BaseCurve or its fusion pass. Display priority stays after the look.
- The Vignette picker uses one compact row with Highlight, Colour and Paint. The full names remain accessible. Escape and pointer cancellation restore the gesture start. The slider's existing double click resets its value.

## Speed

D850 lossless 14-bit, 2880 × 1620 stage, 32 workers. Run from the workspace manifest with `LX_EFFECTS_PHOTO` set, `LX_EFFECTS_CPU_ONLY=1 LX_GPU=off LX_THREADS=32` or `LX_EFFECTS_GPU_ONLY=1`, using `cargo test --offline --release -p lx-app --lib effects_drag_benchmark -- --ignored --nocapture --test-threads=1`. The optional `LX_EFFECTS_AXIS` accepts comma-separated axis names. Each row reports median [range] of nine warm changes and the next step after 1.5 seconds with spare frames released, in milliseconds. These are Document calls, not input-to-present timings. The first matrix predates retention of the small analysis cache. It includes the new vector kernel. One run, no alternating build comparison. The sampled benchmark process peak was at least 5.05 GB.

| Drag | Active | Fit / resumed | 100% / resumed |
|---|---|---:|---:|
| Exposure | None | 38.1 [37.2-39.1] / 43.9 | 53.4 [51.6-55.4] / 77.7 |
| Exposure | Grain | 43.3 [42.8-44.3] / 50.4 | 62.7 [60.8-65.7] / 77.8 |
| Exposure | Glow | 72.4 [70.5-75.5] / 75.0 | 337.6 [332.9-342.7] / 343.9 |
| Exposure | Vignette | 39.0 [36.6-41.7] / 45.2 | 56.6 [55.3-60.3] / 79.7 |
| Exposure | All | 76.0 [75.1-79.7] / 76.9 | 353.2 [344.1-365.4] / 362.0 |
| Clarity | None | 69.3 [64.5-71.3] / 73.9 | 284.0 [278.9-286.4] / 312.4 |
| Clarity | Grain | 73.3 [71.9-77.2] / 76.2 | 303.8 [295.5-313.4] / 306.2 |
| Clarity | Glow | 78.6 [76.7-82.5] / 84.0 | 551.6 [538.6-577.5] / 562.1 |
| Clarity | Vignette | 70.4 [68.3-74.1] / 76.0 | 311.2 [305.8-316.6] / 334.1 |
| Clarity | All | 87.6 [81.9-90.0] / 92.7 | 584.0 [576.3-602.7] / 610.2 |
| Mixer | None | 93.1 [89.8-160.0] / 191.1 | 376.6 [368.1-383.4] / 371.2 |
| Mixer | Grain | 100.5 [97.1-102.1] / 200.6 | 384.9 [377.0-394.5] / 389.4 |
| Mixer | Glow | 111.0 [108.4-116.3] / 214.2 | 734.1 [712.3-755.8] / 743.4 |
| Mixer | Vignette | 104.0 [102.3-106.9] / 204.8 | 393.5 [385.3-403.7] / 415.3 |
| Mixer | All | 118.2 [115.8-120.6] / 226.0 | 762.3 [733.0-777.8] / 750.7 |
| Masked | None | 44.1 [42.2-48.2] / 54.6 | 57.4 [56.6-59.4] / 90.9 |
| Masked | Grain | 49.2 [47.3-51.1] / 61.4 | 65.9 [64.8-72.3] / 101.8 |
| Masked | Glow | 43.0 [42.0-46.3] / 56.9 | 34.1 [33.4-37.6] / 70.9 |
| Masked | Vignette | 44.2 [42.5-47.4] / 59.4 | 35.2 [33.3-40.5] / 69.3 |
| Masked | All | 50.0 [49.3-52.8] / 63.5 | 43.2 [41.8-44.8] / 77.7 |
| Vignette | None | 32.5 [31.7-33.7] / 36.5 | 44.1 [43.5-47.5] / 61.0 |
| Grain | None | 29.8 [29.5-32.1] / 33.2 | 38.7 [38.1-41.5] / 55.1 |
| Glow | None | 52.4 [49.8-53.7] / 51.3 | 81.2 [79.1-86.8] / 98.1 |
| Size | None | 95.2 [86.7-100.3] / 101.2 | 66.1 [63.1-72.4] / 87.6 |
| Roughness | None | 89.8 [88.5-93.3] / 89.1 | 140.1 [135.8-144.3] / 156.8 |
| GlowSize | None | 55.3 [53.0-56.7] / 59.6 | 306.3 [300.8-315.3] / 315.6 |
| Midpoint | None | 32.7 [31.5-35.7] / 34.5 | 46.7 [45.2-48.7] / 66.7 |

The owner measured round one outside the sandbox on the RTX 4090. Exposure was 3.7 / 8.5 ms Fit / detail, Vignette 2.9 / 6.0, Glow 3.0 / 6.3, Grain 9.3 / 11.3. Pool peak rose from 1.2 to 5.5 GB with detail Glow. No new GPU timing claims.

The 2880 × 1620 RAM field microbenchmark (`field_cost`) measured 88.48 / 6.99 ms cold / warm at Size 25, 76.22 / 6.82 at 10 and 111.58 / 6.75 at 60. These include the composite. Before vectorizing the composite the warm costs were 19.11, 19.05 and 18.62 ms. The first field includes allocation. The other two reuse storage. Round one measured 391.5 / 589.6 ms Fit / detail in the uncached app.

## Picture checks

`effects_contact_sheets --ignored --nocapture` writes two PNGs to `LX_PANEL_SHOTS`. Grain shows 96 × 96 native crops from an 8288 × 5520 grid. Rows are flat sky, skin-coloured patch and deep shadow. Size increases 10, 25, 60, each with Amount 25, 50, 100. Fine grain looks irregular. Coarse high-amplitude grain has obvious speckles. No repeating tiles stood out in these crops. Largest absolute mean signed L* shifts by row were 0.0181, 0.0194 and 0.1068. This is brightness bias, not a per-pixel ΔE2000 test or a portrait.

Night uses an 8192 × 1024 synthetic scene, square lights 1–6 px wide at 10, 35 and 100 times white. Same 576 × 288 crop, columns full model, 4096 Fit proxy, 2048 detail proxy. Box reductions isolate the spread from the direct image. Mean / maximum absolute linear RGB difference over that crop at Amount 100 follows.

| Style | Full vs Fit | Full vs detail | Fit vs detail |
|---|---:|---:|---:|
| Diffusion | <0.0000001 / 0.0000038 | 0.0004359 / 0.0013319 | 0.0004359 / 0.0013320 |
| Bloom | 0.0005758 / 0.0009123 | 0.0021393 / 0.0033435 | 0.0015635 / 0.0025538 |
| Halation | 0 / 0 | 0 / 0 | 0 / 0 |

Bloom visibly loses some background light. Default Halation produced no evident halo in this scene, so zero is inconclusive. The reduction precedes the nonlinear threshold in this experiment. Moving that threshold ahead of the camera resize needs scene values at a point where the current graph only has camera RGB. The test does not establish real-photo or in-app Fit parity.

### Real scene comparison

`cargo test --offline --release -p lx-pipe --test effects_scene -- --ignored --nocapture` passed once per RAW. The observer captured the output of channelmixerrgb directly before the default sigmoid. The full, 2880 × 1620 Fit and bounded grids were composited in strips onto the same full-resolution scene. This measures the spread alone, before the tone curve. D750 sizes were 6032 × 4032, 2423 × 1620 and 2048 × 1368. D850 sizes were 8288 × 5520, 2432 × 1620 and 2048 × 1364. Entries are mean / max absolute linear RGB errors at Amount 100. Zero rows have no useful light response on that scene.

| Camera and style | Full vs Fit | Full vs bounded | Fit vs bounded |
|---|---:|---:|---:|
| D750 Diffusion | 5.62e-5 / 0.001781 | 3.96e-5 / 0.001784 | 2.28e-5 / 0.001066 |
| D750 Bloom | 1.61e-5 / 0.000715 | 1.32e-5 / 0.000502 | 6.73e-6 / 0.000461 |
| D750 Halation | 2.66e-6 / 0.002935 | 1.77e-6 / 0.001993 | 9.36e-7 / 0.001012 |
| D850 Diffusion | 4.32e-5 / 0.001124 | 4.69e-5 / 0.001204 | 1.14e-5 / 0.000850 |
| D850 Bloom and Halation | 0 / 0 | 0 / 0 | 0 / 0 |

### Focused rerun after retaining the analysis camera

The D850 CPU test passed with `LX_EFFECTS_AXIS=Exposure,GlowSize`. Warm median / first after pause, ms. Detail Exposure with Glow improved from 337.6 to 145.4 ms, still 89.4 ms over the new baseline. Grain added 6.12 / 8.05 ms and Vignette 2.46 / 1.51 ms. These are separate runs in the same worktree.

| Drag | Fit | 100% |
|---|---:|---:|
| Exposure | 38.20 / 44.16 | 56.00 / 69.40 |
| Exposure with Grain | 44.32 / 48.97 | 64.05 / 78.44 |
| Exposure with Glow | 71.53 / 73.72 | 145.38 / 163.45 |
| Exposure with Vignette | 40.65 / 43.04 | 57.51 / 75.05 |
| Exposure with all | 78.37 / 77.23 | 160.45 / 174.08 |
| Glow Size | 55.10 / 57.30 | 104.94 / 121.53 |

## Verification

- Round one recorded 418,827 exact GreyCard component comparisons with each of one and eight workers. This is the source oracle for Effects. No new darktable code or runtime staging. The original oracle was not rerun this round.
- `cargo test --offline --release -p lx-pipe --lib effects_ -- --nocapture --test-threads=1` passed 9/9 at one and eight workers each on Vulkan, including the enlarged 3072 × 2112 Bayer and X-Trans window test. Maximum detail difference was 1.1921e-6. The 4096 × 3072 noisy rotated crop, raster window, three styles, band and snapshot cases remain. Grain snapshot max 5.961e-7. With camera profile, look and live BaseCurve, max 3.636e-6. A preliminary plain BaseCurve fixture without the profile and look gave 5.2735e-5 even at zero effects. The final new test covers the requested profile and look combination. It does not resolve the unprofiled baseline discrepancy. No existing tolerance was raised.
- `cargo test --offline --release -p lx-app --test effects_panel -- --nocapture` passed 1/1. Real Slint events cover the eleven sliders, four style changes, undo, Escape during a drag, physical double click and panel reset. Inspected the 100% expanded panel. The test uses a generated chart.
- SHA-256 before and after the runs matched. D850 `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2`. D750 `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`.
- In the port, `cargo test --offline --release -- --test-threads=1` passed six tests each at one and eight workers, including the scalar/AVX2 special-values comparison and scale test. The ignored timing test ran separately at 32 workers.
- App library tests `effects_output_grid`, `effects_contact_sheets`, `effects_camera_routes` and `effects_drag_benchmark` passed individually. The latter three require `--ignored --nocapture`. The CPU raster test checks whole and half with high screen sharpening.
- The D750 camera test uses all effects and compares full 1196 × 800 Fit pixels and centred 128 × 128 crops at 100% and Loupe. Fit maxima for plain, radial mask and Clarity were 1.669e-6, 1.7882e-6 and 1.55e-6. Both detail modes reached 5.07e-7, 6.26e-7 and 6.56e-7 respectively. Plain and Clarity produced textures. Mask Fit reported GPU false and detail used a host composite. An initial failure exposed a lost Clarity crop during nested analysis. Saving and restoring the crop fixed the unexpected full-frame fallback. Whole GPU RGB8 rows were byte-identical to packed float output. Half and 2048 GPU finalscale file buffers matched float export exactly. This checks two GPU export entry points, not GPU against CPU export.

## Performance guide §9

- [ ] Existing exact oracle recorded in round one. Current worker counts and route coverage above. No complete workspace rerun.
- [x] AVX2 lx-vmath lanes, each3!, scalar fallback and 76,800 exact component comparisons including offset fields. Eight composite pixels including NaN and signed zero matched the scalar bits.
- [x] Assembly checked using `cargo rustc --offline --release --lib -- --emit=asm=<target>/kernel.s -C codegen-units=1`. Zero calls to __mm256_ intrinsics.
- [ ] Fields and GPU grids reused. Shared CPU images, snapshots, changed analysis planes and spread scratch can still allocate.
- [ ] Parallel CPU rows or strips and GPU workgroups. Round-one single-worker Exposure 288.47 / 533.92 ms, Grain 425.56 / 920.16 ms. Current 32-worker results above. No fresh single-worker speed matrix.
- [x] Neutral pixel operations bypassed. Reusable buffers can remain allocated.
- [ ] The default Vignette path uses strips. Glow uses a global reduced model with bilinear reconstruction. Grain is still a separate pass.
- [ ] Existing history/cache and off/on/off tests cover the tone stages. The GPU unit-field key omits Amount intentionally. The full checkpoint matrix including profile replacements and presence replay remains open.
- [ ] Fit, windows, bands and crop covered in separate CPU/GPU cases. No exhaustive flip, straighten, perspective, mask, look and resize cross product.
- [ ] Pooled f32 GPU fields and prewarmed shaders. Some final consumers already receive host pixels. No Metal execution.
- [ ] No matched darktable fastest-backend workload or round-two unsandboxed GPU timings. The +0.3 GB pool target is unverified.

**Proposed guide addition.** Measure the first unrelated edit with a global effect enabled. On the D850 the initial bounded model took 337.6 ms for a detail Exposure drag despite only 81.2 ms for Glow Amount. Keep the analysis camera separate and save any pending publication crop across nested renders.

## Remaining work

1. Run the GPU matrix outside the sandbox. Peak pool counters accumulate across cases, so compare fresh processes for memory. The bounded model still invokes the normal Fit sensor path and can allocate full sensor scratch. Its scene-only early exit and the memory target remain open.
2. Preserve subpixel light energy before thresholding. The camera downscale currently precedes scene corrections. The real-photo differential is scene-linear only. No display ΔE2000 comparison or matched oracle timing was completed.
3. The cold field exceeds 40 ms. CPU composite still uses both transfer functions for a linear inspector image. Mixer, Clarity and Glow overhead miss drag budgets in the matrix. The field and Glow grid are independent of Amount, but Exposure and Mixer change Glow's source.
4. The host ICC transform and output sharpening sit after GPU readback. Device export Grain requires an equivalent device colour/output tail. Host mask and Defringe results retain CPU compositing. No independent Print, slideshow, edited-thumbnail or batch parity captures. No physical display, screen reader, macOS or Metal run.
5. Plain BaseCurve without a look uses a discontinuous lookup. The initial neutral comparison above fails the float gate. No perceptual measurement on a real photo for that case.
6. No ten-minute hang. Removed assembly and empty scratch directories. Final redirected target size was 4,202,906,855 bytes (3.91 GiB), including the retained release build, logs and six small diagnostic PNGs.

## Integrator's check

GPU outside the sandbox, RTX 4090, D850, 2880 × 1620, median ms Fit / 100 %, fresh process:

| Exposure drag with | Fit | 100 % | Memory pool peak at 100 % |
|---|---:|---:|---:|
| nothing | 3.7 | 8.6 | 1.75 GB |
| Grain | 3.8 | 9.1 | 1.85 GB |
| Glow | 8.1 | 24.6 | 2.95 GB |
| Vignette | 8.5 | 8.8 | |
| all three | 4.8 | 24.6 | 2.95 GB |

Values between 4 and 9 ms at Fit vary from run to run with the card's clock. In the full matrix the outliers are Glow with Clarity at 100 %
(198 ms, 32 without) and with the Mixer (102, 62 without). Neutral photos: 24 exports identical, Exposure drags level on GPU and CPU.

Bloom and Halation were looked at on a photo with the sun in it: Bloom widens the light, Halation adds the red-orange rim of film. Photos
without blown areas do not change. Halation gathers its light over an area by design, so single small lights give none.

The panel sits after Noise, so that Noise stays next to Detail.
