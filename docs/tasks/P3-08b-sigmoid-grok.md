# P3-08b — sigmoid: make Luna's port bit-exact (Grok, escalated)

**Background.**
- Luna wrote `ports/lx-op-sigmoid` blind; its sandbox can't run cargo. The plan is in `docs/tasks/P3-08-result.md`.
- DeepSeek's run (`docs/tasks/P3-08v-result.md`) found:
  - **Harness bugs.** `tests/oracle.rs:49` loads `{"cases":[...]}` into a `Vec`, and `oracle.rs:11` reads `v["data"]`
    where the pixel fixtures use `commit_data`.
  - **commit_params is structurally wrong:**
    - only 5 of 56 `commit_data_sweep.json` entries match;
    - `film_power` is about 1.2% low whenever contrast ≠ 1.6;
    - `paper_exposure` and `film_fog` are also off.
  - **Pixels:** 0 of 36 exact, max abs up to 0.33 on primaries (the per-channel or hue-preserving path).

**Read:**
- `docs/PORTING.md`
- `docs/ports/sigmoid.md`, especially its **Sol review**: the s4 compiler lowers constant-base powers to `expf` and
  changes the slope evaluation.
- `spikes/s4_dt_build/src/src/iop/sigmoid.c`
- the compiled s4 object for sigmoid. Find it in the s4 build tree and disassemble it, as P1-10 did for sharpen
  (`docs/tasks/P1-10-sharpen-asm-result.md`).

## Requirements
1. Fix the harness so that both gates run and report.
2. Make `commit_params` match **all 56** sweep entries bit for bit. Derive the operation order and precision from the
   source and the disassembly, and comment each non-obvious line with its source and asm reference.
3. Then make the pixel oracle bit-exact on all 36 cases (channels 0–2; alpha is already exact). If a case cannot be made
   exact, prove why: for example, a libm function whose result differs. Report the residual, with a TOLERANCE of 0
   unless Opus decides otherwise. **Never loosen it yourself.**
4. Keep the port faithful and readable, with no optimisation yet. Run
   `cargo test --release -- --nocapture` in `ports/lx-op-sigmoid` yourself until it passes. (In PowerShell, prepend
   `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.)

**Rules:**
- No git.
- Touch only `ports/lx-op-sigmoid/` and the result file.
- Fixtures and `spikes/` are read-only.

**Deliverable.** `docs/tasks/P3-08b-result.md`: the root causes (with file:line and asm addresses), the final per-case
table, and open items.
