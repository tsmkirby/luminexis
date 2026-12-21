# Darktable vs GreyCard overlap: owner decision brief

This report compares the implementations for decision preparation only. It does not change any prior owner decisions: lens correction = darktable; denoise = both; masks = GreyCard-style layers over darktable's mechanism; sharpening = blended engine.

| Feature | Recommendation | Confidence | Main reason | Alternative |
|---|---|---:|---|---|
| Dehaze | darktable algorithm canonical; use GreyCard's GPU work split as a twin design reference | Medium | Canonical darktable operator supports exact parity; GreyCard's GPU apply is a useful acceleration pattern | GreyCard as a separate optional look if matched renders establish a worthwhile visual difference |
| Defringe | GreyCard for sampled fringe correction; keep distinct from CA | Medium-low | darktable's legacy defringe is deprecated; GreyCard has explicit purple/green windows and sampling | Exact darktable module for history compatibility until GreyCard crops prove better |
| [Chromatic aberration](chromatic-aberration.md) | Choose darktable raw `cacorrect` and post-demosaic `cacorrectrgb` | High on stage/history, medium on quality | Roof fringes improved in both engines. Darktable RGB better contained the D70s mast residual and ran on the X-Trans test. Separate controls limit stacking with profile TCA and changes to intentional colour edges. | GreyCard raw CA evaluated |
| Crop and perspective | blended: darktable geometry engine; GreyCard normalized model and direct handles | Medium-high | Retains darktable parity while taking GreyCard's reusable fractional geometry and guide UX | GreyCard geometry as sole engine if export/preview stability and parity tradeoff are owner-approved |
| Heal and clone | GreyCard stroke/patch model and UX; defer darktable wavelet decomposition to advanced/compatibility work | Medium | Reversible per-repair data fits local layers and touch editing | Exact darktable retouch first if imported history fidelity is the priority |

Dehaze and defringe have headless comparison renders from the D750 metallic-component fixture. Chromatic aberration now has matched real-photo render sets, two zoom levels, channel-edge measurements, a ColorChecker control and X-Trans coverage. Crop and perspective, and heal and clone, still await comparative renders.

## Owner decisions

- **Defringe: GreyCard** (2026-12-21).
- **Dehaze: darktable `hazeremoval`** (2026-12-21), as one of three Presence controls (Texture, Clarity, Dehaze) after Tone,
  as in Lightroom's Basic panel.
- Chromatic aberration, crop and perspective, heal and clone: under owner review.

## Decision boundary

The recommendations describe proposed product direction. The owner decides whether to accept, change, or defer each one. No implementation work is authorized by this report. Any chosen operator must follow `docs/PORTING.md`: exact darktable port first for parity-bound behavior, shipped darktable 5.6.2 object/DLL as oracle, thread invariance at 1/8 workers, and GPU twin tolerance/throughput gates. The app must remain bridge-free (`docs/BRIDGE-FREE.md`).
