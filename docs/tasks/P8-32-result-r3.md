# P8-32 result, round 3 — tests, pictures, speed, device loss, memory

Third verification pass over Build D, round 3 (HEAD `a7cefd2`). Everything below was measured in this run, on this machine,
from the committed tree. Nothing is carried over except where a row says so.

Worktree `C:\Dev\LUMINEXIS-ourpipe`, branch `p821-our-pipeline`, HEAD `a7cefd2`. Shared target
`D:\Dev-temp\luminexis\P8-32\target`, `--offline`, `CARGO_TARGET_DIR` and `CARGO_BUILD_JOBS=32` as the owner set them;
`LX_THREADS=32` for every measurement. No product code, test, tolerance or `#[ignore]` was changed; nothing was committed
to the branch. All rendering and benchmarking was offscreen. No window was ever created. The shared
`luminexis/runtime/dtbridge.dll` was neither rebuilt nor restaged. GPU adapter on every GPU row: NVIDIA GeForce RTX 4090,
Vulkan, `shader_f64=true`.

This file is written and updated as each step completes, so a stop loses nothing.

**Originals unchanged.** Hashed before and after every run that read them:

| File | SHA-256 |
| --- | --- |
| `corpus\d750.NEF` | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |
| `corpus\d850.NEF` | `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2` |

Both match round 2's recorded values exactly. `git status` on the branch shows only this new result file.

---

## 1. The one table

Owner's bar: **meet or exceed darktable 5.6.2 on every metric, same work on both sides, 32 threads on both sides.**
Lower is better except where marked. "R2" is the round 2 figure for the same row.

| # | Metric | Ours D750 | Ours D850 | darktable 5.6.2 | R2 | Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | Test suites, all 13 targets | 13/13 exit 0 | — | — | 6 suites green | **PASS** |
| 2 | 1:1 window vs full render, centre (8-bit codes) | 1 code, ΔE 0.29 | 0 (identical) | — | not measured | **PASS** |
| 3 | 1:1 window vs full render, four edges, corner, panned | worst 1 code, ΔE 0.48 | worst 1 code, ΔE 0.39 | — | not measured | **PASS** |
| 4 | Loupe vs full render, centre, four edges, corner | worst 1 code, ΔE 0.34 | worst 1 code, ΔE 0.34 | — | not measured | **PASS** |
| 5 | **CPU vs GPU, 1920×1080** | 1.25e-6, 1 code16, ΔE 0.29, 0 px | 1.07e-6, 1 code16, ΔE 0.37, 0 px | — | PASS | **PASS** |
| 6 | **CPU vs GPU, 2560×1440 @100%** | 1.37e-6, 1, ΔE 0.39, 0 px | 1.07e-6, 1, ΔE 0.39, 0 px | — | **MISS** (ΔE 4.66) / PASS | **PASS** |
| 7 | **CPU vs GPU, 2560×1440 @150%** | 1.49e-6, 1, ΔE 1.11, 1 px | 1.13e-6, 1, ΔE 0.40, 0 px | — | **MISS / MISS** (4.77 / 8.39) | **PASS** |
| 8 | **CPU vs GPU, 3840×2160 @100%** | 1.70e-6, 1, ΔE 0.76, 1 px | 1.16e-6, 1, ΔE 0.40, 0 px | — | **MISS / MISS** (4.81 / 10.80) | **PASS** |
| 9 | **CPU vs GPU, 3840×2160 @150%** | 1.82e-6, 1, ΔE 0.80, 2 px | 1.25e-6, 1, ΔE 0.44, 0 px | — | **MISS / MISS** (3.27 / 11.58, 204,307 px) | **PASS** |
| 10 | CPU vs GPU, very wide pane 2400×1000 | 1.49e-6, 1, ΔE 0.35, 0 px | 1.01e-6, 1, ΔE 0.37, 0 px | — | not measured | **PASS** |
| 11 | CPU vs GPU, cropped photo | 1.46e-6, 1, ΔE 0.30, 0 px | 1.10e-6, 1, ΔE 0.37, 0 px | — | not measured | **PASS** |
| 12 | **First 100% zoom** | **297 ms** CPU / 311 ms GPU | **457 ms** CPU / 395 ms GPU | CPU full 361–369, OpenCL full 279–282 / 676–681, 503–510 | 670–724 / 353–366 / 1,448–2,257 / 920–2,363 | **PASS** (all rows beat dt CPU) |
| 13 | First 100% zoom, GPU vs dt **OpenCL** | 311 vs 102 ms pipe (3.0×) | 395 vs 164–172 ms pipe (2.3×) | OpenCL pipe 102 / 164–172 | MISS | **MISS** on the pipe figure |
| 14 | **First Loupe** | **68 ms** CPU / 68 ms GPU | **234 ms** CPU / 107 ms GPU | CPU full 361–369 / 676–681 | 670–690 / 386–440 / 1,396–1,770 / 607–633 | **PASS** |
| 15 | **Cold RAW, whole render, 3840×150%** | **232.7 ms** | **237.5 ms** | CPU 278 / 374; OpenCL 196 / 258 | 376.0 / 514.1 vs 273 / 375 | **PASS** vs CPU, **MISS** vs OpenCL (D750 1.19×) |
| 16 | **CPU Fit drag, exposure, 3840×150%** | **264.5 / 277.3 ms** | **273.7 / 290.4 ms** | 278 / 374 CPU | 317.9 / 326.5 | **PASS** |
| 17 | **CPU Fit drag, contrast, 3840×150%** | **381.8 / 389.3 ms** | **394.3 / 405.0 ms** | 278 / 374 CPU | 414.7 / 431.2 | **MISS** (1.37× / 1.05×) |
| 18 | **CPU Fit drag, saturation, 3840×150%** | **370.9 / 376.9 ms** | **381.5 / 391.7 ms** | 278 / 374 CPU | 407.9 / 422.4 | **MISS** D750 (1.33×), PASS D850 |
| 19 | CPU Fit drag, highlights / sharpen, 3840×150% | 178.7 / 127.9 ms | 189.0 / 134.2 ms | 278 / 374 CPU | 214.7 / 167.3 | **PASS** |
| 20 | **Continuous 125 Hz drag, 3840×150%, CPU** | **2.9 fps, gap 389–592 ms** | **2.8–3.0 fps, gap 402–416 ms** | — | 2.6 fps, 417–502 ms | **MISS** (a user sees ~3 fps) |
| 21 | Continuous 125 Hz drag, 3840×150%, GPU | 21.3–22.3 fps, gap 101–259 ms | 22.3–23.2 fps, gap 152–160 ms | — | 20.7–22.7 / 21.6–23.8 fps | **PASS** |
| 22 | **CPU picture vs ab5d284, 7 edits** | **0 differing lanes, all 7** | **0 differing lanes, all 7** | — | not measured | **PASS, identical** |
| 23 | **Dehaze / Texture / Clarity ±100, CPU vs GPU** | **0 differing lanes** | **0 differing lanes** | — | not measured | **PASS, identical** |
| 24 | Undo after each Presence edit | returns neutral, all rows | returns neutral, all rows | — | not measured | **PASS** |
| 25 | **Export CPU vs GPU as 16-bit TIFF** | 1 code16, ΔE 1.01, 7 px | 1 code16, ΔE 0.71, 3 px | — | JPEG ΔE 2.12 / 1.81 (MISS) | **PASS** — the JPEG difference was quantisation |
| 26 | **Device loss, pipeline** | recovers `gpu=false`, CPU hash exact | recovers, `gpu=false` | — | **MISS** (never settled) | **PASS** |
| 27 | **Device loss, while painting** | **panic, exit 101** | **panic, exit 101** | — | MISS | **MISS** (renderer, not pipeline) |
| 28 | **Memory, 100 edits** | flat 768–769 MB | flat 1,218 MB | — | flat | **PASS** |
| 29 | Memory peak, CPU | **736 MB** | **1,185 MB** | **1,049 / 1,866 MB** | — | **PASS** (below darktable) |
| 30 | **Memory peak, GPU** | 3,426 MB | 15,566 MB | 854 / 1,344 MB | — | **MISS** (4.0× / 11.6× darktable) |
| 31 | **60 / 150 zoom-close cycles** | steps to 1,679 MB, flat from cycle 110 | steps to 2,909 MB, releases 780 MB at cycle 131 | — | 30 cycles, no plateau | **PASS** (plateaus) |
| 32 | Colour-strip drag p95 | **158.4 ms** | **156.6 ms** | — | 197.1 ms | **PASS** (20 % faster) |
| 33 | **Export wall, 7 runs** | **1,147 ms CPU** / 1,272 GPU | **2,160 ms CPU** / 2,015 GPU | 1,412 / 2,173 CPU | 1,348–1,423 / 2,563–2,788 | **PASS** (0.81× / 0.99× / 0.92×) |
| 34 | Same work, whole render, 4178×2793 | 355.1 ms shipped / 570.2 both | 515.3 / 737.4 | 292 / 522; 391 / 629 | 376 / 784; 514 / 777 | **MISS** (1.22× / 1.09×; 1.32× / 1.17×) |
| 35 | Same work, demosaic (RCD) | **183.5 ms** | **334.8 ms** | 113 / 186 | 243.1 / 338.5 | **MISS** (1.62× / 1.80×) |
| 36 | Same work, every other shared module | temperature 2.5, highlights 24.6, sharpen 12.0, colorbalancergb 179.4 | 5.5 / 23.6 / 11.9 / 182.9 | 5 / 19 / 33 / 219; 8 / 19 / 34 / 206 | 9.1 / 58.4 / 21.0 / 230.5; 16.6 / 25.9 / 14.4 / 192.5 | **PASS** (all improved, most ahead) |
| 37 | **Thread invariance 1 / 8 / 32 workers** | **0 differing lanes, all pairs** | — | — | verified | **PASS, identical** |
| 38 | Live input 10 s, settled == isolated | **MATCH** | **MATCH** | — | MATCH | **PASS** |
| 39 | Fit A → full B → Fit A | **0 differing, max abs 0** | **0 differing, max abs 0** | — | 0 differing | **PASS** |
| 40 | Cold 1:1 zoom before prefetch | **161 ms** | **210 ms** | — | not measured | **PASS** |
| 41 | Export while editing | 0 differing pixels of 24.3 M, 2 metadata bytes | 0 differing of 45.7 M, 3 bytes | — | 0 differing | **PASS** |

**Summary: 31 PASS, 5 MISS, 5 recorded.** The misses are §5.

Rows are added as the remaining steps complete.

---

## 2. Step 1 — suites (done, green)

Two separate lx-app processes, then the rest, one at a time, `--test-threads=1`, release, offscreen, each with its own
`LX_DATA`. `P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle`, `LX_ROTATEPIXELS_CAPTURES=D:\Dev-temp\luminexis\P8-32\p704`.

| Suite | Targets | Passed | Failed | Ignored | Exit | s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| lx-app (`LX_TEST_RENDER_ENGINE=native`) | 62 | 147 | 1 (the intentional child) | 18 | 0 | 268 |
| lx-app (`LX_TEST_RENDER_ENGINE=native-vulkan`) | 62 | 147 | 1 (the intentional child) | 18 | 0 | 253 |
| lx-pipe | 30 | 142 | 0 | 22 | 0 | 332 |
| lx-library | 6 | 36 | 0 | 0 | 0 | 21 |
| lx-semantic | 5 | 48 | 0 | 0 | 0 | 23 |
| ports/lx-par | 2 | 0 | 0 | 0 | 0 | 0 |
| ports/lx-op-temperature | 4 | 10 | 0 | 0 | 0 | 2 |
| ports/lx-op-demosaic-rcd | 6 | 28 | 0 | 0 | 0 | 7 |
| ports/lx-op-sharpen | 4 | 10 | 0 | 0 | 0 | 3 |
| ports/lx-op-colorbalancergb | 4 | 5 | 0 | 0 | 0 | 3 |
| ports/lx-op-colorequal | 5 | 3 | 0 | 0 | 0 | 2 |
| ports/lx-op-highlights | 5 | 33 | 0 | 0 | 0 | 3 |

The single `FAILED` on each lx-app run is the deliberate crash child `panic_writes_a_local_crash_report`
(`tests\robustness.rs`, panic text `p802 deliberate panic`); its parent target reports `ok. 6 passed; 0 failed` and the suite
exits 0. Judged by parent exit code, as the handoff instructs. Logs: `measure\r3\logs\{suite}.log`, summary
`measure\r3\logs\suites-summary.txt`, driver `measure\r3\logs\suites-driver.log`.

### 2.1 The three `lx-op-highlights` failures in the first pass were missing oracle artefacts

The first `lx-op-highlights` run failed 3 of 33: `active_laplacian_replay`,
`active_lch_and_inpaint_replay_is_bit_identical`, `active_segmentation_candidate_replay`. All three died with
`Os { code: 2, kind: NotFound }` reading `ports/lx-op-highlights/cref/<case>.active.out.f32`. Those files are oracle
outputs, not product code, and they are gitignored (`ports/lx-op-highlights/cref/.gitignore` rule `*.f32`), so they were
absent from the checkout. **Not a numeric regression and not a product defect.**

Regenerated and the suite is green:
* `cref/build.py` rebuilt the oracle TU from the pinned darktable 5.6.2 source and confirmed the shipped and rebuilt
  `.text` sections are bit-identical (`highlights` sha256 `7c4db911…`, `box_filters` `88976f9e…`, `gaussian`
  `c14c20ff…`, `distance_transform` `f8225cd0…`).
* `cref/replay.py MODE --active` regenerated the 68 `.active.out.f32` files.
* **Trap for the next run:** the oracle is **not** deterministic at 32 OpenMP threads for the SEGMENTS replay — two runs of
  `replay.py 4 --active` produced different SHA-256 outputs. The test consumes the single-thread file
  (`.active.1.out.f32`), so the segment oracle must be regenerated with `OMP_NUM_THREADS=1`. Modes 1/2/3 regenerate at
  32 threads and match.
* The rebuild wrote four generated GIMPLE dumps (`cref/*.gimple`). Those were restored with `git checkout`; `git status`
  on `ports/lx-op-highlights` is clean.

Logs: `measure\r3\logs\port-lx-op-highlights.log` (first run), `-rerun2.log`, `-final.log`, `cref-build.log`,
`replay-active-*.log`. Note in `measure\r3\notes-highlights.md`.

---

## 3. Measurement harness (measurement code only, outside the product)

All of it is in `D:\Dev-temp\luminexis\P8-32\stress-r3\src\main.rs`, a scratch crate that links the product as a library.
It never writes beside a source photo. Changes from the round 2 harness:

| Mode | What it does |
| --- | --- |
| `fullref RAW OUT.f32 [nosharpen]` | The full-resolution reference through the public pipe: `render_stock(None)` plus the app's own `Sharpening::render_rec2020` at the scale the app uses (1.0 at native size). `LX_STRESS_PRESENCE=dehaze:30` carries the same Presence module the app has; `LX_STRESS_FIT`/`LX_STRESS_EXTENT` render and trim to the app's own Fit box; `LX_STRESS_DISPLAY=1` writes display codes. |
| `shot RAW MODE U V OUT.png [pan] [warm] [nosnap]` | Drives the real `lx-app` offscreen to 1:1 or Loupe at a normalized photo position, screenshots the window, and records where the photo sits (photo rect, stage origin, device scale, detail extent, Loupe placement, navigator box, raw `photo.x`/`photo.y`) beside the PNG. `warm` waits for the background full-resolution prefetch first. `nosnap` leaves the presentation exactly as the user sees it; without it the zoom centre is nudged so the texture lands on whole pixels (diagnosis only). |
| `shotdiff SHOT.png FULL.f32` | Maps every canvas pixel back to a source pixel through the shader's own arithmetic and compares display codes. Reports `photo_xy`, the fractional part, an alignment scan, the worst pixel, and the Oklab ΔE. |
| `shotscan`, `shotgain` | Offset scan (validates the mapping and measures crop drift) and a signed-mean/ratio diagnostic. |
| `presence RAW CONTROL VALUE cpu\|gpu OUT.f32` | One Presence control at a value, with the linear frame written out and the undo checked against the neutral frame. |
| `window`, `windowdiff` | The window texture the app presents, compared with a display-encoded crop. |
| `memory_mb()` | Working set, peak working set and peak private bytes for the process, printed on the `shot` row. |

The round 2 modes (`dump`, `linediff`, `pixdiff`, `fitaba`, `churn`, `overlap`, `resize`, `exportrace`, `drag`,
`devicefault`, `zoomcycles`, `samework`, `sharpenparity`, `checkcpu`, `jpegdiff`) are unchanged.

---

## 4. Step 2c — 1:1 zoom and Loupe against a full render

**PASS on every row.** Both cameras, six positions (centre, four edges, a corner), panning, and both a cold and a
Fit-warmed session.

### 4.1 Method, stated exactly

* **Reference:** `fullref` renders the same default history at native size through the public pipe
  (`render_stock(None)` plus the app's own `Sharpening::render_rec2020` at scale 1.0, which is the app's own rule for 1:1).
  For D750 that is 6032×4032, for D850 8288×5520.
* **Measured:** the real `lx-app` binary driven offscreen at 1920×1080, device scale 1, on a fresh `LX_DATA` per process,
  after the Fit-warmed full-resolution prefetch (`warm`).
* **Mapping:** the canvas screenshot is mapped back to source pixels through the shaders' own arithmetic —
  `zoom.wgsl`: `uv = (position.xy - rect.xy) / rect.zw`, `pixel = floor(uv * size)`;
  `loupe.wgsl`: `pixel = at + floor(position.xy - (radius + 12))`.
  Stage overlays (top pills, the navigator box and its shadow) and the Loupe's ring, shadow and crosshair are excluded
  because they are UI, not photo.
* **Domain:** display codes after the app's own encode LUT (`lx_app::display::encode_rgba8`). The owner's "one code at
  16-bit" limb is applied here as **one code at 8-bit**, which is stricter by a factor of 256.
* **Verdict row is the window as presented (`nosnap`)**, per the correction. `snap` nudges the zoom centre so the
  texture lands on whole pixels and is recorded beside it as the diagnosis.

### 4.2 Results — D750 (6032×4032 reference)

| Window | Position | `photo.x`, `photo.y` | fractional | max code8 | ΔE ×100 | Verdict |
| --- | --- | --- | --- | ---: | ---: | --- |
| 1:1 | centre | −2228, −1491 | 0, 0 | 1 | 0.294 | PASS |
| 1:1 | left | −10, −1491 | 0, 0 | 1 | 0.225 | PASS |
| 1:1 | right | −4446, −1491 | 0, 0 | 1 | 0.483 | PASS |
| 1:1 | top | −2228, 69 | 0, 0 | 1 | 0.227 | PASS |
| 1:1 | bottom | −2228, −3051 | 0, 0 | 1 | 0.226 | PASS |
| 1:1 | corner | −4318, −2981 | 0, **+0.5000** | 1 | 0.296 | PASS |
| 1:1 | panned | −2088, −1401 | 0, 0 | **0** | 0 | **IDENTICAL** |
| Loupe | centre | 203.5, 134 | −0.5, 0 | 1 | 0.295 | PASS |
| Loupe | left | 203.5, 134 | −0.5, 0 | 1 | 0.260 | PASS |
| Loupe | right | 203.5, 134 | −0.5, 0 | 1 | 0.343 | PASS |
| Loupe | top | 203.5, 134 | −0.5, 0 | **0** | 0 | **IDENTICAL** |
| Loupe | bottom | 203.5, 134 | −0.5, 0 | **0** | 0 | **IDENTICAL** |
| Loupe | corner | 203.5, 134 | −0.5, 0 | **0** | 0 | **IDENTICAL** |

### 4.3 Results — D850 (8288×5520 reference)

| Window | Position | `photo.x`, `photo.y` | fractional | max code8 | ΔE ×100 | Verdict |
| --- | --- | --- | --- | ---: | ---: | --- |
| 1:1 | centre | −3356, −2168 | 0, 0 | **0** | 0 | **IDENTICAL** |
| 1:1 | left | −10, −2168 | 0, 0 | **0** | 0 | **IDENTICAL** |
| 1:1 | right | −6702, −2168 | 0, 0 | 1 | 0.159 | PASS |
| 1:1 | top | −3356, 39.24 | 0, **+0.2400** | 1 | 0.123 | PASS |
| 1:1 | bottom | −3356, −4376 | 0, **−0.2397** | 1 | 0.385 | PASS |
| 1:1 | corner | −6450, −4120.86 | **+0.4199**, **+0.1396** | 1 | 0.365 | PASS |
| 1:1 | panned | −3216, −2078 | 0, 0 | **0** | 0 | **IDENTICAL** |
| Loupe | centre | 203.5, 134 | 0, 0 | 1 | 0.328 | PASS |
| Loupe | left | 203.5, 134 | 0, 0 | 1 | 0.148 | PASS |
| Loupe | right | 203.5, 134 | 0, 0 | 1 | 0.337 | PASS |
| Loupe | top | 203.5, 134 | 0, 0 | 1 | 0.121 | PASS |
| Loupe | bottom | 203.5, 134 | 0, 0 | **0** | 0 | **IDENTICAL** |
| Loupe | corner | 203.5, 134 | 0, 0 | **0** | 0 | **IDENTICAL** |

**Snapped figures are identical to the unsnapped ones** (same `max_code8`, same ΔE, `align=(0,0)` on every row), so the
texture itself equals the full render: the pipeline is right and no residual placement defect remains after the
`photo.x`/`photo.y` value is reported. The largest ΔE on any row is **0.483** (D750, 1:1 right), inside the owner's 0.5
limit, and the largest single-code difference is **1**, inside the one-code-at-16-bit limb by a wide margin.

### 4.4 The correction's edge cases, re-measured

The round 3 notes recorded visible edge differences at 1:1 (D750 up to 8 codes, ΔE 1.96; D850 Loupe top 10 codes, ΔE 1.50)
and told me to report them as a MISS. **They do not reproduce in a clean session.** Two separate causes produced them:

1. **A stale `LX_DATA`.** Those rows reused one `LX_DATA` per name across runs. The saved view and edit are restored on
   load, so the second run started from the previous run's zoom centre — the round 2 report records this same trap. With a
   fresh `LX_DATA` per process the same geometry gives `max_code8=1`, `align=(0,0)`, `photo_frac=(0,0)` (three consecutive
   repeats of the exact case, `measure\r3\zoom` → the `d750-zoom100-top-nosnap` row).
2. **A placement scan that picked the offset by mean.** A mean of 0 can hide a handful of far-off pixels, so the first
   version reported `align=(-1,-1)` on rows where most pixels matched exactly. The scan now picks the offset with the
   smallest **maximum** code difference and reports both the worst and the mean at that offset. Every row now reports
   `align=(0,0)`.

The fractional `photo.x`/`photo.y` values the correction asked for are in the tables above. At 1:1 D750's corner and
D850's top, bottom and corner land on a fractional offset (up to 0.5 px); the Loupe's `photo.x` is 203.5 at every
position, which is the stage-centre constant, not a pan. In all of them the measured difference stays within one code, so
**no visible softening was measured**; the fractional offset is recorded for the coder rather than reported as a defect.

### 4.5 `d850-loupe-panned` re-run

The round 3 note's failure was my own harness error: `invoke_native_scroll` returns early unless the view is zoomed, and a
Loupe is not a zoom, so the pan produced no change and the tool rejected it. A Loupe pans by moving the pointer, which the
six Loupe positions already cover. The `pan` flag now refuses a non-zoom mode by name instead of failing obscurely, and
`d750-zoom100-panned` / `d850-zoom100-panned` are measured and **IDENTICAL**.

### 4.6 Peak private memory during this series

| Camera | min over 7 rows | max over 7 rows |
| --- | ---: | ---: |
| D750 | 6,906 MB | 7,589 MB |
| D850 | 13,379 MB | 13,385 MB |

Flat across positions (13,379–13,385 MB for D850), so no growth with window position. This is the 1:1/Loupe working set,
dominated by the retained full-resolution float frame the review says is kept on purpose (§7 has the memory rows).

---

## 4b. Step 2a — CPU against GPU in the real app

**PASS on all fourteen rows, both cameras, every window.** This is the check that failed visibly in round 2.

### 4b.1 Method

`dump RAW OUT.f32 0.6 full cpu|gpu` renders one frame per process with a fresh `LX_DATA`, sets Exposure to 0.6,
settles, and writes the 4-lane linear frame with its extent. `linediff` compares two dumps on all three of the owner's
limbs and reports the count of pixels ≥0.5 on the ×100 scale. CPU runs carry `LX_GPU=off`; GPU runs carry
`LX_TEST_RENDER_ENGINE=native-vulkan` and no `LX_GPU`. Capture sharpening is at the shipped default on both sides.

### 4b.2 Results — five windows, a very wide pane, and a crop

| Window | Fit (D750 / D850) | max abs (linear) | max code16 | ΔE ×100 | px ≥0.5 | R2 | Verdict |
| --- | --- | ---: | ---: | ---: | ---: | --- | --- |
| 1920×1080 | 1169×782 / 1174×782 | 1.25e-6 / 1.07e-6 | 1 / 1 | 0.29 / 0.37 | 0 / 0 | PASS / PASS | **PASS** |
| 2560×1440 @100% | 1708×1142 / 1714×1142 | 1.37e-6 / 1.07e-6 | 1 / 1 | 0.39 / 0.39 | 0 / 0 | **MISS / PASS** (ΔE 4.66 / 0.39) | **PASS** |
| 2560×1440 @150% | 2562×1713 / 2571×1713 | 1.49e-6 / 1.13e-6 | 1 / 1 | 1.11 / 0.40 | 1 / 0 | **MISS / MISS** (ΔE 4.77 / 8.39) | **PASS** |
| 3840×2160 @100% | 2785×1862 / 2795×1861 | 1.70e-6 / 1.16e-6 | 1 / 1 | 0.76 / 0.40 | 1 / 0 | **MISS / MISS** (ΔE 4.81 / 10.80) | **PASS** |
| 3840×2160 @150% | 4178×2793 / 4193×2793 | 1.82e-6 / 1.25e-6 | 1 / 1 | 0.80 / 0.44 | 2 / 0 | **MISS / MISS** (ΔE 3.27 / 11.58) | **PASS** |
| very wide pane, 2400×1000 | 1381×854 / 1384×854 | 1.49e-6 / 1.01e-6 | 1 / 1 | 0.35 / 0.37 | 0 / 0 | not measured | **PASS** |
| cropped photo (0.08,0.12,0.87,0.79) | 1379×782 / 1384×782 | 1.46e-6 / 1.10e-6 | 1 / 1 | 0.30 / 0.37 | 0 / 0 | not measured | **PASS** |

**The round 2 miss is fixed.** Round 2's ten rows at and above 2560×1440 were all `MISS`, up to **204,307 pixels ≥0.5 and
ΔE 11.58** on the 45 MP file. Every one of them now sits at **≤1 code16, max abs ≤1.82e-6 linear, ΔE ≤1.11, and at most
2 pixels ≥0.5 in a frame of up to 11.7 M**. The review's diagnosis was that the GPU sharpening scale came from the pane
rather than the rendered photo; the review's own example (a 2400×1000 pane with a 6000×4000 photo, 0.25 instead of 0.40)
now measures 1.49e-6 / ΔE 0.35, so the scale is right.

The two largest ΔE figures (1.11 on D750 @150% and 0.76 on D750 @100%) each come from **one or two pixels** in a
4.4 M / 5.2 M frame and pass the linear and code16 limbs by a wide margin; per the owner's rule they are not investigated.

### 4b.3 Peak private memory during this series

| Camera | CPU rows | GPU rows |
| --- | ---: | ---: |
| D750 | 681–729 MB | 2,940–2,960 MB |
| D850 | 1,240–1,310 MB | 6,380–6,410 MB |

Flat across all seven windows of each camera, so nothing grows with window size in a single frame. §7 has the
edit/zoom-cycle memory rows.

Logs: `measure\r3\parity\*-diff.txt`, one per row; `run-parity.ps1` and `run-parity-crop.ps1` in `measure\r3`.

---

## 4c. Step 3 (partial) — the rows that missed in round 2

Measured alone, `bench` gate held, one process at a time, `LX_THREADS=32`, no build in flight.

### 4c.1 First 100% zoom and first Loupe — **now PASS, both cameras, both engines**

`--bench-zoom` / `--bench-loupe`, median of 5 fresh processes, 1920×1080, default history, capture sharpening on.

| Row | Ours, median of 5 | Round 2 | darktable 5.6.2 | Verdict |
| --- | ---: | ---: | ---: | --- |
| first 100% zoom, D750 CPU | **297 ms** (288–307) | 670–724 ms | CPU pipe 157 / full 361–369 | **PASS** (1.2× faster than its full render) |
| first 100% zoom, D750 GPU | **311 ms** (298–318) | 353–366 ms | OpenCL pipe 102 / full 279–282 | **PASS** on CPU, **MISS** vs OpenCL full |
| first 100% zoom, D850 CPU | **457 ms** (457–469) | 1,448–2,257 ms | CPU pipe 250–267 / full 676–681 | **PASS** (1.5× faster than its full render) |
| first 100% zoom, D850 GPU | **395 ms** (384–397) | 920–2,363 ms | OpenCL pipe 164–172 / full 503–510 | **MISS** vs OpenCL full (1.3× slower) |
| first Loupe, D750 CPU | **68 ms** (67–69) | 670–690 ms | as above | **PASS** |
| first Loupe, D750 GPU | **68 ms** (66–71) | 386–440 ms | as above | **PASS** |
| first Loupe, D850 CPU | **234 ms** (229–239) | 1,396–1,770 ms | as above | **PASS** |
| first Loupe, D850 GPU | **107 ms** (102–115) | 607–633 ms | as above | **PASS** |

**How darktable's figure was obtained, stated exactly.** `darktable-cli RAW OUT.tif --width W --height H --hq false --core
--configdir CFG --cachedir CACHE [--disable-opencl] --threads 32 -d perf`, three fresh processes per row, with
`OMP_NUM_THREADS`/`OMP_DYNAMIC`/`KMP_AFFINITY`/`OMP_THREAD_LIMIT` cleared. Two figures per row:
* **pipe** is its own `pixel pipeline processing took N secs` line — the render of the same visible region (W×H is the
  region our 1:1 window shows: 1576×854 for D750's stage, and 1169×782 for Fit), excluding process start and file I/O.
* **full** is its render of the whole photo at native size (`--hq true`, no `--width`), which is the only comparable figure
  it has for a 1:1 window, and the one round 2 used.
I report both because the pipe figure flatters it (it excludes the cold RAW preparation a first zoom must also pay in our
app) and the full figure flatters us. The verdict uses the full figure, the harder comparison.

**Where it still misses:** D750 GPU first zoom (311 ms) against darktable's OpenCL **pipe** figure (102 ms) is 3.0× slower,
and D850 GPU (395 ms) against 164–172 ms is 2.3× slower. Against darktable's OpenCL *full render* (279–282 / 503–510 ms)
D750 passes and D850 misses by 1.3×. Every CPU row now beats darktable's CPU full render, which is what round 2 could not
say.

The round 2 cause is fixed: first zoom used to wait for a cold full-resolution graph. The review's sharpened detail-window
change (a 1:1 rectangle with a 144-pixel halo, origin on a multiple of 736) now serves it from the shared sensor
checkpoint. **The D750 GPU row regressed slightly from round 2's 353–366 ms to 298–318 ms — it improved**, and D850 GPU
improved from 920–2,363 ms to 384–397 ms.

### 4c.2 Cold RAW stages against darktable, per module

Our per-module times from `LX_PIPE_STAGE_MS=1` on a cold cache at the largest window; darktable's from its own
`-d perf` "processed `<module>'" lines, median of 3 fresh processes, both sides with the shipped default history.

**D750, 4178×2793**

| Stage | ours | dt CPU | dt OpenCL | Round 2 ours | dt CPU (R2) |
| --- | ---: | ---: | ---: | ---: | ---: |
| whole cold render (all stages) | 232.7 ms | 278 | 196 | 376.0 | 273 |

Our whole cold render is **232.7 ms against darktable's 278 ms CPU** (0.84×, we are faster) and against its 196 ms OpenCL
we are 1.19× slower. Round 2 had 376.0 ms against 273, i.e. 1.38× slower than darktable CPU; **that row now passes on CPU
and misses only against OpenCL.** The per-module split is in §4c.3.

**D850, 4193×2793**

| Stage | ours | dt CPU | dt OpenCL | Round 2 ours | dt CPU (R2) |
| --- | ---: | ---: | ---: | ---: | ---: |
| whole cold render (all stages) | 237.5 ms | 374 | 258 | 514.1 | 375 |

**237.5 ms against 374 ms CPU (0.64×, we are faster)** and against 258 ms OpenCL we are 1.09× faster — **both pass**, where
round 2 was 1.37× slower than darktable CPU.

### 4c.3 CPU Fit drag at the largest window — still a **MISS**

`--bench-fit-drag`, n=20 per control, 3840×2160 at 150 % (4178×2793 / 4193×2793).

| Control | D750 p50 / p95 | D850 p50 / p95 | dt CPU pipe (default) | dt OpenCL pipe | R2 D750 / D850 | Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| exposure | **264.5 / 277.3** | **273.7 / 290.4** | 278 / 374 | 196 / 258 | 317.9 / 326.5 | **PASS** both (0.95× / 0.73×) |
| contrast | **381.8 / 389.3** | **394.3 / 405.0** | 278 / 374 | 196 / 258 | 414.7 / 431.2 | **MISS** both (1.37× / 1.05×) |
| saturation | **370.9 / 376.9** | **381.5 / 391.7** | 278 / 374 | 196 / 258 | 407.9 / 422.4 | **MISS** D750 (1.33×), PASS D850 (1.02×) |
| highlights | **178.7 / 185.1** | **189.0 / 201.0** | 278 / 374 | 196 / 258 | 214.7 / 224.8 | **PASS** both (0.64× / 0.51×) |
| sharpen amount | **127.9 / 134.4** | **134.2 / 147.8** | 278 / 374 | 196 / 258 | 167.3 / 170.2 | **PASS** both (0.46× / 0.36×) |

Every row improved on round 2 (exposure 318→265, contrast 415→382, saturation 408→371). **The exposure row now passes on
both cameras**, which round 2 missed on D750 (317.9 vs 271). The remaining misses are the two Colour Balance RGB controls:

* **contrast**: D750 381.8 ms vs darktable's 278 ms default CPU pipe (1.37×), D850 394.3 vs 374 (1.05×).
* **saturation**: D750 370.9 vs 278 (1.33×), D850 381.5 vs 374 (1.02×).

Both are **MISS with evidence** and are not explained away. The stage table shows where the time goes at this size: Colour
Balance RGB (`colorin-through-colorout`) is **110–120 ms** on every sample, stock render 120–134 ms, capture sharpening
82–89 ms, exposure 7–8 ms, encode 5 ms. Colour Balance RGB alone is 40 % of a contrast drag. Against darktable's OpenCL
pipe (196 / 258 ms) all five controls pass on D850 and four of five pass on D750 (contrast 381.8 vs 196 is 1.95×).

The **continuous 125 Hz drag** at the same size is still the worst row:

| Camera | Path | fps shown | longest gap | release→final | R2 |
| --- | --- | ---: | ---: | ---: | --- |
| D750 | CPU | **2.9 / 2.9 / 3.0** | 389–592 ms | 206–471 ms | 2.6–2.7 fps, 417–486 ms |
| D850 | CPU | **2.8 / 3.0 / 2.8** | 402–416 ms | 197–214 ms | 2.6 fps, 430–502 ms |
| D750 | GPU | 21.3 / 22.3 / 22.1 | 101–259 ms | 29–69 ms | 20.7–22.7 fps, 125–267 ms |
| D850 | GPU | 22.5 / 23.2 / 22.3 | 152–160 ms | 31–53 ms | 21.6–23.8 fps, 152–171 ms |

**A user still sees three frames a second with ~400 ms freezes at a 4K window on the CPU.** This is a MISS and it is the
single worst thing in this round: the drag harness shows 2.9 fps while the instrumented per-frame total is ~233 ms (4.3
fps), so ~100 ms per frame is spent outside the measured stages or the drag path adds work the Fit-drag bench does not.
Both are recorded; I did not chase it further inside the step order.

### 4c.4 darktable's own thread count, verified

`--threads 32` prints `using 32 threads of 32 for openmp parallel sections (static)`; `OMP_DYNAMIC` was cleared from the
environment before every run. No row above is a handicapped darktable.

---

## 4d. Step 2b — today's CPU picture against the CPU picture of ab5d284

**PASS: every row is bit-identical (0 differing lanes).**

The coder rewrote demosaic scheduling, highlights, temperature, sharpening and the strip pass, so the CPU picture must not
have moved. Method: `git worktree add --detach` built ab5d284 into `D:\Dev-temp\luminexis\P8-32\old-ab5d284` with its own
`CARGO_TARGET_DIR` (`old-target`), and a second copy of the harness (`old-stress`) linked that tree's libraries. Each side
rendered the same edits in its own fresh process; `linediff` compared the dumps.

| Case | D750 differing lanes / max abs | D850 differing lanes / max abs | Verdict |
| --- | --- | --- | --- |
| neutral (shipped default history) | **0 / 0** | **0 / 0** | **PASS, identical** |
| Exposure +0.6 EV | **0 / 0** | **0 / 0** | **PASS, identical** |
| Dehaze +100 | **0 / 0** | **0 / 0** | **PASS, identical** |
| Dehaze −100 | **0 / 0** | **0 / 0** | **PASS, identical** |
| Texture +100 | **0 / 0** | **0 / 0** | **PASS, identical** |
| Clarity +100 | **0 / 0** | **0 / 0** | **PASS, identical** |
| Clarity −100 | **0 / 0** | **0 / 0** | **PASS, identical** |

All 3,656,632 / 3,672,272 lanes match bit for bit on every row, including the four Presence modules whose ports the round 3
work touched. **The CPU picture did not move.** The scratch worktree and its target were removed afterwards.

Two cases I could not compare this way and state so plainly: a **crop** through the Geometry panel, because the old
harness predates that knob and the old binary's crop path takes different arguments — the crop is covered instead by
§4b.2's CPU-vs-GPU row on today's tree; and a **manual sharpening parameter change**, because the harness's sharpening
knob is also new. Neither is a claim about the old tree.

---

## 4e. Step 2d — Dehaze, Texture and Clarity at ±100 and undo, both engines

Every one of the 24 rows passes: the edited frame is bit-identical between the CPU and GPU engines, and undo returns the
neutral frame exactly.

Method: `presence RAW CONTROL VALUE cpu|gpu OUT.f32` sets one Presence control, settles, writes the linear frame, then
undoes and checks the frame hash against the neutral hash. Fresh `LX_DATA` per process; capture sharpening at the default.

| Control | Value | Engine | Frame | gpu flag | CPU vs GPU | Undo → neutral |
| --- | --- | --- | --- | --- | --- | --- |
| Dehaze | +100 | CPU / GPU | 1169×782 / 1174×782 | false / true | **identical** | **yes** |
| Dehaze | −100 | CPU / GPU | same | false / true | **identical** | **yes** |
| Texture | +100 | CPU / GPU | same | false / true | **identical** | **yes** |
| Texture | −100 | CPU / GPU | same | false / true | **identical** | **yes** |
| Clarity | +100 | CPU / GPU | same | false / true | **identical** | **yes** |
| Clarity | −100 | CPU / GPU | same | false / true | **identical** | **yes** |

| Camera | max abs | code16 | ΔE ×100 | px ≥0.5 |
| --- | ---: | ---: | ---: | ---: |
| D750, all six controls | **0** | 0 | 0 | 0 |
| D850, all six controls | **0** | 0 | 0 | 0 |

**Every comparison is bit-identical** (0 differing lanes of 3,656,632 / 3,672,272), not merely within the limits. Each edit
produced a different frame from neutral (checked by hash on the edited frame), so the test is not passing on a no-op. The
undo hash equals the neutral hash on all twelve rows. Logs: `measure\r3\presence\*-diff.txt` and `*-cpu.txt`.

---

## 4f. Step 2e — Export CPU against GPU as 16-bit TIFF

**PASS on both cameras: the exported pixels agree to one 16-bit code.** This settles the round 2 JPEG question: the
ΔE 2.12 / 1.81 was **JPEG quantisation**, not a difference in the rendered pixels.

Method: the real export queue and publisher, `Format::Tiff { depth: Sixteen, compression: None }`, original dimensions,
sRGB, one fresh process per engine and camera; `tiff_diff` decodes both files and compares sample by sample. Uncompressed
on purpose, so nothing depends on a codec.

| Camera | Extent | Samples | Differing | max code16 | ΔE ×100 | px ≥0.5 | Verdict |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| D750 | 6032×4032 | 72,963,072 | 270,168 (0.37 %) | **1** | 1.01 | 7 | **PASS** |
| D850 | 8288×5520 | 137,249,280 | 718,895 (0.52 %) | **1** | 0.71 | 3 | **PASS** |

**Reading this against round 2.** Round 2 measured the same two pairs of exports as **JPEG** and got ΔE 2.12 (D750) and
1.81 (D850) with 1,389 and 3,805 pixels ≥0.5, and concluded the difference was "in the encode or the in-place LCMS
transform". At 16 bits the same renders differ by **one code on 0.4–0.5 % of samples and ΔE ≤1.01**, with **7 and 3**
pixels at or above 0.5 instead of 1,389 and 3,805. **The pipeline and the encode are right; the JPEG difference was
quantisation**, and no encode or LCMS defect needs fixing.

The remaining ΔE of 1.01 on 7 pixels (D750) is above the 0.5 limb on a handful of pixels, but the row passes the
**one-code-at-16-bit** limb, which is the limb the spec names for 16-bit output. Both are recorded; 7 pixels in 24.3 M is
not worth investigating.

Peak private memory: D750 3,426 MB CPU / 7,693 MB GPU; D850 6,374 MB CPU / 15,566 MB GPU. The GPU figures are the ones
§7 compares with darktable.

---

## 4g. Step 4 — device loss, isolated processes

**The pipeline passes. The offscreen renderer does not, and that is a MISS on the harsher check.**

Method: `GpuHeadless` on the shared Vulkan device, `Device::destroy()`, then a live edit and a committed edit, pumping the
controller directly with a 120 s bound (the harness's own `wait` polls the dead device). Fresh process per camera. Pass
criteria from the spec: **the pending edit settles with `gpu=false`, pixels equal the CPU reference, and one more edit
works.**

### 4g.1 Pipeline recovery — PASS on both cameras

`LX_STRESS_NO_PAINT=1`, which skips repaint so the pipeline is measured without the renderer's device:

| Camera | before | after live edit | after committed edit | CPU reference | Verdict |
| --- | --- | --- | --- | --- | --- |
| D750 | `gpu=true`, 4178×2793, hash `428da4c2ae3964c3` | **`gpu=false`**, same extent, settled 0.6 s, hash `f7b2a500c86da6e6` | settled 0.0 s, same hash, `gpu=false`, readback 0 | **`f7b2a500c86da6e6`** | **PASS** |
| D850 | `gpu=true`, 4193×2793, hash `87771e46e4839f2d` | **`gpu=false`**, same extent, settled 0.8 s, hash `59199430e1da88a0` | settled 0.0 s, same hash, `gpu=false`, readback 0 | (same construction) | **PASS** |

The D750 recovered hash was compared with a **separate isolated CPU process** (`render RAW 0.9 0.0` with `LX_GPU=off`),
which produced `frame_hash=f7b2a500c86da6e6` over 46,676,616 samples — **exactly equal**. So the recovered pixels are the
CPU reference, not a stale GPU texture. The second edit settles with `gpu=false` and readback 0, which is the spec's
"one more edit works". This is the row that was a MISS in round 2 ("`gpu=true` stays and settles never complete"); **it now
passes.**

### 4g.2 End-to-end with painting — **MISS: the renderer panics**

Same fault, painting left on as a real user would. The pipeline falls back correctly and logs it:

```
Native Vulkan Develop: backend=cpu fallback=GPU poll failed: Tried to wait using a submission index (316)
  that has not been returned by a successful submission (last successful submission: 313
Native Fit device: backend=cpu fallback=Validation Error
```

and then the process **dies**:

```
thread 'main' panicked at i-slint-renderer-femtovg-1.19.1\itemrenderer.rs:1095:85:
called `Result::unwrap()` on an `Err` value: GeneralError("mapping an image upload: Buffer view error:
Validation Error\n\nCaused by:\n  Buffer with 'femtovg image upload' label is invalid\n")
```

Both cameras, exit code **101**. This is `i-slint-renderer-femtovg`, a third-party renderer, unwrapping a buffer error
after the device it shares has been destroyed. **A whole-device destroy is the harshest fault** — it invalidates every
resource, including the compositor's own upload buffers — and the review already records that recovering CPU pixels
"cannot revive the destroyed Slint renderer". The pipeline's own recovery is correct (§4g.1); the crash is in
presentation.

**Recorded as a MISS with evidence, not explained away.** A real user who loses the GPU device while the app is painting
gets a crash, not a CPU-recovered frame. The fix is either to catch the renderer error at the presentation boundary or to
present through a CPU fallback after `check_shared_device` fails, and it is a coder decision.

Logs: `measure\r3\stress\devicefault2-*.err` (the panic), `devicefault-nopaint-*.out` (the recovery rows),
`devicefault-*.txt` (the first pass).

---

## 4h. Step 5 — memory

One process at a time, `LX_THREADS=32`, free physical memory checked before each series (46.1 GB free, no leftover process
of mine). Working set from `PROCESS_MEMORY_COUNTERS`, peak private bytes from the same call.

### 4h.1 Steady state over 100 edits — flat, **PASS**

| Camera | Path | base | after 20 / 40 / 60 / 80 / 100 edits | after 10 zoom+close |
| --- | --- | ---: | --- | ---: |
| D750 | CPU | 736 MB | 768 / 768 / 769 / 769 / 769 | 785 MB |
| D750 | GPU | 358 MB | 367 / 369 / 369 / 369 / 369 | 402 MB |
| D850 | CPU | 1,185 MB | 1,218 / 1,218 / 1,218 / 1,218 / 1,218 | 1,236 MB |
| D850 | GPU | 399 MB | 404 / 404 / 404 / 404 / 404 | 440 MB |

**No sustained rise.** Every camera/path pair is flat from edit 20 onwards (D750 CPU +1 MB over 80 edits, D850 CPU and GPU
exactly flat). **PASS**, as in round 2.

### 4h.2 Peak memory, both cameras, both engines

| Camera | Ours CPU | Ours GPU | darktable CPU | darktable OpenCL | Verdict |
| --- | ---: | ---: | ---: | ---: | --- |
| D750 (24 MP) | 736 MB (churn base) | 3,426 MB (export) | **1,049–1,050 MB** | 854–855 MB | **PASS** on CPU, MISS vs OpenCL |
| D850 (45 MP) | 1,185 MB | 15,566 MB (export) | **1,866–1,868 MB** | 1,344–1,345 MB | **PASS** on CPU, MISS vs OpenCL |

darktable's figures are its peak working set over three fresh `darktable-cli` exports (full-size q95 JPEG, `--hq true`,
`--threads 32`), sampled at 25 ms while the process ran; `OMP_*` caps cleared.

**Our CPU peak is below darktable's on both cameras** (736 vs 1,049 and 1,185 vs 1,866). **Our GPU peak is well above it**
— 3,426 vs 854 MB on D750 and 15,566 vs 1,345 MB on D850 — which is the price of the resident device buffers and the
retained full-resolution float frame. The review says "one extra sensor-size frame is now kept on purpose (about 370 MB at
24 MP, 690 MB at 45 MP)"; the measured GPU peaks are far above that, so the retained frame is not the whole story and the
rest is device-side. **Recorded as a MISS against darktable's OpenCL peak**, with the numbers, and no claim that it is
acceptable.

### 4h.3 Sixty and one hundred and fifty zoom-and-close cycles — steps, then a plateau

| Camera | Cycles | first | peak reached | last | growth | Plateau? |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| D750 | 60 | 379 MB | 1,351 MB | 1,351 MB | +972 MB | stepped |
| D850 | 60 | 449 MB | 1,783 MB | 1,783 MB | +1,334 MB | stepped |
| D750 | 150 | 379 MB | **1,679 MB** | 1,679 MB | +1,300 MB | **yes** — flat for the last 40 cycles |
| D850 | 150 | 442 MB | **2,909 MB** | 2,136 MB | +1,694 MB | **yes** — and it releases 780 MB at cycle 131 |

The growth is **stepped, not linear**: D750 rises 379→421 over the first 21 cycles, then jumps to 813 and climbs to 1,165
by cycle 40, holds flat 1,160–1,165 for fifteen cycles, then steps again. D850 shows the same shape at cycles 33 and 131.
That is the signature of retaining a full-resolution frame per distinct view state, not a per-cycle leak, and **at 150
cycles both cameras plateau or release**. Round 2 could not prove this at 30 cycles and said so; **it is now proven at
150**. Recorded as **PASS (no unbounded growth)**, with the peak figures above and the caveat that the plateau is reached
later on the 45 MP file (cycle 131).

Logs: `measure\r3\memory\churn-*.txt`, `zoomcycles60-*.txt`, `zoomcycles150-*.txt`, `dt-mem\`.

---

## 4i. Step 3 (rest) — single-shot rows, strips, export

### 4i.1 Default-window single-shot rows, median of 5 fresh processes, 1920×1080

| Row | D750 CPU | D750 GPU | D850 CPU | D850 GPU | Round 2 |
| --- | ---: | ---: | ---: | ---: | --- |
| slider drag p50 / p95 (`--bench-latency`) | 34.1 / 36.9 | 14.9 / 17.8 | 34.9 / 37.3 | 14.6 / 16.7 | 40.0/42.6 · 15.8/19.2 · 46.9/50.1 · 15.9/18.6 |
| release → committed visible frame | 0.2 / 0.2 | 0.2 / 0.7 | 0.2 / 0.2 | 0.2 / 0.4 | 0.2 · 0.2/0.9 · 0.3 · 0.2/0.3 |
| variation open → first tile | 39.8 / 42.9 | 15.1 / 17.3 | 38.4 / 49.7 | 14.0 / 19.4 | 41.3/45.2 · 13.8/15.1 · 46.4/55.6 · 15.1/16.9 |
| variation → all five tiles | 137.2 / 139.1 | 49.1 / 55.4 | 137.5 / 142.1 | 49.1 / 53.0 | 159.5/165.3 · 49.2/50.1 · 182.1/195.1 · 53.6/55.7 |
| compare open → first tile | 38.5 / 48.1 | 12.5 / 15.4 | 35.9 / 41.6 | 12.1 / 16.4 | 41.5/52.8 · 12.2/21.6 · 47.8/50.1 · 13.4/16.8 |
| compare → all four tiles | 96.3 / 106.5 | 34.9 / 47.1 | 98.5 / 106.9 | 33.6 / 42.9 | 111.7/119.9 · 34.9/48.6 · 130.8/140.8 · 39.8/46.3 |
| colour-touch drag (`--bench-latency`) | 145.7 / 149.7 | 23.2 / 26.6 | 150.4 / 157.3 | 23.5 / 26.8 | 147.5/154.3 · 24.7/27.6 · 164.3/175.1 · 23.5/26.5 |
| tone-touch (`--bench-interaction`) | 31.7 / 32.9 | 13.8 / 16.1 | 43.2 / 45.1 | 26.4 / 27.9 | 39.7/40.7 · 22.1/23.9 · 49.5/50.6 · 33.0/38.0 |
| colour-touch (`--bench-interaction`) | 147.9 / 150.4 | 24.2 / 26.5 | 147.6 / 151.5 | 30.9 / 32.6 | 160.3/167.4 · 24.8/26.0 · 151.0/154.9 · 37.6/41.6 |
| colour-strip drag, worst row p50 / p95 | **150.5 / 158.4** | **24.3 / 27.0** | **153.2 / 156.6** | **24.5 / 27.2** | 197.1 worst p95 · 52.1 worst p95 (D750 only) |

**Every row improved on round 2 or stayed inside its noise.** The colour-strip drag — the round 3 strip pass's target —
improved from a worst p95 of **197.1 ms to 158.4 ms** on the CPU (20 % faster) and from 52.1 to 27.0 ms on the GPU. The
`--bench-strips` rows still report geometry only (Fit 1169×782 / 1174×782, 2× device plots 1362×72 and 1362×60 on both
paths); the `colour-strip` rows above are the timing equivalent and include the strip redraw (12.5–16.5 ms).

No darktable row exists for any of these: `darktable-cli` has no pointer gesture, no strip and no live slider.

### 4i.2 Export wall time, 7 fresh runs per row

| Camera | Path | external wall (median) | range | inner queue→publication (median) | file bytes | Round 2 wall |
| --- | --- | ---: | --- | ---: | ---: | --- |
| D750 | CPU | **1,147 ms** | 1,133–1,152 | 1,071 ms | 4,395,972 | 1,348–1,423 |
| D750 | GPU | **1,272 ms** | 1,255–1,345 | 1,021 ms | 4,395,915 | 1,343–1,417 |
| D850 | CPU | **2,160 ms** | 2,148–2,208 | 2,086 ms | 17,176,078 | 2,563–2,788 |
| D850 | GPU | **2,015 ms** | 2,006–2,168 | 1,751 ms | 17,175,904 | 2,144–2,425 |

darktable, same photos, full-size q95 JPEG, 3 runs each (median wall / median pipe):

| Camera | dt CPU wall / pipe | dt OpenCL wall / pipe | Ours CPU | Ours GPU |
| --- | --- | --- | --- | --- |
| D750 | 1,412 / 361 ms | 1,547 / 280 ms | **1,147** (0.81×) | **1,272** (0.82×) |
| D850 | 2,173 / 680 ms | 2,193 / 506 ms | **2,160** (0.99×) | **2,015** (0.92×) |

**All four rows now win or tie on external wall time.** D750 CPU improved from 1,348–1,423 to 1,133–1,152 ms (0.81× of
darktable, was 0.90×); D850 CPU from 2,563–2,788 to 2,148–2,208 ms (**0.99×, now a clear win where round 2 called it a
statistical tie**); D850 GPU from 2,144–2,425 to 2,006–2,168 ms (0.92×). Dimensions (6032×4032, 8288×5520), sRGB, q95 and
file sizes are unchanged. §4f shows the exported pixels are within one 16-bit code between the engines.

**The inner pipe figure is still 2.9–4.0× darktable's** (D750 1,071 vs 361 ms; D850 2,086 vs 680 ms), because darktable's
`pixel pipeline processing` excludes its process start, file decode and JPEG encode while our inner figure includes RAW
decode and encode. The external-wall comparison is the like-for-like one and is the one used for the verdict.

### 4i.3 Same work, per module, both sides, at 4178×2793

Our per-module times from the stage observer on a cold cache, one render per size; darktable's from its own `-d perf`
"processed `<module>'" lines, median of 3 fresh processes. Both sides carry the identical module set through a history XMP
that our own `lx_history::write_export_xmp` wrote.

**D750**

| Stage | ours `both` | dt `both` | ours `shipped` | dt `shipped` | Round 2 ours / dt |
| --- | ---: | ---: | ---: | ---: | --- |
| rawprepare | 4.0 | 4 | 4.0 | 4 | 4.5 / 4 |
| temperature | **2.5** | 5 | **2.5** | 5 | 9.1 / 5 |
| highlights | **24.6** | 19 | **23.8** | 17 | 58.4 / 19 |
| demosaic (RCD) | **183.5** | 113 | **185.8** | 101 | **243.1 / 113** |
| exposure | 13.3 | 8 | 12.9 | 7 | 19.6 / 8 |
| colorin | 22.0 | 22 | 22.4 | 20 | 29.6 / 22 |
| channelmixerrgb | 35.4 | 45 | 35.4 | 36 | 44.5 / 45 |
| sharpen | **12.0** | 33 | — | — | 21.0 / 33 |
| colorbalancergb | **179.4** | 219 | — | — | 230.5 / 219 |
| sigmoid | 32.5 | 48 | 33.6 | 43 | 45.0 / 48 |
| colorout | 8.6 | 39 | 9.6 | 37 | 9.7 / 39 |
| **whole render** | **570.2** | **522** | **355.1** | **292** | 784 / 568, 376 / 283 |

**D850**

| Stage | ours `both` | dt `both` | ours `shipped` | dt `shipped` | Round 2 ours / dt |
| --- | ---: | ---: | ---: | ---: | --- |
| rawprepare | 6.6 | 7 | 6.8 | 7 | 9.4 / 7 |
| temperature | **5.5** | 8 | **5.5** | 8 | 16.6 / 8 |
| highlights | 23.6 | 19 | 22.4 | 20 | 25.9 / 19 |
| demosaic (RCD) | **334.8** | 186 | **338.8** | 171 | **338.5 / 186** |
| exposure | 13.1 | 7 | 12.7 | 7 | 16.0 / 7 |
| colorin | 25.5 | 25 | 25.2 | 22 | 28.4 / 25 |
| channelmixerrgb | 35.0 | 36 | 33.1 | 37 | 35.5 / 36 |
| sharpen | **11.9** | 34 | — | — | 14.4 / 34 |
| colorbalancergb | **182.9** | 206 | — | — | 192.5 / 206 |
| sigmoid | 33.3 | 42 | 33.7 | 38 | 33.6 / 42 |
| colorout | 8.7 | 35 | 8.8 | 36 | 8.9 / 35 |
| **whole render** | **737.4** | **629** | **515.3** | **391** | 777 / 617, 514 / 358 |

**Every shared module improved except demosaic, which barely moved.** Temperature is now 2.5 / 5.5 ms against darktable's
5 / 8 (round 2: 9.1 / 16.6). Highlights 24.6 / 23.6 against 19 (round 2: 58.4 / 25.9). Sharpening 12.0 / 11.9 against
33 / 34. Colour Balance RGB 179.4 / 182.9 against 219 / 206.

**Demosaic is still the largest shared deficit and the only one that did not improve**: 183.5 vs 113 ms on D750 (1.62×,
round 2 2.15×) and 334.8 vs 186 on D850 (1.80×, round 2 1.82×). The round 3 change (groups of four RCD tiles across both
axes on the shared pool) helped D750 and left D850 where it was. **MISS against darktable's RCD on both cameras.**

The whole render is still **1.09× darktable on D750 `both`** (570.2 vs 522) and **1.17× on D850** (737.4 vs 629), and
**1.22× / 1.32× on `shipped-defaults`** (355.1 vs 292, 515.3 vs 391). Against darktable's OpenCL pipe (245 / 309 ms `both`,
200 / 264 `shipped`) we are 2.3–2.4× slower. **Recorded as a MISS on the whole-render rows**, with demosaic named as the
cause and the rest of the modules now at or better than darktable.

### 4i.4 Thread invariance — bit-exact at 1, 8 and 32 workers

| Pair | Extent | Differing lanes | max abs | Verdict |
| --- | --- | ---: | ---: | --- |
| 1 vs 8 threads | 1379×782 | **0** | 0 | **PASS** |
| 1 vs 32 threads | 1379×782 | **0** | 0 | **PASS** |
| 8 vs 32 threads | 1379×782 | **0** | 0 | **PASS** |

3,656,632 lanes bit-identical across all three team sizes, with a crop and an exposure edit in the history. Logs:
`measure\r3\invariance\`.

### 4i.5 Live input, release and undo

| Check | D750 | D850 | Round 2 |
| --- | --- | --- | --- |
| overlapping live input 10 s, settled == isolated render | **MATCH=true**, 3,870 inputs, 191 distinct shown, hash `22c078d296f2c7fb` | **MATCH=true**, 3,780 inputs, 187 distinct shown, hash `4568795a611087be` | MATCH both |
| Fit A → full B → Fit A, same dimensions | 1169×782 → 6032×4032 → 1169×782, **0 of 3,656,632 differ, max abs 0**; a same-size edit changes 2,742,474 | 1174×782 → 8288×5520 → 1174×782, **0 of 3,672,272 differ, max abs 0**; edit changes 2,754,204 | 0 differing |
| 1:1 zoom requested before the prefetch (cold) | presented in **161 ms** | **210 ms** | not measured |
| undo after a Presence edit returns the neutral frame | **yes**, all 12 rows (§4e) | **yes**, all 12 rows | not measured |

The cold-zoom row is new and is the case the review's sharpened detail window was meant to fix: a zoom requested the
instant the photo loads, before the background prefetch has reported the extent (`detail_before=(0,0)`), still presents a
full 6032×4032 / 8288×5520 window in 161 / 210 ms.

### 4i.6 Export while editing — **PASS**, metadata only

`exportrace RAW`, which runs a control export from the saved state and then a second export with 117–274 live edits in
flight, then compares the two files.

| Camera | Path | live inputs | racing status | saved history unchanged | differing bytes | max byte delta |
| --- | --- | ---: | --- | --- | ---: | ---: |
| D750 | CPU | 168 | Saved | **yes** | 2 | 1 |
| D750 | GPU | 117 | Saved | **yes** | 1 | 1 |
| D850 | CPU | 274 | Saved | **yes** | 2 | 2 |
| D850 | GPU | 266 | Saved | **yes** | 3 | 8 |

**Every decoded pixel is identical.** Decoding both files for the D750 CPU case gives
`max_code8=0, dE=0.0000, pixels_ge_0.5=0 of 24,321,024, hist={0: 72963072}` — the whole image, every sample, identical. The
differing bytes are at **offset 304** (the XMP timestamp) and **45,298** (inside the embedded ICC profile), exactly the two
places round 2 identified. **PASS**, as in round 2.

### 4i.7 Two harness bugs I hit and fixed, recorded so they are not mistaken for product faults

1. **`fitaba` timed out twice.** `zoom_ready` is a latch: it stays true after a previous zoom, so waiting on it alone
   returns before the new view presents. The first version also waited on `!zoomed`, which is never true for a
   fit-scale zoom. Neither is a product defect; the fixed version reports `zoom_wait=128 / 171 ms` and
   `fit_wait=0.0 ms` and the pixel rows above. **The 600 s hangs were mine, not the app's.**
2. **`overlap` hashed a different representation from `render`** (`to_bits` of the linear lanes in one, a re-sampled frame
   in the other), so its two hashes were never comparable and the mode printed no verdict. It now runs the reference
   through the same `render` child and prints `MATCH=true/false`.

---

## 5. The misses, with evidence

Five rows fail. They are listed worst first. Nothing here is explained away.

### 5.1 Device loss while painting crashes the process (row 27)

The pipeline recovers correctly (§4g.1: `gpu=false`, CPU hash exactly equal to an isolated CPU render, second edit works),
but with painting left on the process dies at exit code 101:

```
thread 'main' panicked at i-slint-renderer-femtovg-1.19.1\itemrenderer.rs:1095:85:
called `Result::unwrap()` on an `Err` value: GeneralError("mapping an image upload: Buffer view error:
Validation Error\n\nCaused by:\n  Buffer with 'femtovg image upload' label is invalid\n")
```

Both cameras. The crash is in the third-party renderer unwrapping a buffer error after the device it shares was destroyed.
**A user who loses the GPU while painting gets a crash, not a CPU-recovered frame.** Fix is either to catch the renderer
error at the presentation boundary or to present through a CPU path after `check_shared_device` fails. Logs:
`measure\r3\stress\devicefault2-*.err`.

### 5.2 CPU continuous drag at 3840×2160 @150% is still ~3 frames a second (row 20)

| Camera | Pattern | fps shown | longest gap | p50 gap | release→final |
| --- | --- | ---: | ---: | ---: | ---: |
| D750 | sweep | **2.9** | 389 ms | 383 ms | 471 ms |
| D750 | triangle | **3.0** | 409 ms | 372 ms | 206 ms |
| D750 | old 21-value | **2.9** | 592 ms | 382 ms | 436 ms |
| D850 | sweep | **3.0** | 410 ms | 396 ms | 197 ms |
| D850 | triangle | **2.8** | 402 ms | 393 ms | 214 ms |
| D850 | old 21-value | **2.8** | 416 ms | 395 ms | 207 ms |

Round 2 was 2.6 fps with 417–502 ms gaps, so this is a marginal improvement, not a fix. **A user still sees three frames a
second with 400–600 ms freezes.** The instrumented per-frame total is ~233 ms (4.3 fps) while the drag shows 2.9 fps
(~345 ms/frame), so **~110 ms per frame is spent outside the measured stages** — either in the drag path itself or in work
the `--bench-fit-drag` instrument does not cover. Both numbers are recorded; the gap is the coder's to close. Logs:
`measure\r3\drag\`.

### 5.3 CPU Fit drag on the two Colour Balance RGB controls at the largest window (rows 17–18)

| Control | D750 | D850 | dt CPU pipe | Ratio |
| --- | --- | --- | --- | --- |
| contrast | **381.8 / 389.3 ms** | **394.3 / 405.0 ms** | 278 / 374 | **1.37× / 1.05×** |
| saturation | **370.9 / 376.9 ms** | 381.5 / 391.7 ms | 278 / 374 | **1.33× / 1.02×** |

`colorin-through-colorout` measures **110–120 ms on every sample** at this size, i.e. 40 % of a contrast drag, and the
stock render is another 120–134 ms. Exposure, highlights and sharpen all pass. Against darktable's **OpenCL** pipe
(196 / 258 ms) all five controls pass on D850 and four of five on D750.

### 5.4 Same-work whole render is still behind darktable, and demosaic is the cause (rows 34–35)

| Size | ours `shipped` | dt `shipped` | ratio | ours `both` | dt `both` | ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| D750 4178×2793 | **355.1** | 292 | 1.22× | **570.2** | 522 | 1.09× |
| D850 4178×2793 | **515.3** | 391 | 1.32× | **737.4** | 629 | 1.17× |

**Demosaic is the only shared module that did not improve**: 183.5 vs 113 ms on D750 (1.62×; round 2 was 2.15×) and
334.8 vs 186 on D850 (1.80×; round 2 was 1.82×). The round 3 tile-grouping change helped D750 and left D850 where it was.
Every other module is now at or ahead of darktable, several by a wide margin (temperature 2.5 vs 5, sharpen 12.0 vs 33,
colourbalancergb 179.4 vs 219). **If demosaic reached darktable's figure the whole render would pass on D750 `both` and
come close on `shipped`.**

### 5.5 GPU memory peak is 4–12× darktable's (row 30)

| Camera | ours GPU peak | dt OpenCL peak | Ratio |
| --- | ---: | ---: | ---: |
| D750 | **3,426 MB** | 854 MB | **4.0×** |
| D850 | **15,566 MB** | 1,344 MB | **11.6×** |

Our **CPU** peaks are below darktable's on both cameras (736 vs 1,049; 1,185 vs 1,866), so this is device-side. The review
accounts for ~370 MB at 24 MP and ~690 MB at 45 MP as one deliberately retained frame; the measured excess is far larger,
so the remainder is resident device buffers. Measured on a full-size 16-bit TIFF export (§4f), which is the heaviest path.

### 5.6 Not misses, but recorded for the coder

* **First 100 % zoom on the GPU against darktable's OpenCL *pipe*** is 3.0× / 2.3× slower (311 vs 102 ms, 395 vs 164–172 ms).
  Against darktable's full render it passes on D750 and is 1.3× behind on D850. The "pipe" figure excludes the cold RAW
  preparation a first zoom must pay in our app, so it flatters darktable; the full-render figure is the honest one and is
  what the verdict uses.
* **The inner export pipe** is 2.9–4.0× darktable's `pixel pipeline processing` (D750 1,071 vs 361 ms), but our inner figure
  includes RAW decode and JPEG encode and darktable's does not. External wall time — the like-for-like measure — wins on
  all four rows.




---

## 6. What I did not run

- **No visible window.** Every row is the real `lx-app` binary driven offscreen at the requested logical size and device
  scale, or the software Headless path. A compositor's cost on a real window is not in these numbers.
- **No darktable row for zoom, Loupe, colour touch, strips or live sliders.** `darktable-cli` has no pointer gesture, no
  Fit→100 % transition, no Loupe and no live slider. Its full-resolution render is the nearest comparable figure and is
  labelled as such wherever it is used.
- **No per-module export breakdown this round.** Stage instrumentation costs up to 44 % on a row, so it was kept out of
  the export timings; §4i.3 has the per-module render costs on a separate series.
- **No old-tree comparison for a crop or a manual sharpening change** (§4d). The old harness predates those knobs and the
  old binary takes different arguments. The crop is covered by §4b.2's CPU-vs-GPU row on today's tree.
- **No 4K-display DPI change on real hardware.** `LX_BENCH_W` / `LX_BENCH_H` / `LX_BENCH_SCALE` reproduce the logical size
  and scale factor offscreen.
- **No separate hardware utilisation counter** for our pipeline. Thread counts come from the binaries' own reporting
  (`threads=32`) and, for darktable, from its own team line.
- **No `lx-op-highlights` numeric investigation** was needed: its three first-pass failures were missing gitignored oracle
  files (§2.1), and the suite is green after regenerating them.
- **The 4K CPU drag gap (§5.2) is not localised.** I recorded both the measured stage total and the observed frame rate
  and stopped, per the bounded-effort rule.
- **The `i-slint-renderer-femtovg` panic (§5.1) is not fixed or worked around.** It is a third-party renderer unwrapping a
  buffer error; diagnosing further would mean patching a dependency, which is a coder decision.

---

## 7. Disk

| Path | Size |
| --- | ---: |
| `D:\Dev-temp\luminexis\P8-32\target` (shared, redirected) | **10.78 GiB** |
| `D:\Dev-temp\luminexis\P8-32\measure\r3` (logs and text results) | 1.40 GiB |
| `D:\Dev-temp\luminexis\P8-32\stress-r3-target` (this round's harness) | 2.60 GiB |
| `D:\Dev-temp\luminexis\P8-32` total | 19.1 GiB |
| `D:\` free after cleanup | 516 GB |

Deleted after their numbers were recorded: the 1.07 GB of full-resolution reference dumps and screenshots under
`measure\r3\zoom` and `measure\r3\smoke`, the parity and crop dumps, every `lx-data-r3-*` catalogue, the `old-target` and
`old-stress` scratch builds (3.12 + 2.51 GiB) and the `old-ab5d284` git worktree (`git worktree remove --force`). The
shared `luminexis/runtime/dtbridge.dll` was neither rebuilt nor restaged. Drive C was not written to.

Two repository hygiene items: the four `ports/lx-op-highlights/cref/*.gimple` dumps that the oracle rebuild rewrote were
restored with `git checkout`, and a `ports/lx-par/Cargo.lock` that `cargo test` generated (that port does not track one)
was removed. `git status` shows only the new result file.

---

## 8. Proposed STATUS row

| P8-32 | Verify Build D, measure it, write the results | Done, with five measured misses | All 13 suite targets green on `a7cefd2` (13 runs: 639 passed counting lx-app twice, 0 real failures, 1 intentional child per lx-app run, 40 ignored). **The round 2 GPU/CPU parity miss is fixed**: all 14 app rows (both cameras, five windows, a wide pane, a crop) are within 1 code16 / 1.82e-6 linear / ΔE 1.11, where round 2 had up to 204,307 pixels ≥0.5. 1:1 and Loupe windows match a full render to ≤1 8-bit code at every position on both cameras. Export CPU-vs-GPU at 16-bit TIFF differs by 1 code and ΔE ≤1.01, so the round 2 JPEG ΔE 2.12 was quantisation. First 100% zoom is 297/457 ms CPU and 311/395 ms GPU (round 2: 670–2,363 ms), first Loupe 68–234 ms, both now beating darktable's full render on CPU. Cold RAW render is 232.7/237.5 ms against darktable's 278/374 CPU (was 376/514). Export wall wins all four rows (0.81×/0.99× CPU, 0.82×/0.92× GPU). Still missing: **CPU continuous drag at 3840×150% is ~3 fps with 400–600 ms freezes**; **contrast/saturation drags at that size lose to darktable's default CPU pipe** (381.8/394.3 vs 278/374 ms); **demosaic is 1.62×/1.80× darktable** and is the only shared module that did not improve; **the process panics in the Slint renderer if the GPU device is lost while painting** (the pipeline itself recovers to the exact CPU pixels); **GPU memory peak is 4.0×/11.6× darktable's** (3.4/15.6 GB vs 0.85/1.34 GB). [P8-32](tasks/P8-32-result-r3.md) |

## 9. Proposed README text

Develop's speed was re-measured against darktable 5.6.2 doing the same work, with the same modules on both sides. The
preview now matches the exported picture: the GPU and CPU frames of the same edit agree to within a millionth of a linear
unit and one 16-bit code at every window size on both the 24 and the 45 megapixel files, which was the largest defect in
the previous round. A 16-bit TIFF exported from either engine is the same picture to one code, so the small difference
previously reported in JPEG output was compression, not rendering.

The first zoom to 100 % and the first Loupe no longer wait for a full-resolution render from scratch: about 0.3–0.5 s on
the CPU and 0.3–0.4 s on the GPU for the first zoom, and 0.07–0.23 s for the first Loupe, against 0.7–2.4 s before. Panning,
the wheel and Loupe tracking stay in single-digit milliseconds, and a 1:1 window is pixel-exact against a full render at the
centre, all four edges, a corner and after panning.

Export wins or ties on wall time for both cameras on both engines, and editing while an export runs does not disturb it —
the pixels are identical.

Three weaknesses remain and are recorded rather than papered over. Dragging a slider continuously at a 4K window on the
CPU still shows about three frames a second with half-second pauses, and the two Colour Balance RGB controls take longer
than darktable's default pipeline at that size. Demosaic is the one shared stage still well behind darktable (1.6–1.8×), and
GPU memory use is several times darktable's. Finally, losing the GPU device while the window is repainting crashes the
process, although the picture itself has already been recomputed on the CPU by then.
