# Darktable vs GreyCard overlap: owner decision brief

This report compares the implementations for decision preparation only. It does not change any prior owner decisions: lens correction = darktable; denoise = both; masks = GreyCard-style layers over darktable's mechanism; sharpening = blended engine.

| Feature | Recommendation | Confidence | Main reason | Alternative |
|---|---|---:|---|---|
| [Vibrance and saturation](vibrance-saturation.md) | Native OKLCh pair: gamut-aware vibrance + flat perceptual saturation (design B) | High on diagnosis, medium on product choice | darktable's two sliders land within ΔE 0.4 of each other; RawTherapee's vibrance is inert below Lab chroma 6 and ART's is a constant exponent with no chroma term; the designs separate them to ΔE 1.2-1.6 with no added gamut clipping | GreyCard's pair with its chroma reference recalibrated; or design A to share ChromaScope's skin rule |
| Dehaze | darktable algorithm canonical; use GreyCard's GPU work split as a twin design reference | Medium | Canonical darktable operator supports exact parity; GreyCard's GPU apply is a useful acceleration pattern | GreyCard as a separate optional look if matched renders establish a worthwhile visual difference |
| Defringe | GreyCard for sampled fringe correction; keep distinct from CA | Medium-low | darktable's legacy defringe is deprecated; GreyCard has explicit purple/green windows and sampling | Exact darktable module for history compatibility until GreyCard crops prove better |
| [Chromatic aberration](chromatic-aberration.md) | Choose darktable raw `cacorrect` and post-demosaic `cacorrectrgb` | High on stage/history, medium on quality | Roof fringes improved in both engines. Darktable RGB better contained the D70s mast residual and ran on the X-Trans test. Separate controls limit stacking with profile TCA and changes to intentional colour edges. | GreyCard raw CA evaluated |
| Crop and perspective | blended: darktable geometry engine; GreyCard normalized model and direct handles | Medium-high | Retains darktable parity while taking GreyCard's reusable fractional geometry and guide UX | GreyCard geometry as sole engine if export/preview stability and parity tradeoff are owner-approved |
| Heal and clone | GreyCard stroke/patch model and UX; defer darktable wavelet decomposition to advanced/compatibility work | Medium | Reversible per-repair data fits local layers and touch editing | Exact darktable retouch first if imported history fidelity is the priority |
| Post-crop vignette | GreyCard geometry with explicit style composites | Medium-high on geometry, medium on styles | Crop-normalized controls and hue-preserving darkening give a direct start; three priority/paint composites need calibration | Exact darktable vignette for history fidelity, with its ROI geometry reused for the product styles |
| Grain | GreyCard crystal grain | Medium-high | Native Roughness and shared mask amplitude; size and export sampling are explicit | Exact darktable for legacy monochrome grain, with Roughness as separate work |
| Glow | GreyCard Bloom, Diffusion and Halation | Medium-high on mapping, medium on rendered quality | Scene-linear light scatter, three distinct looks, and a hybrid GPU path | DT Bloom and Soften for compatibility, plus a separate colored Halation operator |

Headless darktable/GreyCard renders, side-by-side images, 100% crops, and one wall-time sample per engine are now recorded for dehaze and defringe. The available D750 fixture depicts small metallic components rather than the landscape or fringe cases needed for a quality verdict, and the controls/output pipelines are not equivalent. Chromatic aberration, crop and perspective, and heal and clone remain without comparative renders.

P5-35 adds three-strength native renders for vignette, grain, Bloom and Diffusion, plus a GreyCard Halation sweep. Grain also has cropped and 1500 px export comparisons. The [task result](../../tasks/P5-35-result.md) records the review sheets, settings and timings. The [Effects panel proposal](../EFFECTS.md) maps the controls for each candidate.

P8-16 adds matched renders for vibrance and saturation across four corpus scenes (a family portrait, a landscape, a muted wood, a vivid lantern) at +60 and -60, with full-frame and 100 % crop sheets and a vibrance-versus-saturation sheet per engine. It measures each candidate's chroma-gain profile, skin movement and gamut clipping, and finds that darktable's two sliders are within ΔE 0.4 of each other while both GreyCard and the two OKLCh designs separate the controls properly. [Report](vibrance-saturation.md), [task result](../../tasks/P8-16-result.md).

P8-29 extends that comparison to RawTherapee 5.13 and ART 1.26.12, rendered through their own command-line renderers on the same four scenes with the same metrics and added to every table. Neither engine is proposed for adoption: RawTherapee's vibrance is inert below Lab chroma 6 (34 % of the portrait) and its "saturation" is an HSV S curve that boosts pale colours hardest and rotates skin hue 3.58°, while ART's vibrance is a constant exponent that never reads the pixel's chroma (lean 1.27) and ART's two saturation sliders are the same operator to ΔE 0.0016. The recommendation is unchanged. [Report](vibrance-saturation.md#what-each-candidate-does), [task result](../../tasks/P8-29-result.md).

**The control surface (P8-28).** [control-surface.md](control-surface.md) compares, module by module, darktable's full
parameter list, GreyCard's panel, and ours: what a third editor that ports darktable code chooses to reveal. Its answer is
that GreyCard hides nearly all of darktable's parameters (0 of its 90 tone-mapper parameters are shown, against our
14) while its whole Develop tab has 90 controls to our 75, and it names the twelve surfaces worth adopting from it. Offscreen
panel shots are in `C:\Dev\LUMINEXIS_data\review\control-surface-p828\`.

Dehaze and defringe have headless comparison renders from the D750 metallic-component fixture. Chromatic aberration now has matched real-photo render sets, two zoom levels, channel-edge measurements, a ColorChecker control and X-Trans coverage. Crop and perspective, and heal and clone, still await comparative renders.

## Owner decisions

- **Vibrance and saturation: pending.** [Report](vibrance-saturation.md) recommends the native OKLCh pair (design B); two alternatives are offered.
- **Defringe: GreyCard** (2026-12-21).
- **Dehaze: darktable `hazeremoval`** (2026-12-21), as one of three Presence controls (Texture, Clarity, Dehaze) after Tone,
  as in Lightroom's Basic panel.
- **Crop and perspective: the blended design** (2026-12-21): darktable's geometry engine with GreyCard's normalised
  model and direct handles.
- **Chromatic aberration: darktable** (2026-12-21, as recommended): raw `cacorrect` for Bayer, plus `cacorrectrgb` as a
  separately enabled post-demosaic option; GreyCard defringe stays a separate downstream control. **Heal and clone: GreyCard** plus AI Remove and AI Heal; no AI clone (2026-12-21).
- **Post-crop vignette, grain and glow: GreyCard** (2026-12-21, as recommended).

## Decision boundary

The recommendations describe proposed product direction. The owner decides whether to accept, change, or defer each one. No implementation work is authorized by this report. Any chosen operator must follow `docs/PORTING.md`: exact darktable port first for parity-bound behavior, shipped darktable 5.6.2 object/DLL as oracle, thread invariance at 1/8 workers, and GPU twin tolerance/throughput gates. The app must remain bridge-free (`docs/BRIDGE-FREE.md`).
