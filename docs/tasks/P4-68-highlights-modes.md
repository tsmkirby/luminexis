# P4-68: highlights — the remaining reconstruction modes to parity (routing v3)

**State (Opus, 2026-12-19):**
- `ports/lx-op-highlights` ports clip, opposed (inpaint opposed) and the linear/raster paths, bit-exact and threaded.
- The other modes return `Error::NotPorted`. `tests/oracle_pixels.rs` only verifies that their fixtures' windows are
  inert copies, so they are **untested**.
- Fixtures exist in `ports/fixtures/highlights`:
  - `inpaint-lch-scan-and-border` (modes 1/2, RGGB and X-Trans);
  - 33 `laplacian-wavelet-boundaries` (iterations, scales, noise level, solid colour);
  - 114 `segments`;
  - corpus captures for ten cameras.

| Phase | Worker | Content | Acceptance |
|---|---|---|---|
| B | Sol (medium) until 2026-12-22, then Grok; one job, mode by mode | Port each mode bit-exact from the shipped object, as in P4-62–67: shipped `highlights` TU (and `segmentation.c`, `distance_transform.c` etc. as used) rebuilt with the exact compile command and `.text` proven byte-identical; standalone replay reproducing the fixtures; transcribe the evidenced lowering. **Order:** (1) LCh (`DT_IOP_HIGHLIGHTS_LCH`), (2) inpaint colour (`DT_IOP_HIGHLIGHTS_INPAINT`), (3) segmentation (`DT_IOP_HIGHLIGHTS_SEGMENTS`, including its recovery modes and the segmentation/distance-transform helpers), (4) guided Laplacian (`DT_IOP_HIGHLIGHTS_LAPLACIAN`). After each mode, replace the inert-copy check for that mode's fixtures with a real bit-pattern comparison at tolerance 0 (never weaken the existing checks), in both thread modes. | every highlights fixture compared at tolerance 0; nothing `NotPorted` |
| C | Luna (high) threading; Sol/Grok GPU twins; Opus times | `lx-par` banding plus a bit-pattern invariance test covering the new modes; GPU twins for the new modes (highlights has no twin yet for any mode) gated against the CPU port; darktable per-module timing per mode, verified by pixel diffs (`bench/p467_toneequal.py` pattern) | invariance; twins inside their gates; speed ≥ darktable best |

**Rules:**
- No git.
- `cargo --offline`.
- Never loosen or delete a test.
- Python at `C:/msys64/ucrt64/bin/python.exe`.

**Report** in `docs/tasks/P4-68-result.md`, written as you go.
