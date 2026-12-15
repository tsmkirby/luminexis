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
  - the curve owns its own native fields: `rgbcurve` and/or `tonecurve`;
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
- **Engine: the rgbcurve port (and GPU twin).** It supplies the preserve-colour norms, luminance-only operation and
  independent RGB.
  - The parametric curve is a **versioned LUMINEXIS stage composed into the curve LUT** before rgbcurve's own nodes.
  - With the parametric curve at neutral, rgbcurve parity with darktable is unchanged.
- **Desaturation near clip (owner: filmic-style, 2026-12-15):**
  - a **"Desaturation near clip" slider** on the curve panel: colour fades as tones approach pure white or black;
  - the maths is **PORT-DT** of filmic rgb's extreme-luminance saturation formula (`filmicrgb.c:1001-1011`, with
    `:4528-4532` for the control), checked against darktable fixtures;
  - it is applied in the same versioned curve stage, after the curve;
  - neutral = identity, so rgbcurve parity is unchanged;
  - it composes with the preserve-colour norms and independent RGB.
