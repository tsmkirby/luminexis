# P3-03 — Independent review of the exposure, sigmoid and colorequal dossiers (Sol)

**Objective.** These three dossiers were written by Sonnet and have not had an in-depth review. Verify each claim against
the darktable 5.6.2 C source before Luna and Grok port from them.

**Read:**
- `docs/PORTING.md`
- `docs/ports/exposure.md`, `docs/ports/sigmoid.md`, `docs/ports/colorequal.md`
- `docs/ports/sharpen.md`: its "Opus review" section shows the expected depth (double vs float evaluation order, int vs
  float exponents, unclamped values, alpha writes, the input colour space)
- the source: `spikes/s4_dt_build/src/src/iop/{exposure,sigmoid,colorequal}.c` and every helper they call (`common/`,
  `develop/`), all read-only
- the fixture JSONs in `ports/fixtures/<module>/`, to see which params are exercised

## For each dossier
- Check every file:line reference, struct layout and size, version, enum value, constant, and the order of operations in
  `commit_params` and `process`.
- Check the precision of each expression: float or double, implicit promotions, `-ffast-math` effects where the build
  flags apply. Find the flags in the s4 build tree.
- Check what happens at the edges of the image and at the edges of the parameter ranges (clamps, NaN and Inf handling)
  and which channels are written.
- Check whether the fixtures cover the risky paths. List the missing fixture cases a port would need.

**Output.** Append a section `## Sol review (2026-12-14)` to each dossier, giving:
- the verdict (approve / approve with corrections / reject);
- a numbered list of corrections, each with file:line evidence;
- the missing fixture cases.

Do not rewrite the dossier body.

**Rules:**
- No git.
- Edit only those three dossiers and the result file.
- Everything else is read-only.

**Deliverable.** `docs/tasks/P3-03-result.md`: a one-screen summary with the verdicts and the riskiest correction per
module.
