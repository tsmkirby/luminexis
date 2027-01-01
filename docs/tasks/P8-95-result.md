# P8-95 CPU slider drags

## A. Measured cause before changes

The large Fit renders 14.15 times the pixels of the small Fit despite a ninefold increase in window area. The Mixer discarded all reusable storage above 8,000,000 pixels. At 4417×2942 a warm Exposure step allocated 11 Mixer vectors (24 floats per pixel, 1,247,502,144 bytes). A temporary process page-fault counter around process_in recorded 356,026 faults in one 547.7 ms call, including first writes to output. The allocation calls themselves took under 0.1 ms for the initial five planes. Input conversion had reached 50,864 faults, prefilter 216,163 and HSB 305,165. Freeing scratch cost 56.4 ms. In another 558.8 ms call the five paired vertical passes took 200.4 ms and horizontal passes 81.6 ms including first touches. Each pair reads and writes six floats per pixel in both directions on both axes, at least 96 bytes per pixel even counting only one read and write per axis.

The app processed 5300×3529, 5816×3568 and 6608×3756 at the three higher stops. No 8288×5520 Mixer pass. The 1.2× trace alternates 760–790 ms Mixer calls with separate 535–565 ms Fit calls to feed the instruments. The combined work crosses the refresh interval again. Shrinking the column group alone was already tested in P8-74.

Only scratch is retained up to 25 MP, which covers the largest measured detail window. The 8 MP limit remains on input-dependent Mixer results. Scratch has no valid picture and the caller overwrites it. The normal global filter path uses about 96 bytes per pixel, approximately 1.25 GB Fit and 2.38 GB at 100% in the large window. This is a real cost for machines short of RAM. Other radii and resampled guide paths can use a different number of buffers. StockCache releases work through release_recycled. Standalone process drops its temporary work on return.

## B. Smaller 2× Mixer

At 2348×1563, a warm 100.07 ms Mixer step recorded zero faults. Its five paired scans spent 28.91 ms vertical and 20.94 ms horizontal. The prefilter ended at 32.01 ms, HSB at 42.66 ms and the guide at 90.52 ms. Fusing the four covariance subtractions into the regression took 150.0 ms per painted step against 153.4 in the diagnostic pair. The stage itself still took about 102 ms. Removed the experiment. The recurrences still need ordered state in both directions. Exposure changes their inputs. Neither a truncated halo nor a different summation order was used.

## C. Clarity, Texture and Dehaze

Use LX_ZOOM_EDITS=trio with LX_ZOOM_DRAG=exposure. All three amounts are +30, Structure is off. The original presence option retains all four. At unity, Texture must still process 8288×5520 before the Clarity reduction. An initial trace spent 35 ms converting to Lab before Texture and 35 + 77 + 36 ms on Lab to RGB, Sigmoid and RGB to Lab afterwards. Clarity reconstructed 1944×1118. The first strip change brought the three tone operations to 56–59 ms in one pass over the unique Lab input and the step to 471.8 ms. The final build also finishes the leading point walk in Lab for uniform Texture. The tone shortcut requires the global detail path, plain Sigmoid without blending, effects or profile curve and Clarity next. All neighbourhood filters still read their full input.

## D. Radial mask and refresh spikes

At 4417×2942, each RGBA float plane costs 208 MB. The old Fit overlay cloned the guide and made another output even for one Exposure layer. It now processes the immutable input into a retired frame plane when available, then applies the same scene blend. Multiple layers and local sharpening keep the general route. LX_MASK_TIMING=1 showed 52–55 ms for the CPU overlay including a serial loop over 13 million weights. Overlay RGBA packing now runs in parallel. The original single-mask-only diagnostic measured 266 ms Fit, while mask after Mixer was 325 ms, so the tables keep the edit sequence fixed.

A zoomed step can wait behind a complete second Fit render on the same worker. In the plain trace warm Fit took 76–98 ms inside the renderer, with separate instrument measurements around 66–105 ms. These measurements can overlap. On a masked refresh drawing the mask overlay adds foreground work. The first plain steps also showed queue delay even at Fit, for example 199 ms input to image with 101 ms in render. The scheduling policy, displayed resolution, sharpening and refresh cadence are unchanged. Remaining waits are visible in the tail columns.

## E. Plain Fit

Warm large Fit showed 42–45 ms sharpening, about 30 ms Exposure through Color Output and about 8 ms display encoding and hashing. The tile filter still reads its halo and uses the same 32-pixel capture blocks. Only core pixels get the final inverse Lab conversion. This removes redundant calculations on overlaps. The overall step remains sensitive to scheduling and presentation.

## Offscreen measurements

D850, 32 workers, lx-app.exe --bench-zoom-drag, LX_GPU=off, LX_PIPELINE=native-cpu, scale 1, fresh data and library store each run. Eight timed painted steps after the first at each stop. Three alternating pairs in separate folders with the same program name. Release builds with the same selector. The baseline had temporary optional Mixer diagnostic probes compiled in and disabled for the tables. No stage logging for these pairs. Each process ran alone, with a SHA-256 check on the NEF before and after. No graphics timings. Each p50 column gives the median and range across runs in ms. The p95 column is the median of the three run p95s, which for eight samples are maxima. Worst is the single slowest step. Treat overlapping ranges as level. Three pairs meet the task minimum but fall short of the guide’s seven. The measurements are preliminary.

The small window ran Fit at 1174×782, then 1408×938 and 2348×1563. At unity the Mixer worked on 2160×1316. The large-window Mixer sizes are above. Clarity alone and the trio have separate rows. The large run omitted the trio.

### 1920×1080

Peak process working set in decimal MB, before 5961.3 [5961.1–5965.2] and after 5964.5 [5955.8–5987.6].

| Edit | Zoom | Before p50 [range] | After p50 [range] | p95 before → after | Worst before → after |
|---|---|---:|---:|---:|---:|
| plain | fit | 16.5 [16.3–16.6] | 16.6 [16.6–16.8] | 18.1 → 18.5 | 18.8 → 19.1 |
| plain | 1.2x-fit | 20.0 [19.2–22.1] | 20.0 [19.8–20.9] | 23.2 → 23.0 | 23.9 → 23.3 |
| plain | 2x-fit | 36.5 [35.6–37.9] | 36.2 [34.8–37.7] | 40.2 → 41.6 | 44.8 → 42.2 |
| plain | 100% | 38.0 [38.0–41.6] | 38.5 [38.4–39.5] | 41.9 → 43.1 | 46.1 → 44.2 |
| mixer | fit | 36.6 [35.4–44.5] | 35.5 [35.0–39.6] | 37.8 → 39.5 | 45.7 → 41.7 |
| mixer | 1.2x-fit | 54.9 [54.1–62.0] | 52.8 [51.1–53.6] | 59.2 → 59.3 | 66.4 → 60.0 |
| mixer | 2x-fit | 152.2 [150.1–154.6] | 150.4 [146.1–153.4] | 186.4 → 180.9 | 187.0 → 184.2 |
| mixer | 100% | 114.9 [112.9–116.4] | 114.7 [112.1–114.9] | 117.7 → 117.2 | 118.9 → 118.7 |
| clarity | fit | 29.2 [28.9–29.7] | 28.0 [27.5–29.0] | 31.8 → 30.2 | 33.3 → 31.2 |
| clarity | 1.2x-fit | 33.1 [31.5–33.5] | 32.9 [32.8–33.4] | 37.9 → 39.2 | 41.2 → 43.8 |
| clarity | 2x-fit | 67.1 [65.2–67.7] | 67.8 [67.6–68.9] | 83.0 → 84.2 | 84.2 → 84.8 |
| clarity | 100% | 254.2 [251.5–256.9] | 252.9 [251.7–253.8] | 273.0 → 279.3 | 285.4 → 282.4 |
| trio | fit | 35.5 [35.5–36.6] | 33.5 [33.1–34.2] | 39.0 → 36.1 | 39.9 → 36.5 |
| trio | 1.2x-fit | 36.1 [36.0–37.7] | 36.4 [36.3–36.6] | 67.3 → 68.3 | 69.5 → 69.5 |
| trio | 2x-fit | 86.7 [85.0–86.8] | 81.9 [81.0–82.9] | 172.8 → 156.0 | 172.9 → 167.0 |
| trio | 100% | 535.0 [528.9–536.0] | 438.3 [434.7–441.9] | 553.4 → 459.7 | 559.0 → 466.6 |
| mask | fit | 32.4 [31.1–33.6] | 26.0 [25.8–27.0] | 34.7 → 29.3 | 36.4 → 30.3 |
| mask | 1.2x-fit | 30.7 [29.5–31.9] | 25.7 [24.7–26.6] | 32.0 → 29.4 | 34.2 → 29.9 |
| mask | 2x-fit | 64.1 [61.1–64.7] | 51.8 [51.5–52.8] | 65.4 → 62.4 | 66.5 → 63.5 |
| mask | 100% | 37.8 [37.6–38.7] | 39.4 [38.4–40.6] | 41.0 → 41.5 | 41.3 → 41.7 |

### 5760×3240

Peak process working set in decimal MB, before 9338.0 [9337.9–9346.7] and after 11381.3 [11375.9–11385.2].

| Edit | Zoom | Before p50 [range] | After p50 [range] | p95 before → after | Worst before → after |
|---|---|---:|---:|---:|---:|
| plain | fit | 104.2 [103.3–109.7] | 100.0 [98.2–100.1] | 199.4 → 218.4 | 211.2 → 231.5 |
| plain | 1.2x-fit | 138.0 [135.2–138.5] | 139.5 [136.2–143.5] | 250.0 → 255.3 | 251.7 → 297.8 |
| plain | 2x-fit | 198.7 [195.4–199.9] | 198.2 [196.0–200.7] | 313.7 → 322.6 | 318.6 → 333.4 |
| plain | 100% | 236.8 [228.8–238.4] | 238.7 [232.9–245.5] | 362.1 → 376.1 | 368.8 → 378.0 |
| mixer | fit | 711.1 [705.5–716.7] | 588.8 [586.1–589.9] | 724.2 → 608.3 | 731.8 → 616.2 |
| mixer | 1.2x-fit | 1666.2 [1650.1–1668.0] | 1385.9 [1364.4–1393.4] | 1674.0 → 1421.2 | 1699.0 → 1428.0 |
| mixer | 2x-fit | 1766.4 [1761.5–1769.3] | 1473.8 [1469.2–1476.0] | 1786.6 → 1483.6 | 1797.5 → 1494.9 |
| mixer | 100% | 1946.8 [1933.8–1955.4] | 1619.6 [1618.6–1628.1] | 1989.3 → 1640.1 | 1989.7 → 1690.9 |
| clarity | fit | 237.7 [235.9–241.4] | 239.8 [235.7–240.4] | 257.7 → 256.4 | 260.8 → 264.5 |
| clarity | 1.2x-fit | 283.7 [279.8–289.8] | 288.6 [288.2–289.4] | 520.5 → 529.6 | 543.8 → 537.7 |
| clarity | 2x-fit | 461.2 [458.7–472.2] | 457.7 [455.9–462.4] | 706.3 → 678.8 | 707.8 → 679.2 |
| clarity | 100% | 691.8 [690.2–700.9] | 706.6 [705.1–709.3] | 721.3 → 722.9 | 740.5 → 737.5 |
| mask | fit | 322.5 [322.1–323.2] | 273.4 [268.1–274.0] | 327.9 → 278.1 | 329.2 → 278.1 |
| mask | 1.2x-fit | 287.0 [283.0–290.5] | 231.3 [229.9–232.2] | 666.3 → 556.6 | 669.4 → 558.6 |
| mask | 2x-fit | 208.8 [204.5–209.0] | 213.2 [212.6–222.8] | 553.4 → 511.3 | 566.0 → 519.2 |
| mask | 100% | 250.8 [242.3–251.1] | 248.9 [247.8–259.8] | 537.4 → 500.9 | 547.7 → 503.1 |

## Interpretation and remaining work

- A. The canvas has 9× the area, but the fixed panels leave 12,994,814 instead of 918,068 rendered pixels at Fit, **14.15×**. Scaling the original 36.6 ms by the actual area gives 518 ms. The new Fit costs 588.8 ms, 238.8 above target. An intermediate scratch-reuse trace still spent 431–443 ms inside the Mixer alone. At 100% the median is 619.6 ms over target. The two views still perform their own full scans. Whole-process page faults across the large benchmark fell from 71.44 to 41.55 million (median). The median process peak grew by 2.04 GB. These results merit a low-memory review before shipping on machines with little RAM.
- B. The smaller 2× median misses by 30.4 ms. Its range overlaps the baseline. The already warm Mixer alone uses about 100 of the 120 ms budget.
- C. All three unity medians beat 450 ms. The worst step still reached 466.6 ms. The full wavelet input and global Clarity reduction limit further cropping.
- D. Large mask Fit improved by 49.1 ms. At 1.2×, p95 fell by 109.7 ms. At 2× the mask median increased by 4.4 ms while p95 fell by 42.1 ms. At 100% the median was level. All six large logs have 22 instrument measurements of 4417×2942. No slow step was suppressed. Refresh spikes remain.
- E. Plain Fit improved by 4.2 ms on this sample. Its p95 rose 19 ms, and plain zoom p95 rose 5–14 ms. The 1.2× and 100% large Clarity medians also rose 4.9 and 14.8 ms with disjoint ranges. Timing alone does not isolate the source of those regressions. No claim of generally smoother plain drags. Separating queue delay, instrument contention and painted-frame time needs a longer trace.

## Verification

All Cargo invocations used --offline --release. The headless benchmark ran the real native CPU renderer. The runtime and bridge were not rebuilt or staged. No new dependency, Windows API in shipping code, GPU kernel, or shader change. Temporary process counters were removed.

- cargo build -p lx-app succeeded for both timed programs.
- cargo test --manifest-path ports/lx-op-colorequal/Cargo.toml at LX_THREADS=1,8,32 passed 11 tests per count before, after A and during B. Final suite 12 per count, including 18 shipped input/output cases in the pixel gate and a new reused versus fresh scratch test over changed inputs, shapes and scales. No tolerance change. No new colour computation or retained result in the Mixer.
- cargo test -p lx-pipe --lib -- tone_lab_strips fused_tiles_match reused_tile_planes passed 3 per count at 1, 8 and 32. Tests compare f32 bits for both Sigmoid modes (5×3, 257×129, 1025×31), partial sharpening tiles and dirty reused tile planes. The first strip test also passed separately after C.
- cargo test -p lx-pipe --test pre_colour_cache passed 2/2 at 32. D750 crop, flip and rotatepixels plus four other changes, Z6 II calibrated lens change, warm against fresh.
- cargo test -p lx-app --lib exposure_windows_match_full_masks passed after D. The test now checks exact bits against the original mask implementation for radial, linear, brush, colour, luminance and grouped cases with a poisoned destination.
- cargo test -p lx-app --lib -- cpu_combined_presence_windows cpu_mixer_and_presence_replay_changes mixer_window_cpu exposure_windows_match_full_masks guided_window_and_fixed_cache passed 5/5 each at 1, 8 and 32 (113.23, 24.56 and 17.61 seconds for the groups). Combined Presence matched full image rows at five positions on both D750 and X-T5, with window dimensions checked. Ten successive edits per camera matched freshly opened processing at Fit. Mixer window uses the existing 1e-5 limit. No changed tolerance.
- cargo rustc --offline --release --lib with --emit=asm and -C codegen-units=1 for lx-op-colorequal and lx-pipe gave zero matches each for call.*__mm256_. No new SIMD kernel.
- Original and fixture hash checks passed. No timeouts. Temporary executables, assembly, benchmark data and scratch copies removed. One Cargo target remains, 3,970,265,088 bytes. An empty Intel temporary directory resisted removal.

## PERFORMANCE.md section 9

- [ ] Focused Mixer suite passed before and after at 1, 8 and 32. Full suites and whole-app before/after bit hashes at all worker counts were not run. The available app benchmark reports timings without float dumps. Exact local comparisons and existing window gates are listed above.
- [x] Existing lx-vmath and scalar paths retained. No new vector math. Existing eight-pixel Mixer checks and dirty-plane tests passed. No new special-value lane test.
- [x] Assembly counts 0 and 0.
- [ ] Large scratch reused within the stated limit. Cold sizes, general mask paths, overlay display buffers and whole-photo stages can still allocate. GPU pools unchanged.
- [ ] Overlay packing parallelized. Existing tile and strip scheduling retained. Single-worker functional timings above. No single-worker drag timing or exhaustive serial-pass audit.
- [x] Neutral stages retain the existing bypass.
- [x] Point operations use strips. Sharpening halo and seams tested. Recursive Gaussian still needs full rows and columns.
- [x] No new result cache or checkpoint. Scratch and retired buffers are overwritten. Existing keys remain in place. Fresh comparisons cover upstream edits, masks, crop, orientation and lens changes separately.
- [ ] Fit and all three zoom stops, Bayer and X-Trans windows covered. No full combinations of geometry with the new paths, separate Loupe test, banded or resized export matrix, or independent screenshots of overlay tint.
- [ ] GPU renderer and shaders unchanged. CPU overlay packing can also serve a GPU-backed window. No GPU or Metal verification here.
- [ ] No new equal-work darktable comparison or graphics peak. This measured the requested starting branch against the candidate. Device timing needs integration outside the sandbox.

## Integration checks

- All suites pass: engine 239, smaller parts 196, app 298 plus the one deliberate crash test, Mixer 12 at 1 and 32 workers.
- 24 of 24 exports identical to the version before. Repairs under 14 combinations of other edits and all edits at once on D850, X100T and Leica M10 pass.
- GPU drags outside the sandbox, seven alternating pairs: level with the version before (mask at 100 % 16.0 and 16.0 ms, all Presence controls 91.2 and 91.4).
