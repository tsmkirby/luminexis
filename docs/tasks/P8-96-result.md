# P8-96 | Graphics memory

## Exposure drag on a 24 GiB RTX 4090

All six pool targets passed in the short four-stop run. Plain peaked at 2.90 GB on D750 and 2.93 GB on D850. Clarity and the trio peaked between 4.86 and 4.94 GB. These are pool bytes. The application still needs more space than the pool. In the short runs the largest sampled allocator total with the trio was 5.31 GB on D850.

The baseline has the new counters and the old allocation policy. Each row used a separate process, empty settings and catalogue, 1920×1080 at scale 1, native Vulkan, default sharpening and 32 workers. The edit called trio sets Clarity, Texture and Dehaze to 30 and leaves Structure off. Mixer sets Blue Lum to −20. The headless app traversed Fit, 1.2× Fit, 2× Fit and 100% in that order. The adapter reported NVIDIA driver 610.88. SHA-256 was checked around each run.

Decimal MB, before → after. Live is allocated minus idle at each checkout. Idle is measured after returns and evictions. The three pool maxima occur at different times. The last two columns sample wgpu total_allocated_bytes and the simultaneous difference from pool bytes on new allocations. That residual includes other allocations such as immutable snapshots, textures, staging and allocator slack. It cannot separate those categories or account for driver-private memory. The same sensor can be outside the pool after ownership transfer. Summing separate peaks or subtracting a pool peak from a different run's board reading would give misleading results.

| Camera | Edit | Live MB | Idle MB | Pool MB | Allocator MB | Outside MB |
|---|---|---:|---:|---:|---:|---:|
| D750 | plain | 1206 → 1268 | 4505 → 2331 | 5089 → 2898 | 5510 → 3335 | 461 → 479 |
| D750 | mixer | 1770 → 1831 | 5868 → 2739 | 6743 → 3039 | 7215 → 3523 | 531 → 550 |
| D750 | dehaze | 2008 → 1683 | 5235 → 2776 | 5843 → 3453 | 6241 → 3959 | 531 → 546 |
| D750 | clarity | 2544 → 2091 | 7017 → 3995 | 8423 → 4885 | 8733 → 5215 | 531 → 546 |
| D750 | trio | 2586 → 2197 | 7197 → 3816 | 8573 → 4901 | 8883 → 5231 | 513 → 546 |
| D850 | plain | 1738 → 1707 | 4428 → 2241 | 5193 → 2929 | 5534 → 3275 | 358 → 383 |
| D850 | mixer | 2165 → 2134 | 6257 → 2576 | 7077 → 2899 | 7636 → 3447 | 575 → 594 |
| D850 | dehaze | 3467 → 3128 | 6489 → 3618 | 7520 → 4827 | 8004 → 4935 | 575 → 346 |
| D850 | clarity | 5017 → 3992 | 7380 → 3375 | 8590 → 4861 | 8819 → 5277 | 333 → 590 |
| D850 | trio | 4815 → 4083 | 7618 → 3363 | 8589 → 4934 | 9115 → 5307 | 557 → 590 |

## Where memory went

Ten largest creation labels in each baseline, summed MB over the run. These include replacement buffers. A single allocation can later serve several labels, so these are not simultaneous live sets.

| Camera and edit | Creation labels and cumulative MB |
|---|---|
| 750-clarity | rcd rgba 2334, sharpen-out 1053, geometry-dst 887, finalscale-temp 754, Local Laplacian vertical scratch 699, working 664, exposure-out 664, retained camera RGB 662, native highlights mask 519, Local Laplacian original and remaps 478 |
| 750-dehaze | rcd rgba 2334, geometry-dst 922, finalscale-temp 754, retained camera RGB 662, Dehaze transition A 662, Dehaze transition B 662, native highlights mask 519, sharpen-out 423, detail Lab 324, working 309 |
| 750-mixer | rcd rgba 1633, geometry-dst 887, finalscale-temp 679, sharpen-out 587, working 352, exposure-out 352, channelmixerrgb-out 352, tail-ping 352, ce-pack 352, ce-cov 352 |
| 750-plain | rcd rgba 2123, geometry-dst 1006, finalscale-temp 754, sharpen-out 591, working 348, exposure-out 348, channelmixerrgb-out 348, tail-ping 348, retained camera RGB 347, detail Lab 294 |
| 750-trio | rcd rgba 2334, Dehaze transition B 1081, geometry-dst 902, finalscale-temp 754, Local Laplacian vertical scratch 720, sharpen-out 678, Dehaze transition A 677, retained camera RGB 662, native highlights mask 519, Local Laplacian original and remaps 504 |
| 850-clarity | rcd rgba 2440, sharpen-out 1754, geometry-dst 1259, finalscale-temp 1036, exposure-out 1022, working 1007, retained camera RGB 1006, native highlights mask 978, Local Laplacian vertical scratch 818, Local Laplacian original and remaps 506 |
| 850-dehaze | rcd rgba 2196, geometry-dst 1268, finalscale-temp 1036, Dehaze transition B 1027, retained camera RGB 1006, Dehaze transition A 1006, native highlights mask 978, sharpen-out 404, native temperature 366, detail Lab 324 |
| 850-mixer | rcd rgba 2264, geometry-dst 1033, finalscale-temp 933, sharpen-out 584, native highlights mask 489, working 344, exposure-out 344, channelmixerrgb-out 344, tail-ping 344, ce-pack 344 |
| 850-plain | rcd rgba 1771, geometry-dst 1338, finalscale-temp 1036, sharpen-out 581, native highlights mask 489, working 339, exposure-out 339, channelmixerrgb-out 339, tail-ping 339, retained camera RGB 337 |
| 850-trio | rcd rgba 2196, Dehaze transition B 1768, geometry-dst 1381, finalscale-temp 1140, sharpen-out 1022, Dehaze transition A 1021, retained camera RGB 1006, native highlights mask 978, Local Laplacian vertical scratch 818, Local Laplacian original and remaps 506 |

- **Checkpoints.** The recovered sensor, camera RGB for Fit and detail, promoted Dehaze result, conditional prefix and pre-tail, pre-Clarity Lab, and final scaled and display frames have readers across calls. A live deferred reader owns its linear pixels until it finishes or is dropped. The window texture has a separate lifetime.
- **Scratch.** RAW preparation, temperature, highlights mask, mosaic crop, RCD output before resampling, horizontal resize, working colour planes, Mixer filters, Texture coarse and detail, Dehaze transmission and moments, and Laplacian levels are temporary. Dehaze B becomes the recovered RGBA result. Size alone does not make a plane disposable.
- **Sharing.** Camera scratch can serve resize after the mosaic crop and tile work have finished. The old tail result goes back before the mixer allocates. With identity history sharpening, the channel mixer hands its output to Exposure's slot. The native colour tail alternates Exposure and ping through colour balance, RGB curve, base curve, sigmoid and mapping. Scene effects and stage tracing retain separate outputs. The deferred grade still needs the ping binding. The native display uses the scaled result, so the generic full-size display allocation is redundant. Texture can borrow a retired colour buffer for the accumulator. The two scalar planes match the finest Clarity levels. Fit can borrow idle larger levels from the window.
- **Dehaze.** Transmission and dark-channel values were replicated four times. They now use one f32 per pixel. The tiled path saves 291.9 MB on 6032×4032 and 549.0 MB on 8288×5520 in A. The untiled solve still needs RGBA capacity for coefficients. The arithmetic, image dimensions and selection order are unchanged.
- **Idle.** Fit and detail track recent requests separately. A new ROI clears the old size history for its own view. Cold sizes become candidates above 2.9 GB, with additional eviction pressure above 4608 MiB. These marks are soft. The card budget still controls ordinary LRU eviction. A 3 GiB pool can now keep both views. The snapshot return queue belongs to the originating pool and uses a weak reference so an old reader cannot populate a rebuilt device's pool.
- **Extent audit.** The production WGSL length users are analysis_fit (pixels), display_hash (src), color_mask (input_mask) and highlights (partials and mask). Those bindings keep their previous contracts. Larger loans are limited to dimensioned scratch. The RCD scratch destination rounds to 4 MiB above 64 MiB within the binding limit. Its crop or resampler consumes explicit dimensions. Resize uses planned rows and taps. Texture uses width, height and band origin. The Laplacian uses shape, scale and layer count. These loans use whole storage bindings with no length-driven dispatch, clear or copy of the extra capacity. Returns and transient destruction use physical capacity. No global change to the size of an exact request.

## Offscreen timings and counts

Order in all slash-separated columns is Fit / 1.2× Fit / 2× Fit / 100%. Each short row measures the median of steps 1–8 after step 0. The creation columns below count all new pool buffers **over steps 3–8 combined** per stop. This catches initial instrument refreshes as well as zoom work. These are single runs with tracing in the sandbox. The measurements include submission and presentation. They do not establish speed parity. The integrator needs to alternate untraced builds of the same name for at least seven pairs.

| Camera | Edit | Before ms | After ms | New before | New after |
|---|---|---|---|---|---|
| D750 | clarity | 6.9/8.6/10.3/25.9 | 7.2/8.4/9.9/24.5 | 0/0/0/6 | 0/0/0/0 |
| D750 | dehaze | 6.8/6.7/8.9/7.5 | 6.4/5.5/8.9/7.0 | 0/0/0/6 | 0/0/0/0 |
| D750 | mixer | 19.8/20.1/40.8/49.2 | 19.3/21.1/39.2/48.0 | 0/0/1/6 | 0/0/0/1 |
| D750 | plain | 6.5/6.6/8.8/8.9 | 6.6/6.0/7.3/8.6 | 0/0/0/6 | 0/0/0/0 |
| D750 | trio | 8.1/8.8/12.8/46.7 | 8.3/8.6/11.8/45.3 | 0/0/0/21 | 0/0/0/14 |
| D850 | clarity | 7.3/8.2/10.5/44.5 | 7.2/8.5/10.2/40.1 | 0/0/0/35 | 0/0/0/7 |
| D850 | dehaze | 6.5/6.7/7.8/7.1 | 6.6/6.8/7.4/7.4 | 0/0/0/6 | 0/0/0/2 |
| D850 | mixer | 18.9/20.0/42.8/46.4 | 18.8/19.7/37.9/41.6 | 0/0/1/6 | 0/0/3/3 |
| D850 | plain | 6.7/6.7/7.2/10.0 | 6.4/5.8/6.8/7.2 | 0/0/0/6 | 0/0/0/0 |
| D850 | trio | 8.4/8.8/11.5/85.6 | 8.2/8.4/11.7/81.9 | 0/0/0/7 | 0/0/0/1 |

The previous detail reader took a 29,410,560-byte buffer out of the pool every step. At 100% with plain Exposure that meant six creations in six measured steps on each Bayer camera. Both now show zero.

## Longer drags with instrument refresh

With LX_ZOOM_STEPS=101, step zero warms up and the next 100 steps repeat the same nine Exposure positions. Counts in this table are totals, including refreshes. Across 23 rows × four zoom stops × the final 50 steps, **0 new pool buffers in 4,600 steps**. A 20-step warm-up alone does not guarantee zero. On D850 plain at 100%, the first instrument render needed a 63.37 MB camera buffer at step 37. D850 Dehaze created a 14.69 MB colour output on the second refresh. A 2× Clarity refresh created a 3.67 MB gamma output. The short tests captured other first-use costs. These are pooled buffers only, not a count of every wgpu object.

D750 rendered 1169×782, 1403×938 and 2339×1564 at the first three stops. D850 rendered 1174×782, 1408×938 and 2348×1563. At unity the Clarity inputs were 6032×4032 and 8288×5520. Dehaze passed on 1936×1113 and 1944×1118 regions. The detail publication was 1840×999. Fit refresh counts below are occurrences of the small resident frame in the last 50 unity steps.

| GiB | Camera | Edit | Peak MB | Median ms | New steps 21–100 | New steps 51–100 | Fit refreshes at 100% in final 50 |
|---:|---|---|---:|---|---|---|---:|
| 8 | 750 | clarity | 4294 | 7.1/8.2/8.8/24.0 | 0/0/0/1 | 0/0/0/0 | 5 |
| 8 | 750 | dehaze | 3558 | 5.3/5.9/6.8/5.5 | 0/0/0/0 | 0/0/0/0 | 1 |
| 8 | 750 | mixer | 2957 | 16.4/18.4/35.6/43.9 | 0/0/0/0 | 0/0/0/0 | 8 |
| 8 | 750 | plain | 2898 | 5.4/6.5/6.9/8.1 | 0/0/0/1 | 0/0/0/0 | 2 |
| 8 | 750 | trio | 4281 | 8.2/8.3/10.4/46.2 | 0/0/0/0 | 0/0/0/0 | 9 |
| 8 | 850 | clarity | 4289 | 7.0/6.9/9.2/42.9 | 0/0/1/0 | 0/0/0/0 | 8 |
| 8 | 850 | dehaze | 4287 | 5.3/5.4/7.0/6.6 | 0/0/0/1 | 0/0/0/0 | 1 |
| 8 | 850 | mixer | 2899 | 16.4/18.1/35.6/41.9 | 0/0/0/0 | 0/0/0/0 | 8 |
| 8 | 850 | plain | 2932 | 5.4/5.6/6.8/7.0 | 0/0/0/1 | 0/0/0/0 | 1 |
| 8 | 850 | trio | 4295 | 8.2/8.3/10.3/83.0 | 0/0/0/0 | 0/0/0/0 | 17 |
| 8 | xt5 | clarity | 4294 | 7.0/7.4/9.0/38.1 | 0/0/0/0 | 0/0/0/0 | 7 |
| 8 | xt5 | mixer | 2937 | 16.4/18.3/35.2/29.1 | 0/0/0/0 | 0/0/0/0 | 6 |
| 8 | xt5 | trio | 4294 | 8.2/8.4/10.3/73.9 | 0/0/0/0 | 0/0/0/0 | 12 |
| real | 750 | clarity | 4916 | 7.0/8.0/8.7/24.1 | 0/0/0/0 | 0/0/0/0 | 5 |
| real | 750 | dehaze | 3453 | 5.3/5.6/6.8/6.8 | 0/0/0/0 | 0/0/0/0 | 2 |
| real | 750 | mixer | 2957 | 16.3/18.6/35.3/43.7 | 0/0/0/0 | 0/0/0/0 | 8 |
| real | 750 | plain | 2898 | 5.4/6.1/7.0/8.3 | 0/0/0/1 | 0/0/0/0 | 2 |
| real | 750 | trio | 4896 | 8.3/8.5/10.4/46.0 | 0/0/0/0 | 0/0/0/0 | 9 |
| real | 850 | clarity | 4921 | 7.2/7.2/8.9/42.6 | 0/0/1/0 | 0/0/0/0 | 8 |
| real | 850 | dehaze | 4627 | 5.4/5.4/6.8/5.7 | 0/0/0/1 | 0/0/0/0 | 1 |
| real | 850 | mixer | 2899 | 16.5/18.4/35.6/42.7 | 0/0/0/0 | 0/0/0/0 | 8 |
| real | 850 | plain | 2932 | 5.6/5.9/7.0/6.9 | 0/0/0/1 | 0/0/0/0 | 1 |
| real | 850 | trio | 4903 | 8.2/8.5/10.5/82.8 | 0/0/0/0 | 0/0/0/0 | 17 |

## Smaller cards

Build the test binary with `cargo build --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --features gpu-memory-test`. Only this feature enables `LX_TEST_CARD_GIB` and `LX_TEST_POOL_NAN`. Run the following with the corpus and output directories supplied explicitly.

```text
python bench/p896/memory.py <exe> <bench/work> <scratch> --cards 4 6 8 12 --cameras 850 750 xt5 --edits plain mixer dehaze clarity trio glow noise fringes radial
```

The simulated 4, 6, 8 and 12 GiB cards use soft budgets of 3, 3, 4 and 6 GiB. A pool creation after eviction that would cross 3, 5, 7 or 11 GiB respectively raises the existing allocation failure before creating a GPU buffer. The hard test covers live plus idle **per pool**. This does not emulate allocator reservations, another graphics device, UI textures, simultaneous export, or a driver with less free memory. An allocation failure in a worker job goes through the normal retry and CPU replay. The 24 GiB hardware remained the actual renderer.

The offscreen edits include Glow amount 40, Noise in Profiled mode, Remaining fringes 60 and a feathered radial Exposure +0.5. The following table reports new buffers **per step** averaged over steps 3–8, with large defined as at least 1 MiB. OOM counts rejected pool allocations across the whole row, including retries. A zero count does not include non-pool objects such as uniforms and presentation textures.

| Card GiB | Camera | Edit | ms | New/step | Large/step | OOM |
|---:|---|---|---|---|---|---:|
| real | 750 | plain | 6.6/6.0/7.3/8.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| real | 750 | mixer | 19.3/21.1/39.2/48.0 | 0/0/0/0.17 | 0/0/0/0.17 | 0 |
| real | 750 | dehaze | 6.4/5.5/8.9/7.0 | 0/0/0/0 | 0/0/0/0 | 0 |
| real | 750 | clarity | 7.2/8.4/9.9/24.5 | 0/0/0/0 | 0/0/0/0 | 0 |
| real | 750 | trio | 8.3/8.6/11.8/45.3 | 0/0/0/2.33 | 0/0/0/1.83 | 0 |
| real | 850 | plain | 6.4/5.8/6.8/7.2 | 0/0/0/0 | 0/0/0/0 | 0 |
| real | 850 | mixer | 18.8/19.7/37.9/41.6 | 0/0/0.5/0.5 | 0/0/0.33/0.33 | 0 |
| real | 850 | dehaze | 6.6/6.8/7.4/7.4 | 0/0/0/0.33 | 0/0/0/0.33 | 0 |
| real | 850 | clarity | 7.2/8.5/10.2/40.1 | 0/0/0/1.17 | 0/0/0/1 | 0 |
| real | 850 | trio | 8.2/8.4/11.7/81.9 | 0/0/0/0.17 | 0/0/0/0.17 | 0 |
| 4 | 750 | plain | 6.8/5.7/7.4/8.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 750 | mixer | 18.9/21.5/38.6/47.1 | 0/0/0/0.17 | 0/0/0/0.17 | 0 |
| 4 | 750 | dehaze | 6.6/6.6/8.5/7.4 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 750 | clarity | 7.1/8.5/10.0/23.5 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 750 | trio | 8.9/10.3/12.1/46.5 | 0/0/0/3.33 | 0/0/0/2.17 | 0 |
| 4 | 750 | glow | 6.9/7.1/8.6/10.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 750 | noise | 6.7/6.9/7.0/7.4 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 750 | fringes | 6.8/6.9/8.7/8.8 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 750 | radial | 12.3/15.9/34.5/20.0 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 850 | plain | 6.0/7.2/8.0/7.2 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 850 | mixer | 19.4/20.0/38.3/44.5 | 0/0/0.5/0.5 | 0/0/0.33/0.33 | 0 |
| 4 | 850 | dehaze | 5.6/5.6/8.4/6.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 850 | clarity | 8.5/8.2/10.2/310.7 | 0/0/0/20 | 0/0/0/10 | 4 |
| 4 | 850 | trio | 8.5/8.9/11.9/528.5 | 0/0/0/19 | 0/0/0/12 | 4 |
| 4 | 850 | glow | 6.9/7.1/8.9/10.1 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 850 | noise | 6.6/6.6/9.0/6.7 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 850 | fringes | 5.5/6.0/9.0/8.3 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | 850 | radial | 12.0/16.2/30.5/17.2 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | xt5 | plain | 6.7/6.7/7.1/6.7 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | xt5 | mixer | 19.4/18.3/38.0/30.5 | 0/0/0.5/0 | 0/0/0.33/0 | 0 |
| 4 | xt5 | dehaze | 6.9/6.7/7.7/6.8 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | xt5 | clarity | 8.3/7.2/10.1/324.7 | 0/0/0/20 | 0/0/0/9 | 4 |
| 4 | xt5 | trio | 8.7/8.6/11.4/481.4 | 0/0/0/19 | 0/0/0/12 | 4 |
| 4 | xt5 | glow | 7.0/6.9/8.8/8.2 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | xt5 | noise | 6.4/6.7/8.2/6.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | xt5 | fringes | 6.4/6.8/8.2/5.7 | 0/0/0/0 | 0/0/0/0 | 0 |
| 4 | xt5 | radial | 12.1/15.9/29.8/14.7 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 750 | plain | 6.7/6.8/8.2/8.5 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 750 | mixer | 19.0/20.8/38.6/48.0 | 0/0/0/0.17 | 0/0/0/0.17 | 0 |
| 6 | 750 | dehaze | 6.2/6.5/8.4/7.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 750 | clarity | 8.0/8.1/9.5/24.5 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 750 | trio | 8.4/8.5/11.6/45.7 | 0/0/0/3.33 | 0/0/0/2.17 | 0 |
| 6 | 750 | glow | 6.9/7.4/8.6/10.5 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 750 | noise | 6.3/6.7/8.0/8.4 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 750 | fringes | 5.4/7.0/8.3/8.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 750 | radial | 12.4/16.0/33.5/18.7 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 850 | plain | 6.5/6.5/8.0/7.0 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 850 | mixer | 19.2/19.2/39.8/44.8 | 0/0/0.5/0.5 | 0/0/0.33/0.33 | 0 |
| 6 | 850 | dehaze | 6.4/6.0/9.2/6.6 | 0/0/0/1.83 | 0/0/0/1.67 | 0 |
| 6 | 850 | clarity | 8.2/8.2/10.3/64.4 | 0/0/0/44.5 | 0/0/0/20.67 | 0 |
| 6 | 850 | trio | 8.3/8.7/10.0/143.9 | 0/0/0/54 | 0/0/0/28 | 0 |
| 6 | 850 | glow | 6.9/6.9/9.2/10.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 850 | noise | 6.5/6.5/9.0/7.2 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 850 | fringes | 6.3/7.0/7.5/8.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | 850 | radial | 12.3/16.4/31.3/17.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | xt5 | plain | 7.1/6.4/7.6/6.0 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | xt5 | mixer | 19.6/19.7/37.1/29.2 | 0/0/0.5/0 | 0/0/0.33/0 | 0 |
| 6 | xt5 | dehaze | 6.6/6.4/8.2/6.2 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | xt5 | clarity | 7.2/8.3/10.2/60.4 | 0/0/0/46.33 | 0/0/0/22.33 | 0 |
| 6 | xt5 | trio | 8.8/8.7/10.5/97.6 | 0/0/0/41.5 | 0/0/0/22.17 | 0 |
| 6 | xt5 | glow | 6.7/7.3/9.9/8.3 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | xt5 | noise | 6.3/6.6/8.4/5.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | xt5 | fringes | 5.4/6.7/8.9/5.7 | 0/0/0/0 | 0/0/0/0 | 0 |
| 6 | xt5 | radial | 12.5/16.1/30.5/15.4 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 750 | plain | 7.3/6.6/8.1/8.0 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 750 | mixer | 19.3/21.0/38.9/48.3 | 0/0/0/0.17 | 0/0/0/0.17 | 0 |
| 8 | 750 | dehaze | 6.9/6.5/8.5/6.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 750 | clarity | 8.0/7.2/10.0/24.7 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 750 | trio | 8.6/9.2/11.0/45.9 | 0/0/0/2.33 | 0/0/0/1.83 | 0 |
| 8 | 750 | glow | 6.9/7.2/8.7/10.8 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 750 | noise | 6.4/6.8/8.4/7.5 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 750 | fringes | 5.3/6.7/8.6/8.8 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 750 | radial | 12.3/14.8/34.4/18.9 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 850 | plain | 6.5/6.6/7.2/8.4 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 850 | mixer | 19.4/19.1/38.9/48.4 | 0/0/0.5/0.5 | 0/0/0.33/0.33 | 0 |
| 8 | 850 | dehaze | 5.3/5.6/8.9/8.5 | 0/0/0/1.5 | 0/0/0/1.33 | 0 |
| 8 | 850 | clarity | 7.0/7.2/10.9/40.2 | 0/0/0/2.5 | 0/0/0/1.5 | 0 |
| 8 | 850 | trio | 8.4/8.3/10.6/82.2 | 0/0/0/0.17 | 0/0/0/0.17 | 0 |
| 8 | 850 | glow | 6.9/7.3/9.2/10.4 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 850 | noise | 6.5/5.7/8.9/7.2 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 850 | fringes | 5.5/6.5/7.6/8.3 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | 850 | radial | 12.5/15.0/30.7/18.1 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | xt5 | plain | 7.0/6.4/7.5/5.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | xt5 | mixer | 18.9/20.9/38.7/33.1 | 0/0/0.5/0.17 | 0/0/0.33/0.17 | 0 |
| 8 | xt5 | dehaze | 5.3/6.5/8.1/6.8 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | xt5 | clarity | 8.2/8.2/10.2/36.6 | 0/0/0/2.5 | 0/0/0/1.5 | 0 |
| 8 | xt5 | trio | 8.4/9.5/10.9/72.6 | 0/0/0/0.17 | 0/0/0/0.17 | 0 |
| 8 | xt5 | glow | 7.1/7.1/9.0/8.5 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | xt5 | noise | 6.8/6.6/8.9/5.7 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | xt5 | fringes | 6.8/6.6/7.1/5.5 | 0/0/0/0 | 0/0/0/0 | 0 |
| 8 | xt5 | radial | 12.1/16.4/30.4/15.8 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 750 | plain | 6.8/6.6/8.4/8.4 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 750 | mixer | 20.3/20.9/39.1/48.1 | 0/0/0/0.17 | 0/0/0/0.17 | 0 |
| 12 | 750 | dehaze | 6.6/6.6/8.4/6.8 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 750 | clarity | 7.0/7.1/9.8/23.7 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 750 | trio | 9.1/9.3/11.1/45.8 | 0/0/0/2.33 | 0/0/0/1.83 | 0 |
| 12 | 750 | glow | 6.9/7.2/9.5/10.5 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 750 | noise | 7.0/6.7/7.0/8.6 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 750 | fringes | 7.0/6.9/8.6/8.8 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 750 | radial | 12.5/14.7/33.8/18.4 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 850 | plain | 6.5/5.7/8.5/7.3 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 850 | mixer | 19.5/20.7/38.4/46.3 | 0/0/0.5/0.5 | 0/0/0.33/0.33 | 0 |
| 12 | 850 | dehaze | 6.7/6.8/8.7/7.1 | 0/0/0/1.5 | 0/0/0/1.33 | 0 |
| 12 | 850 | clarity | 8.5/7.5/10.0/41.1 | 0/0/0/1.17 | 0/0/0/1 | 0 |
| 12 | 850 | trio | 8.2/8.9/11.0/82.6 | 0/0/0/0.17 | 0/0/0/0.17 | 0 |
| 12 | 850 | glow | 7.0/7.3/8.6/10.3 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 850 | noise | 6.6/5.7/9.1/7.2 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 850 | fringes | 5.6/6.0/8.4/8.5 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | 850 | radial | 12.5/16.3/29.6/17.1 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | xt5 | plain | 6.7/6.7/8.2/5.4 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | xt5 | mixer | 19.3/19.3/39.0/29.2 | 0/0/0.5/0.5 | 0/0/0.33/0.33 | 0 |
| 12 | xt5 | dehaze | 6.3/6.7/7.5/6.0 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | xt5 | clarity | 8.0/8.3/10.1/36.9 | 0/0/0/1.17 | 0/0/0/1 | 0 |
| 12 | xt5 | trio | 8.2/8.9/11.4/73.1 | 0/0/0/0.17 | 0/0/0/0.17 | 0 |
| 12 | xt5 | glow | 7.0/7.2/8.6/8.3 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | xt5 | noise | 6.6/6.7/8.5/6.5 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | xt5 | fringes | 6.5/6.8/7.5/5.8 | 0/0/0/0 | 0/0/0/0 | 0 |
| 12 | xt5 | radial | 12.3/14.8/29.6/15.0 | 0/0/0/0 | 0/0/0/0 | 0 |

All 108 simulated rows completed four stops with no presentation error. On the simulated 4 GiB card, D850 and X-T5 Clarity and trio at unity used CPU replay. Each logged two attempts for wheel preview and two for settled detail, then remembered both outcomes. Previously those two keys could clear each other. The D850 Clarity retry had 3,110,983,680 live bytes and zero idle before a 182,999,040-byte request, exceeding 3,221,225,472 available bytes. Four 731,996,160-byte RGBA planes plus the 182,999,040-byte sensor already account for that live set. The full unrestricted Clarity peak was 3.99 GB. The X-T5 retry requested a total of 3,281,062,044 bytes with zero idle. The CPU route completed but parking the GPU drops idle buffers and abandons the document GPU cache. Repeated Fit work on D850 Clarity still created ten large planes per step in this case.

On simulated 6 GiB, the D850 working set exceeds the 3 GiB retention budget while fitting under the 5 GiB hard limit. That causes repeated scratch allocation. Clarity at unity had 41 or more new buffers per step. A different budget or a smaller live set would be needed there. On 8 GiB the four-stop runs include initial refresh allocations. Every 8 GiB row showing large allocations after step two was also tested in the longer runs above.

## Verification

With one renderer worker and ordinary reuse the same six pipeline tests passed. Six app tests passed with filters resident_presence, original_presence_export_fingerprint, same_size_stays and texture_windows_match_full. All three hashes matched the eight-worker poisoned run. This gives 28 passing focused test invocations across the two configurations. No source hash changed.

- Built the release app offline after instrumentation, idle reuse, live changes and card simulation. The baseline completed ten four-stop rows. The first idle experiment completed three D850 rows. An early live experiment panicked at `grade bound` after dropping a bind group too early. That failed offscreen process was stopped and the original hash checked. Keeping the binding for the deferred grade fixed the four D850 reruns. The first 8 GiB simulation still made 41–43 buffers per D850 Clarity step at 100%. Releasing ping before mixer allocation, omitting the unused generic display, and letting Fit borrow larger pyramid planes reduced that pressure.
- Focused tests used `cargo test --manifest-path luminexis/Cargo.toml --offline --release --features gpu-memory-test -p <crate> --lib -- --test-threads=1 --nocapture <filters>`. The test runner serializes device cases. LX_THREADS sets the renderer worker count.
- lx-pipe filters were `bayer_lab_band one_shot_sharpened_bands views_demosaiced_in_bands an_export_only_pipe masks_do_not_outlive frame_budget_follows`. The app filters were `resident_presence original_presence_export_fingerprint same_size_stays oom_at_allocation zoom_mask_windows_gpu presence_and_defringe_gpu_export resized_presence_matches texture_windows_match_full`. The three-camera export selector was enabled.
- With eight workers and NaN fill, 6/6 pipeline and 10/10 app tests passed. The recovery test deliberately injects OOM, invalid alignment and device destruction. A background prewarm reported a panic on the destroyed device. The test passed and no comparable failure appeared in normal drag logs.
- The fill dispatch writes 0x7fc00000 to each word on exact and larger pool hits. It does not change production initialization. It cannot poison between two uses already being recorded into the same unsubmitted encoder. This is a diagnostic for stale contents, not a proof of initialization for every shader.
- Full trio sample hashes with NaN fill matched the P8-75 recorded GPU results on all three cameras. D750 `ef11fb6d4dbda6e4`, D850 `d4cf3f75d2aeb64e`, X-T5 `968dd0879e058831`. The band tests checked identical float bits, including the X-Trans export. D750 and X-T5 resident full trio versus ordered replay measured ΔE2000 0.00422 and 0.00246. The radial Mixer and Presence combinations reached 0.0571. D750 export versus CPU for the individual controls and Defringe reached 5.052e-6 linear and one 16-bit code. No tolerance changed.
- The separate whole-render test used 2.04 GB for D750 Dehaze and 3.16 GB for Clarity, versus 2.14 and 3.06 in P8-69 and 1.21 and 2.73 on that task's old host-heavy path. X-T5 used 3.34 and 4.07 GB. These measurements are separate from the interactive pool. The complete camera image, full Lab path and reconstruction still overlap for a full render.


## PERFORMANCE.md section 9

- [ ] Parity suite before and after at 1 and 8 workers. The focused final checks passed with unchanged tolerances. The before build supplied drag traces. The preserved P8-75 fingerprints supply pre-change bit comparisons for three exports. Whole suites and a paired pixel baseline for every stage remain unverified.
- [x] CPU kernel on lx-vmath lanes, including NaN and −0. No CPU arithmetic changed.
- [x] Assembly check for calls to __mm256_. No new SIMD kernel.
- [ ] No large allocation per frame, tile or band. Zero in the last 50 steps of each long run. Short refresh bursts, small-card pressure and CPU replay exceptions are quantified above. The UI still creates textures.
- [x] No new serial picture pass. The normal code tracks buffer metadata only. Tests at 1 and 8 workers and drag diagnostics at 32. No CPU kernel to time at 1 versus 32.
- [x] Neutral settings skip work. The native identity sharpening copy can hand over the mixer output directly.
- [x] Point and neighbourhood operations. No strip order, tiling or halo change. Band bit and export seam checks passed.
- [x] Parameter hashes. No new image setting. Existing Presence tests vary Exposure and effect amounts. The recovery test now covers alternating wheel and settled requests.
- [ ] Fit, unity regions, whole, banded and resized exports covered in part on Bayer and X-Trans. No exhaustive poisoned all-stage sweep, dedicated Loupe run, rotation and crop matrix or X-Trans resized parity run. Coverage is limited to the named tests. Sampling and export use their existing readers.
- [x] GPU twin in the app. The modified kernels use existing prewarm paths and pooled f32 storage. No new production readback, precision change, reduced preview or platform dependency. The test-only fill runs on the GPU.
- [ ] Equal-work CPU, GPU and process memory comparison with darktable. This work measured the app against its previous allocation policy. Process RSS, board telemetry outside wgpu and equal-work timings need the integrator's external run. There is no matching darktable UI drag harness in these measurements.

## Remaining work and guide proposal

- A 4 GiB card cannot hold the measured full Clarity graph on the larger cameras. The next saving needs a shorter lifetime for a full RGBA plane or a banded colour path. Keeping a small Fit cache across CPU replay needs a safe way to distinguish the healthy parked pipe from a failed graph.
- The long runs cover the main five edits on both Bayer files and the X-Trans cases that had short-run bursts on 8 GiB. The other combinations have only short rows. Driver-private memory and resource retention on Metal, DirectX and physical small cards cannot be inferred from Vulkan pool limits.
- The sandbox traces are allocation diagnostics. They do not settle small timing differences or prove no slowdown on the owner's desktop. No new dependency, bridge call or change to the shipped oracle was needed.
- Proposed guide addition. Check at least two actual instrument refreshes before calling a zoom drag steady. At 100% the first Fit refresh of D850 plain arrived at step 37. Record how many new buffers appeared during warm-up separately from those in the final 50 steps. Compare the allocator and pool on the same event.

The final default release build without test features passed. Three fresh D850 offscreen smoke rows reproduced pool peaks of 2,929, 4,861 and 4,934 MB for plain, Clarity and trio with no CPU replay. One Cargo target remains at 4,158,845,503 bytes. No extra scratch builds or rendered image dumps remain.

## Integration checks

- The pool limit of a 6 GB card is now 4 GB instead of 3. Simulated at 100 %, D850: Clarity 64 to 40 ms per step, all three controls 144 to 83. X-T5: 60 to 37 and 98 to 73. The 6 GB rows in the table above are from before this change.
- Every reused buffer filled with NaN: repairs under 14 combinations of other edits on the D850 and 3 on the X100T, GPU and CPU against a freshly opened photo, all pass. The same without the fill, and all edits at once on D850, X100T and Leica M10, pass too.
- All suites pass: engine 239, smaller parts 196, app 298 plus the one deliberate crash test. 24 of 24 exports identical to the version before.
- Drags outside the sandbox, five alternating pairs, 100 % in the 1920x1080 window, before and after in ms: no edit 8.2 and 7.0, Mixer 44.7 and 43.4, Clarity 44.1 and 40.5, Clarity with Texture and Dehaze 85.6 and 82.3, Dehaze 5.6 and 6.7. Fit and the steps between are level; Mixer at 1.2x Fit varies between 18 and 23 in both.
- Extra memory on the card, all programs of the test included, D850 / D750 in GB: no edit 3.1 / 2.8, Mixer 3.9 / 4.0, Dehaze 5.8 / 3.7, Clarity 6.2 / 4.6, all three 6.4 / 6.0.
