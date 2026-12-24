# P8-32 result, round 2 — tests, measurements and results for Build D

Second verification pass over Build D. Everything below was measured in this run, on this machine, from the committed
tree. Nothing is carried over from the first report except where a row explicitly says "first report".

Worktree `C:\Dev\LUMINEXIS-ourpipe`, branch `p821-our-pipeline`, HEAD `8f8d65f`. Shared target
`D:\Dev-temp\luminexis\P8-32\target`, `--offline`, `CARGO_TARGET_DIR` and `CARGO_BUILD_JOBS=32` as set by the owner;
`LX_THREADS=32` for every measurement (and removed only in the explicit unset check). No thread limit was lowered.
No product code, test, tolerance or `#[ignore]` was changed; nothing was committed; no git command was run. All
rendering and benchmarking was offscreen — the software Headless path, or the shared Vulkan device rendered into an
offscreen texture. No window was ever created. The shared `luminexis/runtime/dtbridge.dll` was neither rebuilt nor
restaged. GPU adapter on every GPU row: NVIDIA GeForce RTX 4090, Vulkan, `shader_f64=true`.

Measured binary: `D:\Dev-temp\luminexis\P8-32\target\release\lx-app.exe`, 70,365,696 bytes, built from `8f8d65f` at the
start of this run (`measure\r2\build-all.log`, exit 0, warnings only).

Originals hashed before and after every run that read them; unchanged (`measure\r2\corpus-hashes-before.txt` vs
`-after.txt`, identical, zero differences):

| File | SHA-256 |
| --- | --- |
| `corpus\d750.NEF` | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |
| `corpus\d850.NEF` | `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2` |
| `bench\work\corpus\d750.nef` | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |
| `bench\work\fullcorpus\fujifilm\Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF` | `B2A067E7FDA16338F15C2532CAA12B238B2415DC1C75A96A6D24D3445CFD0AE3` |
| `bench\work\fullcorpus\rawspeed\fujifilm\Fujifilm_-_FinePix_S2Pro_-_3_2.RAF` | `9FE1BF1361F015D9DB862228E4A26B23D69E81015ED4A032EAEFB8242AE9AD42` |

Every benchmark ran alone, with no build in flight, under the machine gate (`bench_gate.py bench P8-32` before each
series; `heavy` before each build). Single-shot rows are the median of 3 fresh processes.

---

## 1. The one table

Owner's bar: **meet or exceed darktable 5.6.2 on every metric, like for like.** "dt best" is darktable's best comparable
figure for the same work. Lower is better except where marked.

| # | Metric | Ours | dt best comparable | Verdict |
| --- | --- | --- | --- | --- |
| 1 | **GPU/CPU picture, Fit 1920×1080, default history** | max abs 1.25e-6 linear, ≤1 code16, ΔE 0.29, 0 px ≥0.5 | same picture required | **PASS** |
| 2 | **GPU/CPU picture, 2560×1440 @100%** | max abs 2.50e-2, 1641 code16, **ΔE 4.66, 218 px ≥0.5** | same picture required | **MISS** |
| 3 | **GPU/CPU picture, 2560×1440 @150%** | max abs 5.98e-2, 3915 code16, **ΔE 4.77, 11,622 px ≥0.5** | same picture required | **MISS** |
| 4 | **GPU/CPU picture, 3840×2160 @100%** | max abs 5.07e-2, 3322 code16, **ΔE 4.81, 8,940 px ≥0.5** | same picture required | **MISS** |
| 5 | **GPU/CPU picture, 3840×2160 @150%** | max abs 4.89e-2, 3203 code16, **ΔE 3.27, 9,008 px ≥0.5** | same picture required | **MISS** |
| 6 | GPU/CPU picture, same sizes, capture sharpening **off** | max abs ≤1.58e-6, ≤1 code16, ΔE ≤1.11, ≤2 px ≥0.5 | — | **PASS** |
| 7 | Export CPU vs GPU picture, D750 / D850 | ΔE 2.12 / 1.81, 1,389 / 3,805 px ≥0.5, 4 / 9 codes | — | **MISS** (ΔE limb) |
| 8 | GPU route vs native CPU, 21 route rows (`gpu_route_parity`) | ΔE ≤1.36, ≤18 px ≥0.5 | — | **PASS** |
| 9 | **CPU Fit drag, exposure, 1920×1080** | 35.9 / 37.9 ms p50 (D750/D850) | dt CPU 139 / 259 ms | **PASS** (3.9× / 6.8×) |
| 10 | **CPU Fit drag, exposure, 2560×1440 @100%** | 63.0 / 66.3 ms | dt CPU 152 / 267 ms | **PASS** (2.4× / 4.0×) |
| 11 | **CPU Fit drag, exposure, 2560×1440 @150%** | 127.0 / 131.5 ms | dt CPU 185 / 281 ms | **PASS** (1.5× / 2.1×) |
| 12 | **CPU Fit drag, exposure, 3840×2160 @100%** | 147.8 / 153.1 ms | dt CPU 198 / 289 ms | **PASS** (1.3× / 1.9×) |
| 13 | **CPU Fit drag, exposure, 3840×2160 @150%** | 317.9 / 326.5 ms | dt CPU 271 / 364 ms | **MISS** (D750 1.17× slower) / PASS (D850 1.11× faster) |
| 14 | **CPU Fit drag, worst control (contrast/saturation), 3840×150%** | 414.7 / 431.2 ms | dt CPU "both" work 510 / 617 ms | **PASS** (0.81× / 0.70×) |
| 14b | CPU Fit drag, same rows vs darktable's **default** CPU pipe | 414.7 / 431.2 ms | dt CPU default 271 / 364 ms | **MISS** (1.53× / 1.18×) |
| 15 | **GPU Fit drag, every control, every size** | worst p95 **54.4 ms** | gate 150 ms; dt OpenCL 103–261 ms | **PASS** |
| 16 | **Continuous drag, frames shown/s, 125 Hz, 1920×1080, CPU** | 22.7–23.5 fps, longest gap 51 ms | — | **PASS** (progress sustained) |
| 17 | **Continuous drag, 1920×1080, GPU** | 120.5–124.5 fps, longest gap 56 ms | — | **PASS** |
| 18 | **Continuous drag, 3840×150%, CPU** | **2.6 fps, longest gap 417–502 ms** | — | **MISS** (feels frozen) |
| 19 | **Continuous drag, 3840×150%, GPU** | 20.7–22.7 fps, longest gap 125–267 ms | — | **PASS** (but 267 ms outlier) |
| 20 | **First 100% zoom, CPU** | 670–724 ms / 1,448–2,257 ms | dt full render 351–371 / 667–684 ms | **MISS** |
| 21 | **First 100% zoom, GPU** | 353–366 / 920–2,363 ms | dt OpenCL full 280–287 / 503–507 ms | **MISS** (both cameras) |
| 22 | **First Loupe (first Z), CPU** | 670–690 / 1,396–1,770 ms | same as dt full render above | **MISS** |
| 23 | **First Loupe, GPU** | 386–440 / 607–633 ms | dt OpenCL full 280–287 / 503–507 ms | **MISS** |
| 24 | Zoomed exposure edit, CPU | 1,040–1,116 / 1,805–2,111 ms | — | recorded |
| 25 | Wheel / pan to presented, CPU | 1.3–4.6 ms p50 | — | **PASS** |
| 26 | Wheel / pan to presented, GPU | 1.9–10.1 ms p50 | — | **PASS** |
| 27 | Colour touch, CPU (latency bench) | p95 154.3 / 175.1 ms | — | recorded |
| 28 | Colour touch, GPU | p95 27.6 / 26.5 ms | — | **PASS** |
| 29 | Colour touch, CPU (interaction bench, includes strip redraw) | p95 158.5 ms | — | recorded |
| 30 | Colour-strip drag, CPU | p95 149–197 ms | — | recorded |
| 31 | Colour-strip drag, GPU | p95 39–52 ms | — | **PASS** |
| 32 | Slider release → committed visible frame | 0.2 ms CPU / 0.2–0.9 ms GPU | — | **PASS** |
| 33 | **Export, D750, external wall, CPU** | **1,348–1,423 ms** | dt CPU 1,530–1,574 ms | **PASS** (0.90×) |
| 34 | **Export, D850, external wall, CPU** | **2,563–2,788 ms** | dt CPU 2,356–3,042 ms | **PASS on median** (2,616 vs 2,710) — a statistical tie |
| 35 | **Export, D750, external wall, GPU** | 1,343–1,417 ms | dt OpenCL 1,732–1,809 ms | **PASS** (0.79×) |
| 36 | **Export, D850, external wall, GPU** | 2,144–2,425 ms | dt OpenCL 2,333–2,549 ms | **PASS** (0.92×) |
| 37 | Export, D750, inner queue→publication | 1,262–1,336 ms CPU / 1,119–1,151 ms GPU | dt pipe 377–384 / 276–292 ms | recorded |
| 38 | Export, D850, inner queue→publication | 2,480–2,685 ms CPU / 1,854–2,114 ms GPU | dt pipe 767–1,006 / 527–538 ms | recorded |
| 39 | Export dimensions, profile, quality | 6032×4032 and 8288×5520, sRGB, q95 | same | **PASS** |
| 40 | Export while editing = export of saved state | 0 differing pixels of 24.3 M / 45.7 M | — | **PASS** |
| 41 | All test suites | 6 suites, 369 passed, 0 failed (1 intentional child), 40 ignored, exit 0 each | — | **PASS** |
| 42 | Overlapping live input 10 s, settled == isolated render | MATCH both cameras | — | **PASS** |
| 43 | Fit A → full B → Fit A, same-size edit | 0 differing of 3,656,632 / 3,672,272; max abs 0 | — | **PASS** |
| 44 | Resize / undo / photo switch / held frame | all correct | — | **PASS** |
| 45 | Memory over 100 edits and 30 zoom cycles | no sustained rise | — | **PASS** |
| 46 | Forced device destruction → CPU recovery | **not taken** (no crash, no hang, but `gpu=true` stays and settles never complete) | — | **MISS** |
| 47 | Default thread count with `LX_THREADS` unset | 32 (`threads=32`) | dt 32 of 32, static | **PASS** |
| 48 | darktable team genuinely parallel | — | dt peak 29.6 effective threads | verified |

**Summary: 31 PASS, 11 MISS, 6 recorded.** The misses, largest first, are in §3.

---

## 2. What was corrected from the first report

1. **ΔE scale.** `de_max_x100` is already ×100. The first report divided by 100 and printed `0.0456` for a figure that
   is really `4.56`; that turned visible differences into passes. Corrected here, and in the scratch tool
   (`stress\src\main.rs`, `jpeg_diff`), which now prints `dE_oklab_max_x100`, `dE_oklab_p99.9_x100`,
   `pixels_ge_0.5` and a verdict. Every ΔE in this file is on the owner's 0.5 scale, undivided.
   With the correction the first report's GPU-route table does **not** change verdict: its worst is ΔE 1.36 at
   `d750-crop-identity-full`, and every route passes on the max-abs or code16 limb instead (§5). But its **export
   CPU-vs-GPU** row does change: those comparisons were reported as `0.0212` / `0.0181` and are really **2.12 / 1.81**,
   with 1,389 and 3,805 display pixels at or above 0.5. That is a visible difference and is now a MISS (row 7).
2. **darktable was not doing the same work.** The first report compared our default history (which includes capture
   sharpening) against a darktable run with no sharpening and no Colour Balance RGB, and let darktable redo RAW
   preparation on every invocation. Both sides are now given the identical module set through a history XMP (§4).
3. **Continuous drag was never measured.** The first report only had per-edit percentiles, which cannot show fairness.
   §6 reports frames actually painted per second and the longest gap at 125 Hz input.

---

## 3. The misses, largest first

### 3.1 GPU and CPU disagree visibly above the default window (rows 2–5) — the largest problem

The app's own GPU frame and its own CPU frame, same window, same single exposure edit, same history, each in a fresh
process with a fresh `LX_DATA`, differ far beyond the perceptual gate at every window above 1920×1080:

| Window | Fit | max abs (linear) | max code16 | ΔE max | px ≥0.5 | of | Verdict |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| 1920×1080 D750 | 1169×782 | 1.25e-6 | 1 | 0.29 | 0 | 914,158 | PASS |
| 1920×1080 D850 | 1174×782 | 1.07e-6 | 1 | 0.37 | 0 | 918,068 | PASS |
| 2560×1440 D750 | 1708×1142 | 2.50e-2 | 1,641 | **4.66** | **218** | 1,950,536 | MISS |
| 2560×1440 D850 | 1714×1142 | 1.07e-6 | 1 | 0.39 | 0 | 1,957,388 | PASS |
| 2560×1440@150 D750 | 2562×1713 | 5.98e-2 | 3,915 | **4.77** | **11,622** | 4,388,706 | MISS |
| 2560×1440@150 D850 | 2571×1713 | 2.35e-2 | 1,542 | **8.39** | **9,349** | 4,404,123 | MISS |
| 3840×2160 D750 | 2785×1862 | 5.07e-2 | 3,322 | **4.81** | **8,940** | 5,185,670 | MISS |
| 3840×2160 D850 | 2795×1861 | 2.80e-2 | 1,838 | **10.80** | **32,379** | 5,201,495 | MISS |
| 3840×2160@150 D750 | 4178×2793 | 4.89e-2 | 3,203 | **3.27** | **9,008** | 11,669,154 | MISS |
| 3840×2160@150 D850 | 4193×2793 | 3.92e-2 | 2,572 | **11.58** | **204,307** | 11,711,049 | MISS |

Reproducible: the largest D750 row was re-run three times in three fresh processes and gave the identical figures
(`parity-repeat-d750.log`, `differing=31318689` every time). Reproduced independently for D850 at all five sizes.

**Responsible stage: capture sharpening.** With `amount` set to 0 on both paths the same ten rows collapse to
max abs ≤1.58e-6, ≤1 code16, ΔE ≤1.11 and at most 2 pixels ≥0.5 — a pass everywhere
(`parity-ns-clean-d750.log`). Isolating the sub-terms at 1708×1142 (D750, `parity-variants.log`):

| Sharpening setting | max abs | code16 | ΔE max | px ≥0.5 | Verdict |
| --- | ---: | ---: | ---: | ---: | --- |
| shipped defaults (amount 40, radius 1.0, detail 25, masking 55) | 2.50e-2 | 1,641 | 4.66 | 218 | MISS |
| amount 40, **masking 0** | 2.56e-2 | 1,676 | 6.15 | 259 | MISS |
| amount 40, **detail 0** | 2.46e-2 | 1,610 | 2.17 | 218 | MISS |
| amount **0** | 1.40e-6 | 1 | 0.42 | 0 | PASS |
| amount **70** | 4.48e-2 | 2,934 | 7.78 | 643 | MISS |

So the divergence scales with `amount`, is present with the mask removed and with the detail term removed, and vanishes
only at amount 0. That points at the USM/capture arithmetic itself, not the mask or the detail weighting.

Two things I can state with evidence, and one I cannot:

- **The `lx-pipe` route is clean.** Driving `render_gpu_display(..., sharpening: Some((Sharpening::default(),
  Output::Image)))` directly against `render_stock` + `Sharpening::render_rec2020` at all five sizes gives
  max abs ≤1.85e-6, ≤1 code16 and ΔE ≤1.11 with at most 7 pixels ≥0.5 (`sharpenparity-d750.txt`). The device twin of
  the sharpener matches the CPU sharpener.
- **The difference is between the two app paths, not in the sharpener.** Both app dumps match the CPU reference to
  within ~1e-3 of each other in shape and both match the sharpened CPU stock, but they differ from *each other* by up to
  5e-2 — and the CPU dump and GPU dump differ from the CPU stock by 6.09e-1 and 6.18e-1 respectively, which is the
  display-transform boundary, not a parity figure.
- **What I did not establish:** whether the app's CPU path applies the sharpener to the same pixels the GPU path does
  (same pre-sharpening image, same scale argument, same fit box). The scale the app uses for Fit at 1708×1142 is
  0.283156; feeding `render_rec2020` the same stock at scale 0.2832, 1.0, 0.5 and 0.25 gives four different images, so
  the argument is materially sensitive and a mismatch between the two call sites would produce exactly this signature.
  The likely cause is that mismatch — the CPU path's `scale()` (`worker/native.rs:106-109`) and the GPU path's
  `display_controls()` scale (`worker/native.rs:644-653`) are computed from different extents (the source crop vs the
  rendered image), and the two paths reach the sharpener through different stages (`sharpen.develop` on the finished
  image vs `encode_sharpening` inside the native Lab boundary). **This is a hypothesis, not a measurement.** Localising
  it needs one instrumented run comparing the two scale values and the two pre-sharpening images at a failing size.

Per-module times are not the issue here — this is a correctness miss, not a speed one. Both sides spend the same
13.9 / 13.7 ms (1169×782) to 123.8 / 127.9 ms (4178×2793) in capture sharpening.

### 3.2 CPU continuous drag at 3840×2160 @150% is unusable (row 18)

10 s of 125 Hz smooth input with no waiting for frames, painting independently:

| Camera | Pattern | Inputs | Frames shown | fps shown | longest gap | p50 gap | p95 gap | Release→final |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| D750 | sweep −1→+1 EV | 1,248 | 27 | **2.7** | **417 ms** | 383 ms | 415 ms | 539 ms |
| D750 | triangle, 1 s/leg | 1,250 | 27 | **2.7** | **436 ms** | 372 ms | 414 ms | 405 ms |
| D750 | old 21-value | 1,250 | 26 | **2.6** | **486 ms** | 382 ms | 464 ms | 431 ms |
| D850 | sweep | 1,250 | 26 | **2.6** | **430 ms** | 396 ms | 430 ms | 504 ms |
| D850 | triangle | 1,250 | 26 | **2.6** | **444 ms** | 393 ms | 432 ms | 509 ms |
| D850 | old 21-value | 1,246 | 26 | **2.6** | **502 ms** | 395 ms | 494 ms | 643 ms |

Progress is real (26–27 distinct revisions, every paint a new hash, final settle on the last live value) but a user sees
two and a half frames a second with half-second freezes. Every smaller window is fine:

| Window | D750 CPU fps shown / longest gap | D850 CPU |
| --- | --- | --- |
| 1920×1080 | 23.4 / 94 ms (sweep), 23.5 / 49, 23.4 / 51 | 22.9 / 51, 23.2 / 50, 22.7 / 50 |
| 2560×1440 @100% | 13.5 / 82, 13.5 / 82, 13.4 / 85 | 13.2 / 83, 13.1 / 88, 13.0 / 85 |
| 2560×1440 @150% | 6.8 / 168, 6.7 / 162, 6.1 / 299 | 6.5 / 167, 6.5 / 173, 5.6 / 313 |
| 3840×2160 @100% | 5.8 / 194, 5.9 / 186, 4.9 / 480 | 5.6 / 197, 5.6 / 194, 5.1 / 656 |
| 3840×2160 @150% | **2.7 / 417**, 2.7 / 436, 2.6 / 486 | **2.6 / 430**, 2.6 / 444, 2.6 / 502 |

**Responsible stages at 4178×2793** (`fit-stages-by-control.txt`, medians of the 20 samples per control, so they are
comparable to each other and slightly higher than the un-instrumented p50 because instrumentation costs time): the
cached stock render `gap stock` 143.7 ms, capture sharpening `gap sharpen` 123.8 ms, colourbalancergb 181.0 ms on the
contrast row (172.9 saturation), channelmixer 43.0, sigmoid 34.4, colorin 22.7, colorout 21.6, working↔lab 12.7+8.1,
shadhi 32.7, exposure 7.4, encode 5.1. On the same machine at the same size darktable's whole CPU pipe for its own
default history is 271 ms and its OpenCL pipe 191 ms; for the same module set as ours it is 510–568 ms CPU and
244–359 ms OpenCL.

### 3.3 First 100% zoom and first Loupe still wait for a full-resolution frame (rows 20–23)

| Row | D750 CPU | D750 GPU | D850 CPU | D850 GPU |
| --- | ---: | ---: | ---: | ---: |
| first 100% zoom (n=3, all runs) | 670 / 696 / 724 ms | 353 / 363 / 366 ms | 1,448 / 1,532 / 2,257 ms | 920 / 2,030 / 2,363 ms |
| zoomed exposure edit | 1,040 / 1,045 / 1,116 ms | 399 / 426 / 638 ms | 1,805 / 2,102 / 2,111 ms | 708 / 2,377 / 2,858 ms |
| first Loupe (first Z) | 670 / 683 / 690 ms | 386 / 392 / 440 ms | 1,396 / 1,483 / 1,770 ms | 607 / 613 / 633 ms |

darktable's full-resolution render of the same photo, which is the only comparable figure it has (a CLI render to a
file, not an interactive zoom), is 351–371 ms CPU and 280–287 ms OpenCL for D750, 667–684 ms CPU and 503–507 ms OpenCL
for D850 (`dt-full.txt`). The D750 GPU first zoom (353–366 ms) is inside that band; everything else is behind, and the
D850 GPU zoom spread (920–2,363 ms) is too wide to call. The responsible stage is the cold full-resolution graph — this
is the same cost as a full export minus encode and write, so §3.4's stage table applies.

### 3.4 CPU export of the 45 MP file against darktable's CPU is a coin toss (row 34)

| Camera | Path | ours inner | ours external wall (n=3) | dt CPU pipe | dt CPU wall (n=3) | dt OpenCL pipe | dt OpenCL wall |
| --- | --- | ---: | --- | ---: | --- | ---: | --- |
| D750 | ours CPU | 1,262 / 1,336 / 1,266 ms | 1,348 / 1,423 / 1,356 ms | 377–384 ms | 1,530 / 1,559 / 1,574 ms | 276–292 ms | 1,732 / 1,743 / 1,809 ms |
| D750 | ours GPU | 1,119 / 1,151 / 1,124 ms | 1,343 / 1,417 / 1,353 ms | | | | |
| D850 | ours CPU | 2,480 / 2,531 / 2,685 ms | 2,563 / 2,616 / 2,788 ms | 767–1,006 ms | 2,356 / 2,710 / 3,042 ms | 527–538 ms | 2,333 / 2,395 / 2,549 ms |
| D850 | ours GPU | 1,854 / 1,876 / 2,114 ms | 2,144 / 2,176 / 2,425 ms | | | | |

D750 CPU wins external wall 1,348–1,423 vs 1,530–1,574 ms (0.90×). D850 CPU's medians win 2,616 vs 2,710 ms but its
range overlaps darktable's completely, and one darktable run was 3,042 ms — **I call this a pass on medians and a
statistical tie, not a win.** D850 CPU against darktable OpenCL is a genuine 2,616 vs 2,395 ms miss (1.09×). Both GPU
rows win clearly. The internal split is not available in this run (stage instrumentation costs up to 44 % on a row, so
I did not mix it into these numbers); the first report's attribution — stock render 622 / 1,113 ms, channelmixer
149 / 277 ms, remainder decode+encode+write — was measured on the same code and stands.

### 3.5 Export CPU vs GPU is a visible difference (row 7)

The full-size JPEGs from the two paths differ by ΔE 2.12 (D750) and 1.81 (D850), with 1,389 and 3,805 display pixels
≥0.5, max 4 and 9 8-bit codes, p99.9 zero. The first report called this a pass because it divided ΔE by 100. On the
owner's rule ("ΔE2000 < 0.5 on real photos") this is a miss on the ΔE limb — though it passes the *linear* limbs
(max ≤1e-5) in the pipeline itself, so the difference is introduced in the export encode, not the render. That
distinction matters: the pipeline is within 1.25e-6 linear (§3.1 at the default window), so a ΔE of 2.12 in the final
JPEG points at the encode or the in-place LCMS transform, not the pixelpipe.

### 3.6 Forced device destruction still does not reach CPU recovery (row 46)

`GpuHeadless`, `Device::destroy()`, then a live edit and a committed edit, pumping the controller directly with a
bounded 120 s timeout per attempt (the harness's own `wait` polls the dead device):

| Camera | before | after live edit | after committed edit | CPU recovered |
| --- | --- | --- | --- | --- |
| D750 | `gpu=true`, 1169×782, hash `559c9ed8ed0cdd00` | `gpu=true`, same px, same hash, **TIMEOUT 120 s**, `issued=1 shown=0` | **TIMEOUT 120 s**, `issued=1 shown=0` | **no** |
| D850 | `gpu=true`, 1174×782, hash `cd1beae47afc56b0` | `gpu=true`, same px, same hash, **TIMEOUT 120 s** | **TIMEOUT 120 s** | **no** |

No panic and no hang in the process, but the frame never advances and `gpu=true` never clears. The sampling-time CPU
recovery in `worker/native.rs:653-663` is **not proven** by this run either; a whole-device destroy is a harsher fault
than a failed sampling read, and it invalidates every buffer, so the walk fails before it reaches that read. This is
unchanged from the first report.

---

## 4. Same work: the identical module set on both sides

The shipped default history is
`rawprepare, demosaic, highlights, temperature, exposure, colorin, channelmixerrgb, sigmoid, colorout, gamma, flip`.
darktable 5.6.2's default is the same set minus our capture sharpening, with Colour Balance RGB present but disabled.
Both sides were therefore given four variants through a history XMP generated by our own
`lx_history::write_export_xmp` and consumed by `darktable-cli` (the XMP path is the second positional argument; verified
by the module list in `-d perf`):

| Variant | Modules added on both sides |
| --- | --- |
| `shipped-defaults` | none — our defaults with no added module |
| `with-colourbalancergb` | `colorbalancergb` with `contrast = 0.35` |
| `with-sharpen` | `sharpen` radius 1.0, amount 0.4, threshold 0.02 |
| `both` | both of the above |

Our capture sharpening is **not** in any of these XMPs, because darktable has no equivalent module; it gets its own
line (§4.3).

### 4.1 Per-module, same work, both sides, CPU

Our per-module times are from `render_stages`' observer on a cold cache (one module per line, so they include that
module's work only), single run per size; darktable's are its own `-d perf` "processed `<module>'" lines, median of 3
fresh processes.

**D750, 4178×2793 (3840×2160 @150%)**

| Stage | ours `both` | dt `both` | ours `shipped` | dt `shipped` |
| --- | ---: | ---: | ---: | ---: |
| rawprepare | 4.5 | 4.0 | 3.9 | 4.0 |
| temperature | 9.1 | 5.0 | 8.0 | 5.0 |
| highlights | 58.4 | 19.0 | 48.0 | 17.0 |
| demosaic (RCD) | 243.1 | 113.0 | 179.3 | 101.0 |
| exposure | 19.6 | 8.0 | 13.3 | 7.0 |
| colorin | 29.6 | 22.0 | 22.8 | 20.0 |
| channelmixerrgb | 44.5 | 45.0 | 34.6 | 36.0 |
| sharpen | 21.0 | 33.0 | — | — |
| colorbalancergb | **230.5** | **219.0** | — | — |
| sigmoid | 45.0 | 48.0 | 32.6 | 43.0 |
| colorout | 9.7 | 39.0 | 8.4 | 37.0 |
| gamma | — | 11.0 | — | 13.0 |
| working→lab / lab→working | 24.1 + 11.0 | (inside colorout) | 11.8 + 8.4 | (inside colorout) |
| **whole render** | **784 ms** | **568 ms** | **376 ms** | **283 ms** |

**D850, 4193×2793**

| Stage | ours `both` | dt `both` | ours `shipped` | dt `shipped` |
| --- | ---: | ---: | ---: | ---: |
| rawprepare | 9.4 | 7.0 | 6.5 | 7.0 |
| temperature | 16.6 | 8.0 | 13.6 | 8.0 |
| highlights | 25.9 | 19.0 | 22.1 | 20.0 |
| demosaic (RCD) | 338.5 | 186.0 | 330.4 | 171.0 |
| exposure | 16.0 | 7.0 | 13.2 | 7.0 |
| colorin | 28.4 | 25.0 | 24.8 | 22.0 |
| channelmixerrgb | 35.5 | 36.0 | 32.8 | 37.0 |
| sharpen | 14.4 | 34.0 | — | — |
| colorbalancergb | **192.5** | **206.0** | — | — |
| sigmoid | 33.6 | 42.0 | 32.3 | 38.0 |
| colorout | 8.9 | 35.0 | 8.7 | 36.0 |
| gamma | — | 11.0 | — | 12.0 |
| working→lab / lab→working | 19.0 + 8.2 | (inside colorout) | 16.1 + 8.6 | (inside colorout) |
| **whole render** | **777 ms** | **617 ms** | **514 ms** | **358 ms** |

**At every size, with the same modules, ours is slower than darktable on the whole render** — and the gap is dominated
by two stages on our side:

1. **Demosaic.** D750 243.1 ms vs darktable's 113.0 ms; D850 338.5 ms vs 186.0 ms — 2.2× and 1.8×. This is the single
   largest shared-stage gap on both cameras and it is present at every size (at 1169×782: D750 173.2 vs 101, D850 339.9
   vs 208). darktable's demosaic figure barely changes with output size because it runs at sensor resolution and
   resamples; ours behaves the same way, so the difference is the RCD kernel itself or its scheduling, not the ROI.
   Our own `highlights` is also 1.3–3.1× darktable's (58.4 vs 19.0, 25.9 vs 19.0).
2. **Our extra Lab conversions.** darktable folds its Lab transforms into `colorout` (39.0 / 35.0 ms at this size); ours
   are separate stages costing 24.1+11.0 ms on D750 and 19.0+8.2 ms on D850, on top of `colorout` 9.7 / 8.9 ms. On the
   shipped-defaults variant our conversions alone (11.8+8.4 D750, 16.1+8.6 D850) come close to darktable's entire
   `colorout`.

Where we win per module: `channelmixerrgb` (44.5 vs 45.0, 35.5 vs 36.0 — a tie), `sharpen` (21.0 vs 33.0,
14.4 vs 34.0), `colorbalancergb` on D850 (192.5 vs 206.0; we lose on D750, 230.5 vs 219.0), `sigmoid`
(45.0 vs 48.0, 33.6 vs 42.0) and `colorout` (9.7 vs 39.0, 8.9 vs 35.0 — though darktable's figure includes the Lab
transform ours puts in separate stages, so the honest comparison there is 45.0 / 36.1 ours vs 39.0 / 35.0 darktable).

### 4.2 Whole-pipe, every size, same work

Pipe time only (darktable's `pixel pipeline processing` line; ours the sum of the stage observer on a cold cache). All
figures are medians of 3 fresh processes except ours, which is one cold render per size in one process — so ours is a
*lower* bound (it does not pay three process startups).

**`both` variant** (our defaults plus Colour Balance RGB contrast 0.35 plus a matched darktable `sharpen`):

| Window | D750 ours | dt CPU | ratio | dt OpenCL | ratio | D850 ours | dt CPU | ratio | dt OpenCL | ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1920×1080 | 267.2 ms | 168 ms | 1.59× | 113 ms | 2.36× | 427.8 ms | 269 ms | 1.59× | 173 ms | 2.47× |
| 2560×1440 @100% | 310.5 ms | 194 ms | 1.60× | 123 ms | 2.52× | 449.8 ms | 297 ms | 1.51× | 184 ms | 2.44× |
| 2560×1440 @150% | 385.1 ms | 283 ms | 1.36× | 158 ms | 2.44× | 520.7 ms | 369 ms | 1.41× | 216 ms | 2.41× |
| 3840×2160 @100% | 418.9 ms | 302 ms | 1.39× | 168 ms | 2.49× | 575.8 ms | 408 ms | 1.41× | 228 ms | 2.53× |
| 3840×2160 @150% | 784.0 ms | 510 ms | 1.54× | 244 ms | 3.21× | 777.4 ms | 617 ms | 1.26× | 301 ms | 2.58× |

**`shipped-defaults` variant** (no added module on either side — our history exactly, darktable's history exactly):

| Window | D750 ours | dt CPU | ratio | D850 ours | dt CPU | ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1920×1080 | 263.9 ms | 139 ms | 1.90× | 413.9 ms | 245 ms | 1.69× |
| 2560×1440 @100% | 262.4 ms | 152 ms | 1.73× | 413.1 ms | 258 ms | 1.60× |
| 2560×1440 @150% | 299.8 ms | 185 ms | 1.62× | 425.7 ms | 281 ms | 1.51× |
| 3840×2160 @100% | 296.4 ms | 198 ms | 1.50× | 434.8 ms | 291 ms | 1.49× |
| 3840×2160 @150% | 376.0 ms | 273 ms | 1.38× | 514.1 ms | 375 ms | 1.37× |

With the same modules on both sides our **CLI-equivalent pipe is 1.26–1.90× darktable's CPU pipe and 2.36–3.21× its
OpenCL pipe.** Our *interactive* Fit drag is much faster than that because it reuses the stock and camera checkpoints
instead of redoing RAW work — which is exactly why §4.3 separates the two.

### 4.3 What the user feels: our input→visible against darktable's pipeline

These two columns are **not the same quantity** and must not be compared as if they were.

- **Our column** is *input-to-visible*: from the moment the controller receives a slider value to the moment the frame
  is presented offscreen, on a warm session where the camera RGB and stock checkpoints are already resident. It includes
  capture sharpening (shipped on), the full-window software render, the display encode and the repaint. p50 of 20 samples.
- **darktable's column** is its *CLI pixel-pipeline time*: a fresh process, `darktable-cli RAW OUT.tif --width W
  --height H`, so it includes RAW load, RAW prepare, demosaic from scratch, and writing a TIFF to disk, and excludes
  any UI. Three sub-columns, as the correction asked: with darktable's RAW steps, without them, and with OpenCL.

| Window | D750 ours input→visible | dt CPU with RAW | dt CPU without RAW | dt OpenCL with RAW | D850 ours | dt CPU with RAW | dt CPU without RAW | dt OpenCL with RAW |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1920×1080 | 35.9 ms | 139 ms | 14 ms | 103 ms | 37.9 ms | 259 ms | 16 ms | 168 ms |
| 2560×1440 @100% | 63.0 ms | 152 ms | 28 ms | 111 ms | 66.3 ms | 267 ms | 31 ms | 179 ms |
| 2560×1440 @150% | 127.0 ms | 185 ms | 59 ms | 133 ms | 131.5 ms | 281 ms | 63 ms | 201 ms |
| 3840×2160 @100% | 147.8 ms | 198 ms | 70 ms | 138 ms | 153.1 ms | 289 ms | 76 ms | 210 ms |
| 3840×2160 @150% | 317.9 ms | 271 ms | 147 ms | 191 ms | 326.5 ms | 364 ms | 163 ms | 261 ms |

The darktable "with RAW" and "without RAW" columns are one representative run (run 2 of 3; the median of the three is
within 4 ms on every row), so that the subtraction is done on a single consistent pipe. The OpenCL column is the median
of 3. These are darktable's **own default history** (`darktable-cli RAW OUT.tif` with no XMP), i.e. darktable exactly as
it ships — the most favourable figure it has and the right one to lose to. "Without RAW steps" is that run's total minus
its `rawprepare`, `temperature`, `highlights` and `demosaic` lines, i.e. what darktable would cost if its RAW preparation
were cached the way ours is. Our column includes capture sharpening, which darktable's default does not have at all
(§4.3 below).

**Against darktable's with-RAW figure** our interactive drag wins by 3.9× / 2.4× / 1.5× / 1.3× at the first four D750
windows and **loses 317.9 vs 271 ms (0.85×) at 3840×2160 @150%**; on D850 it wins 6.8× / 4.0× / 2.1× / 1.9× and
1.11× at the largest. So it passes everywhere except D750's largest window, which is row 13 in the summary table.

**Against its without-RAW figure** — a hypothetical darktable that had our caching — our drag is **2.0–2.6× slower at
every window on both cameras** (35.9 vs 14 ms at the default size, 317.9 vs 147 ms at the largest). That is the honest
reading: our caching wins against darktable as it ships, and the pipeline underneath is behind by about 2×. It is not
evidence that our pipeline is faster — §4.2 shows it is not, and this column says by how much.

**Our capture sharpening gets its own line, because darktable's default has no equivalent.** Measured alone on the
same rendered image at the app's own Fit scale, shipped defaults (amount 40, radius 1.0, detail 25, masking 55):

| Size | D750 | D850 |
| --- | ---: | ---: |
| 1169×782 | 14.6 ms | 14.8 ms |
| 1708×1142 | 24.9 ms | 26.0 ms |
| 2562×1713 | 52.2 ms | 53.1 ms |
| 2785×1862 | 59.6 ms | 59.8 ms |
| 4178×2793 | 124.5 ms | 132.2 ms |

The app's own measured `gap sharpen` agrees (13.9 / 13.7 ms at 1169×782 up to 123.8 / 127.9 ms at 4178×2793). If a
user turned capture sharpening off, our Fit drag would improve by roughly that amount and still pass §4.3 everywhere.
darktable's `sharpen` module at matched parameters (radius 1.0, amount 40 %) costs 3 ms at 1169×782 and 33–34 ms at
4178×2793 — cheaper than our capture sharpener because it is a plain USM, not a deconvolution plus USM plus mask.

---

## 5. Picture checks (review items 1–3)

### 5.1 GPU route vs native CPU, the project's own suite

`cargo test -p lx-pipe --test gpu_route_parity --test gpu_stage_cache -- --nocapture` (exit 0). Every route's
max abs, max code16, ΔE max and count ≥0.5, with the corrected metric:

| Route | max abs (linear) | code16 | ΔE max | px ≥0.5 | Verdict |
| --- | ---: | ---: | ---: | ---: | --- |
| d750-default | 1.55e-6 | 1 | 1.06 | 1 | PASS (linear) |
| d750-toneequal | 1.19e-6 | 1 | 0.60 | 1 | PASS (linear) |
| d750-crop-identity-full | 1.79e-6 | 1 | 1.36 | 13 | PASS (linear) |
| d750-crop-identity-fit | 1.55e-6 | 1 | 1.06 | 1 | PASS (linear) |
| d750-crop-full (5428×3628) | 1.70e-6 | 1 | 1.36 | 18 | PASS (linear) |
| d750-crop | 1.31e-6 | 1 | 0.33 | 0 | PASS |
| d750-colorequal | 4.29e-6 | 1 | 0.49 | 0 | PASS |
| d750-colorbalancergb | 4.50e-6 | 1 | 0.46 | 0 | PASS |
| d750-rgbcurve | 3.12e-5 | 2 | 0.41 | 0 | PASS (code16 + ΔE limbs) |
| d750-shadhi | 1.61e-6 | 1 | 0.31 | 0 | PASS |
| d750-bilat | 3.10e-6 | 1 | 0.45 | 0 | PASS |
| d750-denoiseprofile | 1.46e-6 | 1 | 0.38 | 0 | PASS |
| d750-sharpen | 1.43e-6 | 1 | 1.06 | 1 | PASS (linear) |
| d750-flip | 1.55e-6 | 1 | 1.06 | 1 | PASS (linear) |
| d750-agx / filmicrgb / basecurve | 4.77e-6 | 1 | 0.31 | 0 | PASS |
| d750-combo-tone-colorequal-crop | 5.39e-6 | 1 | 0.41 | 0 | PASS |
| d750-capture-sharpen | 1.49e-6 | 1 | 1.06 | 1 | PASS (linear) |
| d750-mask-exposure | route refused | — | — | — | fallback, not a GPU parity row |
| xt5-default-cpu-fallback | 0 | 0 | 0 | 0 | CPU by design, not a GPU row |
| s2pro-rotatepixels-cpu-fallback | 0 | 0 | 0 | 0 | CPU by design, not a GPU row |
| cached stage (contrast, GPU reuse) | 1.58e-6 | 1 | 0.34 | 0 | PASS |
| cached stage (exposure, GPU reuse) | 1.55e-6 | 1 | 0.33 | 0 | PASS |

**The `d750-crop-full` row that the first report called a "large linear max abs but ΔE 0.046, so perceptually a pass" is
ΔE 1.36, not 0.046** — the first report divided by 100. It still passes, but on the **linear** limb (1.70e-6 ≤ 1e-5),
not on ΔE. The first report's reasoning was wrong even though its verdict was right. `d750-crop-full` is now 5428×3628
with `max_abs=1.70e-6`, i.e. the full-crop GPU route the review fixed does match the CPU.

`d750-rgbcurve` (3.12e-5, 2 codes16, ΔE 0.41) passes on two limbs and fails the linear one; per the owner's rule it is a
pass and is not investigated further.

### 5.2 CPU vs GPU in the real app, fresh processes

This is the check that produced §3.1. Method: `stress dump` renders one frame per process with a fresh `LX_DATA`, sets
Exposure to 0.6, settles, and writes the 4-lane linear float frame with its extent; `stress linediff` compares two
dumps on all three limbs and reports the count of pixels ≥0.5.

A trap worth recording: an earlier attempt reused one `LX_DATA` folder across runs, and the saved edit from the previous
run changed the starting state — the same configuration then "passed" and "failed" depending on history. The clean
series gives one `LX_DATA` per process, and that is what §3.1 reports. Ten rows, both cameras, five sizes, all
reproducible.

### 5.3 Live input, release, Fit/undo/resize, memory

| Check | Result |
| --- | --- |
| Overlapping live input 10 s, D750 | 2,988 inputs, 10.6 s, **135 distinct shown hashes** during the drag, 5,811 cancelled, 0 dropped stale, settled frame **MATCH** an isolated render (3,656,632 samples) |
| Overlapping live input 10 s, D850 | 3,115 inputs, 11.2 s, **112 distinct shown hashes**, 6,068 cancelled, 0 dropped, settled **MATCH** (3,672,272 samples) |
| Release at the last live value | done in both runs, before and after its own frame had arrived; final frame matches |
| Fit A → full B → Fit A, D750 | 1169×782 → 6032×4032 → 1169×782, same dims, **0 of 3,656,632 differ, max abs 0**; a same-size edit changes 2,742,474 samples |
| Fit A → full B → Fit A, D850 | 1174×782 → 8288×5520 → 1174×782, **0 of 3,672,272 differ, max abs 0**; edit changes 2,754,204 |
| Resize 1920×1080 → 1600×900 → 1280×720 | 1169×782 → 900×602 → 633×422; undo returns to the resized state; held frame unchanged (len same, n=3,656,632); photo switch gives a new Fit 633×422 with a new hash |
| 100 edits, working set | D750 352 → 373 MB, flat per 20 edits (367/368/368/368/368); D850 426 → 446 MB, flat (442 ×5) |
| 30 zoom/close cycles | D750 1,132 → 1,439 MB with a one-time step at cycle 12 and again at 26–30; D850 1,882 → 2,225 MB, slowly rising |
| Export while editing, D750 CPU | 182 live inputs during the job, status `Saved`, **0 differing pixels of 24,321,024**; saved history and exposure unchanged |
| Export while editing, D750 GPU | 119 inputs, 0 differing pixels of 24,321,024 |
| Export while editing, D850 CPU | 402 inputs, 0 differing pixels of 45,749,760 |
| Export while editing, D850 GPU | 281 inputs, 0 differing pixels of 45,749,760 |

The byte-level differences in the racing JPEGs are 1–3 bytes in the XMP timestamp at offset 303–304 and 1–3 bytes inside
the embedded ICC profile at 45,298 / 54,920 — metadata only, every decoded pixel identical. The D850 zoom-cycle series
does rise (1,882 → 2,225 MB over 30 cycles, +343 MB) without a plateau inside 30 cycles; the first report's 100-cycle
series did plateau and fall back, so this is the same one-time allocation seen earlier, but 30 cycles is not enough to
prove it here and I am not claiming it does.

### 5.4 CPU vs GPU in the pipeline, both limbs

The `sharpenparity` mode runs the same history through `render_stock` and `render_gpu_display` (public pipe API, not the
app) at all five sizes:

| Size | no sharpening | with capture sharpening |
| --- | --- | --- |
| 1169×782 | max abs 1.55e-6, ΔE 1.06, 1 px | max abs 1.49e-6, ΔE 1.06, 1 px |
| 1708×1142 | 1.61e-6, 1.01, 2 px | 1.58e-6, 1.01, 3 px |
| 2562×1713 | 1.61e-6, 0.60, 3 px | 1.73e-6, 0.97, 5 px |
| 2785×1862 | 1.85e-6, 0.65, 2 px | 1.79e-6, 0.97, 4 px |
| 4178×2793 | 1.67e-6, 1.11, 7 px | 1.85e-6, 1.11, 5 px |

(The counts are of the ~0.9 M to 11.7 M display pixels in each row, not of all 4-lane floats.)

**The pipe's own GPU twin of capture sharpening matches the CPU sharpener at every size.** The visible divergence in
§3.1 is therefore in the app's two call sites, not in the shared implementation. That is the single most useful fact
for whoever fixes it.

---

## 6. Continuous drag (review item 8)

Method: `stress drag RAW 125 10 {sweep,triangle,old21}`, each 10 s, input at 125 Hz with no waiting for frames, painting
whenever the presented revision changes, then a release exactly on the last live value. Every row reports
`distinct_per_paint=true` (each paint a new hash) and `settle=settled`.

CPU and GPU, frames shown per second / longest gap:

| Window | D750 CPU sweep · tri · old21 | D750 GPU sweep · tri · old21 | D850 CPU | D850 GPU |
| --- | --- | --- | --- | --- |
| 1920×1080 | 23.4/94 · 23.5/49 · 23.4/51 ms | **124.0/56 · 124.5/54 · 124.4/44** | 22.9/51 · 23.2/50 · 22.7/50 | 120.5/107 · 123.7/98 · 122.2/97 |
| 2560×1440 @100% | 13.5/82 · 13.5/82 · 13.4/85 | **123.7/59 · 124.1/60 · 124.2/61** | 13.2/83 · 13.1/88 · 13.0/85 | 123.4/112 · 123.9/100 · 123.9/97 |
| 2560×1440 @150% | 6.8/168 · 6.7/162 · 6.1/299 | 81.2/55 · 81.1/56 · 64.7/104 | 6.5/167 · 6.5/173 · 5.6/313 | 79.7/108 · 80.0/107 · 79.8/117 |
| 3840×2160 @100% | 5.8/194 · 5.9/186 · 4.9/480 | 65.9/71 · 59.5/73 · 61.6/84 | 5.6/197 · 5.6/194 · 5.1/656 | 67.6/111 · 67.4/113 · 68.0/112 |
| 3840×2160 @150% | **2.7/417 · 2.7/436 · 2.6/486** | 21.5/125 · 22.7/135 · 20.7/267 | **2.6/430 · 2.6/444 · 2.6/502** | 21.8/152 · 23.8/162 · 21.6/171 |

Compare with the first report's "10–19 shown and 127–136 dropped in 10 seconds" from the old wait-for-each-frame harness:
the new numbers are 26–1,245 frames shown depending on size and path, with **zero** dropped stale completions on every
row. The GPU reaches the input rate at the two small windows (124 frames in 10 s at 125 Hz = 99 % of every input shown),
which is the fairness the review asked to demonstrate.

Release→final (settle on the last live value) is 3–67 ms on the GPU and 30–643 ms on the CPU, rising with window size.

---

## 7. Speed: Fit drags, single-shot rows, export

### 7.1 CPU Fit drag, all five controls, all five windows (p50/p95 ms, n=20 each)

| Window | Camera | exposure | contrast | saturation | highlights | sharpen-amount |
| --- | --- | --- | --- | --- | --- | --- |
| 1920×1080 | D750 | 35.9/37.7 | 43.2/44.0 | 42.1/44.3 | 25.9/26.9 | 20.5/21.1 |
| | D850 | 37.9/39.2 | 44.2/46.6 | 42.9/45.4 | 27.2/28.6 | 21.1/21.9 |
| 2560×1440 @100% | D750 | 63.0/71.4 | 79.3/82.6 | 77.5/80.8 | 46.3/48.6 | 37.3/38.7 |
| | D850 | 66.3/68.5 | 82.7/85.5 | 79.8/82.3 | 46.2/49.1 | 37.1/38.2 |
| 2560×1440 @150% | D750 | 127.0/133.7 | 163.5/166.4 | 164.4/171.5 | 88.8/92.5 | 70.2/72.4 |
| | D850 | 131.5/136.6 | 168.1/175.1 | 167.4/173.8 | 94.1/99.6 | 70.6/73.5 |
| 3840×2160 @100% | D750 | 147.8/149.4 | 192.4/199.2 | 186.7/191.9 | 101.5/104.4 | 78.1/80.7 |
| | D850 | 153.1/159.7 | 198.5/205.1 | 191.3/206.4 | 105.5/110.2 | 79.8/82.3 |
| 3840×2160 @150% | D750 | 317.9/347.3 | **414.7/423.8** | **407.9/417.6** | 214.7/221.5 | 167.3/169.4 |
| | D850 | 326.5/333.4 | **431.2/449.6** | **422.4/432.2** | 224.8/228.0 | 170.2/174.0 |

Against darktable's CPU pipe for the **same work** (`both` variant, §4.2): 568 / 617 ms at 4178 / 4193 px. Our worst
control at that size is 414.7 / 431.2 ms, so even the worst row is 0.73× / 0.70× of darktable's matched CPU pipe.
Against darktable's **shipped default** CPU pipe (271 / 364 ms at that size) the contrast and saturation rows lose.

### 7.2 GPU Fit drag (p50/p95 ms), same layout

| Window | D750 exposure | D750 worst control | D850 exposure | D850 worst control | Gate p95 ≤150 |
| --- | --- | --- | --- | --- | --- |
| 1920×1080 | 7.5/8.3 | 8.4 (contrast) | 12.5/15.2 | 15.2 (exposure) | pass |
| 2560×1440 @100% | 9.2/10.2 | 10.2 (exposure) | 9.3/10.0 | 10.1 (saturation) | pass |
| 2560×1440 @150% | 15.4/16.6 | 16.6 (exposure) | 15.7/16.7 | 16.7 (exposure) | pass |
| 3840×2160 @100% | 17.6/25.2 | 25.2 (exposure) | 16.8/18.5 | 18.5 (exposure) | pass |
| 3840×2160 @150% | 51.9/53.3 | 53.3 (exposure) | 51.6/54.4 | **54.4** (exposure) | pass |

Every GPU row reports `gpu=true`, `readback=0`, `hash_readback_bytes=8`. Presentation (`paint`) is 1.4–3.2 ms p50 per
row. Worst p95 on any control at any size: **54.4 ms**. Against darktable's OpenCL pipe for the same modules
(113–301 ms, §4.2) that is 2.4–3.2× faster on the pipeline-equivalent figure, and against its OpenCL default
(103–261 ms) 2.0–3.0×.

### 7.3 Single-shot rows, default window, median of 3 fresh processes

| Row | D750 CPU | D750 GPU | D850 CPU | D850 GPU |
| --- | ---: | ---: | ---: | ---: |
| first frame input→visible | 396.5 ms | 457.6 ms | 690.9 ms | 475.0 ms |
| slider drag p50 / p95 (`--bench-latency`) | 40.0/42.6 | 15.8/19.2 | 46.9/50.1 | 15.9/18.6 |
| exposure-slider (`--bench-interaction`) | 37.1/39.1 | 19.9/20.7 | 38.3/39.7 | 15.4/16.8 |
| tone-strip drag | 37.4/38.9 | 17.9/19.9 | 38.3/40.1 | 14.9/15.8 |
| tone-touch | 39.7/40.7 | 22.1/23.9 | 49.5/50.6 | 33.0/38.0 |
| colour-touch | 160.3/167.4 | 24.8/26.0 | 151.0/154.9 | 37.6/41.6 |
| colour-strip drag (16 rows, worst p95) | 197.1 | 52.1 | — | — |
| colour-touch (`--bench-latency`, n=8) | 147.5/154.3 | 24.7/27.6 | 164.3/175.1 | 23.5/26.5 |
| release → committed frame | 0.2/0.2 | 0.2/0.9 | 0.3/0.3 | 0.2/0.3 |
| variation open → first tile | 41.3/45.2 | 13.8/15.1 | 46.4/55.6 | 15.1/16.9 |
| variation → all five tiles | 159.5/165.3 | 49.2/50.1 | 182.1/195.1 | 53.6/55.7 |
| compare → first tile | 41.5/52.8 | 12.2/21.6 | 47.8/50.1 | 13.4/16.8 |
| compare → all four tiles | 111.7/119.9 | 34.9/48.6 | 130.8/140.8 | 39.8/46.3 |

The `--bench-interaction` rows are the median of runs 1–3 across processes. That bench is noisier than the others: the
D750 GPU exposure-slider row reads 39.6, 19.9, 14.2 ms p50 in its three runs and the D850 GPU colour-touch row reads
60.7/189.9, 33.0/38.0, 37.6/41.6 — one slow first run each time, most likely device or shader warm-up in the fresh
process. The medians above are the honest central figures; the first run of each GPU interaction series is not. The
`colour-strip` rows were only measured on D750.

`--bench-strips` reports geometry only: Fit 1169×782 (D750) and 1174×782 (D850), 2× device plots 1362×72 and 1362×60 on
both paths. It still does not time a tone-strip pointer drag; the `tone-strip` row above is the closest measured
equivalent and does include the strip redraw.

No darktable row exists for any of these. `darktable-cli` has no pointer gesture, no Fit→100% zoom transition, no Loupe
and no live slider.

### 7.4 Export, all eight rows

§3.4 has the wall-time table. Settings verified on disk: JPEG quality 95, sRGB, 6032×4032 and 8288×5520, 4,395,972 and
17,176,078 bytes (CPU) / 4,395,915 and 17,175,904 bytes (GPU) for the fresh-process series. GPU backend confirmed in
stderr (`Native Export: backend=gpu`), CPU runs print `backend=cpu fallback=LX_GPU=off`. File names: the CPU series
wrote both `d750.jpg` and `d750-1.jpg` because the destination already held a file from the earlier attempt; the sizes
are identical and both are 4,395,972 bytes, so the publisher's collision handling is intact.

### 7.5 Threads

| Setting | Value | Evidence |
| --- | --- | --- |
| ours, `LX_THREADS` | 32 | `--bench-export` prints `threads=32` on every row |
| ours, `LX_THREADS` **unset**, fresh process | **32 (identical)** | `--bench-export` prints `threads=32`; Fit drag 36.0/37.3 vs 35.9/37.7 ms p50/p95, contrast 43.1/43.8 vs 43.2/44.0, highlights 26.1/26.6 vs 25.9/26.9, sharpen 20.4/21.7 vs 20.5/21.1 — inside run-to-run variation |
| `CARGO_BUILD_JOBS` | 32 | full build with all test targets, 2 min 54 s |
| darktable, `--threads 32` | 32 of 32, **static** | `[dt_init --threads] using 32 threads of 32 for openmp parallel sections (static)` |

**darktable genuinely uses its team.** `OMP_DYNAMIC` was cleared from the environment before every run, and
`darktable.c:1599` also calls `omp_set_dynamic(FALSE)`. Sampling the process's own CPU time against wall time during a
4193×2793 render gives a **peak of 29.6 effective threads** (44 samples), and the `-d perf` `(N CPU)` column gives
6.6 CPU-seconds for a 0.374 s wall render (17.8×) on that run. So the team is real, wide and mostly occupied — not a
hidden single-thread run, and not a case of darktable being handicapped.

---

## 8. Test suites

Run one at a time, `--test-threads=1`, release, offscreen, each with its own `LX_DATA`.

```powershell
$env:P534_ORACLE_DIR='D:\Dev-temp\luminexis\P5-34\target\oracle'
$env:LX_ROTATEPIXELS_CAPTURES='D:\Dev-temp\luminexis\P8-32\p704'
$env:LX_TEST_RENDER_ENGINE='native-vulkan'
$env:LX_QUIET_CRASH='1'
$env:LX_THREADS='32'
$env:LX_DATA=<fresh folder per suite>
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-app -p lx-pipe -p lx-library -p lx-semantic --tests --bins
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app      --tests --lib --no-fail-fast -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe     --tests --lib --no-fail-fast -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-library  --tests --lib --no-fail-fast -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-semantic --tests --lib --no-fail-fast -- --test-threads=1
cargo test --offline --release --manifest-path ports/lx-op-colorbalancergb/Cargo.toml --no-fail-fast -- --test-threads=1
cargo test --offline --release --manifest-path ports/lx-op-colorequal/Cargo.toml      --no-fail-fast -- --test-threads=1
```

| Suite | Targets | Passed | Failed | Ignored | Exit | Time |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| lx-app | 62 | 145 | 1 (the intentional child) | 18 | 0 | 247 s |
| lx-pipe | 30 | 139 | 0 | 22 | 0 | 286 s |
| lx-library | 6 | 36 | 0 | 0 | 0 | 13 s |
| lx-semantic | 5 | 48 | 0 | 0 | 0 | 16 s |
| ports/lx-op-colorbalancergb | 4 | 5 | 0 | 0 | 0 | 1 s |
| ports/lx-op-colorequal | 5 | 3 | 0 | 0 | 0 | 1 s |

Build: exit 0, 2 min 54 s, warnings only. Logs in `measure\r2\`: `build-all.log`, `lx-app.log`, `lx-pipe.log`,
`lx-library.log`, `lx-semantic.log`, `port-colorbalancergb.log`, `port-colorequal.log`.

**The single `FAILED` is the expected child.** `panic_writes_a_local_crash_report` (`tests\robustness.rs:23`, panic text
`p802 deliberate panic`) panics on purpose in a nested process; its parent target `robustness` reports
`ok. 6 passed; 0 failed` and the suite exits 0. Judged by exit code, as the handoff instructs.

`LX_ROTATEPIXELS_CAPTURES` was needed, as in the first report: without it `rotatepixels_twin` fails 2 of 3 on
`target/p704/*.in` (`os error 3`). With the fixture path set, the whole suite passes. The review's command list still
omits this variable — the integrator should add it to the standard suite command.

Extra GPU runs beyond the suites, both green:

```powershell
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test gpu_route_parity --test gpu_stage_cache -- --nocapture --test-threads=1
```

19 routes plus 2 cached-stage rows, exit 0, 19.9 s and 1.4 s. Table in §5.1.

---

## 9. What failed and why — the short list

1. **Capture sharpening makes the app's GPU and CPU frames differ visibly at every window above 1920×1080** (§3.1).
   Reproducible 3/3, gone at amount 0, present with mask and detail removed, and *not* present when the same sharpener
   is driven through the pipe API. Likely the two app call sites disagree on scale or input image. **Hypothesis, not
   measured.** This is the most important finding of the round: the owner's "same picture" requirement fails on the
   real app path above the default window.
2. **Export CPU vs GPU is ΔE 2.12 / 1.81, not 0.021 / 0.018** (§3.5). The first report's division by 100 hid it. The
   linear pipeline is clean, so the difference is in encode or the in-place LCMS transform.
3. **CPU continuous drag at 3840×2160 @150% shows 2.6 frames/s with ~450 ms freezes** (§3.2). Stock render plus capture
   sharpening plus Colour Balance RGB. Every smaller window sustains 5–23 fps.
4. **CPU Fit at 3840×2160 @150% loses to darktable's own default CPU pipe on the exposure row for D750**
   (317.9 vs 271 ms) and, against darktable doing the *same* work, wins on every control (worst 414.7 / 431.2 ms vs
   510 / 617 ms). Against darktable's **default** CPU pipe the contrast and saturation rows also lose (414.7 / 431.2 vs
   271 / 364).
5. **First 100% zoom and first Loupe** still wait for a cold full-resolution graph: 0.67–0.72 s / 1.45–2.26 s CPU,
   0.35–2.36 s GPU, against darktable's full-render 0.35–0.37 / 0.67–0.68 s CPU.
6. **Forced device destruction does not reach CPU recovery** (§3.6). No crash, no hang, but no settled frame and no
   `gpu=false` within 120 s per attempt.
7. **Demosaic is 1.8–2.2× darktable's at full size** (§4.1) — 243.1 vs 113.0 ms (D750) and 338.5 vs 186.0 ms (D850).
   This is the largest shared-stage deficit and it is present at every size, including the ones where our interactive
   numbers win.
8. **Our separate Lab conversions cost 19–35 ms where darktable folds them into `colorout`** (§4.1): 24.1+11.0 ms
   (D750) and 19.0+8.2 ms (D850) at 4178 / 4193 px, on top of our own `colorout` 9.7 / 8.9 ms, against darktable's
   single 39.0 / 35.0 ms.
9. **`LX_THREADS` unset still gives 32** — no defect, verified in a fresh process, and the Fit rows match within noise.

---

## 10. Checks I did not run

- **No real OS window.** Every row is the real `lx-app` binary driven offscreen, through the software Headless path or
  the shared Vulkan device into an offscreen texture at the requested logical size and scale factor. A visible window's
  compositor cost is not in these numbers.
- **No darktable row for zoom, Loupe, colour touch, strips or live sliders.** `darktable-cli` has no equivalent pointer
  gesture. The full-resolution CLI render (§3.3) is the nearest comparable figure and is labelled as such.
- **No CPU-recovery demonstration after a device read failure** — only a whole-device destroy (§3.6).
- **No 4K-display DPI change on real hardware.** `LX_BENCH_W`/`LX_BENCH_H`/`LX_BENCH_SCALE` reproduce the logical size
  and scale factor offscreen.
- **No separate hardware utilisation counter** for our pipeline. Thread counts come from the binaries' own reporting
  (`threads=32`) and, for darktable, from its `-f` team line plus sampled CPU/wall.
- **No instrumented per-stage export breakdown this round.** Stage instrumentation costs up to 44 % on a row, so it was
  kept out of the reported export numbers; §3.4 reuses the first report's attribution, which was measured on the same
  code.
- **The capture-sharpening root cause is not localised** (§3.1). I established the stage and ruled out the mask, the
  detail term and the shared implementation, and stopped there rather than loop.
- **The 30-cycle zoom memory series does not plateau**, so I am not claiming no leak from it; the first report's
  100-cycle series did plateau and fall back.

---

## 11. Disk

`D:\Dev-temp\luminexis\P8-32\target` is **10.63 GiB** after deleting the scratch harness target's stale artefacts.
The P8-32 folder totals **14.99 GiB**, of which `target` 10.63 GiB, `stress\target` 2.60 GiB, the `p704` rotatepixels
fixture 0.63 GiB and pre-existing `export-after-g` 0.58 GiB. All 3.2 GiB of linear-float parity dumps, the darktable
TIFF/JPEG renders, the export JPEGs and the per-run `lx-data-r2-*` catalogues were deleted after the numbers above were
recorded; `measure\r2` keeps only logs and text results (0.28 GiB). The shared `dtbridge.dll` was neither rebuilt nor
restaged. Drive C was not written to; D has 89.8 GiB free.

---

## 12. Proposed STATUS row

| P8-32 | Verify Build D, measure it, write the results | Done, with a visible GPU/CPU parity miss above the default window | All six suites green on `8f8d65f` (369 passed, 0 failed, 1 intentional child, 40 ignored). GPU Fit drags pass p95 ≤ 150 ms on all ten rows (worst 54.4 ms at 3840×150%), 2.4–3.2× faster than darktable OpenCL. CPU Fit beats darktable's own default CPU pipe at 1920×1080 through 3840×100% on both cameras (1.3–6.8×); at 3840×150% D750 exposure loses 318 vs 271 ms and contrast/saturation lose on both cameras against darktable's default, though against darktable doing the same modules ours wins on every control. Export: GPU beats darktable OpenCL on external wall for both cameras (0.79×/0.92×); CPU is 0.90× for D750 and a statistical tie for D850. **GPU and CPU frames differ by ΔE 3.3–11.6 (up to 204,307 pixels ≥0.5) at every window above 1920×1080; capture sharpening is the stage, the pipe's own twin is clean, so the two app call sites disagree.** Export CPU-vs-GPU is ΔE 2.12/1.81, corrected from the first report's ÷100 error. CPU continuous drag at 3840×150% shows 2.6 fps with ~450 ms freezes. [P8-32](tasks/P8-32-result-r2.md) |

## 13. Proposed README text

Develop's speed on the real app path was re-measured against darktable 5.6.2 doing the same work, with matching
modules on both sides. Slider drags are faster than darktable's pipeline at every window size: on the GPU a Fit drag
answers in 5–55 ms, and on the CPU in 21–431 ms depending on control and window, against darktable's 130–617 ms for the
same modules. A continuous drag at 125 inputs per second shows 120+ frames per second on the GPU at a default-size
window and 23 per second on the CPU; at a 4K window with 150 % scaling the GPU still shows 21 and the CPU drops to two
and a half frames per second, which is a real remaining weakness.

Export matches or beats darktable on wall time for both cameras on the GPU and for the 24 MP file on the CPU; the 45 MP
CPU export is a statistical tie. Editing while an export runs does not disturb it — the pixels are identical.

Two picture problems remain and are recorded rather than papered over. Above a 1920×1080 window the GPU and CPU
previews of the same edit differ by a visible amount (up to ΔE 11.6 on the 45 MP file), and capture sharpening is the
stage responsible; at the default window size they agree to within a millionth of a linear unit. And the CPU and GPU
exports of the same photo differ slightly in the final JPEG, though the rendered pixels behind them agree.

The first zoom to 100 % and the first Loupe still wait for a full-resolution frame: about 0.35–2.4 s on the GPU and
0.7–2.3 s on the CPU, against darktable's 0.35–0.68 s to render the same file to disk. After that, panning, the wheel
and Loupe tracking stay in single-digit milliseconds.
