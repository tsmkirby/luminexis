# P3-08 — sigmoid: faithful Rust port (Luna)

**Objective.** A faithful port of darktable 5.6.2 `sigmoid` (CPU path) in `ports/lx-op-sigmoid`, at parity with the
oracle fixtures.

**Read first:**
- `docs/PORTING.md`
- `docs/ports/sigmoid.md`, **including its "Sol review (2026-12-14)" section**. Its corrections override the dossier
  body: the compiler lowers constant-base powers to `expf` and changes the slope evaluation, and commit-data bits must
  match before pixel parity is judged.
- `spikes/s4_dt_build/src/src/iop/sigmoid.c` (read-only)
- `ports/lx-op-exposure` and `ports/lx-op-sharpen` as templates: crate layout, `tests/oracle.rs` (the nested
  `"params"`, `fnum()` for `{"v","bits"}`, ulp/worst-pixel reporting)

**Fixtures:** `ports/fixtures/sigmoid/`, which holds per-case `.in.f32`, `.out.f32` and `.json` files plus
`commit_data_sweep.json`.

## Requirements
1. Port params, `commit_params` and `process`, covering every mode and preserve-hue setting the fixtures exercise.
   List which modes are not covered.
2. **Commit-data test first:** every entry of `commit_data_sweep.json` must match bit for bit. Only then run the pixel
   oracle.
3. **Pixel oracle:** every case; report max abs, max ulp and the worst pixel. Target bit-exact. If it isn't exact, find
   out why from the source and the Sol review (`expf` lowering, FMA, evaluation order). Never loosen the tolerance;
   record what is achieved.

**Environment.** Your sandbox cannot run cargo. Write the code and tests carefully; a DeepSeek run will build and test
them afterwards and report back.

**Rules:**
- No git.
- Touch only `ports/lx-op-sigmoid/` and the result file.
- Fixtures and `spikes/` are read-only.

**Deliverable.** `docs/tasks/P3-08-result.md`: what was ported, the modes covered, and the risk points to watch in the
test run.
