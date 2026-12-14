# P3-02 — exposure: faithful Rust port (Luna)

**Objective.** A faithful port of darktable 5.6.2 `exposure` (CPU path) in `ports/lx-op-exposure`, at parity with the
oracle fixtures.

**Read first:**
- `docs/PORTING.md` (method: source → faithful port → optimise later)
- `docs/ports/exposure.md` (the dossier; Sol is reviewing it in parallel, so treat the C source as the authority where
  they disagree, and note it)
- `spikes/s4_dt_build/src/src/iop/exposure.c` (read-only)
- `ports/lx-op-sharpen` as the template: crate layout, `tests/oracle.rs` fixture parsing (the nested `"params"`, and
  `fnum()` for `{"v","bits"}`)

**Fixtures:** `ports/fixtures/exposure/*.{in.f32,out.f32,json}` (Leica M10 and Nikon Z6 II).

## Requirements
1. Port the params (v7), `commit_params` (the exact order of operations; deflicker only if the fixtures exercise it,
   and report which), and `process`.
   - f32 throughout where darktable is f32.
   - Use the same constants and intrinsics semantics (`exp2f`, `dt_log2f`).
   - No FMA unless the C build uses it.
2. Unit tests for `commit_params` edge cases: compensate-camera-exposure, black level, and very large and negative EV.
3. `tests/oracle.rs`:
   - every fixture case;
   - compare channels 0–2 (alpha only if darktable writes it; check the source);
   - report the max abs error, max ulp and the worst pixel.
   - Target bit-exact. If it is not exact, find out why from the source. Never loosen the tolerance (start at 0 ulp;
     record what is achieved).

**Rules:**
- No git.
- Touch only `ports/lx-op-exposure/` and the result file.
- Fixtures and `spikes/` are read-only.
- Be token-economical.

**Deliverable.** `docs/tasks/P3-02-result.md`: the per-case results table, any dossier errors found, and open issues.
