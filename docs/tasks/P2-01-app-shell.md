# P2-01 — `lx-app` Develop shell (slice 1 of docs/ui/DEVELOP-UI.md)

**Objective.** The first runnable LUMINEXIS Develop view in Rust + Slint. It renders a real RAW through darktable via
`lx-dtbridge`, with Exposure bound for real.

**Read first:**
- `CLAUDE.md`
- `docs/ui/DEVELOP-UI.md` (the definition; follow its layout, tokens, standard control behaviour and engineering rules)
- `docs/adr/ADR-001-foundation.md`
- `docs/PHASE1-PLAN.md`
- `luminexis/crates/lx-dtbridge/src/engine.rs` (Engine API: `start`, `load`, `set_param`, `render(RenderSize)`, …) and its
  tests, to see how the runtime is located.

**Reference.** GreyCard (GPL-3.0, Rust + Slint) is at `spikes/s5_greycard/src` (see `crates/greycard-slint`). Read it for
Slint patterns: image canvas, custom widgets, threading. Do not copy its look. Record any file you adapt in
`docs/THIRD_PARTY.md`.

## Requirements
1. **Crate.** Add `luminexis/crates/lx-app` to the workspace. It is a Slint UI (`slint` crate, GPL licence option) with
   `.slint` files in `ui/`.
2. **Layout.**
   - **Regions:**
     - top bar: workspace tabs, file name, zoom, render state;
     - left column: Looks / Snapshots / Masks placeholders;
     - canvas;
     - canvas footer: Before/After, Clip, Gamut, Change map toggles (placeholders allowed);
     - edit-river strip (placeholder);
     - right column: scope header "Global", a Live wheel placeholder, then the Basic panel and collapsed panel headers
       for Tone, Curves, Mixer, Grading, Detail, Lens, Rendering and Calibration.
   - **Look:** neutral-grey design tokens in one `tokens.slint`; the canvas surround is 18% grey; there is one cool focus
     colour and amber is reserved for advice.
3. **Engine.**
   - Run the engine on a worker thread, never on the UI thread.
   - Load a RAW given on the command line; the default is the Nikon corpus file in P1-08's notes. It is read-only:
     hash it before and after in the test.
   - Render at fit size, about 1600 px on the long edge. Display-encode for the canvas: linear Rec.2020 → sRGB with a
     matrix plus the sRGB TRC. Full display ICC comes later; note it as a TODO.
   - Requests are cancellable and tagged with a revision ID. Stale renders are dropped.
4. **Basic → Exposure, bound for real.**
   - It is a slider row plus a numeric field. It writes darktable `exposure.exposure` via `set_param`. Find the exact
     field name in `docs/ports/exposure.md`.
   - Behaviour:
     - commit on release;
     - double-click resets it;
     - typing a number sets it;
     - Alt+drag gives fine steps;
     - a changed-dot shows when it is not at neutral.
   - Undo/redo (Ctrl+Z / Ctrl+Shift+Z) over a simple edit-state stack.
   - Before/after: holding `\` shows the before view (exposure at its loaded value).
   - The other Basic rows (Temp, Tint, Contrast, Highlights, Shadows, Whites, Blacks, Vibrance, Saturation) are visible
     but disabled, marked "not yet bound".
5. **Latency.** Log slider-input → visible-frame time per render (`tracing` or a simple log file), and add a
   `--bench-latency` mode that reports p50/p95 over 20 scripted exposure changes.
6. **No windows on the owner's desktop.**
   - Never launch the GUI interactively during your work.
   - Add a headless screenshot mode, `lx-app --screenshot out.png [raw]`. Use Slint's software renderer or testing
     backend to render the full window offscreen to PNG: after load, after exposure +1 EV, and with `\` held.
   - Save the PNGs under `docs/ui/shots/`.
7. **Tests.**
   - Unit tests for the edit-state stack and the revision-drop logic.
   - The screenshot mode runs in a test, or is documented as a script.
   - `cargo test` passes for the workspace.

**Rules:**
- No git.
- Never touch `ports/`, `spikes/` (read-only) or ChromaScope.
- Originals are read-only.
- Network access for `cargo fetch` is fine.
- Be token-economical.

**Deliverable.** `docs/tasks/P2-01-result.md`, covering:
- what was built and the run command;
- the screenshots;
- the measured latency p50/p95, with the machine named;
- open issues.
