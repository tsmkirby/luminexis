# P3-06 — Develop slice 3: tone touch, pixel inspector, variation strip (+ Terra fixes) (Sol)

**Objective.** Make the photo the main control surface (`docs/ui/DEVELOP-UI.md` interactions 1, 2 and 4) in the Rust/Slint
app `luminexis/crates/lx-app`. Fold in the accepted fixes from Terra's UX review.

**Read first:**
- `CLAUDE.md`
- `docs/ui/DEVELOP-UI.md`, including the engineering rule **no reduced-resolution previews**
- `docs/ui/CONTROLS.md`
- `docs/tasks/P2-06-result.md`
- `docs/tasks/P3-05-result.md` (Terra's review)
- `prototypes/develop-ui.html`: the reference behaviour for tone touch, the inspector and the strip; reimplement it, do
  not copy its JS pixel maths
- `lx-app/src/{controller,worker,revision,display,headless}.rs`
- `lx-semantic` (the registry and `compose`)

## Owner rules
- **Every preview is a full fit-resolution render.** This includes each variation-strip tile, which is cropped from or
  shown as a full fit render, never rendered small and upscaled.
- The UI holds no pixel algorithms beyond reading the displayed or float frame for the inspector readout.
- Controls write semantic state only.
- Original RAWs are read-only; hash them in the tests.
- No GUI windows on the owner's desktop: offscreen tests and screenshots only.

## Requirements
1. **Pixel inspector** (`I`, plus a new footer toggle "Inspector" with an icon and explicit on/off).
   - The loupe at the pointer shows:
     - the tone zone (EV relative to mid-grey, from the **linear float** frame, not the sRGB bytes);
     - the hue band;
     - clipping (any channel ≥ 1.0, or ≤ 0);
     - mask membership ("Global" for now).
   - Use the zone boundaries from `CONTROLS.md` / the tone-equalizer band mapping, so the inspector and tone touch agree.
   - Arrow keys move the probe 1 px; Shift+arrow moves it 10 px.
   - Click opens a mini-panel with the 2–4 Basic controls that move this pixel. They are live controls with the standard
     behaviour (typed values, double-click reset, Alt fine steps). The panel has a close action.
   - Inspecting never edits.
   - Keep the float frame for the inspector in normal runs, not only under `LX_KEEP_FLOAT`; mind the memory.
2. **Tone touch** (`T` or the footer).
   - A vertical drag on the photo adjusts the Basic control for the zone under the press point: Blacks, Shadows,
     Exposure, Highlights or Whites. The zone locks at press.
   - A readout near the pointer, not covering it, reads like "Shadows +40".
   - An affected-area overlay (pixels in the locked zone) shows during the drag.
   - Release commits one history entry, and the panel shows the exact value.
   - Keyboard: `T` then ↑/↓ (Shift ×10) on the inspector probe's zone.
   - Undo and reset must work.
3. **Variation strip** (`V` on the focused control).
   - Five tiles at −2…+2 steps, using the registry's variation-strip step, each labelled with its exact value.
   - ←/→ select, Enter applies (one history entry), Esc cancels.
   - The wheel changes the step size, and the step size is shown.
   - Each tile is a real full fit-resolution render of that state. Render the five through the cached preview pipe in
     sequence with revision tags, and cancel stale renders when the step or control changes. Show a rendering state per
     tile.
   - Decide and document how the tiles are presented: e.g. five full-width horizontal bands of the same frame, or a 5-up
     with each tile a crop of its full render around the inspector probe or centre. Never downscale the render
     resolution.
4. **Terra fixes** (from P3-05):
   - a visible "Command  Ctrl+K" affordance in the top bar;
   - command results state the operation explicitly ("Shadows: +40 → +60" for relative, "Set Shadows to +20" for
     absolute) with an "Enter to apply · Esc to close" hint;
   - the WB menu shows a check on the current preset and a visible keyboard focus row, and is not wider than needed;
   - changed dots are 6 px, and label/value contrast is raised (the muted text is at least #a8a8a8 on the panel);
   - the Live wheel placeholder shrinks to a compact labelled row until slice 4;
   - the edit river placeholder reads "History coming in a later build" and is compact;
   - the canvas surround is selectable: black, 18% grey and white. **Keep 18% grey as the default and keep its current
     value, about sRGB #777 (L\* 50).** Terra's #2e2e2e is not 18% grey; do not adopt it;
   - the top-bar latency readout labels what it measures ("input → frame").
5. **Redundant render.** When a slider is released at the value whose drag frame is already shown, do not re-render the
   identical state. Reuse the shown frame as the committed frame, keyed on semantic-state equality. Today this costs
   about 63 ms per release.
6. **Tests and evidence:**
   - Pointer tests:
     - the inspector readout at known pixels matches a direct calculation from the float frame;
     - a tone-touch drag on a shadow pixel changes Shadows, and a bright pixel changes Highlights or Whites;
     - the variation strip apply equals the commit of the same value (bit-identical render hash);
     - Esc leaves the state untouched.
   - Screenshots under `docs/ui/shots/`: `p3-06-inspector.png`, `p3-06-tonetouch.png`, `p3-06-variation.png`, and
     `p3-06-basic.png` after the fixes.
   - `--bench-latency`: report the drag frame and release p50/p95 at full fit size; the release should now be about 0 ms
     when the value is unchanged. Also report the time for the variation strip's first tile and for all five.
   - `cargo test -p lx-app` and `-p lx-semantic` pass.

**Rules:**
- No git.
- Do not touch `ports/`, `spikes/`, `lx-dtbridge` or `lx-pipe` (Grok is working there; if you need a bridge feature,
  write it down as an open issue), or ChromaScope.
- Network access for `cargo fetch` is fine.
- Build with cargo from `%USERPROFILE%\.cargo\bin`.

**Deliverable.** `docs/tasks/P3-06-result.md`: what was built, the strip presentation decision, screenshots, latency
numbers and open issues.
