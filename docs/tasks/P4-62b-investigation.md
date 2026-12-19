# P4-62b: colorbalancergb, finish the investigation to parity (one job; Sol at medium)

**Read:** `docs/tasks/P4-62-result.md` (all steps, especially 6, 9, 10b), `docs/PORTING.md` and the tooling in
`ports/lx-op-colorbalancergb/cref/` (`build.py`, `driver.c`, `trace_port.py`, `real.gimple`). Run Python as
`C:/msys64/ucrt64/bin/python.exe`.

**State:**
- Stages 0–8 and the opacities are exact.
- The first divergence is the XYZ → xyY → darktable UCS JCH conversion. Step 10b showed that the emitted form of the
  JCH **chroma** scale makes the two target chroma values exact, but worsened other rows, probably because the
  **brightness** term and the rest of the conversion must take their emitted forms *together*.
- Other outliers (all-wheels-and-zones, the ucs-saturation-limits remnant) have their own first-divergence notes.

**Goal: Gate 1 and Gate 2 at tolerance 0** on every CPU fixture, in both thread modes. Then the retained
`oracle_cases_max_abs_error_le_1e_5` test passes, or is shown to compare against a stale reference. Report that; don't
delete it.

**How:**
- Use the validated trace: every trace build must reproduce 18/18 fixtures before its values are trusted.
- Transcribe each evidenced lowering.
- Do **not** stop after one stage. Iterate until the gates pass, or until a decision is needed (for example, an
  undefined-input case like `singular-midtone-power`'s NaN LUT lane). Record such cases with evidence.

**Rules:**
- No git.
- `cargo --offline`.
- Headless only.
- Never loosen a test.
- Edit only `ports/lx-op-colorbalancergb/` and the result file.

**Report:** append "P4-62b (Sol)" to `docs/tasks/P4-62-result.md`, written first and updated as you go.
