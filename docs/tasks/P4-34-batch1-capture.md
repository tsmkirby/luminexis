# P4-34: oracle fixtures for flip, crop, gamma, finalscale, colorout (DeepSeek, host execution)

The fixture plans are `docs/ports/{flip,crop,gamma,finalscale,colorout}-fixtures.json` (deepened by Sol in P4-33; read
`docs/tasks/P4-33-result.md` first). The current planner cannot express several case kinds:
- callback traces (`modify_roi_in/out`, `distort_transform`/`backtransform`);
- legacy blobs;
- gamma byte buffers;
- the descriptive sweeps.

**Extend the capture harness** the way P4-22 did (`tools/module_oracle/src/bin/p422.rs`, bridge additions in
`tools/module_oracle/c/dtbridge.{c,h}`). Add a `p434` binary.
- Use **one process per case**, with a deadline.
- Record the committed piece data, the ROI/transform callbacks (input and output points), the output pixels (f32
  bits, or bytes for gamma) and the profile bytes for colorout.
- **CPU first.** OpenCL cases: capture when `dtb_init_ex` OpenCL is available, otherwise record them as skipped with
  the reason.

**Write to** `ports/fixtures/{flip,crop,gamma,finalscale,colorout}/` (git-ignored). Use the Z 6 II NEF and the synthetic
hosts as P4-22 did. Hash the originals before and after every run.

**Rules:**
- No git.
- Edit only `tools/module_oracle/` and the result file.
- No GUI.

**Report** in `docs/tasks/P4-34-result.md`: the cases captured, skipped or dropped per module with reasons, and the hash
check.
