# P4-81 X-Trans completion

## Done

- Read the P4-75 and P4-80 results, X-Trans dossier, engineering status and porting guidance. Ran the existing release offscreen GPU launch profile on the X-T5 using the staged runtime and a fresh worktree-local data directory.
- Generated darktable 5.6.2 version-6 XMPs and an OpenCL on/off PowerShell runner in the ignored `ports/lx-op-demosaic-xtrans/target/bench/darktable` directory. PowerShell parsed the runner successfully. Darktable uses method ID 1028 for both FDC variants, so the runner selects each variant through the ISO crossover and uses one thread to reproduce the canonical CPU result. Darktable has no OpenCL FDC implementation. The OpenCL-enabled run exercises its CPU fallback. The dual XMP uses method ID 3074. The CLI was left for the owner to run.
- SHA-256 matched before and after for nine originals, including the X-T5 RAF, Leica DNG, staged bridge, darktable DLLs and inspected demosaic sources. The manifests are under `target/p481`. No GUI windows or junctions were created.

## Measured

- `advice_gpu_launch_profile` passed on the RTX 4090 at 1221×814. Launch to first Fit presentation took **1.086 s**. The two subsequent open-to-Fit measurements were **2.662 s** and **2.718 s**. The worker reported **558, 550 and 562 ms** from its load boundary through first render. These clocks have different boundaries.
- Across those three opens, the worker measured **33–42 ms** for import, **165–176 ms** for preparation and **343–351 ms** for Fit. The bridge measured **21–22 ms** for preview open and **309–317 ms** for preview processing. The first loading-screen paint took **662 ms** in render and submit. Fit paint took **9–20 ms** in render and submit and **2–11 ms** waiting for completion. These timings overlap across threads. The staged bridge produced no native X-Trans hook trace. Decode, rawprepare, demosaic and upload have no isolated measurements from this run.
- The baseline log is `target/p481/baseline-xt5.log`. The test compiled offline with one target directory and completed in 10.89 s after the build. No command hit the ten-minute limit.

## Open

- Stopped at the requested build-path permission boundary. While building the bridge overlay, GCC reported `Cannot create temporary file in C:\msys64\tmp\: Permission denied` and the build exited with code 127. The staged runtime was untouched.
- FDC and dual GPU integration, the 36-phase and full-frame gates, the Fit latency fix and Bayer comparison, and the full `lx-pipe`, `lx-app` and X-Trans suite runs remain open.
- Darktable's `demosaic.c:273–287` selects reduced-resolution reconstruction based on pixelpipe type and scale. Its separate strip scheduler at `demosaic.c:542–637` uses available memory, output size and temporary buffers to choose tile geometry. Neither branch was confirmed as the cause of the 3-pass Fit mismatch. A traced Fit comparison and bit-exact regression test remain open.

## Continuation — Fit investigation

- Rebuilt the shim with UCRT64 GCC using workspace-local `target/gcc-tmp` for `TMP`, `TEMP` and `TMPDIR`. The overlay under `target/p481/runtime` uses ordinary copies. The staged runtime and input files were left in place. The small X-Trans GPU suite passed before running the overlay.
- Stock bridge trace measured 2.186 and 2.414 seconds waiting to start the two reopen requests. Prior-state restore took 7–34 microseconds and the load itself took 540–547 ms. The UI dispatched each reopen within 0.17 ms. The extra work was queued ahead of the load.
- The loupe's speculative full export had been eligible during advice verification. A 39.8 MP X-T5 export also exceeds the bridge's initial 120,000,000-float allocation, so the current full export retries. Waiting for advice before prefetch reduced the reopen queue to 430–438 ms. The remaining wait was the first automatic Amount sample, which reopened the photo's Fit pipe after the grey ramp took the bridge's single cached preview slot.

- Automatic Amount sampling now gives foreground input a 180 ms window after a suggestion is offered. A user-selected Amount still renders immediately. Idle detail prefetch waits for advice and its Amount sweep. The measured reopen queue fell below 0.05 ms in the traced staged-runtime run. Develop also uses the stock CPU path for scaled Markesteijn 1-pass with the rebuilt bridge. It produced identical Fit pixels in the isolated comparison and avoids reading back a full GPU RGB frame before darktable resamples it. Full-resolution and explicitly selected higher-quality methods still use the bridge hook.

## Continuation — GPU modes and Fit parity

- Dual mode 3074 uses the existing 3-pass GPU reconstruction. The GPU calculates the Scharr response and Gaussian mask on that high-detail frame, then blends with two chroma median passes on the linear-only VNG result. The bridge forwards the committed threshold and upstream white balance.
- FDC method 1028 follows darktable's configured ISO crossover. Both variants share the CPU crate's canonical ordered tile preparation, which preserves the scratch aliasing between tiles. The GPU runs the four complex convolutions, inverse transform, cross median and RGB reconstruction, in checked batches. The resident graph reads its post-highlights mosaic back for the ordered preparation.
- FDC hybrid and pure each matched the CPU port bit for bit on all 36 CFA translations with seams and borders, and on all 163,611,648 lanes of the full X-T5. Dual passed the 1e-5 gate in all 36 phases and the full frame. The first full-frame test measured a maximum error of 8.94e-8, with 1,488,821 differing bits before the Markesteijn fix.
- The Fit trace established that the stock bridge reconstructs 7728x5148 at Fit 1600x1066, uses one strip, and produces identical demosaic output if the direct stock result is resampled separately. Comparing the native GPU output before Lanczos found 47 differing RGB lanes. The first isolated tile reproduced four lane differences and localized them to candidate direction 7.
- The shipped Markesteijn worker groups the solitary-green score differently for even and odd candidate axes. GIMPLE `_291`, `_159`, `_2412` and `_2825` identify the four squared terms. The shipped `movhlps`/`addps` pairs at `0xf454` and `0xf600` identify the even-axis reduction order. CPU and GPU now follow those groupings. The explicit `markesteijn_3pass_fit_matches_stock` gate checks all 6,822,400 Fit lanes at zero tolerance and verifies that the GPU callback actually completed. It passed on the rebuilt bridge. The existing CPU oracle suite also passed.

- The final shim exposes decoded source dimensions from the already-open Fit pipe. Develop leaves images larger than the bridge's normal full-export allocation (30 MP) on demand for loupe and zoom, so an idle X-T5 detail export cannot occupy the shared engine before a photo switch. A requested full export uses the decoded size as its initial buffer hint and still retries if geometry makes the output larger. Older runtimes keep their existing prefetch behavior.

- The final precise Vulkan run remained bit-exact in both FDC variants. WGSL-only pure FDC stayed within 1.49e-7 on the full X-T5. The WGSL-only hybrid experiment exceeded tolerance (2.174e-3), because a small rounding change can flip its directional-versus-frequency chroma decision. Hybrid therefore uses the canonical CPU path on devices without the precise shader feature. Its fallback and the WGSL-only pure and dual GPU routes passed all phases and the full frame. The GPU benchmark rejects hybrid timing on that fallback.

## Continuation — GPU timing

Full 7872x5196 X-T5 on RTX 4090 Vulkan. Five runs after warmup. Device time is the median sum of compute timestamps. Wall time is the mean with host work, uploads and synchronization, up to a GPU-resident result.

| Method | GPU compute median | Wall mean |
|---|---:|---:|
| Markesteijn 1-pass | 84.355 ms | 109.362 ms |
| Markesteijn 3-pass | 300.723 ms | 331.111 ms |
| VNG | 7.552 ms | 22.377 ms |
| Dual | 309.023 ms | 384.942 ms |
| FDC hybrid | 131.405 ms | 4788.648 ms |
| FDC pure | 152.668 ms | 4756.772 ms |

The FDC wall times are dominated by the serial CPU tile preparation. The timings and full-frame numerical reports are in `target/p481/gpu-timing.log`, `verified-precise-xt5.log` and `verified-wgsl-xt5.log`.

## Continuation — Fit presentation timing

Completed 1221x814 offscreen presentation on the RTX 4090, in milliseconds. Each row opened three independently copied paths. With zero window delay, the first sample starts at process launch and includes the first Slint loading paint. The reopen samples start at the load request. The delayed-window row starts all three clocks at the load request.

| RAW and profile | First Fit (ms) | Reopen 1 (ms) | Reopen 2 (ms) |
|---|---:|---:|---:|
| X-T5 Square before | 1086 | 2662 | 2718 |
| X-T5 Square before, traced repeat | 966 | 2761 | 2967 |
| X-T5 Square final shim | 1151 | 659 | 712 |
| X-T5 Square final shim, repeat | 977 | 537 | 546 |
| X-T5 Square final shim, after first window paint | 574 | 551 | 552 |
| Nikon D750 Square before | 1062 | 389 | 398 |
| Nikon D750 Square final shim | 843 | 293 | 298 |
| Leica M10 Auto before | 923 | 397 | 395 |
| Leica M10 Auto final shim | 815 | 351 | 374 |

The final X-T5 reopens spent 6–30 microseconds waiting for the worker and presented Fit in 537–712 ms. Advice preview hashes and fit score bits matched before and after. The first X-T5 loading paint alone took 616–710 ms in render and submit, overlapping the RAW work. Immediate launch-to-Fit still varied around one second. The after-window run measured 574 ms for the first open.

The shipped shim and the rebuilt shim use the same numerical default Markesteijn 1-pass Fit path. The final measurements use the workspace overlay in `target/p481/runtime-final`. Logs are `baseline-xt5.log`, `traced-before-xt5.log`, `before-d750.log`, `before-leica.log` and the `sized-*.log` runs in `target/p481`.

## Done

- Offline release suites passed with 71 lx-pipe tests, 64 lx-app tests and 14 X-Trans CPU tests. The 14 X-Trans CPU tests also passed in debug. Ordinary suite ignores stayed in place. The explicit full-frame GPU gates and exact Fit regression were run separately.
- The nine starting manifest entries, the additional D750 RAW and the pinned shipped demosaic object retained their SHA-256 hashes. The final manifest is `target/p481/continuation-after.json`. Build and test artifacts stayed in ignored paths. All presentations were offscreen. No command exceeded ten minutes.
- The replacement shim is staged in `target/p481/runtime-final`. The original staged runtime retained its hashes. Set `LX_RUNTIME` to the overlay, `LX_XTRANS_RAW` to the X-T5 RAF and `LX_DATA` to an ignored worktree directory to reproduce the exact Fit gate with `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test xtrans_fit -- --ignored --nocapture`.

## Measured

- Across all 36 CFA phases, precise GPU FDC was exact and dual's maximum error was 1.79e-7. On the full X-T5 mosaic, precise GPU FDC matched all 163,611,648 lanes per variant and dual's maximum error was 8.94e-8.
- The final bridge comparison repeated the exact 3-pass Fit result, with zero differences across 6,822,400 lanes. The method-1028 bridge trace selected hybrid at the default crossover and pure with the crossover set to zero. The Fit darktable comparison of dual, with the bridge's committed threshold and WB, used the GPU and measured a maximum error of 8.94e-7. The FDC numerical gate uses the canonical single-worker CPU crate.

## Open

- Immediate launch-to-Fit remains sensitive to the initial Slint paint and device startup. In the final profiles it ranged from 977 to 1151 ms. The first open after window paint and all measured reopens were below one second.
- A fully GPU-resident FDC preparation stage remains open. The shipped scratch dependence is reproduced by the CPU preparation, and hybrid uses the canonical CPU implementation on devices without the precise Vulkan shader path.
- The external darktable CLI comparison remains with the owner using the prepared runner.
