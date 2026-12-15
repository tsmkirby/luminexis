# P4-49: source dossiers for denoiseprofile and lens (Sol)

These are the next modules in `docs/PORT-FOCUS.md` order. darktable 5.6.2 source: `spikes/s4_dt_build/src` (read-only).
Write `docs/ports/denoiseprofile.md` and `docs/ports/lens.md`, plus a `*-fixtures.json` plan for each (valid JSON, in
the schema of `docs/ports/colorin-fixtures.json`), at the depth of `docs/ports/toneequal.md`.

**Each dossier covers:**
- params, versions and legacy_params;
- defaults;
- commit_params and the piece data;
- ROI and distort callbacks;
- every process path (plain, SSE, OpenCL);
- every libm call and -ffast-math hazard;
- tiling;
- threading;
- which `lx-*` crate or semantic control consumes it.

**denoiseprofile:**
- the noise-profile database (`data/noiseprofiles.json`) lookup and interpolation by ISO;
- the generalized Anscombe transform;
- the non-local-means path;
- the wavelet path (`eaw` variants, shared with atrous);
- the Y0U0V0 mode and the auto-mode estimates.

**lens:**
- the lensfun dependency: database lookup, the modifier (distortion, TCA, vignetting) and the interpolation used for
  remapping;
- darktable's embedded-metadata correction modes (DNG opcodes, manufacturer data).

Specify what must be ported from lensfun itself (C++, LGPL-3.0) versus called, and the licence implications for a
GPL-3.0 release.

**Rules:**
- No git; no code.
- Cite file:line for every claim. Mark nothing "unverified" that the source can settle.

**Report:** `docs/tasks/P4-49-result.md`, with the size, the hazards, the proposed gates and the days for each module.
