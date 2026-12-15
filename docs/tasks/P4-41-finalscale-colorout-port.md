# P4-41: finalscale and colorout, faithful Rust ports (DeepSeek)

**Read first:**
- the dossiers `docs/ports/{finalscale,colorout}.md` (Sol-reviewed, P4-33);
- the fixture plans and the captured fixtures under `ports/fixtures/{finalscale,colorout}/` (see
  `docs/tasks/P4-34-result.md`);
- `docs/PORTING.md`;
- the structure examples `ports/lx-op-colorin`, `ports/lx-op-toneequal` and `ports/lx-op-highlights` (UCRT libm
  imports, -ffast-math lowering notes, `lx-par` bands with **global** coordinates).

**Build one crate per module:** `ports/lx-op-finalscale` and `ports/lx-op-colorout`. Each gets:
- gate 1: commit data and the legacy migrations, tolerance 0;
- gate 2: the ROI and transform callbacks (`modify_roi_in/out`, `distort_transform`/`backtransform` points), tolerance
  0;
- gate 3: pixels (f32 bits, or bytes for gamma), tolerance 0;
- a thread-invariance test.

Gate 2 does not apply to colorout. colorout: matrix/LUT fast path first; the lcms2 fallback and proofing may return `NotPorted` (as colorin did), but record the profile bytes used. finalscale: every resampling kernel and both preference defaults. Any mode you cannot finish returns `NotPorted`, never an approximation.

**Rules:**
- No git.
- Touch only those two crates and the result file.
- Never loosen a tolerance or delete a failing test.
- Run `cargo test --release` in both thread modes (`LX_THREADS=1` and pooled).

**Report** in `docs/tasks/P4-41-result.md`: per module, the pass counts per gate, the residuals for any failure, the
timing (pooled and single-threaded, full resolution) versus darktable's best in `docs/bench/BASELINE.md`, and what is
not ported.
