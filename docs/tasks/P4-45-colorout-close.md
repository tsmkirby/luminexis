# P4-45: close colorout's two residuals (DeepSeek)

See `docs/tasks/P4-41-result.md`, "What would close the two colorout residuals".

1. **Fix the capture bridge layout.** `p434_colorout_piece_t` lacks the `alignas(64)` of `dt_colormatrix_t`, so
   `cmatrix`, `xform` and `unbounded_coeffs` are read 14 floats short.
   - Spell the real offsets (or read through `dt_colormatrix_t`).
   - Add a static/size assertion against the real struct.
   - Re-capture the affected colorout cases (at least the four `thread-tiles-and-lane-three` matrix cases), hashing
     the originals before and after.
   - Make the extrapolation (`>= 1`) arm **asserted at tolerance 0** in gate 3; it is currently only reported.
2. **PQ/HLG curves:** recover the shipped lcms2 `cmsBuildSegmentedToneCurve` evaluation the way P4-42 recovered RCD's
   (disassembly or GIMPLE of the shipped lcms build), then transcribe it and assert it. If it can't be closed, report
   precisely why.
3. **Audit the other `p434_*_piece_t` replicas** (flip, crop, gamma, finalscale) for the same alignment bug. Re-run
   their gates.

**Rules:**
- No git.
- Edit only `tools/module_oracle/`, `ports/lx-op-colorout/` and (only if the audit finds a layout bug) the affected
  port's tests.
- Never loosen a tolerance.
- Append to `docs/tasks/P4-41-result.md`, writing the section first and updating it as you go.
