# P4-65: Filmic rgb to parity (routing v3)

**State:**
- `ports/lx-op-filmicrgb`: Gate 1 is 197/197 exact.
- Gate 2 is 28/197 bit-exact, with max 2.57e-3 and median 2.4e-7 (`docs/tasks/P4-21-result.md`, P4-21/P4-26).
- Grok's P4-26 attributed the residual to a schedule gap in highlight reconstruction and to the v7 mix.
- There is no GPU twin yet.

| Phase | Worker | Content | Acceptance |
|---|---|---|---|
| B | Sol (medium) until 2026-12-22, then Grok; one job | Investigation to parity, as in P4-62b/63/64: bit-pattern-first comparator; shipped-TU rebuild proven byte-identical; validated trace (spline/rational evaluation, norms, the v7 mix, the multiscale highlight-reconstruction loop); transcribe the evidenced lowering until **Gate 2 passes at tolerance 0 on all 197** in both thread modes. Record undefined-in-darktable cases with evidence. | gates pass |
| C | Luna (high), one job | thread invariance; **a new GPU twin** in `lx-pipe` (WGSL, iop order after colorbalancergb at the tone-mapper position, per-frame pipeline choice as for AgX) gated against the exact CPU port with an approved-style ceiling you propose; timing vs darktable's best | twin passes; timing |

**Rules:**
- No git.
- `cargo --offline`.
- Never loosen a test.
- Python at `C:/msys64/ucrt64/bin/python.exe`.

**Report** in `docs/tasks/P4-65-result.md`.
