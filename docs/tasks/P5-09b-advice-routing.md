# P5-09b: route harmony advice to the right control (Sol, medium effort)

**Problem.** P5-09 works: the fits, chips, advice text and oracle all pass. But its Apply and hover preview turn
ChromaScope's advice into an **S/M/H colorbalancergb grade vector** for every kind of advice. For a selective hue move
("shift the red hues (wheel ≈ 5–18°) by +14 to +22° toward orange"), that tints whole tonal ranges. The D750 preview
(`docs/ui/shots/p5-09-harmony-preview.png`) turns the entire photo green.

**Route each advice kind to the control that means what the advice says:**
- **Selective hue shift** of a hue range → **Mixer hue** on the band(s) covering that range. Use the band-hue model
  from P5-11 (a fraction of the distance to the neighbouring colorequal node; `lx-semantic` mixer), with the amount
  set so the band centre moves by the recommended degrees on ChromaScope's wheel. Choose the middle of the recommended
  interval.
- **Saturation cut or boost** of a hue range → **Mixer saturation** on those bands.
- **Accent or tonal tint** for a missing node (shadows/highlights tint) → **colorbalancergb S/M/H** (the current path).
- **Multiple actions** → apply the top-ranked action only, as now. Report how the card could offer the next one.

**Check (offscreen):** on the D750, hover and apply produce a photo where only the targeted hues move (measure it:
the `lx-chroma` hue histogram before and after, with mass outside the targeted range essentially unchanged), and the
relationship fit **rises** after apply. Add a test asserting both. Regenerate the screenshots
(`p5-09-harmony-preview.png`, `-pinned`, `-auto`) into `docs/ui/shots`.

**Notes:**
- Calibrating the colorbalancergb path (wheel_map) stays in P5-04, but don't make the tint path worse.
- The status label "Previewing ·" is cut off: show the full text, for example "Previewing: Split-complementary advice".

**Rules:**
- No git.
- Offscreen only.
- `cargo --offline`.
- All lx-app, lx-chroma and lx-semantic tests pass.
- Edit `lx-app` and `lx-semantic`.

**Report:** append to `docs/tasks/P5-09-result.md`.
