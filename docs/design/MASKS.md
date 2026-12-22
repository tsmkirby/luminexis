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

- **Underneath:** **GreyCard's defringe** (owner decision, 2026-12-21), run inside the layer with the layer's combined mask. This is darktable's per-module
  blending, as for every local module.
- **Global defringe** stays available as well, as in Lightroom's Lens Corrections.
- **Preview:** like the other local sliders, it previews live at Fit and in the 100% Loupe, where fringes are judged.

## Nested adjustment groups (P6-26)

The Masks panel separates adjustment groups, masks, and the components that build each mask.
**New mask** (Shift+M) and **New group** (Shift+G) create top-level rows. **Add mask to this group**
(Shift+A) creates a child of the selected group. **Move to group** can move either a mask or a group,
including back to the top level. Moving a group preserves its children. Disabling a group disables its
subtree. **Ungroup** places the direct children in the removed group's parent. The catalogue records
these operations in one edit step, with stable layer IDs and parent IDs. The stored list stays in creation
order so raster references continue to reach their sources after moves. Older snapshots without a parent
or group field open as top-level masks. Shift+W, View → Masks and the command bar toggle the panel.
Esc cancels drawing, clears the selected scope, then closes the panel on successive presses.

### Darktable representation

1. A drawn mask serializes its shapes and their component operations into a version-6 stored form of
   type `DT_MASKS_GROUP`. The catalogue adjustment group also becomes a version-6 group form. It refers
   to its direct child forms. The first child initializes the destination, and later children use
   `DT_MASKS_STATE_UNION`. The group ROI operation takes the maximum of
   the child weights after applying each child's inversion and opacity. Nested group forms use the same
   operation recursively. Disabled children and empty forms are omitted.
2. An adjusted node emits one darktable module instance per active operation. Its blend record enables
   drawn masking and refers to that node's stored group form. All operations for the node share its form
   ID. A group blends once across its union even where members overlap. Each member only blends its own
   adjustment values. For repeated operations, the base instance runs first and the parent runs before
   its descendants. Different operations keep darktable's module ordering.
3. Fit, full-size Develop and Export can construct the same per-instance history through `lx-history`
   and render it through `lx-pipe`. This currently covers circle, ellipse and path masks supported by
   the existing registration and component mapping. For exposure and sharpening, the app can also
   composite other coverage sources at its working-image checkpoint. That route uses the same
   `lx-blend` group union, then blends each node's own adjustments in tree order. It has no equivalent
   replayable darktable history for app-specific rasters and component algebra.

The thumbnail worker shares coverage planes from Fit when available. It evaluates missing planes in the
background, samples them together with the photo into at most 64 × 64 pixels, and dispatches the tint
on the shared graphics device. The software offscreen presenter uses the same samples and tint. Hovering
a mask or group row shows its full overlay on the stage.
