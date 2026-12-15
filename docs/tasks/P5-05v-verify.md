# P5-05v: verify Develop v2 stage 2 (DeepSeek, host execution)
Run exactly the PowerShell block in `docs/tasks/P5-05-result.md` ("Verification and commands for DeepSeek") from
`C:\Dev\LUMINEXIS\luminexis`.

**Rules:**
- No git. Do not edit any source file, test or tolerance.
- The originals' SHA-256 must be identical before and after.

**Report** in `docs/tasks/P5-05v-result.md`:
- each command's exit status;
- the pass/fail count per test target, naming every failing test and its message (the known failure is
  `gpu_rotated`);
- the latency p50/p95 at viewport Fit and at 1600;
- the screenshot list;
- the hash check;
- any warning beyond `LNK4078`.
