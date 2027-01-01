# P8-98 · Combined Develop edits

**Partial.** The three requested radial combinations meet the absolute unity targets in the sandbox. Clarity with Mixer still takes 275 ms. Two combinations still allocate during long drags. The serial library suite passed and 188 corpus hashes matched.

## Diagnosis recorded before code changes

These are route findings from the source and the supplied D850 measurements. A selector explains the work requested, not how much time each shader took.

| Exposure drag | Work selected before the change |
|---|---|
| Clarity, radial, Mixer, trio separately | Resident global graph and bounded reconstruction for Clarity and trio, supported readback rectangle for the overlay, ordinary 64 px Mixer overlap. |
| Clarity + radial, Dehaze + radial, trio + radial | Without explicit geometry, detail_region_eligible rejects the view and whole_presence also excludes the overlay. Whole photo processing and linear host composition at unity. |
| Cropped versions of those three | Mapped overlay already reaches the shared reconstruction or camera cut. Below unity presence_photo rejects the crop and calls ordered replay, including host sharpening and composition. |
| Texture + radial, turned Texture + radial | Unmapped masked Texture fails the GPU readback guard. A turn opens it. Below unity the turn still takes ordered replay. |
| Structure + mask | Structure has a separate guide and halo. Check that the ordinary window stays available. |
| Mixer + radial | GPU global colour graph followed by a linear host overlay, already windowable at unity. |
| Clarity + Mixer, cropped Clarity + Mixer, trio + Noise + Mixer | presence_tail_window rejects colorequal. The colour graph runs Mixer before the Lab pyramid, so even a reconstruction cut cannot remove the full upstream Mixer during Exposure. Noise precedes Exposure. |
| Clarity + Noise, Clarity + Remaining fringes, turned trio | Noise and cacorrectrgb are upstream. The latter is distinct from post-render Defringe. Check pool churn and checkpoint reuse with Fit refreshes, since the tail selector itself admits these operations. |
| Clarity + AgX | Missing tone mapper in the reconstruction whitelist. AgX precedes the pyramid. |
| CPU cropped and turned Dehaze | leading_exposure rejects pending geometry. The history with consumed flip and crop exists only for the detail haze cut. |
| CPU cropped Texture, Noise, radial and turned Clarity | Pending geometry blocks leading strips. Noise and plain overlay bases also lack the spatial-stage trigger. A full turn of the camera and separate colour walks scale with the entire Clarity input. |

Below unity an uncropped Presence overlay already uses render_shared_display, then finish_photo_on and encoding. The host sees the scaled linear frame and does not use the ordinary Fit overlay cache there.

## Implementation and limits of the cut

The controller and worker now admit supported overlays independently of the crop flag. Native mask histories, unsupported mask types, masked warps and Defringe retain their exclusions. The mask support rectangle goes to render_detail_into, then apply_window or apply_mapped_window. Structure already uses its own guide and radius. Parametric range components still fail window_supported. The 96 D850 range comparisons below actually returned whole pictures at unity.

The resident tail accepts the Mixer, AgX, single-exposure Base curve and Filmic without highlight reconstruction. The shared Mixer helper contributes 64 pixels per supported instance only when the cut precedes the Mixer. Clarity is later. Its key already hashes the source, ROI, scale, profile, earlier controls and repairs while excluding bilat. A Lab hit can bypass the graph. A change to Exposure invalidates that input. The planar path now borrows retired Mixer buffers for two scalar planes and vertical scratch. It recycles each at physical capacity. No shader math changed.

On the D850 the full level zero has 45,749,760 sites. Each original and remapped reduction still reads the complete input. The coarsest levels feed the reconstruction, so a 64-pixel Mixer overlap alone cannot supply this graph. The existing reconstruction propagates a rectangle to parent levels with two neighbouring samples on either side, preserving the padded origin. The small interleaved path at or below 16,777,216 sites stays whole.

For a Fit overlay the GPU runs the resident global graph through sharpening. The worker reads the scaled linear rows once into a recycled plane, reuses Fit coverage and applies grain after composition. The guide remains available to the editor. There is still a host blend and display upload. This change does not implement a GPU-only overlay. Unsupported histories retain their existing fallback.

## Camera checks during development

Each part built with cargo test --offline --release -p lx-app --features gpu-memory-test --lib --no-run in luminexis. Camera runs used the resulting test executable with --ignored --nocapture --test-threads=1, LX_TEST_POOL_NAN=1, LX_CA_PHOTO, LX_CA_CASE and fresh data and catalogue directories. LX_CA_SURVEY was absent. The additions runs used LX_ADDITION=sigmoid unless AgX is named. Lens cases requested the Nikon D3 24–70 mm f/2.8E ED VR RAW LCP. The moving-case helper now actually applies lens, radial, Mixer and AgX tokens. No comparison limits changed.

| Build and test | Photo and edits | Comparisons | Result |
|---|---|---:|---|
| 2 crop_moves_under_every_edit | D850 Clarity range lens | 96 | Pass, no value above 1e-5 |
| 4 additions_camera_routes | X100T Clarity Mixer AgX lens | 22 | Pass, no value above 1e-5 |
| 4 repair_moves_under_every_edit | OnePlus One Clarity Noise fringes range | 52 | Pass, peak ΔE2000 0.108. Phone rejected the LCP |
| 3 additions_camera_routes | D850 crop trio radial lens | 30 | Pass, no value above 1e-5 |
| 3 additions_camera_routes | X100T Texture radial | 22 | Pass, peak ΔE2000 0.00145 |
| 5 crop_moves_under_every_edit | X100T Dehaze Texture radial lens | 96 | Pass, peak ΔE2000 0.00304 |
| 5 additions_camera_routes | D850 crop turn Clarity Noise lens | 30 | Pass, no value above 1e-5 |

The final repair_moves_under_every_edit run on the EXIF-turned OnePlus One with Structure and radial passed 52 comparisons, including 977×698 windows, with no value above 1e-5. The final D850 additions_camera_routes with Clarity, Mixer, radial and lens passed 22 comparisons with peak ΔE2000 0.00078. That includes two Fit sizes, CPU and Vulkan detail, Loupe, full and resized export and second views. The nine passing camera invocations total 422 comparisons.

The OnePlus One rejected the Nikon profile. The additions run with that pairing failed the required lens assertion after two Fit comparisons. The Structure and radial repair check without that profile then failed the GPU-route assertion on step zero. Structure has a separate semantic control. The follow-up explicitly includes Structure with overlays in the Fit dispatch.

## CPU work

At Fit, the corrected camera feeds Dehaze before the flip. The existing promotion keeps its filtered result. The planned crop has input and output of equal size, so the contiguous crop copy can be replaced with an origin change. After a real flip the existing transformed-camera slot holds the turned result keyed by upstream controls, geometry, lens, Dehaze, repairs and scale. Only the pre-colour walk sees consumed geometry. The original history still supplies downstream keys. The path requires an unobserved global preview without a pending lens, warp or sensor rotation. It reuses the default strip walk for Noise and radial bases, and the spatial strip walk for Texture and Clarity.

On a steady turned Clarity step the trace showed 45,749,760 pixels through Sigmoid in 89.28 ms, working to Lab in 35.53 ms and 1808×1052 bilat reconstruction in 138.69 ms. Keeping the turned frame has a host memory cost. Peak working set was 5,633 MB versus 4,851 MB unturned.

## D850 timings

Offscreen lx-app --bench-zoom-drag with LX_BENCH_W=1920, LX_BENCH_H=1080, LX_BENCH_SCALE=1, LX_ZOOM_DRAG=exposure, LX_ZOOM_EDITS per row, default sharpening, fresh settings and catalogue, 32 workers. Vulkan used LX_TEST_RENDER_ENGINE=native-vulkan and CPU used LX_GPU=off with LX_PIPELINE=native-cpu. LX_PIPE_MEMORY=1 throughout and LX_PIPE_STAGE_MS=1 on CPU. Before is the supplied external median, with missing CPU cells rounded from P8-97. After is a sandbox diagnostic in ms, Fit / 1.2× / 2× / 100%. These are different sessions, without seven alternating pairs. No speed sign-off.

Steps exclude warm-up step zero. The CPU rows use four measured steps. New counts pooled buffer creations over the last 50 steps of each stop combined for 101-step runs. A dash means unmeasured. Peak WS is Windows process peak working set. Pool is peak traced pool allocation, in decimal MB. Neither measures driver-private VRAM. The short measurements preceded the final Structure dispatch and combined Mixer pool adjustment. Only the affected rows were replaced.


Local before used the original release binary under the same executable name with five measured steps. The greatest observed pool increase was 44 MB for cropped Clarity + Mixer. Long-run peaks are compared with short baselines. Single-edit rows are controls, with insufficient pairs to rule out a regression. The D850 plain extent was 8288×5520, Fit 1174×782, 1.2× 1408×938 and 2× 2348×1563. The corresponding cropped scaled sizes were 1311×782, 1311×782 and 2019×1203. At unity Dehaze passed on 1944×1118 and Texture processed 3424×2320 for radial composition.

| Vulkan | External before | Local before | After | Pool MB before → after | Peak WS MB | New | Steps |
| --- | --- | --- | --- | ---: | ---: | ---: | ---: |
| clarity+radial | 22 / 29 / 63 / 709 | 25.4 / 31.2 / 67.0 / 741.5 | 13.1 / 15.0 / 30.7 / 52.9 | 6248 → 4824 | 2490 | 0 | 100 |
| crop+clarity+radial | 47 / 48 / 113 / 40 | 49.4 / 48.4 / 95.3 / 42.3 | 16.5 / 15.9 / 27.7 / 40.1 | 4594 → 3570 | 1731 | — | 5 |
| dehaze+radial | 29 / 29 / 90 / 1001 | 32.3 / 41.3 / 90.1 / 1004.2 | 11.5 / 13.4 / 28.2 / 15.2 | 4829 → 4298 | 2114 | 0 | 100 |
| crop+dehaze+radial | 48 / 53 / 205 / 13 | 49.8 / 50.9 / 176.3 / 16.4 | 14.3 / 14.6 / 25.9 / 15.5 | 3525 → 2882 | 1743 | — | 5 |
| texture+radial | 22 / 22 / 65 / 219 | 24.6 / 31.3 / 68.4 / 196.2 | 12.7 / 14.9 / 29.6 / 30.0 | 3173 → 2893 | 2168 | — | 5 |
| turn+texture+radial | 26 / 25 / 169 / 26 | 27.6 / 66.4 / 169.9 / 27.2 | 11.1 / 17.9 / 40.0 / 23.9 | 3661 → 2895 | 2164 | — | 5 |
| trio+radial | 30 / 38 / 91 / 1082 | 33.0 / 40.9 / 92.5 / 1101.7 | 14.3 / 15.5 / 32.0 / 94.2 | 6296 → 4836 | 2836 | 0 | 100 |
| crop+trio+radial | 71 / 77 / 352 / 67 | 78.7 / 73.4 / 267.9 / 72.1 | 17.1 / 17.9 / 29.3 / 68.5 | 4831 → 3667 | 1810 | — | 5 |
| structure+radial | — | 12.7 / 17.2 / 31.1 / 21.3 | 11.2 / 13.8 / 29.5 / 19.7 | 5475 → 5475 | 2131 | — | 5 |
| mixer+radial | 24 / 28 / 59 / 52 | 26.5 / 30.6 / 64.3 / 62.5 | 26.7 / 29.1 / 63.8 / 62.2 | 2900 → 2900 | 2345 | — | 5 |
| clarity+mixer | 20 / 22 / 44 / 567 | 20.3 / 22.5 / 43.0 / 410.4 | 17.5 / 19.7 / 36.9 / 275.2 | 6978 → 6442 | 4502 | 0 | 100 |
| crop+clarity+mixer | 20 / 20 / 33 / 407 | 22.4 / 18.0 / 33.4 / 223.0 | 22.4 / 18.2 / 32.2 / 207.1 | 4858 → 4902 | 2187 | — | 5 |
| trio+noise+mixer | 22 / 21 / 49 / 615 | 22.2 / 26.0 / 45.9 / 437.3 | 20.6 / 25.2 / 47.7 / 370.9 | 6978 → 6445 | 4351 | — | 5 |
| clarity+noise | 7 / 7 / 10 / 160 | 7.1 / 8.4 / 9.9 / 40.1 | 6.9 / 7.0 / 8.7 / 42.9 | 4889 → 4921 | 3556 | 168 | 100 |
| clarity+fringes | 8 / 9 / 12 / 174 | 8.6 / 8.3 / 10.1 / 40.9 | 8.1 / 8.6 / 10.5 / 41.3 | 5651 → 5651 | 1963 | — | 5 |
| clarity+agx | 8 / 8 / 13 / 278 | 8.2 / 8.6 / 10.1 / 68.3 | 8.4 / 8.4 / 10.2 / 40.6 | 6227 → 4861 | 1864 | — | 5 |
| turn+trio | 7 / 8 / 14 / 235 | 9.2 / 9.0 / 12.0 / 99.0 | 8.0 / 8.2 / 10.3 / 97.9 | 4938 → 4938 | 2517 | 384 | 100 |
| clarity | 6 / 7 / 9 / 43 | 7.2 / 8.4 / 10.7 / 40.1 | 8.8 / 8.3 / 9.9 / 41.1 | 4861 → 4861 | 1839 | — | 5 |
| radial | 11 / 14 / 28 / 16 | 12.6 / 16.7 / 32.7 / 19.6 | 12.2 / 15.0 / 28.2 / 17.5 | 2898 → 2898 | 1903 | — | 5 |
| trio | 7 / 7 / 10 / 82 | 8.7 / 8.8 / 11.6 / 83.6 | 8.4 / 8.6 / 12.0 / 83.9 | 4934 → 4934 | 2160 | — | 5 |
| mixer | 19 / 19 / 38 / 44 | 19.7 / 22.5 / 41.2 / 44.7 | 18.9 / 22.2 / 38.8 / 42.6 | 2896 → 2899 | 2085 | — | 5 |

| CPU | Before | After | Peak WS MB |
| --- | --- | --- | ---: |
| dehaze | 19 / 22 / 45 / 35 | 19.4 / 22.9 / 45.8 / 38.1 | 3914 |
| crop+dehaze | 51 / 51 / 112 / 32 | 20.3 / 38.6 / 33.3 / 33.5 | 2697 |
| turn+dehaze | 32 / 31 / 142 / 33 | 12.5 / 22.9 / 43.4 / 37.6 | 3835 |
| clarity | 31 / 33 / 66 / 248 | 28.7 / 33.3 / 68.7 / 241.7 | 4851 |
| turn+clarity | 20 / 19 / 84 / 431 | 19.5 / 35.1 / 71.1 / 259.9 | 5633 |
| texture | 24 / 29 / 64 / 95 | 23.8 / 29.0 / 67.2 / 100.1 | 2962 |
| crop+texture | 32 / 32 / 53 / 110 | 26.9 / 26.3 / 49.1 / 114.3 | 1924 |
| noise | 17 / 20 / 36 / 28 | 17.0 / 21.1 / 36.6 / 31.0 | 4066 |
| crop+noise | 23 / 22 / 35 / 30 | 19.3 / 18.2 / 31.3 / 36.0 | 3368 |
| radial | 20 / 24 / 50 / 39 | 19.2 / 25.0 / 51.3 / 40.4 | 3360 |
| crop+radial | 30 / 29 / 53 / 32 | 26.0 / 24.4 / 48.7 / 32.7 | 2704 |

The short CPU crop + Dehaze 1.2× miss did not repeat over 20 measured steps. Dehaze was 18.0 / 22.8 / 40.2 / 36.6 ms and crop + Dehaze 19.4 / 20.4 / 31.8 / 33.2. Radial was 19.0 / 23.8 / 49.7 / 38.5 and crop + radial 24.8 / 25.1 / 44.0 / 33.4. Cropped radial Fit remains just above 1.3× at the printed precision. Its 1311×782 frame has 12% more pixels. The trace shows 3–4 ms through the colour strips and about 20 ms worker render time including sharpening and projected overlay, with no finer split of the remaining cost.
## What remains

- Clarity with Mixer is still over 95 ms. In a separate LX_PIPELINE_PROBE_GPU_TIMINGS=1 D850 step, the native graph took 359.3 ms wall time. GPU ColorEqual alone took 185.59 ms versus 13.53 ms LocalContrast and 0.31 ms sharpening. With trio, Noise and Mixer it was 189.92 ms versus 12.96 ms. Stage tracing changes submission timing. These are diagnostic samples, not a breakdown of the untraced median. The full-resolution recursive Mixer feeds every remap reduction. Cropping that input to the reconstruction halo would change the coarser levels. No exact local replacement was validated. Mixer with radial also misses 25 and 45 ms below unity. The single Mixer itself took 38.8 ms at 2× before host overlay work.
- Early Clarity + Mixer traces repeatedly created ce-pack, ce-cov and ce-coeff at 731,996,160 bytes each and 365,998,080 bytes of level-zero terms. The reconstruction cut and loans reduced the short unity run from 406.2 to 328.5 ms, but the last three steps still made 174 pooled allocations. For this resident combination only, recent planes now get a 6144 MiB soft pressure threshold instead of 4608 MiB. Cold sizes and the card budget still evict. The 101-step check reached 275.2 ms with zero new buffers in the final 50 steps at all four stops.
- The steady allocation gate remains open for Clarity + Noise and turned trio. The 101-step traces show 168 and 384 creations respectively in the four final 50-step intervals. Alternating instrument and detail work replaces scratch near the soft threshold. Raising it globally would put the single-edit memory limit at risk. Remaining fringes and Noise already pass the absolute short timing goal here on the original route when a refresh does not interfere. There is no general fix for their external slowdown in this patch.
- Scope of the measurement is exposure changes. No independent check of every later slider, all lens and repair permutations, simulation of small cards, Metal, all orientations, or complete export byte sweep. The old test binary was not run through the whole suite before edits. No equal-work darktable or external GPU comparison. No dependency, platform-specific implementation or export code added. The common native worker and pool still require integration checks.

## Verification and performance guide §9

The full command was cargo test --offline --release -p lx-app --lib --features gpu-memory-test. The parallel run passed 164 with one failure, edit_storage_timings_and_full_state, reopen p95 69.7713 ms against 20 ms. Repeating the whole suite with -- --test-threads=1 kept all 32 render workers and passed 165, failed 0, 48 marked ignored, 0 filtered. No assertion changed. This includes original_presence_export_fingerprint, export band seams, local mask exports and resident Presence with mask and Mixer. Three additional mask tests ran at LX_THREADS=1 and 8, 6/6 passed. They were mapped_mask_windows_follow_changed_crop, guided_window_and_fixed_cache and exposure_windows_match_full_masks.

- [ ] Full before and after parity at 1 and 8 workers was not run. Same existing thresholds, camera comparisons above and six targeted worker-count runs.
- [x] No new arithmetic kernel. Existing SIMD and scalar paths, including NaN and signed zero handling, are unchanged.
- [x] No new vector kernel to disassemble. No new intrinsic call sites.
- [ ] Recycled guide and result planes and borrowed GPU scratch. Two long runs still allocate during refresh as detailed above. No proof of zero host allocations.
- [ ] No new serial image walk. Timed at 32 workers only. One-worker checks were correctness checks.
- [x] Neutral edits bypass the new overlay and combined pool path.
- [x] Existing strip walks and aligned halo windows. Centre, edge and Loupe checks above.
- [x] Original render keys retained. Turned camera key covers upstream operations and crop, scale, lens and repairs. Changed crops and repairs on open views compared to fresh documents.
- [ ] Fit, 100%, Loupe, crop, turns, full and resized export sampled on Bayer and X-Trans. No exhaustive cross-product.
- [ ] Uses existing prewarmed GPU kernels and pool. One scaled linear readback for host composition. No new shader.
- [ ] CPU, GPU and memory measured locally. No matched darktable timings or external sign-off.

Trace the displayed dimensions alongside a passing window comparison. A range-mask test returned 8288×5520 and passed. A radial test of Clarity and Mixer returned 1050×748. Count new buffers across the instrument refresh too. On this D850 the live Mixer alone crossed the normal 4608 MiB eviction threshold with only 44 MB idle.

SHA-256 matched for all 188 files under bench/work/corpus and bench/work/fullcorpus before and after testing. The camera and benchmark driver also checked each input around each process. No hung command or compiler crash. The task-specific Cargo target was cleaned with cargo clean --offline, final size 0 bytes.

## Integration checks

The timings above come from a sandbox. The figures in STATUS were measured outside it.

- **Fault found and fixed, older than this task.** A render that a newer edit cancelled dropped the plane it held, up to 732 MB, without telling the pool. The count grew with every cancelled render until nothing was reused. New test `superseded_renders_return_every_plane` cancels at 35 check points and fails without the fix.
- The "external before" figures of Clarity with Noise, fringes, AgX and the Mixer, and of the turned trio, were inflated by that fault. In a fresh process Clarity with Noise and with fringes already took about 40 ms.
- **Second fault, in the CPU's Dehaze.** darktable's quick-select can move its pivot and then miss the exact rank. On the turned Leica photo with a mask that tinted the picture slightly against the GPU (peak colour difference 0.68, five pixels over 0.5). Develop and exports now use the exact percentiles on the CPU as well. `render_stock`, the reference render, keeps the shipped selection and still replays bit for bit in darktable.
- `pre_colour_cache` compares the cached picture with the uncached one of the same calculation, bit for bit as before. For every step but Dehaze the shipped render must be identical too. New tests: `exact_light_is_the_sorted_percentile` and `exact_dehaze_light_is_not_visible` (slider from -100 to 100 on two photos, peak 0.08).
- Measured with raw darktable values beyond the slider (strength 0.8, distance 0.5) the two selections differ visibly in 88 of 700,000 pixels of the D750 photo.
- 114 camera runs on five cameras: crops, turns, lens profiles, masks, Mixer, tone mappers, Defringe, repairs, and nine with NaN in reused buffers. One failed, the Leica case above. After the fix it and 67 further runs with Dehaze pass.
- Suites: engine 240, smaller parts 196, app 300 plus the one deliberate crash test, both timing gates. 24 of 24 exports identical to the version before. Drags with a single edit level.
