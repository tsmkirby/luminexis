# P5-02 — Develop UI overhaul, round 2: be bold (Terra)

**Opus review of round 1** (`docs/ui/V2-DESIGN.md`, `prototypes/develop-v2.html`):
- It is cleaner than the app, but it is **not** what the owner asked for ("100x more aesthetic, better laid out,
  intuitive, and importantly INNOVATIVE").
- All three directions keep the conventional left-rail / photo / right-slider-stack layout. The recommendation picked
  the safest one.
- The prototype is largely illustrative: CSS filters instead of pixel processing, a proxy colour touch, a static
  inspector and wheel.
- Bug: the "FIT / 18% GREY" label is overlapped by the photo.

**Round 2 is the most important deliverable in the project right now. Take the time to build it fully.**

## Keep (non-negotiable)
- Neutral chrome, the photo as the hero, one cool accent, and amber only for advice. "Neutral" does not mean bland:
  premium pro tools are neutral **and** beautiful (depth through tone steps, light borders, precise type, generous
  rhythm).
- Principle 7: every idea must be **innovative AND intuitive**. A Lightroom user must find every value within one look
  or one keystroke, and Lightroom-like controls remain the fallback **inside** the new concept.
- The feature list from P5-01, every gesture's keyboard path, no reduced-resolution renders, and Slint-buildable chrome.

## Change: make the photo the control surface, and bring the controls to the photo
Develop **one** bold direction, built from ideas like these. Improve on them; don't just copy them.
1. **A tone ribbon instead of five tone sliders.**
   - A full-width band under the photo shows the photo's **live luminance histogram**, split into five zones (Blacks,
     Shadows, Exposure/mid, Highlights, Whites).
   - Drag a zone up or down to edit it. Hovering a zone lights those pixels on the photo. Clipping shows at the ends.
   - It is the same data as the sliders (they stay in the panel, synced), but now **visible and directly
     manipulable**. Tone touch on the photo moves the same zone.
2. **A hue ribbon for the Mixer.**
   - A continuous spectrum strip showing **where the photo's colours actually live**: the hue distribution as a glowing
     density.
   - Eight band handles: drag one vertically for saturation, with modifiers for hue and luminance, matching colour touch.
   - Clicking the photo lights the band position on the ribbon.
3. **A contextual lens.** While you touch the photo, a small radial readout or palette appears **at the pointer**: the
   zone or colour, the value, and a mini dial. The big panels become optional detail.
4. **A Character carousel.** Rendering characters appear as large live tiles that flank or overlay the photo, with an
   A/B wipe on hover. They are not a cramped shelf.
5. **The edit river as a real, beautiful timeline:**
   - thumbnails of each step;
   - snapshot pins;
   - scrubbing previews on the main photo;
   - branches shown.
6. **A right column that is calm.**
   - Collapsible **intent cards** (Light, Colour, Rendering, Detail, Optics), each with a one-line summary of what is
     changed (e.g. "Exposure +0.4 · Shadows +18"), expanding to precise sliders.
   - The Live wheel sits at the top as a beautiful instrument, not a thumbnail.
7. **Chrome that recedes.** Panels can auto-hide to an edge (F to toggle); a focus mode leaves only the photo, the
   ribbons and the lens.

## Quality bar
- **Real pixel processing in the prototype.** Load the JPEGs into a canvas and apply Exposure, Contrast and the tone
  zones, plus WB, Saturation, Vibrance and the Mixer, with per-pixel JS (reuse the pipeline in
  `prototypes/develop-ui.html`).
  - The ribbons' histogram and hue density are **computed from the photo**.
  - Colour touch samples the real pixel and moves the real bands.
  - The range highlight is a real mask.
  - Keep it smooth: process a fit-size canvas off the main path if needed (OffscreenCanvas or chunked); do not lower
    the displayed resolution.
- **Visual craft:**
  - Inter, or a similar typeface, with tabular figures;
  - a strict 4/8 px grid;
  - refined sliders (fill from neutral, value pills, a changed-dot);
  - subtle depth (2–3 surface tones, hairline borders);
  - motion of 120–180 ms ease-out, with no constant animation;
  - icons drawn inline as SVG in a consistent stroke style.
- **No layout bugs at 1920×1080 or 2560×1440.** Check your own layout carefully (no overlaps, no clipped labels).

## Deliver
- `docs/ui/V2-DESIGN.md`: rewrite it with this direction. Keep a short note of round 1 as "rejected: too
  conventional".
- `prototypes/develop-v2.html`: replace it with the new single-file prototype.
- `docs/tasks/P5-02-result.md`: what each innovation is, why it is intuitive, and what is still illustrative (keep that
  list honest and short).

**Rules:**
- No git.
- Use only the given photos.
- Don't imitate another product's branding.
- No browser windows. DeepSeek and Opus render screenshots headless afterwards.
