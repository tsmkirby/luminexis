# P4-53: Base curve exposure-fusion residual (DeepSeek)

`ports/lx-op-basecurve`: gate 2 is 55/74, with the exposure-fusion residual ≤ 2.4e-7 (see `docs/tasks/P4-10-result.md`).

**Close it the way RCD and channelmixerrgb were closed** (`docs/PORTING.md`, "The shipped object is the oracle"):
- link or rebuild the shipped `basecurve` translation unit with its exact command;
- prove the build byte-identical;
- locate the residual stage by stage (the Gaussian pyramid, the Laplacian, the weights);
- transcribe the evidenced lowering.

**Target:** 74/74 at tolerance 0, in both thread modes. Also thread the port with `lx-par` if it isn't already
(global coordinates), and report its timing against darktable's best.

**Rules:**
- No git.
- Edit only `ports/lx-op-basecurve/`.
- Never loosen a test.
- Write the section at the top of your result first: `docs/tasks/P4-10-result.md`, "P4-53".
