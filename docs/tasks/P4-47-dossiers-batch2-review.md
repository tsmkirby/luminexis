# P4-47: review and deepen dossier batch 2 (Sol)

Luna's P4-46 dossiers (`docs/ports/{shadhi,bilat,atrous}.md`, about 5 KB each; their fixture JSON files do not parse
items) are too thin to port bit-exact. The reference depth is `docs/ports/toneequal.md` (15 KB) and
`docs/ports/colorin.md`. darktable 5.6.2 source: `spikes/s4_dt_build/src` (read-only).

**For each module:**
- **Resolve every unverified item from source,** or state precisely why it cannot be resolved statically.
- **bilat:** follow `common/bilateral.c` and `common/locallaplacian.c` to the arithmetic: the grid size from
  sigma, the splat weights, the blur passes and the slice interpolation; the Laplacian pyramid levels, the remapping
  curve and the tiling rules.
- **atrous:** follow the EAW decompose/synthesize kernels, the scale count from the ROI, the curve evaluation and
  every exp/pow, and the SSE paths.
- **shadhi:** the gaussian and bilateral paths (`common/gaussian.c` recursive coefficients; the bilateral grid shared
  with bilat), and the Lab compression maths.
- **Fixture plans** (`*-fixtures.json`): extend them to cover every mode, boundary and legacy version you identify.

**Rules:**
- No git; no code.
- Edit only those 6 files (make every JSON parse) and write `docs/tasks/P4-47-result.md`: per module, what changed, the remaining open items,
  and the port difficulty in days.
