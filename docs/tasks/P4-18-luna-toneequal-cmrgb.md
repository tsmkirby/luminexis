# P4-18 — Luna: dossiers + fixture plans for toneequal and channelmixerrgb (one batched call)

**Why.** The Basic sliders Highlights, Shadows, Whites and Blacks drive `toneequal`. Temp, Tint and the WB presets drive
`channelmixerrgb` (CAT16). Neither has a dossier yet, and both are needed for the native GPU pipe to cover every Basic
slider.

**Read:**
- `docs/PORTING.md`
- the depth and format to match: `docs/ports/agx.md` and `docs/ports/agx-fixtures.json`
- `docs/ui/CONTROLS.md`: how our controls bind to these two modules, so the plans cover the bound fields first
- the source: `spikes/s4_dt_build/src/src/iop/{toneequal,channelmixerrgb}.c` and their helpers (guided filter, EIGF,
  `chromatic_adaptation.h`, `colorchecker`), read-only

## For each module
Write `docs/ports/<module>.md` covering:
- the call graph with file:line;
- `commit_params` and `process` for every mode (toneequal: the guided filter vs EIGF, the details/smoothing,
  exposure/contrast compensation; channelmixerrgb: every adaptation method, the gamut handling, the grey/normalisation
  modes);
- the layout, versions and `legacy_params`;
- numerics (flag likely compiler lowering for later checking in the s4 DLLs);
- neighbourhood behaviour, ROI and tiling;
- OpenCL differences;
- the ranked hazards.

Write `docs/ports/<module>-fixtures.json` covering every mode and extreme, and the **CONTROLS.md-bound fields first**.
It must be precise enough for DeepSeek to capture without reading C.

**Rules:**
- No git.
- Write only those four files and `docs/tasks/P4-18-result.md` (a one-screen summary with the open questions for Sol's
  later review).
