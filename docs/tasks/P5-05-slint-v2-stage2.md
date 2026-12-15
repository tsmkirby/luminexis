# P5-05 — lx-app v2, stage 2: fix the verification failures and finish the polish (Sol)

**Read:**
- `docs/tasks/P5-03v-result.md` (the DeepSeek verification: FAIL)
- `docs/tasks/P5-03-result.md`
- `docs/ui/V2-DESIGN.md` (all of it, including the later owner decisions)
- `prototypes/develop-v2.html`

## Fix (tests must pass under plain `cargo test -p lx-app -p lx-semantic -- --test-threads=1`, with no forced `LX_FIT_PX`)
1. **Viewport fit is the design.**
   - Update `photo.rs:66` and `gpu_hybrid.rs:18` to assert the **viewport fit size** (full resolution of the displayed
     rectangle) instead of the constant `FIT = 1600`.
   - Keep an explicit `LX_FIT_PX` case as a separate test.
   - Remove the forced `LX_FIT_PX` from the test scripts.
2. **The colour-touch neutral gate** (`colour_touch.rs:246`): at the viewport size the cool metal pixel measures OKLab
   chroma 0.055.
   - **Do not raise the 0.05 gate.**
   - Re-derive the probe points from the actual frame at the size being tested, e.g. a pixel the inspector reports as
     neutral; or make the gate resolution-independent by measuring on a fixed-size local mean.
   - Document the choice.
3. **Latency.** At 1600 the slider p50 went from 69 to 91 ms. Find the regression (for example extra strip or wheel
   computation on the render path, or per-frame histogram work on the UI thread) and remove it. The strip and wheel
   analysis must run off the UI thread and must not delay the frame.
4. **The wide rail is 344 px** (owner), not 320.
5. **Hovering the photo highlights the strips** (V2-DESIGN addendum; not implemented in stage 1):
   - the tone zone and colour band light up, with exact markers;
   - the markers track the pressed pixel during a touch.
6. **Polish:**
   - the Live wheel cloud is squeezed at the centre: scale chroma to the ring as the prototype does;
   - the tone strip's zone labels collide: abbreviate when narrow, as the prototype does;
   - the title shows camera make and model (EXIF), not the file name;
   - the colour strip is **evenly spaced** with the piecewise axis (V2-DESIGN).

**Evidence:**
- screenshots regenerated;
- the photo-area shares;
- `--bench-latency` at the viewport size and at 1600, both ≤ the stage-1 baseline (69 ms p50 at 1600).

**Rules:** as P5-03. The environment can't run cargo; list commands for DeepSeek.

**Deliverable.** `docs/tasks/P5-05-result.md`.

## Addendum (owner, 2026-12-15): Touch sample setting
- Add **Settings › Touch sample: Pixel / 3×3 / 5×5 / 10×10**, persisted, **default 3×3** (owner). See `V2-DESIGN.md`, "Touch sample", and
  `prototypes/develop-v2.html` `sampleAt`.
- Tone: average **linear** luminance over the patch, then EV.
- Colour: sum each chromatic pixel's band weights, chroma-gated, then normalise, so the bands move in the ratio of the
  colours present. Drop bands < 10% and renormalise. Below 30% chromatic coverage, show "no colour".
- Use it for tone touch, colour touch, the strip markers and the inspector.
- Tests:
  - a synthetic 70/30 blue/aqua patch yields weights ≈ 0.7/0.3 at 5×5;
  - Pixel mode is unchanged from today; the default is 3×3.
