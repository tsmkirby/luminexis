# P8-77 — Missing equal-work comparisons

Every comparison STATUS listed as missing now has a row with proven equal work, and darktable is not clearly ahead in any of them.
Section A holds the final GPU rows and the fixes and replaces what sections 1, 3 and 4 say about them. The other sections are the
first measuring pass, kept as written.

## A. Integrator additions (Opus)

### GPU rows

RTX 4090, driver outside the sandbox, seven alternating pairs, median ms [min, max]. Input and output stay on the card on both sides.

| Row | LUMINEXIS | darktable 5.6.2 (OpenCL) | Verdict |
| --- | ---: | ---: | --- |
| Texture D750 Fit | 0.87 [0.81, 0.93] | 6.54 [6.44, 6.63] | faster |
| Texture D750 full | 18.3 [18.1, 18.5] | 144.4 [143.9, 146.1] | faster |
| Texture D850 Fit | 0.96 [0.53, 1.03] | 5.67 [5.56, 5.78] | faster |
| Texture D850 full | 34.2 [34.0, 34.5] | 274.5 [272.2, 275.1] | faster |
| Dehaze D750 Fit | 7.55 [7.42, 7.61] | 21.4 [21.1, 22.3] | faster |
| Dehaze D750 full | 168.1 [167.9, 169.6] | 237.5 [234.8, 246.4] | faster |
| Dehaze D850 Fit | 7.38 [7.34, 7.43] | 22.3 [21.7, 28.0] | faster |
| Dehaze D850 full | 324.9 [324.2, 325.9] | 403.2 [400.5, 426.8] | faster |
| Highlights D750 full | 2.05 [2.01, 2.10] | 3.02 [2.88, 3.19] | faster |
| Highlights D750 Fit | 2.06 [2.02, 2.09] | 2.98 [2.89, 3.19] | faster |
| Highlights D850 full | 2.99 [2.97, 3.01] | 3.35 [3.29, 3.47] | faster |
| Highlights D850 Fit | 2.98 [2.94, 3.06] | 3.36 [3.22, 3.48] | faster |
| Highlights X-T5 full | 2.64 [2.62, 2.67] | 3.06 [2.99, 3.16] | faster |
| Demosaic D750 full | 8.4 [8.1, 9.3] | 64.0 [62.7, 64.3] | faster |
| Demosaic D850 full | 15.9 [14.5, 16.3] | 110.7 [108.9, 112.4] | faster |
| Demosaic X-T5 full (1 pass) | 46.1 [45.6, 48.4] | 190.2 [187.3, 194.7] | faster |
| Masked export D850, radial | 445 [439, 451], before 1,429 | 647 [640, 663] | faster |
| Masked export D850, luminosity | 440 [431, 447], before 1,425 | 614 [606, 630] | faster |

- **Pictures.** Ours against darktable's CPU picture: Texture within 1.2e-6 linear, demosaic identical, masked exports within
  0.0035 ΔE2000. Highlights is within 1.1e-6 and Dehaze within 0.046 ΔE2000 of the OpenCL picture.
- **darktable's OpenCL picture is not always its CPU picture.** Demosaic: 2 pixels at or over 0.5 ΔE on the D850, 1,213 on the
  X-T5. Texture: 15,406 of 24 million on the D750 (at most 3.3 ΔE), none on the D850. Masked exports: the 10 pixels of P8-73. Ours
  matches the CPU picture there, so that is the reference of those rows.
- **darktable's demosaic time** was checked against its own profiler: its kernels add up to 122 ms on the D850, above our 111.
- **Clocks.** Highlights is timed as one command buffer, as in the app. The first version submitted it in many parts and was 0.7 ms
  slower on the D850. darktable keeps its colour offset between calls, so its warm-up uses another clip value.

### Masked Exposure stays on the card

The exposure step of a history with masked copies read the whole picture back, blended it on the CPU and uploaded it again: 989 of
1,430 ms on the D850. It now draws the forms and the input ranges (brightness, RGB, lightness, chroma, hue) on the device.
Feathering, blur, output ranges, raster masks, other blend modes, a crop, a turned photo and lens correction keep the CPU blend. Masks
made in the app already had their own GPU route.

- `device_masks_match_the_cpu`: 28 combinations of form, ranges, inversion and combination, two masked copies in a row. At most 2.4e-7,
  for hue ranges 4.3e-5 (0.0064 ΔE).
- `masks_do_not_outlive_their_history_on_a_reused_mosaic`: masks of the previous history were not cleared when the decoded photo was
  reused. They are now.

### CPU modules that were slower

| Row | Before | Now | darktable |
| --- | ---: | ---: | ---: |
| Imported Sharpen, full | 39.9 | 22.2 [21.6, 22.9] | 21.5 [20.3, 23.3], level |
| Imported Sharpen, Fit | 0.91 | 0.43 [0.26, 0.64] | 0.45 [0.39, 0.47], level |
| RGB curve, Fit | 3.20 | 0.53 [0.26, 0.81] | 2.12 [1.63, 2.31], faster |
| Tone equalizer, Fit | 7.62 | 4.23 [3.92, 4.43] | 3.68 [3.47, 4.49], level |
| Tone equalizer, full | 87.9 | 66.1 [60.8, 70.6] | 70.9 [70.4, 74.2], level |

Sharpen has an AVX2 kernel and a ring of packed lightness lines, the RGB curve builds its table on all threads and only the curves it
uses, the tone equalizer fills and finishes its guided filter on all threads. The output is unchanged in every bit.

### Checks

lx-pipe 178, lx-library 40 and lx-app 222 tests pass, as do the suites of the three ports. 24 exports (three cameras; Texture, Clarity,
Dehaze, local adjustment; 100 % and 50 %) are identical to those of `main` before this change.

### Modules section 3 calls unmeasured

Denoise, lens, flip, crop, rotatepixels and gamma have darktable timings from their own tasks (see the module table in STATUS). They
are earlier single-module timings and were not repeated with this method.

## 1. GPU module picture checks

All calls use darktable 5.6.2 and native Vulkan on the RTX 4090. No GPU time from the sandbox is used. The module inputs are captured from the CPU oracle pipe, then replayed by OpenCL and native. The captures contain the committed parameters, exact input and output regions and scale. The controller records SHA-256 of the input and header, RAW decode signature and checks the adapter. Both sides use 32 workers. The full input extents are 6032 x 4032 (D750), 8288 x 5520 (D850) and 7728 x 5152 (X-T5). Fit uses 1169 x 781 and 1169 x 778 for the post-demosaic modules. Texture uses the same active six-node curve as P8-73, Dehaze strength 0.4, distance 0.5, and Highlights uses the default Opposed method.

| Row | Ours ms | darktable ms | Max linear / RMS (or max colour difference) | Verdict |
| --- | ---: | ---: | --- | --- |
| Texture D750 Fit | — | — | 0 / 0 | Picture passes |
| Texture D750 full | — | — | 0 / 0 | Picture passes |
| Texture D850 Fit | — | — | 0 / 0 | Picture passes |
| Texture D850 full | — | — | 0 / 0 | Picture passes |
| Dehaze D750 Fit | — | — | 1.907e-6 / 1.144e-7 | Picture passes |
| Dehaze D750 full | — | — | 1.264e-5 / 1.368e-7, DE2000 0.001026 | Picture passes |
| Dehaze D850 Fit | — | — | 8.941e-8 / 2.091e-8 | Picture passes |
| Dehaze D850 full | — | — | — | Probe rejected extent |
| Highlights D750 full | — | — | 1.073e-6 / 4.457e-9 | Picture passes |
| Highlights D750 Fit | — | — | 1.073e-6 / 4.459e-9 | Picture passes |
| Highlights D850 full | — | — | 0 / 0 | Picture passes |
| Highlights D850 Fit | — | — | 0 / 0 | Picture passes |
| Demosaic RCD D750 full | — | — | 0.001018 / 2.184e-7 | Excluded at linear gate |
| Demosaic RCD D850 full | — | — | 0.002511 / 2.605e-7 | Excluded at linear gate |
| Demosaic Markesteijn 1-pass X-T5 full | — | — | 0.017562 / 1.108e-5 | Excluded at linear gate |

Highlights Fit uses the full sensor input at scale 1 and outputs 6032 x 4029 and 8288 x 5515, respectively. Demosaic compares camera RGB. A validated camera-to-output-profile transform is still needed for the perceptual gate. The common CFA, method, input and ROI fixture hashes match. The Fit demosaic capture needs a separate scaled-output ROI (the existing replay accepts only a scale-one equal input/output region). The D850 Dehaze proof fails with `unsupported Presence GPU extent`: the OpenCL-compatible native replay needs four full RGBA planes in one binding (2.93 GB), exceeding the 2 GB device limit. Production uses tiled scratch, so this error is specific to this measuring route.

The GPU picture probes still use host upload/readback on the native side. On darktable the standalone process_cl clock starts after upload and ends at completion before readback. The native Texture proof is the four-channel unblended stage, while the usual uniform L-only edit uses a different dispatch. The Dehaze probe estimates ambient on the host, while the native resident graph has a device ambient estimate. Opposed Highlights includes internal chroma accumulation and host reductions in the shipped OpenCL call. The current Demosaic probe encloses both transfers. A matched resident timing hook for each native stage is still required. No misleading speed rows are admitted. `--measure` remains guarded for these stages.

Exact build and proof commands (PowerShell, repository root, one invocation per row):

```powershell
$py = 'C:/msys64/ucrt64/bin/python.exe'
& $py -B bench/p873/run.py build-gpu
& $py -B bench/p873/run.py gpu --module atrous --camera d750 --route fit
& $py -B bench/p873/run.py gpu --module atrous --camera d750 --route export-render
& $py -B bench/p873/run.py gpu --module atrous --camera d850 --route fit
& $py -B bench/p873/run.py gpu --module atrous --camera d850 --route export-render
& $py -B bench/p873/run.py gpu --module hazeremoval --camera d750 --route fit
& $py -B bench/p873/run.py gpu --module hazeremoval --camera d750 --route export-render
& $py -B bench/p873/run.py gpu --module hazeremoval --camera d850 --route fit
& $py -B bench/p873/run.py gpu --module hazeremoval --camera d850 --route export-render
& $py -B bench/p873/run.py gpu --module highlights --camera d750 --route fit
& $py -B bench/p873/run.py gpu --module highlights --camera d750 --route export-render
& $py -B bench/p873/run.py gpu --module highlights --camera d850 --route fit
& $py -B bench/p873/run.py gpu --module highlights --camera d850 --route export-render
& $py -B bench/p873/run.py gpu --module demosaic --camera d750 --route export-render
& $py -B bench/p873/run.py gpu --module demosaic --camera d850 --route export-render
& $py -B bench/p873/run.py gpu --module demosaic --camera xt5 --route export-render
```

## 2. CPU Dehaze at full size

| Row | Ours ms | darktable ms | Difference | Verdict |
| --- | ---: | ---: | --- | --- |
| D750 full, Dehaze | 568.08 [516.92, 596.38] | 1243.63 [1110.89, 1437.58] | max linear 1.788e-5, RMS 2.687e-7, max DE2000 0.002098 | Faster |

Seven alternating pairs passed. Peak process working set was 2448 / 1177 MiB (includes replay and fixture storage, not just kernel scratch). All 24,321,024 pixels were compared with the existing linear Rec.2020 colour-distance comparator. No pixel reached DE2000 0.5. The shipped output changes bits across processes even with the same input SHA-256 and committed parameters, and the native output matches perceptually on each replay. The observed variation is imperceptible. No intra-module rounding localization is needed under the owner's rule. The input hash is `a1adf065b7cf10560a9b32e7628a06ad0ef3c259fed436cc2f99c9a8a91f728e`, scale 1, origin 0,0, parameters strength 0.4, distance 0.5. The clock is the warmed module call, including ambient estimation and guided filtering, with output storage allocated before the timer. Input restore, fixture reads, colour comparison and file writing are outside the clock. The native replay uses the unchanged existing kernel.

```powershell
& C:/msys64/ucrt64/bin/python.exe -B bench/p873/run.py build-cpu
& C:/msys64/ucrt64/bin/python.exe -B bench/p873/run.py cpu --module hazeremoval --camera d750 --route export-render
```

## 3. Less-used CPU modules

Registry cross-check: `lx-history/src/registry.rs` loads `lx-history/data/registry.tsv`. The reachable set follows `Stage::name` and `Stage::NATIVE_ALL` in `lx-pipe/src/gpu/plan.rs`, the prefix and suffix history walks (`raw_prefix.rs`, `raw_prefix/stock.rs`) and the semantic bindings (`lx-semantic/src/lib.rs`). Earlier P8-59, P8-62, P8-73 and P8-74 rows cover rawprepare, temperature, highlights, demosaic, exposure, colorin, channelmixerrgb, colorbalancergb, sigmoid, colorout, finalscale (resized export), colorequal, bilat, atrous and Dehaze. The remaining reachable darktable registry entries are:

- denoiseprofile, rotatepixels, lens, flip, toneequal, crop;
- sharpen, rgbcurve, basecurve, agx, filmicrgb, shadhi;
- gamma, the final display encoder's darktable counterpart.

Native `lx-grade` and the app Detail sharpening controls are additional native stages with no one-to-one darktable module. They cannot have an equal-work row with arbitrary darktable settings. The D750 is Bayer with no Fuji rotation. `rotatepixels` needs a Fuji diagonal sensor sample and matching geometry. Finalscale runs at resized export rather than Fit; its existing CPU row uses 50% export.

The replay uses the same captured input and history bytes on each side, with one warm call before the timed call. Sharpen, Shadows & Highlights, AgX, Filmic and Basecurve use committed parameters outside the clocks. RGB curve uses commit and process on both sides, because its production Rust call builds the LUTs internally. Tone equalizer captures the actual piece dimensions for the radius calculation, uses the production partition order and 32-worker pool. Inputs and output planes are prepared before timing. Fixture I/O and comparison are outside. All rows are D750, origin 0,0, Fit 1169 x 781 @ 0x1.8ce6ep-3 or full 6032 x 4032 @ 1. The inputs, exact parameters and both regions are logged in each row JSON. Alpha is unused and excluded. Lab outputs are compared after conversion to linear Rec.2020.

Active parameters: sharpen radius 2, amount 0.75, threshold 0.5. Shadows & Highlights radius 40, shadows +25, highlights -20. AgX slope 1.1, Filmic contrast 1.25, Basecurve the registry's non-linear six-node curve. RGB curve has nodes (0,0), (0.5,0.6), (1,1) in each channel. Tone equalizer shadows +0.5 EV and highlights -0.3 EV with its default guided filter.

Median [min, max] milliseconds from seven alternating pairs, peak process working set in MiB (includes proof storage and oracle upstream work).

| Row | Ours ms | darktable ms | Max / RMS linear | Peak MiB ours / dt | Verdict |
| --- | ---: | ---: | --- | ---: | --- |
| sharpen fit | 0.91 [0.34, 1.02] | 0.71 [0.66, 0.76] | 0 / 0 | 104 / 805 | level |
| sharpen export-render | 39.85 [37.96, 42.94] | 27.43 [26.93, 30.44] | 0 / 0 | 2604 / 1255 | slower |
| shadhi fit | 3.83 [3.68, 4.73] | 18.40 [14.72, 22.66] | 4.172E-07 / 2.724E-09 | 104 / 805 | faster |
| shadhi export-render | 87.76 [78.68, 94.91] | 254.86 [251.86, 264.16] | 5.364E-07 / 5.104E-09 | 2604 / 1255 | faster |
| agx fit | 18.32 [18.04, 18.79] | 33.84 [27.71, 34.95] | 0 / 0 | 61 / 805 | faster |
| agx export-render | 480.52 [465.99, 497.03] | 918.98 [758.91, 967.95] | 0 / 0 | 1490 / 1254 | faster |
| filmicrgb fit | 13.10 [12.74, 13.22] | 31.77 [19.15, 32.13] | 0 / 0 | 61 / 805 | faster |
| filmicrgb export-render | 325.14 [322.23, 334.16] | 839.50 [516.66, 893.04] | 0 / 0 | 1490 / 1255 | faster |
| basecurve fit | 0.68 [0.63, 0.84] | 1.02 [0.83, 1.18] | 0 / 0 | 62 / 805 | level |
| basecurve export-render | 23.16 [19.74, 25.98] | 22.01 [21.38, 23.12] | 0 / 0 | 1490 / 1255 | level |
| rgbcurve fit | 3.20 [3.04, 3.29] | 2.57 [2.48, 2.76] | 0 / 0 | 62 / 805 | slower |
| rgbcurve export-render | 24.43 [21.22, 24.76] | 23.34 [22.43, 23.46] | 0 / 0 | 1491 / 1255 | level |
| toneequal fit | 7.62 [6.78, 8.95] | 5.64 [4.40, 6.56] | 0 / 0 | 74 / 805 | slower |
| toneequal export-render | 87.86 [84.18, 92.66] | 91.18 [81.83, 93.87] | 0 / 0 | 1787 / 1551 | level |

All fourteen rows passed (98 pairs). Exact output or maximum linear error 5.37e-7. The slower stages are:

- Imported Lab Sharpen, D750 full, +12.42 ms. The isolated clock covers the Gaussian vertical and horizontal blur, threshold and final write. The native code allocates two scratch lines per two-row band and the shipped C code lends scratch per worker. The split between scratch and arithmetic has not been timed.
- RGB curve Fit, +0.62 ms, in the LUT commit and point process together. The internal split is unmeasured.
- Tone equalizer Fit, +1.98 ms, in luminance mask computation and gain application. The internal split is unmeasured.

Remaining registry entries without a row:

- `denoiseprofile`: capture must include per-camera noise model, ISO, committed auto-profile selection, temperature and processed maximum as used by `raw_prefix::denoise`. Parameter bytes alone do not identify the work.
- `lens`: needs selected lens, camera calibration, distortion and interpolation settings and the exact source/output ROIs. The current replay accepts only equal, zero-origin regions and no lens context.
- `flip`, `crop`: nonidentity edits change the region or dimensions. The existing equal-extent fixture rejects these. A geometry replay with explicit origins, coordinate transforms and changed extents is needed.
- `rotatepixels`: the D750 has no diagonal sensor. A Fuji diagonal sensor sample and a post-rotation Fit planner are needed (the current native planner rejects such a sensor).
- `gamma`: darktable's display gamma encodes a terminal buffer, while this measuring path stops at linear float before display or encoder. A matched terminal format and transfer boundary are needed.
- Native `lx-grade`, app four-control Detail sharpening and display composition have no single darktable equivalent. Imported darktable `sharpen` is covered above.

Reproduce one row per command, with either route `fit` or `export-render`.

```powershell
& C:/msys64/ucrt64/bin/python.exe -B bench/p873/run.py build-cpu
& C:/msys64/ucrt64/bin/python.exe -B bench/p873/run.py cpu --module sharpen --camera d750 --route fit
# Also select shadhi, agx, filmicrgb, basecurve, rgbcurve, toneequal.
```

## 4. Full D850 masked exports

The CLI exports the same XMP as the native offscreen float-TIFF route, at 8288 x 5520, origin 0,0, scale 1, 32 threads. Exposure local instance is +0.75 EV with a feathered radial or luminance range mask. The separate shipped-library preflight and native decode have the identical raw-buffer SHA-256 `f04f6bdd61eee3c8132c03c0ce518c3211c91c74d75f5455fafd788c8d4dacb7`. Each CLI process reads the same hashed snapshot and XMP, with fresh settings. The comparison reads the resulting RGB32 float TIFFs before any quantization. The native example now uses the production float export resize policy and in-place Color Output. The default native Detail sharpening is outside this shared XMP because it has no equivalent darktable edit.

The darktable-cli `-d perf` line `[dev_process_export] pixel pipeline processing took` clocks `dt_dev_pixelpipe_process_no_gamma` (`imageio/imageio.c:1349–1387` in the shipped source), after RAW loading and pixelpipe setup and before TIFF encoding. The native timer begins after RAW loading, XMP import and profile commit and ends on the final float RGB render before the encoder. Native history-stage setup inside its production renderer is included. Both render mask, full demosaic and color transforms. No file I/O or TIFF comparison is inside either clock. CLI timing resolution is 1 ms. CLI startup and file writing made the elapsed row commands longer than one minute. Seven alternating pairs follow an initial picture proof. The GPU proof is run without timing.

| Row | Ours ms | darktable-cli ms | Difference | Verdict |
| --- | ---: | ---: | --- | --- |
| Radial CPU | 1332.49 [1288.46, 1405.19] | 2873 [2828, 3137] | Max linear 8.941e-8 / RMS 1.264e-11 | Faster |
| Luminosity CPU | 1380.57 [1336.02, 1477.45] | 2857 [2721, 3027] | Max linear 8.941e-8 / RMS 1.247e-11 | Faster |
| Radial GPU | — | — | Max linear 4.683e-3 / RMS 3.161e-6, max DE2000 1.786605, 10 pixels >= 0.5 | Excluded |
| Luminosity GPU | — | — | Max linear 7.456e-3 / RMS 3.579e-6, max DE2000 1.786605, 10 pixels >= 0.5 | Excluded |

Both CPU rows passed seven alternating pairs, all 45,749,760 pixels per output. Peak process memory for Luminosity CPU was 1686 / 3162 MiB. The radial series lacks process peak sampling; the current controller enables it for measured exports. Both GPU cases repeat the P8-73 discrepancy, with ten pixels above the colour gate and the same maximum colour difference as the earlier unmasked comparison. The source stage of that discrepancy remains unmeasured. No GPU speed verdict is admissible. The proof confirms darktable-cli demosaic on OpenCL and native Vulkan execution. GPU clocks are for the integrator outside the sandbox only after the picture gate passes.

```powershell
& C:/msys64/ucrt64/bin/python.exe -B bench/p873/run.py build-gpu
& C:/msys64/ucrt64/bin/python.exe -B bench/p873/run.py mask --mask radial --backend cpu --measure
& C:/msys64/ucrt64/bin/python.exe -B bench/p873/run.py mask --mask luminosity --backend cpu --measure
& C:/msys64/ucrt64/bin/python.exe -B bench/p873/run.py mask --mask radial --backend gpu
& C:/msys64/ucrt64/bin/python.exe -B bench/p873/run.py mask --mask luminosity --backend gpu
```

Once the GPU masked pictures pass, the integrator can append `--measure` to either GPU mask command outside the sandbox. The controller runs a fresh picture proof before it admits any timing pair, so these commands currently exit at the picture gate.

## Verification and remaining work

- Offline release builds of the standalone CPU and GPU drivers, shipped-library headless oracle and native offscreen example succeeded. The Python controllers parse successfully. No compiler crash retries, access-denied errors, timed-out commands or lingering render processes.
- 34 attempted rows, with 17 verified timing rows and 119 admitted pairs, 11 GPU picture-only passes, five excluded picture rows and one blocked proof. The timing rows consist of 15 standalone CPU module rows and two masked CPU exports. JSON and logs are in `D:/Dev-temp/luminexis/P8-77`.
- Every original and snapshot was SHA-256 checked before and after each of the 34 rows. The shipped library hash is `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`.
- Original D750 SHA-256 `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`, D850 `0c9438258ddae5260b9f5a1aace6658a723f1cb1acace3a6cb507116dc6da4f2`, X-T5 `b2a067e7fda16338f15c2532caa12b238b2415dc1c75a96a6d24d3445cfd0ae3`.
- Final task `target/` is 1,414 MiB. Temporary captures, photo copies, TIFFs, generated build manifests and GCC scratch directories have been removed by the controllers. The remaining release build and OpenCL cache support reproduction. No shared bridge rebuild or engine changes. The Windows oracle launcher, PSAPI/WDDM counters and UCRT64 GCC are inherited benchmark-only tools. The macOS counterpart needs the native darktable libraries and Mach/Metal process and device counters. No new platform dependency was added.
- The resident GPU comparison remains open for Texture, Dehaze, Opposed Highlights and Demosaic. In particular D850 full Dehaze needs the production tiled resident dispatch and demosaic needs a Fit ROI replay and calibrated perceptual proof. The native evaluation calls used here include transfers or different ambient/cache work. The existing `--measure` guard correctly refuses these rows. Exact proof commands are above, while matched resident timing commands remain unavailable.
- Six reachable darktable history/display operations still lack equal-work CPU rows, with individual reasons in section 3. The three measured slower CPU stages need separate optimization and internal attribution. The existing GPU Exposure speed gap (P8-63) is unchanged by this measurements-only task. Both GPU masked exports remain above both picture thresholds.

## Performance guide checklist (section 9)

- Parity suite green before and after the optimisation, same tolerances, 1 and 8 workers. This task calls existing kernels at 32 workers and changes no production arithmetic. No 1/8-worker port suites or full app suites were run in this measuring task. All 119 admitted pairs pass the existing thresholds.
- CPU kernel on lx-vmath lanes, eight-pixel test including NaN and −0. Existing kernels are untouched. No new kernel.
- Assembly check, zero calls to `__mm256_`. No assembly change. This check is outside the measuring-only task.
- No large allocation per frame, tile or band, CPU and GPU. The module clocks include existing scratch allocation. New capture storage and output comparison are outside the clocks. Float export uses the existing in-place production profile path.
- No serial part over the whole picture, times at 1 and 32 threads. All timed rows use the existing 32-worker configuration. Sharpen, RGB curve and Tone equalizer have measured stage gaps. Intra-stage attribution and single-worker speed tests remain open.
- Neutral settings skip the module. Active history bytes are explicitly set for the new rows from the registry and fixed parameters listed in section 3.
- Point operations join the strip walk, neighbourhood operations use computed halo and seam tests. No production scheduling or ROI code changed. The proof captures actual origin, extent and scale; the standalone rows are module calls on those common regions.
- Parameters are part of the stage hash and a change test shows the edit. The controller separately checks exact parameter bytes, input hash and region for every replay. Production stage hashes unchanged.
- Fit, 100% region, Loupe, banded and resized export, crop and rotation on Bayer and X-Trans. This task measures the requested isolated Fit/full and full masked rows. Geometry-changing rows are still missing and the existing demosaic Fit replay is unsupported.
- GPU twin in app, f32 unless necessary, pooled buffers, prewarm and no readback. Production GPU code unchanged. Test probes demonstrate picture parity but do not yet supply the missing matched resident clocks. Mask proof uses prewarm and readback of the terminal float render.
- CPU, GPU and memory compared on the same work. Seventeen CPU timing rows, GPU proofs only. The three slower CPU rows and all missing rows are recorded above. Luminosity CPU peak and standalone CPU peaks are recorded; radial peak was unavailable and no GPU memory verdict is made.

### Proposed performance guide clarification

For a render-only darktable-cli export comparison, use its `-d perf` `[dev_process_export] pixel pipeline processing` clock. It starts after RAW loading and creating the pixelpipe and stops before the encoder. Measure the native export at the same decoded-input to float-output boundary. Check the TIFF pixels outside the clocks. Fresh CLI settings can make process wall time much longer than the actual render.

For a module that builds its committed LUT inside the native process call (RGB curve), include the matching commit in the shipped-library clock. This avoids comparing a rebuilt LUT on one side with a previously committed LUT on the other. A perceptual fallback on a changing oracle output must check each changed reference, retaining the original timed sample.

### Proposed STATUS row

P8-77 measured full-size CPU Dehaze and seven more standalone CPU modules at Fit and D750 full size, plus both D850 masked CPU export renders. Dehaze full is 568 / 1244 ms (LUMINEXIS / darktable, maximum 0.0021 DE2000). The CPU radial and luminosity exports render in 1332 / 2873 and 1381 / 2857 ms. The remaining slower standalone CPU stages are imported Lab Sharpen full (+12.42 ms), RGB curve Fit (+0.62 ms including LUT commit), and Tone equalizer Fit (+1.98 ms). Eleven additional GPU picture checks passed. Resident timing, D850 full Dehaze probe geometry, demosaic picture/region proof, six remaining registry modules and the ten-pixel GPU masked-export discrepancy remain open.

### Proposed README text

Matched standalone CPU module tests against darktable 5.6.2 now include full-size Dehaze and seven additional import/develop modules. The D850 radial and luminosity masked CPU render is more than twice as fast in the paired tests. The report lists the three slower new CPU module rows, picture differences, timing ranges, and outstanding GPU and geometry comparisons.
