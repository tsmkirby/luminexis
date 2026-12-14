# P4-08 — Colour touch: HSL editing directly on the canvas (owner request, 2026-12-14)

**Owner request.** Extend on-canvas editing (today: tone touch for Exposure, Highlights, Shadows, Whites and Blacks) to
HSL:
- click + drag **left/right** sets **Saturation**;
- **Ctrl** + click + drag left/right sets **Hue**;
- **Alt** + click + drag left/right sets **Luminance**.

The clicked point works like Lightroom's HSL Targeted Adjustment tool: it modifies the values for **the colour under the
pointer**, so it may move **more than one HSL colour band at once**.

**Reference behaviour (research, 2026-12-14).** Lightroom's TAT samples the colour under the pointer and moves "the
appropriate sliders as needed". The adjustment applies to all similar colours in the whole photo, not just the clicked
spot. A spot containing both yellows and greens moves the yellow and green sliders together, and "Visualize Range"
highlights the affected areas. Adobe does not document the exact split between adjacent bands; treat proportional
weighting as our design.
- Sources: Adobe Color Mixer help (helpx.adobe.com/lightroom-classic/desktop/process-and-develop-photos/color-mixer.html),
  Adobe HSL target adjustment tutorial, photographylife.com/how-to-use-hsl-panel-lightroom.
- Lightroom drags **vertically**. The owner specifies **horizontal**, with modifiers.

## Design (`docs/ui/DEVELOP-UI.md`, interaction 3 "Colour touch"; principle 7: innovative AND intuitive)
1. **Engine.** The Color Mixer is darktable `colorequal`, through the bridge now and the Rust port later. It has 8 nodes:
   red, orange, yellow, green, cyan, blue, lavender and magenta, the same 8 bands as Lightroom (Lightroom names them
   aqua and purple). Its per-node fields are `sat_<node>` (0..2, default 1), `hue_<node>` (−180..180, default 0) and
   `bright_<node>` (0..2, default 1), and `hue_shift` sets node placement (`colorequal.c:91,117-144`). Its curves are
   interpolated over hue (`colorequal.c:~444`).
2. **Semantic layer.**
   - Add the Color Mixer group: 24 controls, `mixer.<band>.{hue,sat,lum}`, with Lightroom-like display ranges (−100..+100
     for Saturation and Luminance, ±degrees for Hue), monotonic transfers to the native fields, exact neutrals, and
     ownership rules (only Mixer controls write `colorequal`).
   - Record the mapping in `CONTROLS.md`.
   - Add a Mixer panel: Hue / Saturation / Luminance tabs plus an "All" view, using the standard slider behaviour.
3. **Weights = how much each band actually affects that colour.**
   - At press, sample the pixel's hue and chroma from the **linear float frame** (the inspector already does this), in
     the same hue space `colorequal` uses (read the source and use that conversion).
   - Evaluate `colorequal`'s own node-interpolation basis at that hue, which gives the weight of each node (usually two
     adjacent nodes, sometimes three). Lock those weights for the drag.
   - The drag delta `d` sets, for each band `i`, `value_i = start_i + w_i * d`. Each band's start value is respected:
     existing edits are not reset.
   - Below a chroma threshold (pick it from measurement and document it), show "No colour here — try a more saturated
     spot". Do not edit.
4. **Gesture rules:**
   - **Plain press-drag:** the axis locks after about 6 px. Vertical continues as **tone touch** (as today); horizontal
     is **colour touch, saturation**.
   - **Ctrl or Alt held at press:** colour touch for hue or luminance, horizontal only.
   - **Shift** = fine (×0.25) during the drag.
   - **On Windows, a bare Alt press and release must not trigger menu focus.** Consume it.
   - **On release:** one history entry for all the bands moved. Double-click on the photo does nothing (avoid accidental
     resets). Esc during the drag cancels to the start values.
5. **Feedback (innovative and intuitive):**
   - a readout next to the pointer, not covering it, e.g. `Saturation · Blue −12 · Cyan −5`;
   - while dragging, a **range highlight** dims the pixels the change does not affect. Weight is computed from the same
     node basis, so the user sees exactly what moves; Lightroom's "Visualize Range" is a separate checkbox;
   - the Mixer panel's sliders move live, with changed-dots.
6. **Keyboard parity:**
   - `C` targets the inspector probe's colour; ←/→ change saturation, with Ctrl for hue and Alt for luminance;
     Shift ×10;
   - the command bar accepts `blue saturation -20` and `sky hue +5`. `sky` is an alias that resolves to the probe colour's
     bands or to blue/cyan; document it.
7. **Previews stay full fit-resolution.** Each drag step renders through the cached preview pipe, as tone touch does.

## Tests
- **Weights:**
  - a pure-node hue gives one band at weight 1;
  - a midpoint hue gives two bands, each at about 0.5;
  - the weights sum to 1 (or document `colorequal`'s basis if they don't);
  - hue wrap-around (magenta/red).
- **Gestures:**
  - a horizontal drag on a blue-sky pixel changes only the blue and cyan saturation fields, in the weighted proportion;
  - Ctrl changes only hue fields, Alt only brightness fields;
  - vertical still does tone touch;
  - Esc restores bit-identically;
  - undo is one step.
- **Near-neutral:** no edit is made, and the message shows.
- **Ownership:** only Mixer controls write `colorequal`.
- **Screenshots (offscreen):** `p4-08-colour-touch.png` (mid-drag, with readout and range highlight) and
  `p4-08-mixer.png`.
- **Latency:** report the colour-touch drag frame p50/p95.

**Rules:**
- No git.
- Don't touch `ports/`, `spikes/`, `lx-chroma` or `lx-pipe`.
- No GUI windows. Originals are read-only.
- Never use reduced-resolution previews.

**Deliverable.** `docs/tasks/P4-08-result.md`:
- the weighting function, with `colorequal.c` references;
- the innovative/intuitive line for each interaction;
- tests;
- latency;
- open issues.
