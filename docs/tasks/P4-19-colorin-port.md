# P4-19 — colorin: faithful Rust port of the matrix path (DeepSeek, medium; escalate to Grok on a structural mismatch)

**Why.** It is on the critical path for live GPU frames: the ADR-002 correction puts colorin between exposure and
channelmixerrgb in the GPU suffix.

**Read:**
- `docs/ports/colorin.md`, **including the Sol review**: the immediate output is Lab; built-in sRGB selects the nonlinear
  proper path; blue mapping
- `docs/ports/colorin-fixtures.json`
- `docs/tasks/P4-15-result.md`: the fixture format (descriptors now carry width/height, a windowed capture, the folder
  `ports/fixtures/colorin/`)
- `docs/tasks/P4-09-result.md` (AgX) and `docs/tasks/P3-08b-result.md` (sigmoid): how bit-exactness was reached (UCRT
  libm, compiler lowering, `static` vs `const` pointer identity)
- `ports/lx-op-agx` as the template
- the source: `spikes/s4_dt_build/src/src/iop/colorin.c` and `common/iop_profile.c`, read-only; the DLL is
  `spikes/s4_dt_build/install/lib/darktable/plugins/libcolorin.dll`

## Requirements
1. Port into `ports/lx-op-colorin`:
   - the params and data;
   - `commit_params` (matrix derivation for the corpus cameras' matrices; working-profile handling);
   - the **matrix paths** of `process`: the fastpath, proper (nonlinear LUT) and blue mapping.
   The lcms2 fallback is out of scope; record it as not ported.
2. Gate 1: commit data is bit-exact. Gate 2: pixels are bit-exact on every captured matrix-path case. The tolerance is 0;
   never loosen it, and document any undefined-output case as AgX did.
3. Also expose the derived **3×3 matrices** through a small API (`camera_to_lab` / `camera_to_working`). The GPU twin
   (next task) needs them.
4. Multithread with `ports/lx-par`, as P4-12 did, keeping the results bit-exact.
5. Run `cargo test --release -- --nocapture` yourself; prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.
   After two honest failed attempts at a structural mismatch, stop and write it up.

**Rules:**
- No git.
- Touch only `ports/lx-op-colorin/` and the result file.

**Deliverable.** `docs/tasks/P4-19-result.md`: the gates, root causes, timing (1 thread and N threads vs darktable's
colorin in BASELINE table B), and open items.
