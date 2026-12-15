# P5-11 result: colour strip direct manipulation

**Changed**
- `lx-semantic/src/mixer.rs`: Hue semantic is now -100..100 = percent of the way to the neighbouring colorequal node
  (`NODE_SPACING_DEG` = 45 deg, gain 0.45; +100 reaches the next node, -100 the previous). Added `hue_shift_degrees`.
  Test updated (+-100 -> +-45 deg, checked against `node_hue`). End-to-end calibration (as for the Live wheel) still to do.
- `lx-app/ui/shell.slint`: `Ribbon` strip 1: S/H/L mode buttons removed; dots drawn from a `BandDot` model (x = hue shift with
  dotted tether, y = luminance, fill = resulting colour, saturation ring clockwise/bright for +, counter-clockwise/grey for -,
  thicker while adjusting, "H+20 S+35 L-10" readout on hover or drag); new `band-press/band-move/band-wheel` callbacks;
  double-click and Delete reset the band.
- `lx-app/ui/app.slint`: `band-dots` property, callbacks, Colour panel blocks use resulting colour and delta text
  (single delta or a dot when several).
- `lx-app/src/controller/v2.rs`: `band_press/band_move` (5 px lock; vertical = luminance, horizontal = hue with one band
  spacing = 100, Shift = saturation, Alt = fine), `band_wheel` (+-5, Alt +-1, commits after 600 ms idle via
  `arm_wheel_timer`/`wheel_flush`), `band_dot`/`band_colour`, release/cancel handling, keyboard nudge (arrows = luminance,
  Ctrl or Left/Right = hue, Shift = saturation, step 5, Alt 1). `controller.rs` fills the dots model. Two unit tests added.
- `lx-app/src/headless.rs`: `--screenshot-v2` now also writes the three P5-11 shots.
- `docs/ui/CONTROLS.md`: hue model and strip interaction documented.

**Tests** (`cargo test --release --offline -p lx-app -p lx-semantic -- --test-threads=1`): all pass, 0 failures
(lx-app lib 19 incl. 2 new, integration 1 each incl. `gpu_rotated` which passed this run; lx-semantic 7 + 2 + 3 + 12).

**Screenshots** in `docs/ui/shots/`: `p5-11-strip-edits.png`, `p5-11-colourtouch.png`, `p5-11-tonetouch.png`
(plus the existing p5-05 set regenerated).

## Follow-up (owner)
- Saturation ring shows only while saturation is being adjusted (Shift-drag, or wheel until the 600 ms commit), on the strip
  dot and on the Colour block. At rest there is no ring; the fill alone shows the total change. Driven by `sat-active` /
  `strip-active` window properties set in `controller/v2.rs`; shared `SatRing` component in `shell.slint`.
- The 8 Colour blocks are 44 px swatches with no permanent text or marker; fill = the same `band_colour` as the dots. Same
  controls as the strip (drag up/down = luminance, left/right = hue with one block width = 100, wheel or Shift+drag =
  saturation, Alt fine, double-click resets the band).
- Readout (per the owner's correction): hovering a strip dot or a block shows that band's values ("H+20 S+35 L-10", nothing
  if unchanged); it also shows during drag/wheel. On blocks it is a small pill above the swatch. Absolute values live in
  "Precise values". **Note for V2-DESIGN.md (owner edits it):** values on hover/adjust only; ring only while adjusting saturation.
- Screenshots regenerated with `--screenshot-v2`: `p5-11-strip-edits.png` (at rest, no ring), `p5-11-sat-adjust.png` (wheel on
  Blue in progress; ring on dot and block; blocks visible), `p5-11-colourtouch.png`, `p5-11-tonetouch.png`.
- Tests: all lx-app and lx-semantic pass, 0 failures. Only lx-app files changed in this follow-up.
