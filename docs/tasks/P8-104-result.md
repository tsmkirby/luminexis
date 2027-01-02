# P8-104 — Mixer tiles and instrument startup

Partial. The CPU Mixer uses less scratch and improves large-window drag times. It still misses the speed targets.

## A. CPU

The old path held 24 floats of scratch per pixel and scanned full planes repeatedly. Before implementation, a temporary offscreen tap captured Rec.2020 input at the Mixer on D850 (1174×782), X100T (1171×782) and Leica (1173×782). Independent 136×104 cores ran the original chain at scales 0.15, 0.4, 0.6, 0.8 and 1, plus a unity run with black, grey, 8.0 and negative patches. All 18 comparisons were bit-identical. The halo is ceil(24 × max(0.5, scale)), 12–24 pixels for the supported settings. This is empirical through the final RGB conversion, not a mathematical bound for arbitrary IIR inputs.

The cached path now runs the same walk inside each tile, with local coordinates, clipped edges, shared saturation weights, reusable worker storage and RGB conversion only on the core. Both P8-100 inputs use it. Stock and stage reference renders, other radii, scale above one, fast mode, no filter and fewer than 65,536 pixels use whole scans. The kept slider path through 8 MP is unchanged. A synthetic exceptional-value case differed by 8.58e−6 at scale 0.875. Nonfinite input takes the original walk to retain the stricter test. No test threshold changed.

D850 Fit input repeated to 4696×2346, 32 workers, warm module median ms (three samples, before skipping halo RGB conversion and adding the finite check).

| Scale | Whole | 96×64 | 128×96 | 160×96 | 192×128 | 256×128 |
|---|---:|---:|---:|---:|---:|---:|
| 0.55 | 342 | 231 | 193 | 187 | 189 | 204 |
| 1 | 350 | 312 | 261 | 248 | 244 | 262 |

Use 160×96 through 0.6 and 192×128 above. At unity, 240×176 with halo costs 5.41 MB per active worker including local input and output, about 173 MB for 32, against 1.25–2.38 GB of large-window scratch. This is a storage calculation. The active scans still pay for up to 72% extra area on interior unity tiles. No sharing between adjacent tiles. The whole chain at unity already costs 244 ms for 11 MP in isolation.

## C. Instruments

At 1.2× Fit the first 512×341 CPU stock render took 229.2 ms against 1.43 warm. Foreground sharpening and encoding rose to 72.6 and 89.7 ms during it. Sharing the cache alone still took 270 ms because scaled Fit only reused unscaled sensor data behind a perspective correction. The overview worker now requests the same source's immutable prefix once. Its private cache can resample a matching Bayer sensor checkpoint even when the Fit sizes round the last row differently. Crop, lens, AI and warp retain their existing routes. Display, per-gesture reply channels and release are unchanged. No new finished picture cache.

First stock time fell to 102.2 ms. Plain Exposure at 1920×1080, 1.2× Fit, median / p95 ms before → after, CPU 19.5 / 43.7 → 21.1 / 23.7, GPU 5.1 / 7.4 → 5.2 / 8.4. CPU meets 1.5× but one step still took 118 ms. GPU misses. Its 31 steps can finish before the 225 ms refresh and the GPU need not have a CPU sensor checkpoint. CPU trace peak working set 4.03 → 3.09 GB, GPU untraced 2.69 → 1.66 GB.

## B. GPU

Temporary Vulkan timestamp pairs around every compute pass of eval_colorequal on the same restored D850 inputs. Warm median of five, ms. At 4696×2346, scale 0.6, a 30.37 ms sample spent 7.38 vertical, 8.73 horizontal, 0.90 holding rows, 3.10 HSB, 4.69 finish and 5.58 other point work. The existing shader already uses independent 16-pixel scans with warm-up. A 12-pixel halo around even a 1×1 core needs 50 KB for five vec4 planes before temporary storage, above the current 16 KiB tile.

| Replay | Original | 8 KiB forward storage | Narrow brightness shortcut |
|---|---:|---:|---:|
| 1174×782 | 3.29 | 4.06 | 3.11 |
| 4696×2346 | 30.37 | 30.97 | 29.58 |

Removed the 8 KiB version, which reread the input on the backward pass. At brightness sigma ≤0.05 the CPU already clamps instead of scanning. HSB now writes that clamp directly while the products still use the original value. Dispatch counts fall from 267 to 247 and 735 to 679. No new GPU storage, readback or batch size change.

## Offscreen speed

D850, release lx-app.exe --bench-zoom-drag, 32 workers, scale 1, 31 steps with the first excluded. Fresh LX_DATA and LX_LIBRARY_STORE per process. LX_ZOOM_DRAG=exposure with LX_ZOOM_EDITS=mixer unless marked. LX_GPU=off and LX_PIPELINE=native-cpu or LX_TEST_RENDER_ENGINE=native-vulkan. CPU before is the supplied main measurement. GPU before and after are a single sandbox pair on the RTX 4090 under the same executable name. These are indicative results, not seven-pair comparisons. Peak working set in decimal GB sampled through the process, not VRAM.

| Median ms | Fit | 1.2× | 2× | 100% | Peak GB |
|---|---:|---:|---:|---:|---:|
| CPU 1920×1080 | 40 → 38.7 | 64 → 49.7 | 170 → 107.2 | 127 → 115.2 | 3.52 |
| CPU 5760×3240 | 586 → 394.9 | 848 → 535.7 | 934 → 699.5 | 1099 → 833.2 | 7.63 |
| GPU 1920×1080 | 16.5 → 16.5 | 18.1 → 19.7 | 32.3 → 29.5 | 36.8 → 34.2 | 3.21 → 2.45 |
| GPU 5760×3240 | 71.3 → 67.7 | 92.0 → 88.1 | 111.3 → 104.6 | 126.7 → 119.3 | 7.34 → 5.52 |
| CPU blue luminance drag | 28.2 | 39.0 | 94.0 | 74.4 | 3.56 |
| GPU blue luminance drag | 14.7 | 19.7 | 29.2 | 33.7 | 2.34 |
| CPU clarity+mixer | 48.6 | 58.2 | 136.1 | 432.6 | |
| GPU clarity+mixer | 16.2 | 21.0 | 30.8 | 85.6 | |
| CPU mixer+radial | 45.1 | 57.9 | 127.3 | 114.0 | |
| GPU mixer+radial | 15.3 | 19.2 | 30.9 | 34.5 | |
| CPU exposure | 18.2 | 20.8 | 40.0 | 42.1 | |
| GPU exposure | 5.4 | 5.5 | 8.8 | 8.6 | |

Additional rows use 1920×1080. The last three edits ran in sequence per engine, peak 5.85 / 5.86 GB. The new LX_ZOOM_DRAG=mixer selector changes blue luminance. The original binary has no such selector, so no paired slider result. The GPU 1.2× Mixer median rose in this pair. The remaining 12 Gaussian scans dominate the GPU replay and the larger CPU tiles trade cache misses for overlap. No outside-sandbox GPU or equal-work darktable speed claim.

## Verification

- cargo test --offline --release --no-fail-fast in lx-op-colorequal passed 13 before at 1 and 8 workers and 15 after at 1, 8 and 32. Includes the bitwise shipped fixtures, odd and tiny shapes, exceptional lanes, signed zeros, repeated scratch, guide floors and each integer halo. Scale is continuous, so this samples the range.
- cargo test --offline --release -p PACKAGE --no-fail-fast -- --test-threads=1. lx-app passed 302, 75 ignored by the suite. The crash-report child deliberately failed and its parent passed. Two test screenshot directories temporarily redirected and restored. lx-pipe passed 243 distinct tests, 31 ignored by the suite, across runs. The wrapper stopped a progressing run at 599 s during rawspeed_inputs. Reran that target through xtrans_twin directly. Also reran cr3_p807 with CARGO_TARGET_TMPDIR redirected after access denied and presence_twin with P534_ORACLE_DIR set. No tolerance changes.
- App library binary --ignored --nocapture --test-threads=1 with LX_CA_PHOTO. D850 near_mixer_drags, LX_CA_CASE="clarity mixer", 24 comparisons, 7 estimated frames per engine, peak ΔE2000 0.00327. zoom_drag_refreshes_and_restores_instruments, 96 CPU steps in 4.03 s with 24 histogram and Navigator changes, 513 GPU steps in 4 s with 17 each. Exact release checks passed.
- D750 crop_moves_under_every_edit with LX_CA_CASE mixer, "mixer changes", "clarity mixer", "mixer radial" passed 384 comparisons, peak 8.583069e−6 linear. "mixer noise dehaze" failed at step 10, GPU 991×719 centre detail with crop B turned twice, peak 0.00231019 linear, 14 pixels over ΔE2000 0.5, maximum 2.77914. The unmodified control reproduced the same step, dimensions, count and both peak errors. No fix here for that existing GPU combination. The control used the original versions of the changed sources for a separate library-test build, then restored the edits.
- SHA-256 checks unchanged for camera runs and monitored fixture sets. Task target peaked at 13.71 GB observed. cargo clean --offline removed it, final size 0 bytes. No new bridge dependency or OS-specific code. Metal remains untested on this Windows host.

## Performance guide §9

- [x] Mixer parity before and after at 1 and 8, plus 32 after. Same gates. Final tiled output on three captures at 0.15, 0.6 and 1, 27 comparisons across the three thread counts, max absolute difference 0.
- [x] Existing lx-vmath lanes and eight-pixel scalar tests, including exceptional inputs. No new AVX2 kernel.
- [x] cargo rustc --offline --release --lib with --emit=asm and one codegen unit, 0 calls to __mm256_.
- [x] CPU pool reused across tiles and steps. Existing GPU pool. No new full-frame allocation on the tiled route.
- [x] Parallel input check and disjoint core writes. D850 1174×782 scale 0.15, warm whole → tiled 139.0 → 162.1 ms at 1 worker and 19.7 → 17.2 at 32. At unity on the same small input 18.1 → 21.9 at 32, so the halo can cost more than it saves.
- [x] Existing neutral-stage bypass unchanged.
- [x] Neighbourhood tiled with scale-dependent halo, whole-chain seam tests.
- [x] Existing edit and profile keys unchanged. The overview verifies source identity and camera hash. Its answers retain SemanticState and profiles::Chosen. No finished view added to the cache. Mixer changes test passed.
- [ ] Fit, detail, Loupe, crop and turn exercised. Band, resize, X-Trans and GPU tests passed in the suites. No exhaustive cross-product or new full export comparison. One existing crop failure above.
- [x] GPU twin remains f32 with existing prewarm and pooled buffers. No new readback. No increase to dispatch counts. No independent worst-batch timing.
- [ ] No new matched darktable speed or VRAM run. The CPU and GPU Mixer targets remain open at both window sizes. The isolated GPU overview p95 also remains open.

Guide finding for integration — Check the scaled consumer of a shared sensor checkpoint. Passing the Arc alone still cost 270 ms where the resampler required a warp. A short GPU drag can also finish before the first overview request.

## Integration checks

Repeated independently outside the sandbox, old and new version in turn, fresh process and empty data folder per run. The figures in STATUS are medians of these runs: three pairs at 1920x1080, two in the large window.

- CPU, Mixer: every zoom faster on the D850, X100T and Leica, in both windows. With Clarity 15 % at 100 % at 1920x1080 and 27 % in the large window. With a radial mask 9 to 31 % at 1.2x, 2x and 100 %. Plain Exposure level. Its 95th percentile at 1.2x Fit is 24, 25 and 31 ms against 46.
- GPU: Mixer 5 to 10 % faster, plain Exposure and the radial mask level. The 95th percentile at 1.2x Fit stays at 12 to 14 ms.
- `near_mixer_drags` and `zoom_drag_refreshes_and_restores_instruments` pass on the D850, X100T and Leica, the second one with and without the GPU.
- `crop_moves_under_every_edit`: 11 runs of 96 comparisons on four cameras, one with NaN in reused buffers. `repair_moves_under_every_edit`: 3 runs of 52. All pass.
- Suites: lx-op-colorequal 15 at 1, 8 and 32 threads, lx-pipe 242, lx-app 301 and the one deliberate failure, smaller parts 196, both gates. 24 of 24 exports identical to the version before. None of these exports has a Mixer edit. The tile tests cover that case.
