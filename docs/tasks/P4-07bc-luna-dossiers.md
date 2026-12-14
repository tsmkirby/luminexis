# P4-07b/c — Luna: dossiers + fixture plans for rawprepare, temperature, colorin (one batched call)

**Read first:**
- `docs/tasks/P4-07-raw-side-breakdown.md` (your steps are 07b and 07c)
- `docs/ports/raw-side-plan.md`
- `docs/ports/raw-side-map.md`: Haiku's source map, your starting point. **Verify every `[scan]` item yourself;** don't
  trust it blindly.
- `docs/PORTING.md`
- the depth to match: `docs/ports/sigmoid.md` and `docs/ports/agx.md`
- the fixture-plan format: `docs/ports/agx-fixtures.json`

Source: `spikes/s4_dt_build/src/src/iop/{rawprepare,temperature,colorin}.c` and `common/iop_profile.c`, read-only.

## For each module
Write `docs/ports/<module>.md` covering:
- the call graph with file:line;
- `commit_params` and `process` for every mode and path;
- the params and data layout and size, with versions and `legacy_params`;
- numerics (float/double, intrinsics; note where compiler lowering is likely and must be checked in the s4 DLL);
- ROI and crop handling and **CFA phase after crop** (rawprepare);
- OpenCL differences;
- the ranked hazards.

Write `docs/ports/<module>-fixtures.json` (`{case, params, note}`) covering:
- every mode and param extreme;
- **both taps:** `pre:colorin` for camera RGB and `post:colorin` for working RGB, where relevant;
- the corpus cameras (the Nikons, the Leica DNG, the Canon CR3);
- synthetic CFA phase ramps and odd crops (rawprepare);
- WB presets and the bogus-daylight fallback (temperature);
- the matrix fastpath, proper and blue-mapping paths, and one lcms2-fallback case (colorin).

The plans must be precise enough for DeepSeek to capture them without reading C.

For **colorin**, the matrix path is the priority. Scope the lcms2 fallback, but keep it brief.

**Rules:**
- No git.
- Write only those six files and `docs/tasks/P4-07bc-result.md` (a one-screen summary with the open questions for Sol).
- Everything else is read-only.
