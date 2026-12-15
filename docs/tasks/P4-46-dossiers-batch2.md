# P4-46: source dossiers, batch 2 (Luna): shadhi, bilat, atrous

From `docs/tasks/P4-31-module-census.md`, these are the next common modules (shadows and highlights, local contrast, contrast equalizer). Write one dossier per module
in `docs/ports/<module>.md`, in the same format and depth as `docs/ports/toneequal.md` and `docs/ports/colorin.md`.
darktable 5.6.2 source is `spikes/s4_dt_build/src` (read-only).

**Each dossier covers:**
- params, versions and legacy_params;
- defaults;
- commit_params and the piece data;
- modify_roi_in/out and distort_transform/backtransform (for flip, crop and finalscale);
- process paths (plain, SSE, OpenCL kernels);
- every libm call and -ffast-math hazard;
- tiling;
- threading;
- which `lx-*` crate or semantic control consumes it.

Also write a fixture plan `docs/ports/<module>-fixtures.json` in the existing schema (see
`docs/ports/colorin-fixtures.json`), covering every mode and boundary.

**Notes:**
- **Depth:** match `docs/ports/toneequal.md` (about 15 KB). Batch 1's 3 KB drafts had to be redone. Follow every
  helper to the arithmetic:
  - bilat → `common/bilateral.c` (the grid splat, blur and slice);
  - atrous → its wavelet decomposition and the `eaw` kernels;
  - shadhi → its gaussian/bilateral blur choice.
- **Mark nothing "unverified"** that the source can settle.

**Rules:**
- No git; no code.
- Cite file:line for every claim and mark anything unverified.

**Report:** `docs/tasks/P4-46-result.md`, with one paragraph per module (size, hazards, proposed gates).
