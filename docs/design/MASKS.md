# Masks: GreyCard tools on LUMINEXIS layers (plan v1, 2026-12-15)
Source: `docs/tasks/P5-07-greycard-masks-inventory.md` (Haiku). Owner decision: borrow GreyCard's masking and AI masks.

**Confirmed (owner, 2026-12-20):**
- Masks use **GreyCard's implementation, as local adjustment layers**.
- **darktable's AI segmentation is included too** (owner, 2026-12-20; this reverses the earlier note). It is ported as
  another mask type inside the same layers. Its interaction is redesigned to be intuitive in LUMINEXIS, because that
  was the concern with darktable's interface. Its models are subject to the same licence review as GreyCard's.
- **darktable's drawn and parametric masks are included** (owner correction, 2026-12-20), ported exactly as mask types
  inside the same local adjustment layers, alongside GreyCard's mask kinds:
  - drawn shapes: path, brush, circle, ellipse and gradient, with feathering;
  - parametric ranges on darktable's channels, with feathering and the details mask;
  - combining them with darktable's mask operations.
- darktable's **raster masks** (reusing another module's mask) are undecided. In the layer model they could become
  "reuse this layer's mask".

## What we lift (BORROW-GC)
- **Mask geometry and composition** (`greycard-edit/src/mask.rs`, `brush.rs`):
  - 13 kinds: Linear, Radial, Brush, Subject, Background, Sky, Landscape, Object, People parts, Luminance, Colour,
    Depth;
  - Add / Subtract / Intersect, invert, opacity, refine edge.
  - Easy to medium to lift.
- **The GPU weight maths:** `viewport.wgsl` `mask_at` (analytic per fragment) becomes our WGSL weight stage.
- **The AI runner:** `greycard-ai` on `ort` with `load-dynamic`, a CPU fallback, and the "Download / Not now" first-use
  sheet.
- **UI interactions** (`mask.slint`, `panel/mask.rs`) are a reference for our own Slint Masks panel. They are tightly
  coupled, so we rebuild rather than lift.

## What we change
- **Local adjustment layers instead of parameter-weighted sums.**
  - Each mask owns a **semantic adjustment set**: Basic, Mixer, local WB, Curve and Live-wheel grading, through
    `lx-semantic`.
  - `lx-pipe` renders each layer's delta on the GPU and blends it by the weight map.
  - Global edits keep darktable parity.
  - Per-layer cost is measured against the ADR-002 gate.
- **Stored weight maps:** brush and AI rasters are kept at **full photo resolution**, never a reduced 2048 px raster
  (the no-reduced-resolution rule). Analytic shapes stay analytic.
- **No sidecars beside originals:** masks live in the app edit store, versioned.
- **Mask-in-mask:** GreyCard has none; add it later if wanted.
- **Touch gestures inside a mask scope** act on that layer (the DEVELOP-UI scope header).

## AI models: licence decision (owner, 2026-12-15)
**Include every model GreyCard ships, under GreyCard's interpretation** (GreyCard `docs/notes/170-...md:11-23`).
- **Clean:** the weights allow any use, and either the training data does too or the data's owner published the
  weights.
- **Clean with the ImageNet caveat:** the only non-commercial link is a pretrained backbone.
- **Ruled out:** a third party trained on someone else's non-commercial data, or the weights' own licence forbids
  commercial use.

| Model | Use | Licence | Caveat recorded in notices |
|---|---|---|---|
| BiRefNet lite | subject / background | MIT | ImageNet-pretrained backbone |
| EoMT-S | sky, landscape labels | MIT | — |
| SAM 2.1 Hiera-S | object click/box; sky fallback | Apache-2.0 | trained on Meta's SA-1B (research-only data, same owner) |
| SAM 3 | people parts | SAM License (Meta, custom) | the licence text is shown at download |
| Depth Anything 3 Metric Large | depth range | Apache-2.0 (per GreyCard registry; verify the model card at implementation) | — |
| LaMa | fill (retouch) | Apache-2.0 | — |
| RORem | generative remove (retouch) | CreativeML Open RAIL++-M | use-based restrictions must be passed on to users; training sets include non-commercial data (as GreyCard notes) |

**Rules:**
- Never bundled. Each model is downloaded on first use after a sheet showing its licence, with a SHA-256 check and its
  `LICENSE.txt` stored beside the model.
- Runs locally and never uploads.
- Each model and caveat is listed in `docs/THIRD_PARTY.md`.

## Order of work
1. Port the mask schema and composition with unit tests (Luna).
2. The WGSL weight stage and a single local layer on the GPU (Grok).
3. The Masks panel and scope header in Slint (Sol).
4. The AI runner with the MIT models only (DeepSeek), then the licence-cleared models.

## Architecture (owner decision, 2026-12-20): Lightroom-style layers in the UI, darktable's mechanism underneath

**What you see** (like Lightroom's and GreyCard's masking):
- A **Masks panel** lists the local adjustment **layers**. Each layer has its own adjustment set: Basic, Mixer, local white
  balance, Curve, Live-wheel grading, and any ported module that is useful locally (denoise, local contrast, sharpening
  and so on).
- **A layer's mask is built from components:**
  - **Area masks:** brush, linear gradient, radial gradient, and darktable's drawn shapes (path, circle, ellipse).
  - **AI masks:** subject, sky, background, people and objects (GreyCard's), and darktable's AI segmentation.
  - **Range masks:** luminance, colour and depth (GreyCard's), and darktable's parametric ranges and details mask.
- **Components combine Lightroom-style:** **Add**, **Subtract** and **Intersect** with, plus invert, opacity, feather and
  refine edge. "Intersect" is how you get "sky, but only the top half" or "subject, but only the bright parts".
- Each component and the combined mask can be shown as an overlay on the photo; hovering a component highlights it.
- **Reusing a layer's mask** in a new layer is "duplicate mask". This is what darktable calls a raster mask.

**What runs underneath** (darktable's own mechanism, ported exactly):
- Each layer compiles to a **group of darktable module instances that share the layer's combined mask**. This is
  darktable's multi-instance blending with raster-mask reuse.
- Darktable's blending code (`src/develop/blend.c` and `blend_gui`'s maths, `src/common/` mask code) is ported exactly:
  - every mask type;
  - feathering, the details mask and mask combination;
  - every blend mode, with opacity.

  Local edits therefore match darktable bit for bit when expressed the same way.
- GreyCard's mask kinds and AI masks produce weight maps that enter the same combined mask, so every component mixes
  freely with the others.
- Global edits keep exact darktable parity. Masks live in the app's edit store, never in sidecars.

## Local defringe (owner requirement, 2026-12-20)

As in Lightroom's masking, each local adjustment layer has a **Defringe** control: −100 to +100, where negative values
remove fringes and positive values protect colours. It removes purple and green fringing only where the layer's mask
applies, for example along a backlit branch line or one high-contrast edge, without affecting the rest of the photo.

- **Underneath:** the defringe engine chosen in the darktable-versus-GreyCard comparison (darktable's `defringe` against
  GreyCard's stronger defringe), run inside the layer with the layer's combined mask. This is darktable's per-module
  blending, as for every local module.
- **Global defringe** stays available as well, as in Lightroom's Lens Corrections.
- **Preview:** like the other local sliders, it previews live at Fit and in the 100% Loupe, where fringes are judged.
