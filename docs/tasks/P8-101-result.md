# P8-101 · Detail windows

## Causes recorded before changes

| Edit | What selects the whole picture |
|---|---|
| Straight alone | Control. The ashift whitelist and warp_window accept it. |
| Straight + Dehaze | hazeremoval is outside supports_window. whole_presence and presence_tail_window reject a warp without Clarity. The ordinary haze cut precedes the warp. |
| Straight + Noise | warp_window explicitly rejects profiled_noise even when window_halo can remove Noise and add its wavelet support. Lens plus Noise also fails that recursion. |
| Straight + radial | detail_region_eligible rejects any active warped mask before dispatch. warp_window independently excludes masks. |
| Range | window_supported omits Source::Parametric, so the controller and worker discard the detail request. |
| Range + Clarity | Same mask veto prevents even the existing whole-input Clarity reconstruction cut. |
| Defringe | can_window excludes it. fringe_preview cuts only at correction, after render_base and detection. Exposure changes the plain input. |
| Defringe + Dehaze | detail_region_eligible rejects Defringe with Presence. preview_presence and the dedicated fringe path also exclude this pair. |
| Crop + Defringe + Dehaze | Same exclusions apply before the mapped camera cut can help. |

## What changed

The detail planner keeps the visible rectangle and capture sharpening overlap in displayed coordinates. It inverts the crop and orientation before asking ashift for its input. The existing perspective plan covers interpolation, the horizon case and the sensor tile grid. A warped mask uses the same camera orientation, distortion, turn and 16-bit quantization as the full mask. The original spatial component is rasterized at full source size on a projection miss. Only the requested destination is projected. The document's existing window cache checks region, extent, geometry and input layers. Moving the view invalidates that projection.

Dehaze keeps the complete camera footprint of the full crop, including the lens step. The first requests still pay for whole-camera filtering and light selection. The retained result feeds a window-sized warp before Exposure. The CPU can retain the transformed window as well, keyed on the camera stages, geometry, crop, repairs and Dehaze, with source and window changes handled by StockCache. No change to the shipped light selection in render_stock.

Noise uses the sensor-space reach of the wavelets, 254 pixels rounded up to whole 92 or 96 pixel tiles outside the inverse footprint, when the complete plan uses the ordinary sensor. It reuses the existing source statistics. Where a lens, different full crop footprint or Dehaze requires the original camera calculation, the complete filtered camera feeds the smaller warp. The unwarped 224-pixel trim would be in the wrong axes here.

Parametric masks read the current linear display RGB guide after global processing, grading and capture sharpening, before any overlay adjustments and grain. Both inputs to make_parametric_mask use that same guide. The four control points feather in channel value, with zero spatial reach. Refinement and local sharpening retain their own support. Range coverage stays guide-dependent. Clarity still builds its global pyramid and can restrict the reconstruction. Overlays still read linear rows back to the host.

## Defringe remains open

All modes in lx-gc-defringe use the mean squared Oklab chroma deviation of the entire current picture. Detection::update_radius computes it after two Gaussian blurs. Detection::correct uses it both for the threshold and in every neighbour weight. The correction reach is options.window() minus one on each side. No fixed halo gives the global mean. The existing FringeInput checks fit, profiles::Chosen, sharpening preview and controller::same_edit on the edit without Defringe. A radius change also invalidates the detection. Exposure changes the input itself. On six D850 CPU steps the full stock input alone took 222.25 to 229.33 ms and occupied 731,996,160 bytes, already beyond the 120 ms target. No stale mean or local estimate is used. The standalone correction can already publish a rectangle. The full analysis and the combinations with Presence and masks remain on their previous routes.

## D850 measurements

Offscreen release lx-app --bench-zoom-drag with 1920×1080, scale 1, LX_ZOOM_DRAG=exposure, LX_ZOOM_STEPS=6, LX_ZOOM_EDITS per row, fresh settings and catalogue, 32 workers. Vulkan used LX_TEST_RENDER_ENGINE=native-vulkan. CPU used LX_GPU=off and LX_PIPELINE=native-cpu. LX_PIPE_MEMORY=1, plus LX_PIPE_STAGE_MS=1 on CPU. Before is the supplied external median. After is a short sandbox sample, in ms at Fit / 1.2× / 2× / 100%. The first measurements preceded the tighter Noise input and CPU transformed Dehaze cache. Peak pool and process working sets in decimal MB. The pool excludes driver-private allocations.

| Edit | Before GPU / CPU at unity | GPU after | CPU after | GPU pool | Working set GPU / CPU |
|---|---:|---:|---:|---:|---:|
| Straight | 5 / 25 | 6.8 / 6.6 / 8.4 / 6.8 | 17.1 / 20.0 / 36.9 / 23.6 | 2932 | 1712 / 2382 |
| Straight + Dehaze | 1226 / 1742 | 6.9 / 7.0 / 7.6 / 7.7 | 52.0 / 66.3 / 149.8 / 42.7 | 3305 | 1947 / 3210 |
| Straight + Noise | 534 / 1387 | 7.2 / 6.7 / 8.4 / 7.3 | 17.4 / 19.3 / 34.3 / 31.4 | 3157 | 1706 / 3732 |
| Straight + radial | 747 / 1081 | 17.8 / 22.3 / 43.7 / 16.1 | 28.2 / 33.9 / 67.9 / 28.2 | 2895 | 1972 / 2546 |
| Range | 683 / 1140 | 17.3 / 22.5 / 48.2 / 27.8 | 23.9 / 28.6 / 62.6 / 46.9 | 2898 | 1939 / 3384 |
| Range + Clarity | 772 / 1571 | 18.1 / 22.0 / 50.7 / 59.2 | 35.9 / 44.4 / 96.4 / 255.3 | 4819 | 2187 / 4883 |
| Defringe | 657 / 640 | 33.0 / 41.0 / 83.8 / 659.2 | 28.6 / 35.4 / 71.3 / 624.2 | 1114 | 4031 / 4020 |
| Defringe + Dehaze | 1298 / 1994 | 30.9 / 40.4 / 79.1 / 1321.4 | 31.6 / 40.6 / 82.9 / 2006.0 | 4699 | 7574 / 6952 |
| Crop + Defringe + Dehaze | 1270 / — | 33.3 / 32.7 / 55.2 / 1281.9 | 34.9 / 35.7 / 60.8 / 1533.6 | 1438 | 6199 / 4336 |

Straight + Dehaze logged Resident Presence CPU fallbacks outside the six timed unity steps. The CPU unity trace showed 1823×1043 through the point stages. These figures cannot establish a single-edit regression or parity against darktable. No seven-pair alternating run.

## Camera checks

Built in luminexis with cargo test --offline --release -p lx-app --features gpu-memory-test --lib --no-run and cargo build --offline --release -p lx-app --features gpu-memory-test --bin lx-app. Camera tests used the release test executable with --ignored --nocapture --test-threads=1, LX_CA_PHOTO, LX_CA_CASE or LX_SPATIAL, LX_ADDITION=sigmoid, LX_TEST_POOL_NAN=1 and fresh data and catalogue folders. The lens rows used the Nikon D3 24–70 mm f/2.8E ED VR RAW LCP via LX_PICK_LENS. All original thresholds remain in place.

| Test and photo | Comparisons | Largest difference |
|---|---:|---:|
| mapped_spatial_detail, EXIF-turned OnePlus One, straight+noise | 90 | 2.444e-6 linear |
| Same, straight+dehaze | 90 | 2.265e-6 linear |
| Same, straight+radial | 90 | 3.040e-6 linear |
| D750 straight+perspective+radial+lens | 90 | 2.862e-6 linear |
| crop_moves_under_every_edit, X100T range changes | 96 | 2.981e-6 linear |
| Same, OnePlus straight radial changes | 96 | 3.517e-6 linear |
| additions_camera_routes, D750 straight noise | 22 | ΔE2000 0.00131 |
| Same, X100T range clarity lens | 22 | ΔE2000 0.00109 |
| repair_moves_under_every_edit, OnePlus range | 52 | 3.517e-6 linear |

The mapped test requires an actual smaller frame, checks the GPU texture where applicable and compares against the CPU whole picture at the four corners and middle. Nine settings cover angles −10°, 2° and 45°, both Keep inside settings, flips, turns and odd crops. The moving cases use freshly opened references, Fit, two detail views and Loupe. The changes token also moves and deletes masks and changes range points. Additions includes original, 50% and 2048-pixel exports against CPU. The OnePlus fringe_input_dependencies test passed, including radius, threshold, purple amount, rendering and profile changes.

An initial Dehaze route rejected the view because global Presence lives in an additional uniform instance. The planner now checks active rows. The new cancellation check initially compared an unpromoted Dehaze camera with a promoted one. The latter had returned the 1,072-byte ambient model (48 + 256 × 4). The test now warms and restores the same promoted state with two consecutive identical requests and compares the exact byte counts. No other cancellation checks changed.

The OnePlus straight Dehaze changes run passed 96 comparisons, including amount changes (peak ΔE2000 0.00144). The cropped, turned Defringe + Texture + radial additions run passed 30 (max 2.368e-6 linear), including the existing full 3618×2402 fallback. The original live Mixer selector produced seven estimated CPU frames in near_mixer_drags with range + Clarity + Mixer. Newly supported range and warped overlays now require exact Mixer input. The final run passed 24 comparisons, 0 estimated frames on either engine, max 5.961e-6 linear. Total camera comparisons in these rows and the table above were 798.

## Suites and integrity

- cargo test --offline --release -p lx-app --lib --features gpu-memory-test -- --test-threads=1 passed 166, failed 0, 50 marked ignored. Passed both before and after restricting the live Mixer selector. Includes original_presence_export_fingerprint and band seams.
- cargo test --offline --release -p lx-pipe --features gpu-memory-test --no-fail-fast -- --test-threads=1 plus the remaining integration binaries passed 243 distinct tests, 31 marked ignored and zero doc tests. The wrapper stopped the combined command at 585 seconds during pre_colour_cache. The suite was progressing. Repeated that binary in full and completed the rest in groups using --test and --doc. Two Presence tests initially lacked P534_ORACLE_DIR. Rerunning presence_twin with the existing shipped OpenCL captures passed 3/3. Their hashes were unchanged. The extended superseded_renders_return_every_plane passed in sequence with the existing checks.
- exposure_windows_match_full_masks, guided_window_and_fixed_cache and mapped_mask_windows_follow_changed_crop passed at LX_THREADS=1 and 8 (6/6). The synthetic range windows had max absolute error 0. No tolerance changes. Test harness serialization leaves the 32 render workers available.
- No new dependency or platform code. No changes to export entry points, the reference algorithm or the shared bridge. No separate old-build export byte sweep, Metal run or full before/after suite at both worker counts.
- All 188 SHA-256 hashes under bench/work/corpus and bench/work/fullcorpus matched at the end. The camera and benchmark driver also hashed its input around every process. cargo clean --offline removed 4.9 GiB from the task build directory. Final target size 0 bytes.

## Final drag checks

Same harness, LX_ZOOM_STEPS=101 for Vulkan and six steps on CPU. CPU Dehaze and Noise rerun after the last camera changes. Other CPU timings are from the first table. All five measured combinations met their unity targets here. The integrator measures outside the sandbox.

| Edit | Vulkan Fit / 1.2× / 2× / 100% ms | GPU goal | CPU 100% ms / goal | Peak pool MB | Vulkan working set MB |
|---|---:|---:|---:|---:|---:|
| Straight + Dehaze | 6.0 / 6.5 / 6.8 / 6.9 | 15 | 33.0 / 90 | 3305 | 1889 |
| Straight + Noise | 6.3 / 6.6 / 6.8 / 5.4 | 20 | 26.4 / 90 | 2909 | 3505 |
| Straight + radial | 17.3 / 21.2 / 44.1 / 16.5 | 30 | 28.2 / 70 | 2895 | 1976 |
| Range | 17.2 / 22.1 / 49.1 / 26.0 | 30 | 46.9 / 80 | 2898 | 1903 |
| Range + Clarity | 17.7 / 21.1 / 44.8 / 62.1 | 70 | 255.3 / 320 | 4825 | 2494 |

CPU straight + Noise measured 16.2 / 19.9 / 33.9 / 26.4 ms, peak working set 3813 MB. Straight + Dehaze measured 54.3 / 65.2 / 156.2 / 33.0 ms, peak 3231 MB. No new pooled buffers appeared in steps 51–100 of any stop (1,000 steps total). The first and final runs differ in length. Old-build peak parity is unverified. The smaller Noise window still needs whole-camera statistics on a cold source, and the Vulkan process working set increased from 1706 to 3505 MB between these runs.

## Performance guide §9

- [ ] Same thresholds throughout. Final suites green. Six mask checks at 1 and 8 workers. No complete pre-change suite or full dual-worker matrix.
- [x] Existing scalar and lx-vmath kernels unchanged. No new vector arithmetic or NaN/signed-zero semantics.
- [x] No new SIMD kernel to disassemble. No intrinsic call sites added.
- [ ] Zero steady pool creations in the measured intervals. No proof of zero host allocations. Range coverage follows each new guide, and a changed projection still rasterizes the original shape. No matching peak baseline from the old executable.
- [ ] No new serial full-picture walk. Speed measured at 32 workers only. One-worker runs checked correctness.
- [x] Neutral edits use the existing paths.
- [x] Existing strip walks, perspective sampling, demosaic grid, wavelet margin and sharpening overlap. Corner and centre checks above.
- [x] Existing history, profile, source and region keys retained. The transformed Dehaze window uses the full Dehaze key. Changed angles, masks, range points, crop, turns and amounts checked against fresh views.
- [ ] Fit, detail, Loupe, original and resized exports, crop, rotation, Bayer and X-Trans sampled. No exhaustive combinations, all export hashes or full Defringe matrix.
- [ ] Both engines use the app routes and existing prewarmed kernels. Mask composition still requires one linear readback. No new shader.
- [ ] No equal-work darktable comparison, external GPU sign-off or seven-pair single-edit regression test. Defringe misses all unity goals and both optional Fit goals. Its whole-image input and detection remain the blocker.

For the performance guide, compare the same cache state in cancellation checks. With Dehaze, alternating two windows left the ambient model live. Two identical requests promoted the filtered camera and reduced the retained count by exactly 1,072 bytes. Check both the selected history instance and the actual view size before crediting a timing.

## Integration checks

The timings above come from a sandbox. The figures in STATUS are medians of three rounds (GPU) or two (CPU) outside it, old and new version in turn, fresh process per edit. Other edits are level with the version before.

- **One fault found and fixed.** On the CPU, a straightened and cropped photo with Noise took its input from a larger demosaic when Fit had left one behind. Its border differs, and Noise carried that up to 254 pixels inwards (OnePlus One, one pixel at ΔE2000 0.53). It now uses the input of the whole render. `turned_noise_corners_match_the_whole_picture` fails without the fix. With it, the corners equal the whole render bit for bit on six cameras.
- Camera runs on six cameras pass: crops, turns, lens profiles, straightening with perspective, amounts, points and masks that change on open views, pairs of edits, repairs, tone mappers, Effects, and NaN in reused buffers. Everything the fix can reach was run again after it, 28 runs, largest difference 1e-5.
- Suites: engine 242, smaller parts 196, app 301 plus the one deliberate crash test, both timing gates. `read_budget_is_kept_and_large_files_still_pass` in the Library failed once in its second run. Its check counted an empty file as a holder when a large file started beside it. The check now skips the empty file's own view, and passed 500 runs in a row. The Library code is unchanged. 24 of 24 exports identical to the version before.
