# P4-40: flip, crop, gamma, faithful Rust ports (DeepSeek); then finalscale and colorout (P4-41)

**Read first:**
- the dossiers `docs/ports/{flip,crop,gamma}.md` (Sol-reviewed, P4-33);
- the fixture plans and the captured fixtures under `ports/fixtures/{flip,crop,gamma}/` (see
  `docs/tasks/P4-34-result.md`);
- `docs/PORTING.md`;
- the structure examples `ports/lx-op-colorin`, `ports/lx-op-toneequal` and `ports/lx-op-highlights` (UCRT libm
  imports, -ffast-math lowering notes, `lx-par` bands with **global** coordinates).

**Build one crate per module:** `ports/lx-op-flip`, `ports/lx-op-crop` and `ports/lx-op-gamma`. Each gets:
- gate 1: commit data and the legacy migrations, tolerance 0;
- gate 2: the ROI and transform callbacks (`modify_roi_in/out`, `distort_transform`/`backtransform` points), tolerance
  0;
- gate 3: pixels (f32 bits, or bytes for gamma), tolerance 0;
- a thread-invariance test.

Gate 2 does not apply to gamma. Any mode you cannot finish returns `NotPorted`, never an approximation.

**Rules:**
- No git.
- Touch only those three crates and the result file.
- Never loosen a tolerance or delete a failing test.
- Run `cargo test --release` in both thread modes (`LX_THREADS=1` and pooled).

**Report** in `docs/tasks/P4-40-result.md`: per module, the pass counts per gate, the residuals for any failure, the
timing (pooled and single-threaded, full resolution) versus darktable's best in `docs/bench/BASELINE.md`, and what is
not ported.
