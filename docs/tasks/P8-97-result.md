# P8-97 · Cropped and upright detail

**Partial.** All ten measured crop and turn GPU rows met the absolute and relative timing targets in the sandbox. The CPU unity rows measured here met 1.3×, but CPU Fit still misses. Turned Clarity still allocates on refresh. See the final controls and remaining checks below. Timings are medians, not an external performance sign-off.

## Diagnosis before edits

- At unity controller/loupe and worker both filter through detail_region_eligible. Explicit geometry with masks or Presence loses the request there. Even with an EXIF turn, Document::develop_view excludes mapped masks, Noise and Presence from can_window and excludes all mapped views from whole_presence. warp_window excludes the same spatial work. The fallback is develop_full. Structure alone already has a guide and an interactive halo. Mixer already has 64 px support.
- Texture has 510 px of support and a 1024 px minimum. Clarity and Dehaze cannot pass the ordinary detail_halo operation whitelist. The GPU presence_tail_window whitelist also rejects crop and nonidentity flip. Clarity cuts at reconstruction, Dehaze before orientation at camera_for_exposure, which explicitly rejects a turn. prepare_gpu_with_mosaic rejects planned crops for Dehaze. CPU leading_exposure and the identity-only haze and clarity selectors limit the matching CPU shortcuts.
- At Fit resident_presence and presence_photo reject explicit non-warp geometry. replay_presence_photo uses ordered host replay with GPU twins, returns float pixels and does capture sharpening and grade on the host. Noise already uses the camera graph. Overlay masks have a separate composition route and detail reads linear rows for apply_window. Structure is separate from the three Presence instances.
- The current whole reference plans the camera ROI through Geometry::plan before demosaic. This changes sensor borders. Dehaze sees that camera before flip, while Texture and the Clarity reduction see the oriented image after crop. Reusing an uncropped pyramid unconditionally would change the reference. Preserve the existing whole picture as the oracle.

## What the window uses

The worker plans the published area in the final photo. The capture sharpener uses the full preview scale and 32-pixel block phase. Texture keeps its eight-band overlap. The inverse geometry already used for point operations anchors the demosaic to the planned camera. A global Clarity pass still takes the complete Lab input. The large planar kernel can limit the reconstruction to the requested rectangle. The small interleaved kernel still processes the complete image below the existing 16,777,216-pixel cut-off.

For Dehaze, the tile selector and final cut both need the camera coordinates before flip. Structure, vignette, grain and publication need the output coordinates. Reusing one origin for both gives an apparently valid picture of the wrong corner. Noise statistics use the actual complete demosaic footprint and the existing source and upstream parameter hash. A pure turn leaving that footprint unchanged does not change this key.

For overlay masks, vector coordinates use the full displayed dimensions. AI maps, angled ellipses and brushes under nonuniform crops use the original inverse mapping and 16-bit quantization at the absolute position of each requested pixel. The saved projection depends on the source layers, geometry, extent and rectangle. Range and refined coverage still depend on the current guide.

## Camera evidence

Offline release builds used the app feature 'gpu-memory-test'. The command was
`cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --features gpu-memory-test --lib --no-run`.
The resulting test executable ran with `--ignored --nocapture --test-threads=1 mapped_spatial_detail`, LX_CA_PHOTO set to the camera file, LX_SPATIAL to the edit, LX_THREADS=8 and LX_TEST_POOL_NAN=1. LX_CA_SURVEY was unset. The new test shares the existing turned-detail comparison and additions_close limits. Each row uses an uncropped warm-up and nine passes through orientations 0–7 and back to 0, alternating two odd crops. It compares all four corners and the centre with the CPU whole picture on the same open document. Each pass includes grain, vignette and +0.3 EV. Masks use a host overlay, so their texture is absent by design.

| D750 edit | CPU + GPU comparisons | Peak absolute RGB error |
|---|---:|---:|
| Texture | 90 | 2.534e-6 |
| Structure | 90 | 2.027e-6 |
| Clarity | 90 | 2.027e-6 |
| Dehaze | 90 | 9.895e-6 |
| Noise | 90 | 1.848e-6 |
| Radial | 90 | 2.742e-6 |

The first two rows ran on the first detail build, the other four on the subsequent build. These are checks against today's whole-photo calculation. The uncropped picture and the crop do not necessarily use the same sensor tile phase or sharpening scale.

## Speed and memory

D850, 1920×1080 at scale 1, 32 workers, fresh settings and catalogue per process, default sharpening. Headless `lx-app --bench-zoom-drag <photo>`, LX_ZOOM_DRAG=exposure, LX_TEST_RENDER_ENGINE=native-vulkan, LX_PIPE_MEMORY=1. Short runs of four steps before and after, p50 ms, decimal MB peak pool from allocated bytes. Sandbox diagnostics only. These are separate from the integrator's numbers and are too short for a clock or steady allocation claim.

| Edit | Fit | 1.2× Fit | 2× Fit | 100% | Pool MB |
|---|---:|---:|---:|---:|---:|
| Crop + Clarity | 40.0 → 9.7 | 37.8 → 8.0 | 70.4 → 9.8 | 782.7 → 30.5 | 4686 → 3824 |
| Crop + Texture | 41.3 → 9.4 | 40.2 → 6.8 | 83.7 → 8.7 | 907.9 → 16.8 | 6421 → 2898 |
| Crop + Dehaze | 40.8 → 11.5 | 43.6 → 6.6 | 84.9 → 11.6 | 785.7 → 8.3 | 2609 → 2883 |
| Crop + Noise | 10.0 → 7.8 | 8.4 → 6.6 | 11.5 → 7.0 | 276.8 → 15.1 | 4484 → 2856 |
| Crop + radial | 20.4 → 16.7 | 18.1 → 14.6 | 31.1 → 28.0 | 468.0 → 15.9 | 4829 → 2531 |
| Turn + Dehaze | 24.8 → 9.6 | 58.2 → 10.2 | 215.7 → 13.2 | 1176.7 → 10.6 | 2899 → 4405 |

The last row had 2,138 MB idle when the 732 MB retained camera was allocated. Live usage peaked at 2,883 MB. The first result exceeded the +300 MB limit. The follow-up releases idle storage before a cold turned Dehaze camera when more than a whole RGBA frame is idle.

## Longer runs and CPU

The next release build added the shared overlay cut, the Dehaze + Texture halo and the cold-camera eviction. Same settings, 101 steps (step 0 warm-up). The last 50 steps per zoom stop had zero 'pool new' events in 1,200 steps. This measures pool requests only. It does not count every wgpu object or CPU allocation. Fit refreshes at unity occurred 12 times for Clarity and three times for cropped Dehaze. The usual crop was 7127×4250, resident Fit and 1.2× both 1311×782 in this harness, and 2× 2019×1203. The crop's unity Dehaze tail was 1812×1025, the radial readback work area 2324×1121. The turned row rendered 520×782, 938×1408, 1563×2348 and a unity tail of 1808×1052.

| D850 Vulkan | Fit | 1.2× | 2× | Unity | Peak MB |
|---|---:|---:|---:|---:|---:|
| Crop + Clarity | 8.2 | 8.1 | 8.5 | 32.0 | 3833 |
| Crop + Texture | 6.7 | 6.6 | 6.9 | 14.8 | 2898 |
| Crop + Dehaze | 6.4 | 6.3 | 6.4 | 6.6 | 2883 |
| Crop + Noise | 6.5 | 6.7 | 6.8 | 14.6 | 2884 |
| Crop + radial | 15.4 | 15.7 | 27.5 | 17.1 | 2381 |
| Turn + Dehaze | 5.4 | 6.4 | 7.2 | 5.7 | 3348 |

The camera cut before rotation cannot use the old post-Noise trim in display coordinates. The mapped run was also missing with_resident_display, so it lost the denoised checkpoint and allocated wavelet scratch on replay. The last build retains that checkpoint without applying the unturned trim. Turned Dehaze's second request promoted a full corrected plane with 686 MB idle. The follow-up also releases excess idle scratch at promotion.

CPU used LX_GPU=off, LX_PIPELINE=native-cpu, 8 steps, 32 workers. Before values here are the supplied integrator medians, after values are sandbox hints from a different session. No matched speedup claim.

| D850 CPU | Fit | 1.2× | 2× | Unity |
|---|---:|---:|---:|---:|
| Crop + Clarity | 34 → 33.4 | 36 → 34.8 | 61 → 57.5 | 640 → 302.7 |
| Crop + Texture | 32 → 30.8 | 32 → 30.9 | 55 → 51.4 | 617 → 111.9 |
| Crop + Dehaze | 52 → 50.7 | 54 → 52.0 | 100 → 101.8 | 1305 → 31.8 |
| Crop + Noise | 22 → 21.9 | 23 → 24.4 | 34 → 36.0 | 1373 → 33.2 |
| Crop + radial | 32 → 29.4 | 29 → 29.5 | 50 → 53.5 | 599 → 32.9 |
| Turn + Dehaze | — → 30.9 | — → 62.8 | — → 149.0 | — → 35.7 |

## Additional checks

- mapped_presence_fit with the same camera harness and NaN fill compared the resident GPU snapshot to CPU Fit at 637×451 bounds. Eight turns, odd crop, two exposures, Clarity, Texture, Dehaze and all three. 64/64 passed per camera. Peak ΔE2000 0.02221 D750 and 0.13758 X-T5.
- mapped_spatial_detail, D750 dehaze+texture, 90/90 passed, peak ΔE2000 0.00207. X-T5 texture+radial, 90/90 passed, max linear 2.265e-6.
- mapped_mask_windows_follow_changed_crop, guided_window_and_fixed_cache and exposure_windows_match_full_masks passed at LX_THREADS=1 and 8 (6/6 invocations). The first test compares 112 transformed mask windows with full composition across seven sources and two changed crops at identical window coordinates.

## Final Noise and turned Dehaze checks

| 101-step Vulkan rerun | Fit | 1.2× | 2× | Unity | Pool MB | New buffers in last 50, all stops |
|---|---:|---:|---:|---:|---:|---:|
| Crop + Noise | 6.4 | 6.4 | 6.5 | 8.4 | 2884 | 0 |
| Turn + Noise | 5.6 | 6.5 | 7.0 | 8.3 | 2914 | 0 |
| Turn + Dehaze | 5.3 | 6.6 | 7.0 | 6.6 | 3035 | 0 |

The matching four-step turned Dehaze rerun also peaked at 3035 MB (+136 MB), 9.5 / 10.1 / 11.4 / 7.4 ms. In the six rows with a measured baseline the largest observed final increase was 274 MB for cropped Dehaze. No before-pool figure for turned Noise. The 101-step measurements count only pool checkouts between the lx-step markers. The poisoned pixel tests and the drag measurements were separate runs.

When a camera-space filter publishes a turned region, inverse-map both its first tile selection and its final cut. Log the first repeat separately. Turned Dehaze had a second peak when promoting the result, after the cold camera surge was fixed. Peak pool fell from 4405 to 3348 to 3035 MB.

## Final controls and exceptions

Same D850 and harness. Vulkan uses 101 steps and CPU eight. Values run from Fit through 1.2×, 2× and unity in ms. Ratios use the matching uncropped edit in this session. These were sequential runs, not seven alternating pairs. No darktable comparison is implied.

| Edit | GPU unturned | GPU turned | Max GPU ratio crop / turn | CPU unturned | Max CPU ratio crop |
|---|---|---|---|---|---:|
| Clarity | 7.0 / 7.2 / 9.0 / 42.3 | 6.8 / 7.0 / 8.8 / 44.8 | 1.17 / 1.06 | 28.2 / 32.8 / 63.6 / 241.6 | 1.25 |
| Texture | 6.7 / 6.8 / 8.6 / 16.7 | 6.7 / 6.7 / 8.8 / 13.7 | 1.00 / 1.03 | 21.9 / 27.2 / 59.7 / 99.9 | 1.41 |
| Dehaze | 5.6 / 5.3 / 6.8 / 6.4 | 5.3 / 6.6 / 7.0 / 6.6 | 1.19 / 1.25 | 18.3 / 22.0 / 42.9 / 38.2 | 2.77 |
| Noise | 6.4 / 5.8 / 6.9 / 6.9 | 5.6 / 6.5 / 7.0 / 8.3 | 1.22 / 1.21 | 16.0 / 20.3 / 35.6 / 27.9 | 1.37 |
| Radial | 12.3 / 15.0 / 30.6 / 17.0 | 10.4 / 17.7 / 39.0 / 15.4 | 1.25 / 1.28 | 18.9 / 24.4 / 50.6 / 41.2 | 1.56 |

- **Turned Clarity still allocates.** Its 4897 MB peak is close to plain Clarity's 4921 MB, but at unity the final 50 steps created 185 pool buffers. Ten refresh cycles included 70 reconstructed levels, ten 6.61 MB Exposure outputs and ten 6.61 MB mixer outputs, then new detail scratch. Fit and the 5520×8288 Lab graph compete for retained sizes. A blanket pool increase would undermine the memory target. Turned Texture (2941 MB) and radial (2898 MB) had zero late allocations. No old-build pool baseline for those three turns.
- **CPU below unity.** The explicit pre-flip Dehaze shortcut is scoped to the detail cut. The Fit history still goes through ordered replay. With LX_PIPE_STAGE_MS=1 on crop + Dehaze, Fit step 2 used 39.84 ms in stock, including only 6.12 ms in the individually logged Exposure-through-output stages, then 8.63 ms sharpening. Turn + Dehaze reached 3.47× at 2× Fit. Crop + radial used 7.92 ms stock in a 24.0 ms render, leaving sharpening, projection, composition and encoding. Texture and Noise also missed at Fit. The crop runs 1311×782 versus 1174×782 and loses some strip shortcuts. No isolated breakdown of the remaining difference. CPU turns other than Dehaze, Structure timings and wider combinations remain unmeasured.
- Final poisoned runs passed D750 Noise (90 checks, max 1.848e-6) and X-T5 Dehaze (90, max 4.910e-6). Across builds, 10 spatial invocations including the Noise rerun and two Fit invocations gave 1,028 camera comparisons. The closer-to-zero numbers are recorded without further investigation.
- All measured camera and drag processes checked SHA-256 before and after, with no changed source. No oracle or exported picture dumps were created. The temporary test executable copy was removed. One Cargo target remains, 3,161,641,182 bytes. Final offline release app and library tests compiled with gpu-memory-test. No default-feature rebuild, full suite, or platform-specific dependency change.

## PERFORMANCE.md section 9

- [ ] Before/after at one and eight workers. The focused mask tests ran at both counts. Real-camera comparisons used eight, timings 32. No full paired pre-change suites.
- [x] CPU lanes and NaN/−0. No arithmetic kernel added. Existing flip, wavelet, mask, strip and pyramid implementations are reused.
- [x] Assembly. No new SIMD kernel to check.
- [ ] No large allocation per frame. The warm GPU pool measurements above passed. The transformed raster cache is per region, with host allocation on a move. CPU allocation and all masked drag cases were not instrumented.
- [x] No new serial whole-picture loop. Raster rows use lx-par. No 1-versus-32 scaling claim for these routing changes.
- [x] Neutral edits bypass the new filter work. No change to the export selector.
- [ ] Point and neighbourhood operations. Existing strips, Texture support, 512-pixel Dehaze tiles, wavelet reach and 32-pixel sharpening phase. Corner and centre coverage above. No complete seam sweep for the combined routes.
- [ ] Parameter hashes. Projection invalidation checked at fixed extent with moved crops. Noise uses upstream and actual camera ROI. No exhaustive recomputation counter tests for camera/profile switches, ambient light, Clarity and guide data. Whole-camera reductions must keep the current reference's input dimensions and origin. Reusing a different crop's Lab plane is unsafe.
- [ ] Fit and unity on Bayer and X-Trans as listed. No new Loupe, banded/resized export or byte-for-byte export suite. Export, ordinary unturned output and profile workflows need the integration gate.
- [ ] GPU route wired into Develop, existing pooled f32 shaders and prewarm. No new shader or platform dependency. Mask composition still reads linear rows at unity and the base picture at Fit. No Metal run.
- [ ] Equal-work darktable CPU, GPU, process and board memory. Only the app ran here. No new module port, bridge call, oracle rebuild or darktable speed claim. Peak process RSS and driver-private memory remain unmeasured.

## Remaining coverage and constraints

- The whole-photo reference itself limits reuse. The current crop determines camera ROI, sharpening scale, wavelet statistics and the Lab pyramid input. A crop-independent version of those stages needs a separately approved reference change or a proof of identical input. The reduction still visits all upstream pixels when Exposure changes. A windowed publication alone does not establish bounded upstream work.
- Warped Texture can use the existing inverse geometry plan and Clarity has a final-coordinate cut. Warp plus Dehaze alone, Noise or projected overlays retains the full fallback. The pre-warp camera and final rectangle are not interchangeable. Applying the turn-only cut would omit the resampler footprint. No warp timing or parity run. Defringe combinations stay on existing routes because their full-input cache and the spatial tail have no joined plan.
- No lens-profile timing or parity matrix. Lens + Noise retains the existing lack of a window halo. The wavelet crop shortcut returns before lens sampling. Lens users need their own mapped source overlap. No proof of the lens non-regression target.
- Overlay masks retain the existing support and window_supported checks. Nested refinement, native history blends and unsupported local adjustments still require the whole route. No new support for arbitrary mask blur. No exhaustive real-camera AI/brush/path/refinement, repair dependency, Glow, changed profile, new EXIF source or all-pairs sweep. The synthetic mask rows do not exercise camera or lens projection.
- No full additions_camera_routes run. The focused cases use its comparator. One full D750 spatial case took roughly 40–59 seconds. The complete multi-camera cross product, cold-restart and unchanged-export hash matrix remain outside this bounded run. Release app and library test builds were combined across some parts. The NaN diagnostic runs poison reused pool buffers between submissions only.

## Integration checks

- **Fault found and fixed.** With a lens profile, Dehaze at 100 % on the CPU failed with a buffer size error, with and without a crop. The window was cut before the lens correction ran. The lens now comes first. "Lens + Dehaze" and its crop and turn variants pass on the D850 and the EOS R5.
- New test `crop_moves_under_every_edit`: twelve changes of crop, turn and exposure on open views, each compared with a freshly opened photo in Fit, at the corner, in the middle and in the Loupe, on GPU and CPU. Passes with 15 combinations on the D850, 6 on the X100T, 5 on the upright OnePlus One and 4 on the Leica M10, and with reused buffers filled with NaN for 7 and 2 of them.
- `additions_camera_routes` accepts any combination. 50 more runs with crop, turn, straightening, perspective, lens, masks, mixer, effects, tone mappers and Defringe pass, exports included (GPU against CPU).
- **One existing check was replaced.** `dehaze_display_checkpoint_matches_cold` required the GPU to refuse a cropped photo with Dehaze. That route now works. The test compares the cropped picture with the CPU's instead, on a warm and on a cold graph: colour difference at most 0.014. No tolerance was changed.
- Suites: engine 239, smaller parts 196, app 299 plus the one deliberate crash test, both timing gates. 24 of 24 uncropped exports identical to the version before. Uncropped drags level in three to seven alternating pairs.

One Exposure step, D850, 1920x1080, outside the sandbox, median ms:

| Edit | GPU Fit | 1.2x | 2x | 100 % | CPU Fit | 1.2x | 2x | 100 % |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| clarity | 6.3 | 6.5 | 8.6 | 43.2 | 31.4 | 32.8 | 66.3 | 247.5 |
| crop + clarity | 6.3 | 6.4 | 8.1 | 32.7 | 34.7 | 33.3 | 58.1 | 284.9 |
| turn + clarity | 5.3 | 6.3 | 8.5 | 45.1 | 20.0 | 19.3 | 83.5 | 430.5 |
| texture | 5.3 | 5.4 | 8.8 | 16.4 | 24.3 | 28.8 | 64.4 | 95.0 |
| crop + texture | 5.1 | 5.2 | 7.2 | 15.1 | 32.4 | 31.6 | 53.2 | 109.9 |
| turn + texture | 5.2 | 5.2 | 8.5 | 13.8 | 19.1 | 19.7 | 80.5 | 112.6 |
| dehaze | 5.4 | 5.2 | 7.3 | 5.7 | 18.5 | 21.9 | 44.9 | 34.8 |
| crop + dehaze | 5.2 | 5.3 | 5.3 | 5.5 | 51.3 | 50.8 | 111.9 | 32.3 |
| turn + dehaze | 5.2 | 5.3 | 7.0 | 5.5 | 31.8 | 31.1 | 142.2 | 33.4 |
| noise | 5.2 | 5.6 | 7.3 | 7.0 | 17.2 | 20.3 | 36.3 | 27.7 |
| crop + noise | 5.4 | 5.4 | 5.9 | 8.9 | 23.0 | 22.4 | 34.7 | 30.1 |
| turn + noise | 5.4 | 5.4 | 7.1 | 8.5 | 15.0 | 14.8 | 50.1 | 33.5 |
| radial | 11.2 | 14.1 | 27.7 | 15.8 | 19.7 | 23.6 | 50.2 | 39.2 |
| crop + radial | 14.1 | 13.9 | 24.8 | 15.3 | 30.4 | 29.3 | 53.1 | 32.4 |
| turn + radial | 9.2 | 9.2 | 34.4 | 14.3 | 16.5 | 16.7 | 73.8 | 33.3 |

With a lens profile the GPU times are the same within 1 ms.
