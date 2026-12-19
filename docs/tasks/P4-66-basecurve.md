# P4-66: Base curve to parity (routing v3)

**State (Opus, 2026-12-19):**
- `ports/lx-op-basecurve`: commit data exact.
- Pixel gate fails on the exposure-fusion cases: 1–512 ULP, max abs 1.2e-7 (`cargo test --release --offline`,
  `pixel_oracle_is_bit_exact`). P4-10 and P4-53 notes are in `docs/tasks/P4-10-result.md`.
- `cref/` already holds an earlier real-TU build (`build_real_tu.cmd`, GIMPLE, disassembly) from P4-53.
- No `lx-par` threading. A GPU twin exists (`lx-pipe` `basecurve_twin_on_fixtures_and_corpus`, gated against the CPU
  port).

| Phase | Worker | Content | Acceptance |
|---|---|---|---|
| B | Sol (medium) until 2026-12-22, then Grok; one job | Investigation to parity, as in P4-62b/63/64/65: bit-pattern-first comparator; shipped-TU rebuild proven byte-identical (`.text`); validated trace (Gaussian pyramid down/up, Laplacian, fusion weights, the curve LUT/extrapolation, preserve-colour norms); transcribe the evidenced lowering until the **pixel gate passes at tolerance 0 on all cases** in both thread modes. Record undefined-in-darktable cases with evidence. | gates pass |
| C | Luna (high) for threading; Opus times | Thread with `lx-par` (bands on global coordinates; pyramid passes band by output rows), bit-pattern invariance test over all fixtures; re-gate the GPU twin against the now-exact CPU port; darktable per-module timing (`bench/p465_*` pattern, verify the module actually runs). | invariance passes; twin inside its gate; speed ≥ darktable best |

**Rules:**
- No git.
- `cargo --offline`.
- Never loosen a test.
- Python at `C:/msys64/ucrt64/bin/python.exe`.

**Report** in `docs/tasks/P4-66-result.md`.
