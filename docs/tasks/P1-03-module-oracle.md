# P1-03 — Per-module oracle fixtures via the darktable bridge (Sonnet)

Goal: for a darktable module M, export its exact input and output buffers inside the real pipeline, plus its
parameters, so a Rust port of M can be tested in isolation.

Use the working S6 bridge (`spikes/s6_dt_bridge`: `dtbridge.dll`, `src/lib.rs`, `examples/render.rs`,
`dtb_render_filter(..., "pre:<op>")`, `dtb_set_param`, `dtb_set_enabled`, `dtb_history`). Read
`docs/phase0/S6-result.md`. Work in `tools/module_oracle/` (a standalone crate depending on the S6 crate by path, or a
copy of it). Do NOT edit `luminexis/` (Grok's workspace) or `spikes/`.

1. **Tap semantics.** Establish exactly what `pre:<op>` returns: is M included or excluded? Prove it with exposure,
   where ×2 is known. Then define:
   - `input(M)` = the buffer entering M;
   - `output(M)` = the buffer leaving M.

   Both are float RGBA in the pipe's working space at that point (state which space: for colorbalancergb and rgbcurve
   it should be linear Rec.2020 scene-referred; verify from the module's `input_colorspace`/`output_colorspace`, or
   from the iop_order position).
2. **Export cases** at `Fit(512, 512)` from `leica_m10.dng` (a copy) and one Nikon NEF from
   `C:\Dev\LUMINEXIS_data\corpus\nikon`:
   - **colorbalancergb**, with the module enabled after setting fields via `dtb_set_param` (use the introspection
     field names): 8 cases.
     1. defaults;
     2. vibrance +0.5;
     3. saturation (global) +0.3;
     4. chroma (global) −0.3;
     5. shadows lift hue 200° / chroma 0.2;
     6. highlights gain hue 40° / chroma 0.2;
     7. contrast +0.2;
     8. a combined case.
   - **rgbcurve**: 4 cases. The default (identity) and 3 curves set via XMP or params: an S-curve on luminance, a
     red-channel-only lift, and a curve with clipping.
3. **Output:** `ports/fixtures/<module>/<case>.in.f32`, `.out.f32` (raw little-endian, w×h×4) and `<case>.json`
   (w, h, every introspected field name and value of the module's params, the module version, and the pipe working
   profile). Also write `ports/fixtures/<module>/README.md`.
4. **Sensitivity**, to set honest tolerances: render each case twice (repeatability), then report the max/mean of
   `output − input` (how much the module changes things). Write `docs/tasks/P1-03-result.md`.

Rules:
- the corpus and fixtures are read-only (copies only, hash before and after);
- never open windows;
- no git commands;
- report real numbers.
