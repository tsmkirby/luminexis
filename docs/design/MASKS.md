# Masks: GreyCard tools on LUMINEXIS layers (plan v1, 2026-12-15)
Source: `docs/tasks/P5-07-greycard-masks-inventory.md` (Haiku). Owner decision: borrow GreyCard's masking and AI masks.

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

## AI models: licence status (owner decision needed before shipping each one)
| Model | Use | Licence | Proposed |
|---|---|---|---|
| BiRefNet | subject / background | MIT | ship (download on first use) |
| EoMT | people parts / segmentation | MIT | ship (download on first use) |
| SAM 2.1 | object click | Apache-2.0 (code/weights); research-data caveat noted by GreyCard | owner decision |
| SAM 3 | object / text prompts | SAM License (custom) | owner decision |
| DA3 Metric Large | depth range | to verify | verify, then decide |
| LaMa | inpaint (retouch, not masks) | to verify | out of scope for masks |
| RORem | object removal | RAIL++-M (use restrictions) | exclude for now |

Models are never bundled. Each is downloaded on first use after a licence prompt, runs locally, and never uploads.

## Order of work
1. Port the mask schema and composition with unit tests (Luna).
2. The WGSL weight stage and a single local layer on the GPU (Grok).
3. The Masks panel and scope header in Slint (Sol).
4. The AI runner with the MIT models only (DeepSeek), then the licence-cleared models.
