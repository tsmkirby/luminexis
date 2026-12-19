# P4-67: toneequal as native Rust, then parity (routing v3)

**State (Opus audit, 2026-12-19):**
- `ports/lx-op-toneequal` reaches its bit-exact gates by compiling darktable's own C into the shipping build:
  `src/gcc/solve_like.c` (commit-side solve) and `src/gcc/kernels.c` (guided-filter chain), linked by `build.rs`
  with the s4 Release flags.
- `build.rs` explains why: `-ffast-math` plus `extra_optimizations.h` pragmas turn the filter divisions into
  `rcpps`/`rsqrtps` plus a Newton step. `box_filters.cc` keeps a real `divss`, so `box_mean` is already Rust.
- Tests: `oracle.rs`, `oracle_pixels.rs`, `residual.rs`, `stability.rs`, `thread_invariance.rs`.

| Phase | Worker | Content | Acceptance |
|---|---|---|---|
| B | Sol (medium) until 2026-12-22, then Grok; one job | Replace every C function in `src/gcc/` with native Rust transcribed from the shipped lowering, as in P4-62–66: prove the shipped toneequal TU `.text` byte-identical on rebuild; for each C function, dump its disassembly/GIMPLE and transcribe (reassociation, SLP lanes, `rcpps`/`rsqrtps` + Newton, using the hardware tables already in the repo: P4-43 Intel reciprocal table, Filmic `rsqrt_table.rs`); move the C to `cref/` as test-only reference (as colorequal did in P4-64) and remove it from `build.rs`, so the shipping crate links no darktable C. | every existing toneequal test passes at its current tolerance (tolerance 0 where it is 0) in both thread modes, with no C linked |
| C | Luna (high) threading check; Sol/Grok GPU twin; Opus times | thread invariance (existing test) on the native port; GPU twin in `lx-pipe` (guided filter multi-pass; colorequal precedent) gated vs the exact CPU port with a proposed ceiling; darktable per-module timing verified by pixel diffs (`bench/p466_basecurve.py` pattern) | invariance; twin inside its gate; speed ≥ darktable best |

**Rules:**
- No git.
- `cargo --offline`.
- Never loosen or delete a test.
- Python at `C:/msys64/ucrt64/bin/python.exe`.

**Report** in `docs/tasks/P4-67-result.md`.
