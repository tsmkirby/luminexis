# P1-07 — `sharpen`, step 1 of 3: source dossier (Luna)

Follow `docs/PORTING.md`, section 1, exactly. Write `C:\Dev\LUMINEXIS\docs\ports\sharpen.md` from the darktable 5.6.2
source at `C:\Dev\LUMINEXIS\spikes\s4_dt_build\src` (read-only): `src/iop/sharpen.c` and everything its processing path
reaches (`src/common/*`, `src/develop/*`, e.g. gaussian/blur helpers, tiling and ROI functions).

The dossier must include:
- the processing call graph from `commit_params()`, `modify_roi_in()` / `tiling_callback()` if present, and
  `process()`, with file:line references and LOC;
- the params struct (fields, types, defaults and ranges from the introspection comments), the module version,
  `legacy_params` and the data struct;
- the colour space in and out (`default_colorspace`, `input_colorspace`): which channel(s) are sharpened, and the
  conversions involved;
- numerics:
  - kernel construction (radius → sigma, kernel size, normalisation, float vs double);
  - edge handling;
  - the threshold logic and clamps;
  - the order of operations;
  - how `roi_in->scale` / `piece->iscale` changes the radius (preview vs export);
- hazards: ROI padding, tiling, NaN handling, OpenCL-only differences;
- an oracle plan: fixture cases covering every branch (default; large radius; zero amount; high threshold; at least two
  pipe scales), and the expected sensitivity that should set the tolerance.

Put a 10-line summary of the riskiest porting hazards at the top. Do not write Rust. Write only `docs/ports/sharpen.md`.
No git.
