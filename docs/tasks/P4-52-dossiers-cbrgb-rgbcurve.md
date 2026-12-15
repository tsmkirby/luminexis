# P4-52: source dossiers for colorbalancergb and rgbcurve (Sol)

Both were ported early (P1-04/05) without dossiers. They are about 1e-5 from darktable, with a thin fixture set
(`ports/fixtures/colorbalancergb` has one case). Write `docs/ports/colorbalancergb.md` and `docs/ports/rgbcurve.md`,
plus valid `*-fixtures.json` plans, at the depth of `docs/ports/toneequal.md`.

**Cover:**
- params, versions and legacy_params;
- defaults;
- commit_params and the piece data (colorbalancergb's gamut LUT, the hue-preserving matrices; rgbcurve's curve LUTs,
  the spline/monotone fits and the preserve-colour norms);
- every process path (plain, SSE, OpenCL);
- every libm call and -ffast-math hazard, including any vectorised helpers (see `docs/PORTING.md`, "The shipped object
  is the oracle");
- tiling;
- threading.

**Also:** read the existing ports (`ports/lx-op-colorbalancergb`, `ports/lx-op-rgbcurve`) and their P1 results, and
list exactly where they depart from the source.

**Rules:**
- No git; no code.
- Cite file:line for every claim. Mark nothing "unverified" that the source can settle.

**Report:** `docs/tasks/P4-52-result.md`.
