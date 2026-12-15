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
