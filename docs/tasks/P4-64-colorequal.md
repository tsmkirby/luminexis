# P4-64: colorequal to parity (routing v3)

**State** (`docs/tasks/P4-11-result.md`, P4-23):
- Gate 1 (commit data) is 18/18 exact, but the commit path uses a **test-only C reference** (`ports/lx-op-colorequal/src/gcc`),
  not native Rust.
- Gate 2 (pixels) fails on all 18 fixtures, on channels 0–2 (alpha exact).
- The GPU twin is 4.1 ms at Fit 1600 and 52–63 ms full, against darktable's OpenCL at 297 ms, so it already beats
  darktable.

| Phase | Worker | Content | Acceptance |
|---|---|---|---|
| B | Sol (medium), one job | Investigation to parity, as in P4-62b/P4-63: switch the gates to the bit-pattern-first comparator; shipped-TU rebuild proven byte-identical; validated trace (the guided filter, the LUTs, the UCS conversions); transcribe the evidenced lowering until **Gate 2 passes at tolerance 0** in both thread modes. Then **replace the `src/gcc` C commit path with native Rust** that keeps Gate 1 exact (where a C reference stays useful, it moves to `cref/` as a test oracle only). | gates pass; no C in the shipping build |
| C | Luna (high), one job | thread invariance (`lx-par` banding on global coordinates); GPU twin re-gate against the exact CPU port; timing (clear `%TEMP%/lx-pipe-p414-bench` first) | twin within its gate; timing |

**Rules:**
- No git.
- `cargo --offline`.
- Never loosen a test.
- Python at `C:/msys64/ucrt64/bin/python.exe`.
- Record decision items with evidence and continue.

**Report** in `docs/tasks/P4-64-result.md`.
