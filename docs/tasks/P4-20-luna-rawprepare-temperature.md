# P4-20 — Luna: faithful ports of rawprepare and temperature (one batched call)

**Read:**
- `docs/ports/rawprepare.md` and `docs/ports/temperature.md`, **including the Sol reviews**;
- their `-fixtures.json`;
- `docs/tasks/P4-15-result.md`: the fixture format (windowed mosaic taps, `valid_interior`, `processed_maximum`, WB
  coeffs, uint16 fields, `reload_defaults` probes for temperature);
- the template `ports/lx-op-agx`, and what made sigmoid and AgX bit-exact (`docs/tasks/P3-08b-result.md`,
  `P4-09-result.md`).

## Do
Create `ports/lx-op-rawprepare` and `ports/lx-op-temperature`:
- params, `commit_params` and `process`, including CFA phase after crop, gain maps and the black/white levels
  (rawprepare), and the coefficient selection and fallbacks (temperature);
- oracle tests over every captured fixture: gate 1 is commit data, gate 2 is pixels within the `valid_interior`. The
  tolerance is 0;
- multithreading with `ports/lx-par`, keeping the results bit-exact.

**The sandbox can't run cargo.** Write carefully and list exact commands; DeepSeek runs them.

**Rules:**
- No git.
- Touch only those two crates and `docs/tasks/P4-20-result.md`.
