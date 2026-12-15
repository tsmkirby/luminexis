# P5-01 — Develop UI overhaul: design direction + high-fidelity prototype (Terra)

**The owner's verdict on the current build:** "VERY basic. Needs a massive overhaul — 100x more aesthetic, better laid
out, intuitive, and importantly INNOVATIVE." The current state is in `docs/ui/shots/`: `p4-06-compare.png`,
`p4-08-colour-touch.png`, `p3-06-inspector.png`, `p3-06-variation.png` and `p4-08-mixer.png`.

**Read first:**
- `docs/ui/DEVELOP-UI.md`, the whole definition, including **principle 7: innovative AND intuitive, or it doesn't ship**;
  fall back to Lightroom-like conventions where the innovation would be less intuitive.
- `docs/ui/CONTROLS.md`
- `docs/design/RENDERING-PROFILES.md` (future: Profile layer with Amount + optional JPEG-match look)
- `prototypes/develop-ui.html` (the first prototype; you may reuse its JS pixel pipeline and its interactions as a
  starting point)
- `prototypes/library-space.html` (the 3D Library time river; the Develop UI must feel like the same product)

## Fixed constraints (do not break)
- **The photo is the hero.** Chrome is **colour-neutral** so the photo is never judged against tinted UI.
  - The canvas surround is selectable: black, 18% grey (default) or white.
  - There is **one cool focus accent** and **amber reserved for advice**.
  - Semantic colours (clip, gamut) always come with an icon.
- **Never reduced-resolution previews.** Every preview is a real full render.
- **Every gesture has a keyboard path,** numeric entry, undo, and a double-click reset.
- **Features that exist and must be present:**
  - Basic (Temp, Tint, Exposure, Contrast, Highlights, Shadows, Whites, Blacks, Vibrance, Saturation, WB presets);
  - Rendering characters (AgX / Sigmoid / Filmic / Base curve) with Compare and Advanced;
  - the Mixer (8 bands × H/S/L);
  - tone touch (vertical drag), colour touch (horizontal drag = saturation, Ctrl = hue, Alt = luminance), the inspector
    and the variation strip;
  - the command bar (Ctrl+K), before/after, clip/gamut, the change map;
  - the edit river (history, snapshots), masks scope, Looks, the filmstrip;
  - the Live wheel (the photo's hue cloud plus S/M/H grading handles and harmony ghost advice).
- **Efficiency is a product value.** No effect may cost frame time on the photo path. The UI chrome must render cheaply:
  avoid full-screen blur under the canvas, heavy shadows, and constant animation.
- **The implementation target is Slint 1.19** on a wgpu/femtovg renderer. It supports rounded rects, gradients, drop
  shadows, opacity, clipping, paths, animations, custom fonts and images. Design for that, and flag anything that would
  need custom rendering.

## Deliver
1. **`docs/ui/V2-DESIGN.md`:**
   - **Critique:** a short, frank critique of the current build (the 10 biggest problems).
   - **Three distinct directions,** each with:
     - a name and a mood;
     - the layout concept;
     - its signature innovation(s);
     - how it stays intuitive for a Lightroom user;
     - a score of 1–5 for aesthetics, intuitiveness, innovation and build cost.
   - **The recommendation:** one direction, fully specified:
     - layout grid and breakpoints (1920×1080 and 2560×1440, plus a 1440×900 minimum);
     - panel anatomy;
     - **design tokens** (neutral greys, the accent, the advice amber, type scale, spacing, radii, elevation, motion
       durations);
     - iconography (stroke style; licence-safe sources only, e.g. Lucide/MIT);
     - **states** for every control (idle, hover, focus, active, changed, disabled, advice);
     - how each signature interaction looks on canvas (the overlays and readouts for tone touch, colour touch, the
       inspector, the variation strip and Compare characters).
2. **`prototypes/develop-v2.html`:** a **high-fidelity, interactive, single-file prototype** of the recommended
   direction.
   - It uses the real photos in `prototypes/assets/` (D750.jpg, Z_f.jpg, D850.jpg; relative paths), with a filmstrip to
     switch between them.
   - It must demonstrate:
     - the Basic sliders live on the photo;
     - tone touch and colour touch on the canvas with their readouts and range highlight;
     - the inspector;
     - the variation strip;
     - Compare characters (four looks);
     - the command bar;
     - the edit river with scrubbing and snapshots;
     - before/after.
   - Inline CSS and JS, and no network dependencies other than an optional Google Font.
   - It must be smooth at 1920×1080.
   - **It must look like a premium, category-defining pro tool, not a form.**
3. **`docs/tasks/P5-01-result.md`:** what you built, the open design questions for the owner, and the Slint feasibility
   notes.

**Rules:**
- No git.
- Write only those three files, plus additions under `prototypes/` if you need them (no external assets except the given
  photos).
- **Do not** name or imitate another product's branding.
- Never open a browser window. DeepSeek will render screenshots headless afterwards.
