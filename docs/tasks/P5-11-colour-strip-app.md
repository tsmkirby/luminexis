# P5-11: colour strip direct manipulation in the real app, plus edit screenshots (Sonnet)

**Spec.** `docs/ui/V2-DESIGN.md`, "Colour strip direct manipulation" (the last sections). The reference
implementation is `prototypes/develop-v2.html`; search for `hueShiftDeg`, `bandColour`, `satActive`,
`hueRib.onpointerdown`, `hueRib.onwheel` and `chips8`.

**In `luminexis/crates/lx-app`** (Slint `ui/shell.slint` component `Ribbon` with `strip == 1`, `ui/app.slint`, and
the controller strip handlers in `src/controller/v2.rs`: `strip_press`, `strip_move`, `strip_release`, `adjust_strip`):
1. **Band dot drag:**
   - lock direction after 5 px;
   - vertical = luminance; horizontal = hue toward the neighbour (±100 = all the way; one band spacing on the
     even axis = 100);
   - Shift+drag (any direction) = saturation;
   - Alt = fine; double-click = reset.
2. **Mouse wheel over a band = saturation** (±5 per notch, Alt ±1). Commit once after a short idle, as the prototype
   does.
3. **Dot rendering:**
   - x offset by the hue shift (with a dashed tether line to home), y = luminance;
   - fill = the band's resulting colour (hue, saturation and luminance applied, as `bandColour` does);
   - a saturation **ring**: an arc of |sat|/100 of a turn, clockwise and bright for +, counter-clockwise and grey for −,
     thicker while adjusting;
   - readout "H+20 S+35 L−10" on hover or drag.
4. **Remove the S/H/L mode buttons** from the colour strip. The keyboard nudge keeps working (arrows = luminance,
   Ctrl = hue, Shift = saturation, or similar; document it). "Precise values" stays.
5. **The Colour panel's 8 band blocks** (the Mixer swatches) show the same resulting colour and deltas.
6. **Hue model.** `lx-semantic` `mixer` maps band hue to darktable colorequal's per-node hue shift. Change it so +100
   means a shift of the full angular distance to the neighbouring colorequal node in that direction (−100 likewise
   toward the previous node), using colorequal's own node hues (see the comments at the top of `mixer.rs`).
   - Keep everything else in `lx-semantic` unchanged.
   - Update its tests and `docs/ui/CONTROLS.md`.
   - Note that end-to-end calibration (as for the Live wheel) is still to do.

**Screenshots** (offscreen only, never open a window). Extend `src/headless.rs` `--screenshot-v2` with:
- `p5-11-strip-edits.png`: Basic tone edits (for example Shadows +30, Highlights −25) and mixer edits on several bands
  (one hue shift, one luminance, one saturation ± so the rings show), so both strips visibly reflect the edits, with
  the Colour panel blocks in view.
- `p5-11-colourtouch.png`: a colour-touch drag in progress on the photo with edits applied.
- `p5-11-tonetouch.png`: a tone-touch drag in progress.

Build and run from `C:\Dev\LUMINEXIS\luminexis`:
```
export LX_RUNTIME="$(pwd)/runtime/darktable" PATH="$(pwd)/runtime/darktable/bin:$PATH"
cargo test --release --offline -p lx-app -p lx-semantic -- --test-threads=1
cargo run --release --offline -p lx-app -- --screenshot-v2 ../docs/ui/shots "C:/Dev/LUMINEXIS_data/corpus/nikon/Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF"
```

**Rules:**
- No git.
- Never open a GUI window.
- Never modify the RAW (it is read-only).
- Don't loosen any test. All existing lx-app and lx-semantic tests must pass, except the known `gpu_rotated` status
  (report it).
- Touch only `lx-app`, `lx-semantic` (the mixer), `docs/ui/CONTROLS.md` and the result file.

**Report** in `docs/tasks/P5-11-result.md`: what changed, the test results and the screenshot list.
