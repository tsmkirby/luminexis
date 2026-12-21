# Darktable vs GreyCard overlap: owner decision brief

This report compares the implementations for decision preparation only. It does not change any prior owner decisions: lens correction = darktable; denoise = both; masks = GreyCard-style layers over darktable's mechanism; sharpening = blended engine.

| Feature | Recommendation | Confidence | Main reason | Alternative |
|---|---|---:|---|---|
| Dehaze | darktable algorithm canonical; use GreyCard's GPU work split as a twin design reference | Medium | Canonical darktable operator supports exact parity; GreyCard's GPU apply is a useful acceleration pattern | GreyCard as a separate optional look if matched renders establish a worthwhile visual difference |
| Defringe | GreyCard for sampled fringe correction; keep distinct from CA | Medium-low | darktable's legacy defringe is deprecated; GreyCard has explicit purple/green windows and sampling | Exact darktable module for history compatibility until GreyCard crops prove better |
| Chromatic aberration | darktable raw `cacorrect` + post-demosaic `cacorrectrgb` | High on stage/parity; medium on quality | Two distinct darktable stages; GreyCard is a RawTherapee-derived raw algorithm and not a replacement for RGB residual correction | GreyCard raw CA as opt-in only after quality/memory comparison |
| Crop and perspective | blended: darktable geometry engine; GreyCard normalized model and direct handles | Medium-high | Retains darktable parity while taking GreyCard's reusable fractional geometry and guide UX | GreyCard geometry as sole engine if export/preview stability and parity tradeoff are owner-approved |
| Heal and clone | GreyCard stroke/patch model and UX; defer darktable wavelet decomposition to advanced/compatibility work | Medium | Reversible per-repair data fits local layers and touch editing | Exact darktable retouch first if imported history fidelity is the priority |

Headless darktable/GreyCard renders, side-by-side images, 100% crops, and one wall-time sample per engine are now recorded for dehaze and defringe. The available D750 fixture depicts small metallic components rather than the landscape or fringe cases needed for a quality verdict, and the controls/output pipelines are not equivalent. The other three features remain without comparative renders. Confidence levels are unchanged; see the feature reports for evidence and limits.

## Owner decisions

- **Defringe: GreyCard** (2026-12-21).
- **Dehaze: darktable `hazeremoval`** (2026-12-21), as one of three Presence controls (Texture, Clarity, Dehaze) after Tone,
  as in Lightroom's Basic panel.
- **Crop and perspective: the blended design** (2026-12-21): darktable's geometry engine with GreyCard's normalised
  model and direct handles.
- Chromatic aberration: comparison with renders running (P5-36). Heal and clone: under owner review.

## Decision boundary

The recommendations describe proposed product direction. The owner decides whether to accept, change, or defer each one. No implementation work is authorized by this report. Any chosen operator must follow `docs/PORTING.md`: exact darktable port first for parity-bound behavior, shipped darktable 5.6.2 object/DLL as oracle, thread invariance at 1/8 workers, and GPU twin tolerance/throughput gates. The app must remain bridge-free (`docs/BRIDGE-FREE.md`).
