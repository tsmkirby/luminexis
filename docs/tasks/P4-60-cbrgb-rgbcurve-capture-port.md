# P4-60: colorbalancergb and rgbcurve, capture then exact ports (Luna, medium effort)

The new Sol dossiers (`docs/ports/colorbalancergb.md`, `docs/ports/rgbcurve.md`, `docs/tasks/P4-52-result.md`) list
where the early P1 ports depart from the source:
- **colorbalancergb:** forced FMA (the shipped worker has no FMA), and the serial UCS reduction.
- **rgbcurve:** the monotone limiter, arithmetic precision, the Lab D50 Z constant, the TRC paths, and the cutoff at the
  fitted last anchor.

**1. Capture.** Extend `tools/module_oracle` with a `p460` bin, following P4-34/P4-22:
- one process per case, with a deadline;
- committed piece data, with size/offset assertions against the real struct alignment (the P4-45 lesson);
- pixels as f32 bits;
- the plan cases in `docs/ports/{colorbalancergb,rgbcurve}-fixtures.json`.

Write to `ports/fixtures/{colorbalancergb,rgbcurve}/`, keeping the existing pairs. Hash the originals before and after
every run.

**2. Ports.** Fix every departure the dossiers list, in `ports/lx-op-colorbalancergb` and `ports/lx-op-rgbcurve`:
- gate 1 (commit) and gate 2 (pixels) at tolerance 0, plus thread invariance with `lx-par` banding (global
  coordinates);
- use the shipped-object method where `-ffast-math` or vectorisation bites (`docs/PORTING.md`).

**Rules:**
- No git.
- Edit only `tools/module_oracle/`, those two port crates and the result file.
- Use `cargo --offline`.
- Never loosen a tolerance.

**Report** in `docs/tasks/P4-60-result.md`, written first and updated as you go.
