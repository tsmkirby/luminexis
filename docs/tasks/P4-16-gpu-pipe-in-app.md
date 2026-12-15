# P4-16 — Put the native GPU pipe into lx-app, with a hybrid fallback (Sol)

**Read:**
- `docs/tasks/P4-14-result.md` (the GPU pipe v0: architecture, API, approved gates, open issues)
- `docs/adr/ADR-002-quality-efficiency-gates.md`
- `docs/ui/DEVELOP-UI.md` (the engineering rules: never block the UI thread; never reduced resolution)
- the `lx-app` worker, controller, display and headless code
- the `lx-pipe` `gpu/` module

## Goal
Slider edits go through `lx-pipe`'s GPU graph whenever every enabled module after the cached prefix has a GPU twin:
**exposure, sigmoid and display** today. Anything else falls back to today's bridge path, unchanged.

## Requirements
1. **The prefix cache.**
   - On load, tap the working image once (`pre:exposure`, with exposure disabled, as P4-14 does) at Fit, and upload it.
   - **Invalidate and re-tap** when a prefix-side control changes: WB Temp/Tint and presets (`channelmixerrgb`,
     `temperature`). Show the render state while it re-taps.
2. **Routing.**
   - **Use the GPU path when** the active character is Sigmoid and every non-prefix module that the semantic state
     enables has a twin.
   - **Otherwise** use the bridge preview path, exactly as today. Examples: Contrast/Vibrance/Saturation (which enable
     `colorbalancergb`), Highlights/Shadows/Whites/Blacks (`toneequal`), the Mixer (`colorequal`), AgX, Filmic, Base
     curve.
   - Log which path each frame took.
   - Switching paths must not change the image beyond the approved gates (ADR-002; P4-14 Opus approval).
3. **Display.** The GPU display stage produces sRGB8. Read it back into the Slint image for now, as one readback per
   frame. Zero-copy sharing with Slint's renderer is a later task; note what it needs.
4. **Orientation (flip).** Resolve the P4-14 open issue so the GPU frame is oriented exactly like the bridge frame. Test it
   on a rotated corpus image if one exists; otherwise synthesise the test with darktable's flip params.
5. **Tests.**
   - For an exposure drag on the GPU path, the displayed frame equals the bridge frame within the approved
     display/sigmoid gates.
   - Path switching (enable Contrast, then reset it) works correctly.
   - A WB change triggers a re-tap.
   - Undo and redo across both paths work.
   - The originals are hashed before and after.
6. **Bench.** `--bench-latency` with a "path" column. Report the slider drag p50/p95 on the GPU path vs the bridge path at
   full fit resolution, the first-frame cost and the memory.

**The environment cannot run cargo.** Write the code and tests, and list exact commands for DeepSeek.

**Rules:**
- No git.
- Don't touch `ports/`, `spikes/`, `lx-dtbridge`, or `lx-pipe/src/gpu` internals (request API additions in the result
  instead).
- No GUI windows. Originals are read-only.

**Deliverable.** `docs/tasks/P4-16-result.md`.
