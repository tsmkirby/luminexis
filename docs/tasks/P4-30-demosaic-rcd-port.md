# P4-30: demosaic-rcd, faithful Rust port (DeepSeek)

**Read first:** `docs/ports/demosaic-rcd.md` (the dossier, with the Sol review notes), `docs/ports/demosaic-rcd-fixtures.json`, the captured
fixtures under `ports/fixtures/` (see `docs/tasks/P4-22-result.md` for toneequal/channelmixerrgb), and
`docs/PORTING.md`. Use `ports/lx-op-colorin`, `ports/lx-op-rawprepare` and `ports/lx-op-highlights` as structure
examples (UCRT libm imports, the -ffast-math lowering notes, `lx-par` bands with global coordinates).

**Build** `ports/lx-op-demosaic-rcd`:
- gate 1: commit data, tolerance 0;
- gate 2: pixels, tolerance 0;
- a thread-invariance test (`LX_THREADS=1` vs pooled).

Any mode you cannot finish returns `NotPorted`, never an approximation.

**Rules:**
- No git.
- Touch only `ports/lx-op-demosaic-rcd/` and the result file.
- Never loosen a tolerance or delete a failing test.
- Run `cargo test --release` yourself in both thread modes.

**Report** in `docs/tasks/P4-30-result.md`: pass counts per gate, the residual distribution for any failures, the
timing versus darktable's CPU and OpenCL best from `docs/bench/BASELINE.md`, and what is not ported.
