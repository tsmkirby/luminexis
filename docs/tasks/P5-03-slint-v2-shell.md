# P5-03 — Rebuild lx-app to the accepted v2 design, stage 1: layout and chrome (Sol)

**The reference:**
- `prototypes/develop-v2.html` (open it as source; it is the accepted interaction and visual spec);
- `docs/ui/V2-DESIGN.md`, all of it, including the owner-review decisions and the "Status: accepted" section;
- `docs/ui/DEVELOP-UI.md`.

The existing app is `luminexis/crates/lx-app` (Slint 1.19). Keep its engine plumbing (worker, revision gate, semantic
layer, live swaps, the P4-16 GPU route).

## Stage 1 scope: layout, tokens and chrome, plus wiring to what already exists
- **Tokens.** Bring the prototype's `:root` into `ui/tokens.slint`: neutral greys, the accent, the advice amber, the type
  roles (Instrument Sans for the UI, Geist Mono for numbers; bundle the fonts if their licences allow — both are OFL —
  and record them in `docs/THIRD_PARTY.md`), radii, motion of 120–180 ms.
- **Layout:**
  - the top bar: mark, workspaces, photo title, scope chip, command field, render state, focus toggle;
  - the stage with surround and a pill row (Before/after, Clipping, Inspect, Characters, Range, Surround);
  - the right column: scope header, the Live wheel card, the intent cards (Light / Colour / Rendering / Detail /
    Optics) with one-line change summaries and badges;
  - the deck: a compact **tone strip and colour strip side by side** above a **full-width edit river** with the photo
    roll at its right end.
- **The wide layout.** When the window aspect is > 1.9 and the width ≥ 2200 px, the strips and a **vertical** river move
  into a 344 px left column (matching the right column) and the pills move into the top bar, centred over the canvas column at their natural width (measured in the prototype at 2560×1080 and 3440×1440).
- **Wire existing features into the new chrome:**
  - the Basic sliders (with changed-dots, typed values, double-click reset, Alt fine steps);
  - WB presets;
  - Rendering characters, with Compare as the **canvas-filling 2×2** (toggle closes with no change);
  - the variation strip;
  - the inspector;
  - the command bar;
  - tone touch and colour touch, with the owner's changes: **Shift = luminance, Alt = fine, Ctrl = hue; no range mask
    while dragging**; a Range toggle (Q) shows the mask only on strip hover;
  - the lens readout at the pointer.
- **The tone strip and colour strip:** draw them from the current frame (histogram and hue density), with zone and band
  dragging wired to the semantic controls (Exposure / zones; Mixer sat/hue/lum).
- **The edit river** over the existing history: nodes, the lit path, pins (S), scrub preview, click to return. Branches
  are kept when editing after a return.
- **Live wheel:** the hue cloud from `lx-chroma` on the current frame, and the S/M/H handles. Bind them to
  colorbalancergb at **full range** (V2-DESIGN). If the semantic bindings for grading don't exist yet, add them in
  `lx-semantic`, with ownership tests. Harmony chips and the advice use `lx-chroma`'s relationship fitting if it is
  exposed; otherwise show the chips and note the gap.

**Evidence:**
- offscreen screenshots `docs/ui/shots/p5-03-{1920x1080,2560x1080,3440x1440,compare,colourtouch}.png`;
- the photo-area share at each size, compared with the prototype's measurements;
- `--bench-latency` unchanged or better.

**The environment can't run cargo.** Write the code and tests, and list exact commands for DeepSeek, which verifies with
real cargo.

**Rules:**
- No git.
- Don't touch `ports/`, `spikes/` or `lx-pipe/src/gpu` (Grok is working there).
- No GUI windows. Originals are read-only.
- Never use reduced-resolution previews.

**Deliverable.** `docs/tasks/P5-03-result.md`.

## Addendum (owner, 2026-12-14): hovering the photo highlights the strips
- Hovering the canvas highlights the tone zone and the colour band of the pixel under the pointer, with exact markers
  (the pixel's EV on the tone strip, its hue on the colour strip; none for near-neutral pixels).
- During tone or colour touch the markers follow the pressed pixel's live value.
- See `prototypes/develop-v2.html` `probeAt` and `drawRibbons`. If stage 1 is already done, carry this into stage 2.
