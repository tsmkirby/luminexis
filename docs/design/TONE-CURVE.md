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

  darktable `rgbcurve` and `tonecurve` already expose these behaviours (to be mapped exactly by the P5-06 research).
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
