# Grain

## Source and algorithm

darktable 5.6.2 `src/iop/grain.c` (v2) generates a fixed-permutation simplex field via `_simplex_noise` and three-frequency `_simplex_2d_noise`. `process` offsets the field using the image filename hash modulo a function of the output ROI width, samples in shorter-side-normalized image coordinates, and adds a Lab L* correction. It passes a* and b* through. `commit_params` runs `evaluate_grain_lut`, which uses the paper exposure/density model; `dt_lut_lookup_2d_1c` reads the result. The legacy channel enum persists in the schema; processing is lightness-only. Coarseness is shown on the ISO-like 20–6400 range (stored divided by 213.2; default 1600), Strength is 0–100 (25), and Midtones Bias is 0–100 (100).

GreyCard's `greycard-edit/src/grain.rs` uses a hashed hierarchical lattice of jittered crystals with soft radial footprints. `Grain::at`, `candidate` and `field` sum nearby candidates, fade across size octaves, and add a small, correlated RGB dye component. `Grain::rough` varies the ordering, size/strength regularity and clumping, and applies an energy correction. `Grain::apply` adds the field in encoded output RGB with a scanned-negative-inspired mid/upper-midtone curve and a floor at the toe and shoulder. Cubic and Tabular grain have different radius, variance and dye parameters. The integer hash is shared with WGSL; floating-point agreement still requires measurement. The source module's introductory description mentions value noise; the current field is a crystal sum, with value noise used to drive clumping.

## Controls and UX

Adobe's Amount controls strength, Size controls apparent particle size, and Roughness controls irregularity. Adobe warns that raising Size can also soften detail. [Adobe Camera Raw Effects](https://helpx.adobe.com/camera-raw/desktop/edit-and-enhance-images/tone-and-color/vignette-grain-effects-camera-raw.html)

| Control | darktable candidate | GreyCard candidate |
|---|---|---|
| Amount | Strength 0–100. Off is a bypass. | Scale the UI to the normal 0–1 amount band; upstream allows 2.0 for stronger saved edits. |
| Size | Map via the ISO-like coarseness scale (use a perceptually calibrated curve). | Map to lattice pitch, in thousandths of frame width. Use a similar perceptual/UI calibration. |
| Roughness | Requires a separate field/shaping extension, for example reweighting noise octaves and normalizing amplitude. Midtones Bias shifts tone response and cannot serve as roughness. | Map directly to 0–1. Below 0.5, grains become more uniform; above 0.5, they cluster. Stock type can remain a preset option. |

## Quality, crop and export size

DT's coherent field is inexpensive at native sampling relative to its filtered path. Lightness-only noise avoids colored specks, and the response LUT controls where texture shows. Its fixed octave mix can look uniformly mottled at high strength. In the standard crop-first order, the shorter side shrinks on a smaller crop and the pattern is defined again over that crop. Filename changes, and ROI width changes when this operator runs at a different scale or in a different ROI, can change phase. Its non-fast scaled CPU path uses 21 rank-1 lattice samples per pixel when the ROI scale differs from 1 by more than 0.01; fast mode skips that filter. A high-quality export can apply grain at native scale and run `finalscale` afterward, where resampling attenuates it. Inspect the ROI trace before attributing a specific render to the 21-tap branch.

GreyCard's size is frame-relative and the export evaluates the field at the final pixel grid (`greycard-render/src/export.rs`, `frame_at` closure). A new crop can reframe the pattern. The same normalized pitch occupies fewer pixels at 1500 px than at native size. This preserves relative size, but a subpixel grain can alias when sampled once per export pixel. Viewport `grain_at`/sampling helpers also support cached field sampling and footprint-aware taps. Test tiny exports, Fit-to-100% consistency, ultrawide crops, and strong roughness on faces. Low roughness can look orderly or show a lattice; high roughness can look like blotches, and clipping RGB can shift texture near saturated colors. GreyCard gives a closer model of varied photographic grains and their clumps, while both methods approximate a scanned film response. Neither reproduces a measured emulsion and scanner chain.

## Render evidence

At native resolution the matched gray wedge shows visibly different structures: darktable adds larger, soft mottling, while GreyCard's grains are finer and more distinct at these sizes. The printed portrait crop shows the difference on skin tones without needing to infer it from the full-frame view. At medium strength the native gray-wedge RMS luma change was 3.82 DT / 3.74 GreyCard in 8-bit code values. At 1500 px it was 2.44 / 3.82. Darktable's texture recedes at that size, while GreyCard still shows a fine field. This matches the different export sampling order in the traces, and is a result for these settings and fixtures. [Sheets, settings and timings](../../tasks/P5-35-result.md)

## Speed and GPU

Darktable supplies a threaded CPU path. Its double-heavy simplex, LUT sampling and 21-tap scaled branch make both exact WGSL parity and competitive performance more involved. GreyCard already has CPU and WGSL implementations; the neighborhood crystal search is substantial, so cache one field by crop, size and roughness, and change only the amplitude for Amount/masks where the numerics permit it. Measure rendering, rebuild and cache-hit cases separately. See the task result for CPU export timings.

## Port effort and LUMINEXIS fit

A faithful GreyCard port is medium effort: port the lattice, tonal response, viewport sampling and the masked amplitude contract. It uses one continuous frame field. Per-layer Amount changes that field via coverage, with global Size and Roughness shared (`LocalGrain`, `Grain::drawn`, `scale`, `finish.rs::grain_share`). Use a stable document seed if the product needs deliberate per-image variation and specify treatment of subpixel sizes. An exact DT port is medium-high effort: preserve filename bytes and ROI-width phase, f64 and LUT behavior, scaled sampling and the original stage, then validate against the shipped CPU path. A compatible extension would carry additional state for Roughness separately from the DT module.

## Recommendation for the owner

**Prefer GreyCard grain** for real Size and Roughness controls, believable clumping and shared masked amplitude. Alternative: exact darktable for legacy/history use or a monochrome print-grain look, with Roughness available only through a separately specified extension. **Confidence: medium-high on product fit, medium on the look at very small export sizes.**
