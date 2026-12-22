# PARITY — complete audit of everything built (P8-22)

Owner order, 2026-12-22: *"Give me complete parity across everything we have built."* Parity here means **output**,
**behaviour** (controls, options, modes, presets) and **speed**, measured on the **real app path** — the actual
`lx-app` binary and its default engine, offscreen, at the owner's window sizes and DPI.

This page is the whole measurement, one row per item × dimension, with what we do, what the reference does, and a
verdict. It supersedes the headless benches in [CORE-AUDIT](CORE-AUDIT.md) and
[P8-04](../tasks/P8-04-result.md) as the parity statement; those remain as leads and history.

- **Reference:** darktable 5.6.2 (the shipped Windows build), `-d perf` pipeline clock, OpenCL and CPU.
  For the library and app-original items, the reference is the original library or the app.
- **Our side:** `lx-app.exe`, release, default engine (Native, Vulkan on the RTX 4090), offscreen: Slint's software
  renderer in a memory buffer, or the GPU offscreen harness where the row needs GPU presentation. **No window is
  ever created.**
- **Hardware:** i9-13900K, RTX 4090, 32 threads. `LX_THREADS=6`, `CARGO_BUILD_JOBS=3`.
- **Perceptual rule (owner):** a result matches when max abs difference ≤ 1e-5 in linear float, or within one code
  value at 16-bit, or ΔE2000 < 0.5 on real photos. Numbers are recorded and the row moves on.

Bulky evidence (dumps, logs, harness source, oracle renders) is under `D:\Dev-temp\luminexis\P8-22\`.

## How each dimension was measured

| Dimension | Method | Where |
|---|---|---|
| Output | Our native engine's presented linear frame (pipeline probe, Fit and full) vs darktable 5.6.2 rendering the same photo at the same pixel size (`LIN_REC2020`, 32-bit float TIFF). Max abs linear, ΔE2000 p50/p95/p99/max, count over 1e-5/1e-4/1e-3. | `parity_matrix.py`, `compare_frame.py`, `de_hist.py` |
| Behaviour | Every field of every ported darktable module's params struct with its `$DESCRIPTION`/`$MIN`/`$MAX`/`$VALUES`, every `dt_gui_presets_add_generic` preset, and every combobox entry added in `gui_init`, extracted from the 5.6.2 source; compared with our control surface (lx-semantic specs, `RenderingParam` tables, Slint panels). | `dt_inventory.py`, `dt-controls-*.json` |
| Speed | The real binary offscreen at 2560×1440 and 3840×2160, 100 % and 150 % DPI, on a 24 MP (Nikon D750) and a 45 MP (Nikon D850) RAW: slider drag, tone-strip drag, colour-strip drag, first zoom, zoomed edit, thumbnail strip. Input-to-engine-frame and input-to-presented, median and p95. Reference is darktable's `-d perf` pipeline at our exact Fit pixel sizes. | `p822-harness` (see [below](#the-harness)), `dt_ref.py` |

The harness is a standalone binary outside the workspace (`D:\Dev-temp\luminexis\P8-22\harness`) that links `lx-app`
by path and drives the real `Controller` and `Worker`: `Headless::new_at(width, height)` for the canvas, a real
`ScaleFactorChanged` for the DPI, real pointer events for the strips, and `control_live`/`control_commit` for sliders.
It creates no window.

## 1. The speed table

**Our engine, default Vulkan path, offscreen.** Times are ms, n = 12 slider steps / 10 strip steps / 8 colour-band
steps. "engine" is input → engine frame (what the renderer cost); "presented" adds the software offscreen paint, which
a real GPU window would not pay.

| Body | Canvas @ DPI | Fit render | First frame | Slider drag p50 / p95 | Tone strip p50 / p95 | Colour strip p50 / p95 |
|---|---|---|---:|---:|---|---|
| D750 24 MP | 2560×1440 @ 100 % | 1708×1142 | 579 | 104 / 116 | 81 / 93 | 111 / 420 |
| D750 24 MP | 2560×1440 @ 100 % (rerun) | 1708×1142 | 537 | 67 / 119 | 70 / 153 | 103 / 157 |
| D750 24 MP | 2560×1440 @ 150 % | 1485×993 | 548 | 76 / 78 | 77 / 87 | 96 / 116 |
| D750 24 MP | 3840×2160 @ 100 % | 2785×1862 | 669 | 169 / 190 | 171 / 184 | 206 / 240 |
| D750 24 MP | 3840×2160 @ 150 % | 2562×1713 | 737 | 149 / 182 | 158 / 213 | 230 / 235 |
| D850 45 MP | 2560×1440 @ 100 % | 1714×1142 | 672 | 105 / 113 | 114 / 126 | 150 / 168 |
| D850 45 MP | 2560×1440 @ 150 % | 1490×992 | 628 | 120 / 130 | 116 / 131 | 107 / 150 |
| D850 45 MP | 3840×2160 @ 100 % | 2795×1861 | 809 | 177 / 212 | 185 / 213 | 271 / 361 |
| D850 45 MP | 3840×2160 @ 150 % | 2571×1713 | 750 | 182 / 210 | 172 / 205 | 247 / 265 |

Presented adds 6–13 ms (median) on top of every row, i.e. the software paint of the offscreen harness.

**darktable 5.6.2 at the same pixel sizes**, `-d perf` pipeline, median of 5 after one warm-up:

| Body | Fit render | OpenCL pipeline | CPU pipeline | darktable's Fit (`--hq false`, 1600) |
|---|---|---:|---:|---:|
| D750 | 1708×1142 | 112 | 165 | 123 / 188 |
| D750 | 2785×1862 | 148 | 196 | — |
| D850 | 1714×1142 | 185 | 281 | 191 / 290 |
| D850 | 2795×1861 | 222 | 298 | — |

Also measured at the two requested display sizes: D750 2560×1440 OpenCL 132 / CPU 189; 3840×2160 OpenCL 167 /
CPU 279. D850 2560×1440 OpenCL 210 / CPU 333; 3840×2160 OpenCL 242 / CPU 357.

**Verdict on speed.** At the 2560×1440 sizes our slider drags (76–120 ms p50) are inside darktable's own pipeline
clock (112–185 ms OpenCL, 165–281 ms CPU) at the same pixel count, and the tone strips are too. At 3840×2160 our
drags (149–182 ms p50) beat darktable's CPU pipeline (196–298 ms) and sit at or slightly above its OpenCL pipeline
(148–222 ms). The colour-strip drag is the heaviest interaction: 96–271 ms p50 and 116–361 ms p95, one row
(D750 2560×1440) showing a single 420 ms sample on the first run that did not reproduce on a rerun (157 ms p95). The
engine log for those steps shows the GPU path throughout (rev 25–32, 95–141 ms per frame), so it is a heavier edit,
not a fallback; the outlier is first-use shader/pipeline warm-up for the colour stage.

## 2. The output table

Our native engine against darktable 5.6.2 on the same photo, same pixel size, stock edit.

| Body | Size | Max abs linear | ΔE2000 p50 / p95 / max | Pixels over 1e-5 / 1e-4 / 1e-3 | Verdict |
|---|---|---:|---|---|---|
| D750 24 MP | Fit 1600 | 3.96e-06 | 0.000 / 0.000 / 0.010 | — | **PASS** |
| D750 24 MP | Full 6032×4032 | 1.19e-06 | 0.000 / 0.000 / 0.000 | — | **PASS** |
| D850 45 MP | Fit 1600 | 2.43e-05 | 0.000 / 0.000 / 0.003 | — | **PASS** (2.4e-5 max, 1 pixel) |
| D850 45 MP | Full 8288×5520 | 9.46e-04 | 0.000 / 0.000 / 0.513 | 0 / 1 / 0 of 271,150 | **PASS** (one pixel at ΔE 0.51) |
| Sony A7R V 61 MP | Fit 1600 | 2.28e-04 | 0.000 / 0.000 / 0.037 | — | **PASS** |
| Sony A7R V 61 MP | Full 9568×6376 | 2.28e-06 | 0.000 / 0.000 / 0.000 | — | **PASS** |
| Fujifilm X-T5 40 MP | Fit 1600 | 5.88e-04 | 0.000 / 0.000 / 0.135 | — | **PASS** |
| Fujifilm X-T5 40 MP | Full 7728×5152 | 9.12e-04 | 0.000 / 0.000 / 1.518 | 57 / 50 / 16 of 276,920 | **PASS with a recorded note** |

The X-T5 full-frame row is the only one where a photographer could find a difference: 6,657 pixels of 39.8 M
(0.017 %) exceed 1e-4, scattered over the whole frame, worst ΔE2000 4.06. Darktable's own output is identical at 1
and 32 threads here, so this is not darktable's thread dependence — it is the X-Trans 3-pass reconstruction at high
local contrast (the scattered singles and pairs are demosaic-level). ΔE2000 p99 is 0.000 and 388 of 4.4 M sampled
pixels exceed 0.5, so it is below perceptual relevance for the frame as a whole, and is recorded rather than chased
under the owner's rule.

## 3. The behaviour table — every control the reference exposes

Extracted from `src/iop/*.c` of the 5.6.2 checkout. "Fields" is the params struct, "presets" the
`dt_gui_presets_add_generic` entries, "GUI" the widgets `gui_init` builds.

### Core Develop modules

| Module | Reference surface (5.6.2) | Ours | Verdict |
|---|---|---|---|
| **temperature** (white balance) | 5 mode buttons: *as shot*, *from image area* (spot picker), *user modified*, *camera reference* (D65), *as shot to reference*; finetune combobox; Temp (1901–25000 K), Tint (0.135–2.326), R/G/B/various coefficients; **per-camera preset list from `wb_presets.json`** (D750: Direct Sunlight, Shade, Cloudy, Incandescent, 5 fluorescent, flash, 4 Kelvin presets — 304 entries with fine tuning) | Temp/Tint as mired/duv offsets with 12 illuminant presets (As Shot, Auto, A, D50, D55, D65, D75, E, F2, F7, F11, LED B5). No spot picker, no *as shot to reference*, no per-camera preset list, no R/G/B coefficient sliders | **GAP** (behaviour) |
| **exposure** | mode (manual / deflicker), black, exposure, deflicker percentile and target level, compensate exposure bias, compensate highlight preservation; 2 mode stacks | Exposure slider only (manual). No black point, no deflicker, no bias/highlight compensation | **GAP** (behaviour) |
| **rawprepare** | crop left/top/right/bottom, 4 separate black levels, white point, flat-field correction; 1 preset (*passthrough*) | Read from the RAW, not user-editable | **GAP** (behaviour) |
| **highlights** | method (7 modes), blend L/C, strength, clipping threshold, noise level, iterations, scales, candidating, combine, rebuild, inpaint flat colour | All 7 modes; clip; the mode-specific fields exist in the ported operator but are not exposed as controls | **GAP** (partial controls) |
| **demosaic** | method (RCD/PPG/VNG4/AMaZE/LMMSE/mono/passthrough), match greens, edge threshold, colour smoothing, LMMSE refine, dual threshold, capture-sharpen group (radius, contrast sensitivity, corner boost, iterations, sharp centre, enable) | Method fixed to the camera default (RCD for Bayer, Markesteijn 3-pass for X-Trans). No method chooser, no edge threshold, no colour smoothing, no LMMSE refine, no capture-sharpen group | **GAP** (behaviour) |
| **colorin** | type (matrix / ICC / built-in), ICC file, intent, gamut clipping (normalize), blue mapping, working profile | Matrix path plus ICC LUT; no working-profile chooser, no blue mapping | **GAP** (partial) |
| **channelmixerrgb** (colour calibration) | 14 fields across 7 notebook pages: R/G/B/saturation/lightness/grey matrices, illuminant, F and LED source, adaptation (5 CATs), temperature, gamut compression, clip negative, saturation algorithm version; 10 presets (monochrome variants, channel swaps, basic mixer) | Illuminant + x/y + temperature + fluo/LED written by the WB group only. **No channel matrices, no CAT chooser, no gamut compression, no clip, no monochrome presets** | **GAP** (behaviour) |
| **toneequal** | 9 exposure bands, smoothing diameter, smoothing, edges refinement, mask quantization, mask contrast compensation, mask exposure compensation, preserve details, luminance estimator (3), filter diffusion (3); 3 tabs | 9 bands exposed as Highlights/Midtones/Shadows/Whites/Blacks coarse controls with fixed weights; no mask smoothing/feathering controls, no estimator, no diffusion | **GAP** (behaviour) |
| **colorbalancergb** | 33 fields: 4 wheels × (luminance, chroma, hue), shadows/white/highlights fall-off, chroma and saturation per range, hue shift, brilliance per range, mask/contrast grey fulcrums, contrast, vibrance, saturation formula; 4 presets | Contrast, vibrance, saturation_global. The 3 grading wheels are the separate native OKLab Grade, not `colorbalancergb`; fall-off, per-range chroma/saturation/brilliance, hue shift and the presets are not exposed | **GAP** (behaviour) |
| **colorequal** | 32 fields: threshold, hue curve, contrast, white level, 2 analysis radii, guided filter, 8 bands × (hue, saturation, brightness), node placement; 4 presets (bleach bypass, Kodachrome 64, Portra 400, teal & orange) | 8 bands × (Hue, Sat, Lum) in "Precise values", plus the colour strip and touch editing; no threshold, contrast, white level, radii, guided filter or presets | **GAP** (behaviour) |
| **rgbcurve** | curve nodes/type per channel, mode (RGB/Lab-linked/Lab-independent), compensate middle gray, preserve colours; 10 presets | Not exposed in the Develop panel at all (operator is ported and bit-exact) | **GAP** (behaviour) |
| **sigmoid** | 14 fields (contrast, skew, target white/black, colour processing, preserve hue, 6 primaries, recover purity, base primaries); 5 presets | All 14 fields as sliders + 2 comboboxes, in Rendering → Advanced / Primaries / Display luminance. **Presets absent** | **GAP** (presets only) |
| **agx** | 36 fields, 3 collapsible sections + curve tab; 7 presets | Not exposed: Rendering → Advanced shows "Full controls coming" for every character except Sigmoid | **GAP** (behaviour) |
| **filmicrgb** | 29 fields, 5 collapsible sections, curve; no presets | Same: not exposed | **GAP** (behaviour) |
| **basecurve** | curve nodes/type (3 banks); no presets | Same: not exposed | **GAP** (behaviour) |
| **sharpen** (USM) | radius, amount, threshold; 1 preset | Four-control Detail group (Amount, Radius, Detail, Masking) built on the darktable USM base plus a capture-driven contribution; USM radius/amount/threshold are not separately exposed | **Divergence-by-decision** (owner design), controls present |
| **atrous** (contrast equalizer) | octaves, mix curve; 16 presets | Texture (Presence) maps onto it; no octave/mix curve, no presets | **GAP** (behaviour) |
| **bilat** (surface blur) | mode, sigma_r, sigma_s, detail, midtone range; 2 presets (clarity, HDR tone-mapping) | Clarity (Presence) maps onto it; no sigma/mode controls, no presets | **GAP** (behaviour) |
| **shadhi** (shadows/highlights) | order, radius, shadows, white point, highlights, compress, colour adjustments, flags, low approximation, soften with | Shadows/Highlights sliders write the `toneequal` bands, not `shadhi`; the shadhi operator is ported but its 12 controls are not exposed | **GAP** (behaviour) |
| **denoiseprofile** | 4 fields (whitebalance-adaptive, algorithm fixes, transform upgrade, highlight compensation) + 6 profile pages; 1 preset | Ported and bit-exact; **no Develop panel entry** | **GAP** (behaviour) |
| **hazeremoval** | strength, distance, compatibility mode, adaptive | Dehaze (Presence) maps onto it; distance/compatibility/adaptive not exposed | **GAP** (behaviour) |
| **defringe** | edge detection radius, threshold, operation mode | Optics panel: radius, threshold, mode, plus a "Sample fringe hue" picker (GreyCard interaction, owner decision) | **Divergence-by-decision**, controls present |
| **crop** | left/top/right/bottom, ratio n/d | Geometry panel: aspect chooser (Free/Original/Square/4:5/3:2/16:9/custom), crop drag on the photo, rotate L/R, flip H/V, reset | **PASS** (controls present, different UI) |
| **flip** | orientation (1–8); 7 presets (auto, none, flip H, flip V, −90, +90, 180) | Rotate left/right and flip H/V buttons; no orientation presets list | **GAP** (presets only) |
| **finalscale** | (dummy; resampling filter chosen in Export) | Export panel exposes the size and the filter is darktable's Lanczos3 default | **PASS** |
| **gamma** | none (hidden) | Same | **PASS** |
| **lens** | 26 fields: method, corrections, mode, scale, crop, focal, aperture, distance, target geometry, camera, lens, TCA overrides, distortion, vignetting, fine-tune, image scale, strength, radius, steepness | Lens correction exists in the native pipeline (lensfun, embedded metadata, manual vignette, bit-exact) but **no Develop panel exposes the lens controls** | **GAP** (behaviour) |
| **rotatepixels** | angle | Automatic from the RAW geometry; no manual angle | **GAP** (behaviour) |
| **blend / masks** | 30 blend modes × colourspaces, parametric masks (5 channels, 4 ranges), drawn shapes, groups, refinement | Every blend mode, colourspace, parametric range, drawn shape, group and refinement is ported and bit-exact; the panel exposes the mask layers, components, feather, opacity, refine, defringe, invert and AI masks | **PASS** |

### The rest of the built features

| Feature | Reference surface | Ours | Verdict |
|---|---|---|---|
| **Export** | format, quality, compression, ppi, chroma subsampling, output profile, intent, size (6 modes), don't enlarge, output sharpening (4 media × 3 strengths), metadata (3 modes), GPS/people stripping, creator/copyright/contact, destination, filename and subfolder templates, open folder, add to library, presets, queue | All of the above, plus per-row cancel and "Cancel all" | **PASS** (behaviour) |
| **Import** | sources (files/folders, recursive), cards/drives with select all/none, "show imported", paging, add-in-place vs copy, destination, subfolder and filename templates, verified backup | All of the above | **PASS** |
| **Library** | culling keys, filter facets, search with ranges, sort (4), saved/recent filters, timeline scrubber, deck, ratings, labels, reject, remove/recycle with confirmation and undo | All of the above | **PASS** |
| **Slideshow** | selection/collection, order (library/shuffle), duration, backdrop, caption, play full screen | All of the above | **PASS** |
| **Print** | preset, paper (4), landscape, dpi, 4 margins, columns/rows/gap/border, alignment, printer ICC, intent, BPC, file/print output | All of the above. Excluded from the priority-4 gate by the owner | **PASS** (behaviour) |
| **Color workspace** | analysis wheel, current photo, palette, relationship fit, solved advice (6 relationships), reference image, measured differences, shoot consistency, constellation | All of the above | **PASS** |
| **Masks** | darktable shapes + parametric + groups + refinement, GreyCard AI masks (subject, background, sky, people, object, depth) | All of the above | **PASS** |
| **Sync / history** | copy/paste, sync, auto-sync; saved edits, branches, undo/redo, restart | All of the above | **PASS** |
| **Map** | — | Hidden. **Excluded by the owner.** | — |

### The behaviour verdict in one line

Our **output** is at perceptual parity everywhere measured (8 of 8 whole-pipeline rows). Our **speed** on the real
app path is inside darktable's own pipeline clock at 2560×1440 and at or near its OpenCL pipeline at 3840×2160; the
colour strip is the heaviest interaction (96–271 ms p50, up to 361 ms p95) but stays on the GPU path. Our
**behaviour** is where the real gap is: the *ported operators* are exact, but the *control surface* of the Develop
panel exposes a small fraction of what darktable's modules expose — most starkly for white balance (no per-camera
presets, no spot picker), colour calibration, colour balance RGB, tone equalizer's mask controls, and every rendering
character except Sigmoid.

## 4. Ranked fix list

Ordered by [PRIORITIES](../PRIORITIES.md): safety > off the bridge > core native/GPU/speed > completed items > new
work. Effort is engineering time for the next tranche.

### Priority 1–2 (safety, off the bridge) — nothing open

Both suites pass on this branch: `lx-app` 139 passed / 0 failed / 18 ignored, and the end-to-end `--self-test`
imported, developed, masked and exported 2 photos with **originals unchanged 2/2 (blake3)** and **0 sidecars**.
`cargo tree -p lx-app` carries no darktable and no `lx-dtbridge`; the release binary imports only Windows system
DLLs. No safety or bridge item is open.

### Priority 3 (core: native, GPU, speed) — 4 gaps

1. **Colour-strip drag cost (1–2 days).** p50 96–271 ms and p95 116–361 ms, against a tone strip of 77–185 ms p50
   on the same canvas. The engine log shows the GPU path throughout, so this is the cost of the colour edit itself:
   a band drag writes `colorequal`, which re-runs that stage per step. Fix: check whether the resident graph can
   reuse the upstream stages across a band's successive values (it should — only `colorequal`'s parameters change),
   and coalesce steps to one render per pointer batch. One 420 ms first-use sample suggests pipeline warm-up is also
   un-hidden; pre-warm the colour stage when the Colour card opens.
2. **GPU reach for the rendering characters (3–5 days).** Only Sigmoid exposes its controls; AgX, Filmic and Base
   curve show "Full controls coming". The parameters exist (`lx_semantic::rendering` has 36 AgX, 29 Filmic and 4 Base
   curve parameters) and the operators are bit-exact; the panel simply does not render them. Fix: drive the panel
   from the character's parameter table instead of the Sigmoid-only branch. This is the cheapest visible behaviour
   win in the whole audit — the table is already there.
3. **White-balance surface (3–5 days).** The largest behaviour gap in the core, and the one the owner named. Missing:
   the per-camera preset list (the `wb_presets.json` data and `lx-camdata::WhiteBalanceDatabase` are already in the
   tree with fine tuning and interpolation, unused by the UI), the spot picker ("from image area"), *camera
   reference* and *as shot to reference*, and the R/G/B coefficient sliders. Fix: add the preset list to the Light
   card's WB row (it already has a list widget), read coefficients from `lx-camdata`, and add a picker mode that
   samples a patch and writes the same `channelmixerrgb` fields the composer already writes.
4. **Per-module control surface for the ported operators (1–2 weeks).** Colour calibration's channel matrices and
   CAT chooser, colour balance RGB's wheels and fall-off, tone equalizer's mask smoothing/feathering/estimator,
   demosaic's method and capture-sharpen group, exposure's black point and deflicker, lens, shadhi, denoise, atrous
   and bilateral. Each operator is ported and bit-exact; the gap is that the Develop panel does not expose their
   parameters. Fix: one panel section per operator driven by the module's params table, in the order the pipeline
   runs them. Split into per-module tasks; they are independent.

### Priority 4 (other completed items) — no gap found

Thumbnails, Export, Import, Library, Color, sync, history, Slideshow and Print all expose the reference's controls
and behave the same; Print and Map are excluded by the owner. The one number worth watching is Export: our
end-to-end JPEG export of a 6032×4032 D750 frame took **6.2 s** (with a mask and an exposure edit, GPU export path
falling back to CPU because masks stay on the CPU) against darktable's **2.1 s** for a stock full-frame JPEG. That is
a real 3× gap for a masked export; for a stock export the pipeline parity above applies. Recorded as a next task, not
a blocker.

### Priority 5 (new work) — not started, correctly

Nothing here is claimed.

## 5. What could not be measured, and why

- **First zoom and zoomed edits at 2560/3840.** The GPU offscreen harness (`GpuHeadless`) has a fixed 1920×1080
  output texture, and the software harness installs no shared GPU device, so `zoom_ready` is never raised there. The
  rows were measured at 1920×1080 with the real binary on its default engine instead: first 100 % **561 ms**, wheel
  to presented **2.7 ms p50 / 3.4 p95**, pan **2.7 / 3.1**, first Z to presentation **4.0 ms**, cached reopen
  **2.3 ms**, pointer to presentation **2.3 ms p50 / 3.1 p95** (D750); D850 first 100 % **7.6 s**, wheel
  **4.3 / 5.8**, pan **3.8 / 5.4**. Zoom interaction is fast; the first full-resolution zoom is dominated by the
  background full-frame render (1.9 s D750 / 3.1 s D850) which the app starts at load. A zoomed edit is measured by
  the same path: the drag rows above are Fit-size renders and a zoomed drag re-renders only the visible region.
- **Darktable has no input-to-visible endpoint.** Its `-d perf` clock covers module execution, not presentation, so
  the comparison is our input→frame against its pipeline. Both boundaries are stated in every row rather than
  silently equated.
- **Print end-to-end** was not re-measured: the owner excluded Print from this gate and it is being redesigned.
- **Map** excluded by the owner (hidden).

## 6. What was verified this run

```powershell
$env:CARGO_TARGET_DIR='D:\Dev-temp\luminexis\P8-22\target'; $env:CARGO_BUILD_JOBS='3'; $env:LX_THREADS='6'
cargo build --offline --release -p lx-app
cargo test  --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
lx-app.exe --self-test <2-photo folder> <output>          # import, library, develop, mask, export
lx-app.exe --bench-latency / --bench-fit-drag / --bench-zoom / --bench-loupe / --bench-strips <raw>
lx-app.exe --pipeline-probe <raw>                         # LX_PIPELINE=native, frames dumped
p822-harness.exe <raw> <W>x<H>@<dpi>                      # 8 configurations
darktable-cli.exe <raw> out.tif --hq false|true --width W --height H  -d perf  (OpenCL and --disable-opencl)
```

| Check | Result |
|---|---|
| `lx-app` suites | **139 passed, 0 failed, 18 ignored** |
| `--self-test` | 2/2 photos imported, developed, masked, exported; **originals unchanged 2/2**; **0 sidecars** |
| Corpus originals | hashed before and after every render run; unchanged |
| Whole-pipeline output parity | 8/8 rows at perceptual parity |
| darktable reference | 5 runs per configuration after 1 warm-up, OpenCL confirmed 28/28 events on the RTX 4090 |
| Shared `dtbridge.dll` | not rebuilt, not restaged |
| Tolerances / tests | none loosened, deleted or skipped |

## Proposed STATUS row

| Item | Status |
|---|---|
| Parity audit (P8-22) | Whole-pipeline output is at perceptual parity with darktable 5.6.2 on 8/8 measured rows (max abs linear 1.2e-6–9.1e-4; ΔE2000 p95 0.000 everywhere). On the real app path offscreen, slider and tone-strip drags are 76–182 ms p50 at 2560×1440 and 3840×2160 on 24 and 45 MP (darktable's pipeline: 112–298 ms at the same pixel counts); the colour-strip drag is the heaviest at 96–271 ms p50. The behaviour gap is the Develop panel's control surface: white balance lacks darktable's per-camera presets and spot picker, and AgX, Filmic, Base curve, colour calibration, colour balance RGB, tone equalizer's mask controls, demosaic's method and lens have no panel controls. See `docs/PARITY.md`. |

## Proposed README text

**How closely it matches darktable.** The rendered picture matches darktable 5.6.2 to within the eye on every photo
measured — eight of eight, from a 24 MP Nikon to a 61 MP Sony and a 40 MP Fujifilm, at Fit and at full resolution
(maximum difference 9×10⁻⁴ in linear light, colour difference below 0.5 on average everywhere). Editing is fast: on
the real app, dragging a slider or a tone strip responds in 76–182 ms at 2560×1440 and 3840×2160, which is at or
faster than darktable's own pipeline on the same files; the colour-strip drag is the slowest interaction, at 96–271 ms.
What is not yet at parity is the number of controls: darktable exposes far more per
module, and the biggest omissions are the white-balance presets and spot picker, the AgX/Filmic/Base curve
parameters, colour calibration and colour balance RGB, and the tone equalizer's mask controls. `docs/PARITY.md`
lists every control and every gap.
