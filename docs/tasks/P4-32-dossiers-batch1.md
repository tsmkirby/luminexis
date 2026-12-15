# P4-32: source dossiers, batch 1 (Luna): flip, colorout, gamma, finalscale, crop

From `docs/tasks/P4-31-module-census.md`, these are the default-on pipeline gaps plus crop. Write one dossier per module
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
- colorout depends on the output and display profiles and on lcms2. Separate the matrix fast path from the lcms2
  fallback, as colorin's dossier does.
- gamma is the display encode: note what the GPU `display` twin in `lx-pipe` already does.

**Rules:**
- No git; no code.
- Cite file:line for every claim and mark anything unverified.

**Report:** `docs/tasks/P4-32-result.md`, with one paragraph per module (size, hazards, proposed gates).
