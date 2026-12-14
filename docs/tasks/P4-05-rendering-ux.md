# P4-05 — Ideation: an innovative "Rendering" experience over darktable's tone mappers (Terra)

**Context.** LUMINEXIS is a Rust RAW editor. Read `docs/ui/DEVELOP-UI.md`; its concept is "Touch the photo, see before
you set". Its existing interactions are:
- the pixel inspector;
- tone touch;
- colour pull;
- the variation strip (5 real full-resolution renders);
- the Live wheel;
- ghost advice;
- the edit river;
- the command bar.

`docs/adr/ADR-002-quality-efficiency-gates.md` sets the product rule: **innovation first; default to a Lightroom-like
design wherever the innovation would be less intuitive or more complex.**

**The engine fully supports four darktable scene-to-display tone mappers, with all of their options:**
- **AgX:** 36 controls (primaries inset/rotation/outset, curve contrast/toe/shoulder, pivot, auto-tune pickers);
- **Sigmoid:** contrast, skew, target black/white, per-channel vs RGB-ratio modes, primaries;
- **Filmic rgb:** 28 controls (white/black relative exposure, contrast, latitude, shoulder/toe, preserve-chrominance
  norms, highlight reconstruction, spline types);
- **Base curve:** camera-like curves, preserve-colours modes, exposure fusion.

Control counts are in `docs/tasks/P4-02-ui-complexity-counts.md`. Lightroom has no visible tone mapper: it bakes one into
its profiles and the Basic sliders.

## The design problem
Expose **all** of this power without making a beginner face four expert modules and 30+ sliders. A Lightroom user must
never feel lost, and an expert must be able to reach every parameter.

## Deliver
1. **Three distinct concepts** for the "Rendering" experience. For each, give:
   - the mental model in one sentence;
   - what a beginner sees first;
   - how an expert reaches every parameter;
   - how mapper choice works (e.g. "characters" previewed as real renders);
   - how it uses the photo itself (inspector, tone touch, the photo's own histogram or dynamic range), the variation strip
     and the command bar;
   - how the Basic sliders (Exposure, Contrast, Highlights, Shadows, Whites, Blacks) relate to the active mapper without
     two controls fighting over one parameter.
2. **Score each concept** 1–5 on innovation, intuitiveness for a Lightroom user, expert depth, and implementation
   complexity.
3. **Recommend one,** say where it falls back to Lightroom-like, and give a short layout sketch in ASCII for the right
   panel and the canvas overlays.
4. **The risks,** and what to prototype first.

Keep it under 1,200 words. Plain Markdown, no preamble.
