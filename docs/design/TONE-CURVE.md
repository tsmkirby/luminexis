# Tone curve: Lightroom-style controls on darktable's engine options (owner, 2026-12-14)

## Owner direction
- **Controls look and operate like Lightroom's tone curve.** This does not mean matching Lightroom's output; it means
  the familiar interaction:
  - a **parametric** curve with region sliders (Highlights, Lights, Darks, Shadows) and three movable region splits;
  - a **point** curve with draggable anchors;
  - **per-channel** R / G / B point curves;
  - (the targeted on-photo adjustment comes from our tone touch).
- **Keep darktable's engine options:**
  - **luminance-only** operation (preserve colours by a norm);
  - **desaturation near clip**;
  - **independent RGB** channel curves.

  **Correction (P5-06):**
  - `rgbcurve` exposes **preserve-colour norms** (7: none, luminance, max, average, sum, norm, power) and
    **linked/independent** RGB;
  - **"desaturation near clip" is not a curve-module control**. The nearest features are filmic rgb's saturation at
    extreme luminance (`filmicrgb.c:1001-1011`) and tonecurve's Lab chroma scaling (`tonecurve.c:442-455`);
  - the owner confirmed (2026-12-15) that **filmic-style** is meant.
- **Evaluate GreyCard's curve implementation first.** Borrow it if it fits; otherwise **build our own controls**.

## Design constraints (from DEVELOP-UI and ADR-002)
- Principle 7 (innovative and intuitive): Lightroom-like by default. Innovation candidates:
  - **the photo-hover marker** on the curve: the pixel under the pointer is shown on the curve, the same as on the tone
    strip;
  - **tone touch adds or moves the nearest curve region or point**;
  - **the histogram of the current frame behind the curve**;
  - the variation strip for a region slider.
- **Ownership** (CONTROLS.md):
  - the user curve owns its own native fields, independent of imported curves;
  - the Basic Highlights/Shadows/Whites/Blacks stay on `toneequal`;
  - a curve never writes a Basic control's fields.
- The engine is native Rust/GPU: `rgbcurve` already has a port and a GPU twin. `tonecurve` would need one if it is used.

## Next
P5-06 research (Haiku) → an Opus decision (borrow GreyCard's controls or build) → the build is folded into the Slint v2
stages.

## Photo gesture for the curve (owner, 2026-12-15)
**Shift + vertical drag on the photo edits the tone curve.**
- **Shift's direction locks on the first ~6 px of movement:**
  - vertical edits the **curve**;
  - horizontal edits **colour-touch luminance**, unchanged.
- **Parametric mode:** it moves the region slider (Shadows / Darks / Lights / Highlights) that contains the pressed
  pixel's tone.
- **Point mode:** it moves the curve point at the pixel's input value, adding one if none is near (the
  Lightroom-style targeted curve adjustment).
- The readout at the pointer names the region or point. The pixel's marker on the curve tracks the edit.
- Alt = fine.

| Gesture on the photo | Effect |
|---|---|
| Drag ↕ | tone touch: the Basic zone (toneequal) |
| **Shift + drag ↕** | **tone curve** (region or point) |
| Drag ↔ | colour touch: saturation |
| Ctrl + drag ↔ | colour touch: hue |
| Shift + drag ↔ | colour touch: luminance |
| Alt + any | fine |

## Decision (Opus, 2026-12-15, from `docs/tasks/P5-06-tone-curve-research.md`)
- **Maths: BORROW-GC.** GreyCard's parametric curve model (Highlights / Lights / Darks / Shadows with three splits) and
  its monotone point-curve maths (`greycard-edit/src/curve.rs`, about 530 non-test LOC, GPL-3.0-or-later, depends only
  on serde and grading).
  - Credit it in `docs/THIRD_PARTY.md`.
  - GreyCard applies the parametric curve per channel; ours must **not** be locked to that (see Engine).
- **Widget: BUILD.** Our own Slint curve widget, with Lightroom-like parametric / point / R-G-B tabs, plus the hover
  marker, Shift + vertical drag on the photo, the histogram backdrop and the variation strip. GreyCard's widget is
  coupled to its app.
- **Engine (P8-81a).** The user curve runs in display-linear Rec.2020 after the tone mapper
  or the camera profile's own curve, Shadows/Highlights, Local contrast and capture sharpening.
  It runs directly before Grade, sharing its CPU and GPU pass. Imported darktable edits keep
  their original scene-referred rgbcurve and its position.
  - The tone axis is square-root encoded, with black at 0 and white at 1. Use the same encoding
    for the histogram and tone strip. Parametric precedes RGB master, then individual R, G, B,
    then R/G and B/Y offsets to Oklab a and b indexed by Oklab L.
  - Natural maps the extrema and interpolates the middle in linear RGB. Per channel maps
    all components independently. Luminance only uses rgbcurve's Max norm to scale RGB
    together. A saturated primary can have low weighted luminance while its peak is already
    near white. The peak avoids amplifying that channel as if it were a shadow.
  - The global edit is saved as tone_curve_v1 and transferred separately from grading.
- **Desaturation near clip: not part of the tone curve** (owner, 2026-12-15).
  - It stays where darktable has it: filmic rgb's saturation, available when the Filmic character is active.
  - A dedicated home elsewhere in LUMINEXIS is to be decided later (open item).
  - The curve panel keeps only the curve controls and the preserve-colour / RGB options.