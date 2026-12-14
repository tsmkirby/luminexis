# P4-03 — Source dossiers: AgX, Filmic rgb, Base curve (Sol, one batched task)

**Owner direction (2026-12-14).** LUMINEXIS fully supports darktable's AgX, Sigmoid, Filmic rgb and Base curve:
- the engine supports every mode and option;
- the UI interpretation is our own (`docs/adr/ADR-002-quality-efficiency-gates.md`).

Sigmoid already has a dossier and is being made bit-exact (P3-08b). This task covers the other three. The deprecated
`globaltonemap` and `tonemap` are out of scope.

**Read:**
- `docs/PORTING.md` (dossier format)
- `docs/ports/sharpen.md`, including its Opus review, and `docs/ports/sigmoid.md`, including your own Sol review: these
  show the expected depth
- the source: `spikes/s4_dt_build/src/src/iop/{agx,filmicrgb,basecurve}.c` and every helper they call, all read-only
- the compiled s4 objects, for compiler lowering (`expf` substitution, FMA, vectorisation), as in your P3-03 review

## For each module, write `docs/ports/<module>.md` covering
1. **Call graph**, `commit_params` and `process`, with file:line and LOC. Cover **all modes and versions**:
   - filmic rgb v1–v7 spline and curve types, "preserve chrominance" norms, the highlight reconstruction loop, and the
     v3/v4+ colour science variants;
   - AgX primaries, inset/rotation/outset, curve params, and the auto-tune/picker parameters that end up in params;
   - base curve camera presets, the preserve-colours modes, and exposure fusion.
2. **Params struct layout and size** for every version, plus the `legacy_params` migration chain.
3. **Numerics:** float vs double, intrinsics, `-ffast-math` effects from the build flags, constants, and the risky
   expressions.
4. **Image-wide or neighbourhood operations:** filmic's highlight reconstruction and base curve's exposure fusion are not
   per-pixel. Cover ROI handling and tiling.
5. **The OpenCL kernel's differences from the CPU path,** which matter for our GPU twin.
6. **A fixture plan,** written as a machine-readable list in `docs/ports/<module>-fixtures.json`. It is an array of
   `{case, params: {...}, note}` covering every mode, the extremes of each param, and each legacy version. It must be
   precise enough that DeepSeek can capture the oracle fixtures from it without reading C.
7. **The top hazards,** ranked.

**Rules:**
- No git.
- Write only `docs/ports/{agx,filmicrgb,basecurve}.md`, the three `-fixtures.json` files and
  `docs/tasks/P4-03-result.md`.
- Everything else is read-only.

**Deliverable.** `docs/tasks/P4-03-result.md`: a one-screen summary, plus the porting difficulty and estimated effort per
module.
