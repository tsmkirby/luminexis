# P5-20 Grading strength and Loupe polish

Read the three design sections, P5-18/19/21 and Known issues. Prior cold first Z was 626 ms on M10 and 3185 ms on Sony. P5-21 already requests a shared full frame. Checking scheduling and cache reuse. Prior pinned Fit load to advice was 1926 ms on D750 and 1345 ms on Z 5.

## Grade controls

Blending 50 and Balance 0 preserve the old 3/116 half-width and 51/116, 86/116 pivots. Width ranges from 0.5 to 15 in L* units. Positive Balance lowers both pivots by up to 14, favouring highlights. The existing GPU uniform already packs these three values. Extended the fixture and mapped graph gates. All eight grade tests and the tiny Vulkan gate passed (3.5762787e-7 active maximum). Initial concurrent build saw an older lx-grade artifact while editing, rebuilt after edits.

## GPU and advice profiling

Tiny graph passed, then both ignored grade_graph and grade_twin suites passed serially with LX_GRADE_GPU_SIZE=fit and full. On RTX 4090 Vulkan the real fixture maxima were 1.6093254e-6 at 1600x1066 and 1.9073486e-6 at 5976x3984 for both the legacy and 90/65 controls, below 1e-5. Logs in luminexis/target/p520-gpu-*.log.

The D750 Square trace after adding source reuse but before reordering showed three rejected Mixer trials taking 170, 157 and 162 ms. The qualifying native tint cost 581 ms including cold GPU pipeline creation. Engine setup itself took 3304 ms in this cold session. Advice appeared 1271 ms after the photo. The worker now starts pipeline preparation alongside photo loading, tries resident native proposals before bridge candidates and reuses the ungraded Fit frame keyed by all upstream writes, modules, mapper and Fit dimensions. All existing suggestion protections remain in place.

Amount scales wheel vectors and Mixer deltas. The worker measures real Fit trials at 25-point intervals, one at a time, and prioritizes requested intermediate settings. Baseline changes cancel outstanding work. The cached 100% proposal stays independently available. The stage colour is now a Loupe uniform and part of the redraw key. Background detail waits for Fit eligibility and a brief idle period, and checks for a texture even on restored photos with known dimensions.

## Integration notes

The first offscreen Amount test measured 265 ms from D750 Fit to advice and 1490 ms including engine startup under concurrent test load. All nine measured scores matched independent analysis of preview pixels. A rapid 63/134/160 input sequence settled at the measured 160% result. The test clicked the 200% best marker, verified the preview remained uncommitted, applied 150%, compared the pixels, changed both zone controls and undid them.

The initial warm-up test exposed a missing detail-arrived notification when the texture was already cached. Stopped the waiting benchmark process after identifying it, corrected the delivery condition and reran. The intermediate M10 benchmark showed 859 ms to background completion, 15.51 ms first Z and 1.91 ms reopen. The following revision queues the unchanged ungraded full export on the single engine FIFO and receives and uploads it off the Fit worker, so cached GPU grading can continue during export. The new asynchronous route is limited to the exact current edit with identity native grade. Stock bridge edits still serialize with an in-flight export.

The first pipe run lacked ignored synthetic *.active.in.f32 inputs. Regenerated them using the exact ports/lx-op-highlights/cref/replay.py --active transformation (first width * height float32 samples multiplied by 65535 and packed as float32), leaving the fixture junction untouched. The first app run used the short d750.nef name and failed the Library Nikon title assertion. Restored the original filename on an identical copy in target/p520-inputs via the LX_DEFAULT_RAW compile-time override. SHA-256 f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665. No tolerance or assertion was relaxed. Pipe live and GPU corpus tests load worktree copies.

## Final measurements

Offline release on RTX 4090 Vulkan, 1920x1080 offscreen, CARGO_BUILD_JOBS=8, LX_THREADS=8, LX_QUIET_CRASH=1. The audit pinned Square before each D750 load (1217x814 Fit), using three fresh disposable copies in the same process. Timings include presentation.

| Load | Fit available | Advice visible | Time after Fit |
| --- | ---: | ---: | ---: |
| First, including 336 ms engine initialization | 1054 ms | 1305 ms | 251 ms |
| Second | 698 ms | 864 ms | 166 ms |
| Third | 702 ms | 875 ms | 173 ms |

The verified 100% tint improved Square from 36.539% to 37.379% on every load. The independent shared-device test measured Analogous at 85.486% and 86.626% from actual GPU textures. The measured sweep selected 200% on the D750. The separate drag run measured 4.95 to 5.65 ms per cached offscreen presentation and 21.36 ms for a rapid three-value burst through presentation of the exact last render. During a cache miss the nearest completed rendered frame is displayed while the exact fit is pending. Apply waits for the selected measurement. Only the original 100% proposal has passed the recommendation protection gates. Amount is a manual adjustment. Logs are p520-timing.log, p520-drag.log and p520-actual.log in luminexis/target.

Leica M10 5976x3984, 640 px Loupe, reduced motion. Background readiness took 863 ms after Fit and initial repaint. First Z to completed GPU presentation took 3.86 ms compared with P5-19 cold 625.88 ms, cached reopen 1.95 ms, 60 moves min/p50/p95/max 1.58/1.76/2.04/2.59 ms. The timer deliberately distinguishes prefetch time from Z latency. An immediate Z can still wait for outstanding work. Source and disposable copy SHA-256 matched 26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E.

### Offscreen captures

- [Advice at 150% with the best-fit marker](../readme/advice-amount.png)
- [Grading values with Blending and Balance](../readme/grading-values.png)
- [M10 corner with 18% grey outside the image](../readme/loupe-edge-surround.png)

### Test commands

From luminexis, LX_DATA points into target and LX_DEFAULT_RAW is the absolute staged Nikon path described above. The default tests ran with cargo test --offline --release -p lx-app -p lx-grade --no-fail-fast -- --test-threads=1 and cargo test --offline --release -p lx-pipe -- --test-threads=1. The explicit grade tests ran with --test grade_twin --test grade_graph -- --ignored --nocapture --test-threads=1 for each requested size after the tiny probes. Set LX_WHEEL_ADVICE_INITIAL_SELECTION=6 and LX_WHEEL_ADVICE_RAW_LIST to three semicolon-separated copies of the worktree D750 path for the ignored live_wheel_advice_audit. For captures set LX_STRENGTH_SHOTS to docs/readme for the strength integration test. The --bench-loupe mode takes the staged input and an optional screenshot directory.

## Summary

**Done.** The advice card has a 0–200% Amount control, live targets and preview, measured scores, a clickable marker for the best measured sample, and explicit Apply. No quick presets were added. Blending and Balance are adjustable under Grading values and one drag creates one history entry. Default processing is bit-identical. The Loupe uses the chosen stage surround and warms the same full-resolution source as canvas zoom. The GPU test checks the exact out-of-bounds RGB values 5, 119 and 244 with clipping enabled.

**Measured.** Final release suites passed with 53 lx-app tests plus three panel subprocess phases, 8 lx-grade tests and 66 lx-pipe tests. The ordinary runs left 10 app and 11 pipe tests ignored. Separate ignored runs passed all three graph tests and both twin probes at each size, the actual GPU advice test and the D750 corpus audit. Maximum grade errors remained 1.61e-6 at Fit and 1.91e-6 at full resolution. Logs are p520-verified.log, p520-pipe-verified.log and p520-recheck-{fit,full}.log. No GUI windows, device faults, access-denied errors or ten-minute timeouts occurred. All Cargo commands used --offline and one worktree target.

First Z after background completion was 3.86 ms on M10. A separate synthetic 9568x6376 grayscale RGB PNG test exercised 61,005,568 pixels through the full export, GPU upload and Slint presentation. It took 2308 ms to warm, 3.03 ms on first Z, 1.64 ms on reopen and 2.15/3.03 ms for median/p95 movement. See p520-loupe.log and p520-large.log.

**Open.** The under-one-second goal was met on warm D750 loads (864 and 875 ms). The cold process took 1305 ms with 1054 ms spent reaching Fit. Other relationships and unsuccessful searches can still require multiple bridge renders. The marker is the maximum among measured samples, with an initial 25-point grid and subsequently measured user positions. A bridge-dependent edit can wait behind an in-flight full export. No Sony RAW was available in this worktree, so the synthetic test verifies the large-frame path only. The previous Sony RAW time of 3185 ms has no directly comparable after measurement.
