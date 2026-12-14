# P4-10 — Base curve: faithful Rust port (DeepSeek, medium; escalation to Grok on a structural mismatch)

**Objective.** A faithful port of darktable 5.6.2 `basecurve` (CPU path, params v6, including exposure fusion and the preserve-colours modes) in `ports/lx-op-basecurve`, **bit-exact** with
the oracle fixtures.

**Read first:**
- `docs/PORTING.md`
- `docs/ports/basecurve.md` (Sol's dossier)
- `docs/tasks/P4-04-result.md`, for how the fixtures were made: the direct-process path; synthetic `$pixels`/`$roi`
  cases; `sibling_tone_mappers`
- `spikes/s4_dt_build/src/src/iop/basecurve.c` and its helpers, read-only
- **`docs/tasks/P3-08b-result.md`, which shows how sigmoid became bit-exact.** The same compiler effects apply here
  (`-O3 -ffast-math`, SSE2, no FMA):
  - constant-base `powf` lowered to `expf(log_const*x)`;
  - reassociated sums;
  - UCRT `powf`/`expf`/`atan2f`/`sinf`/`cosf`, which Rust's own f32 functions do not reproduce. Use the same approach
    `ports/lx-op-sigmoid` uses to call UCRT, and read its code.
- `ports/lx-op-agx` and `ports/lx-op-sigmoid` as the crate and test templates (AgX: `docs/tasks/P4-09-result.md`, the same compiler lessons, plus `static` vs `const` for pointer-identity checks)

**Fixtures:** `ports/fixtures/basecurve/ (note the `<case>.lut.f32` LUT files and the `commit_data_hex` layout `d[8..16]|d[262160..262192]`; the first member is a heap pointer)`. Each case is a JSON plus `.in.f32` and `.out.f32`; synthetic cases record their ROI,
scale and iscale.

## Requirements
1. Port the params, `commit_params` (including the LUT build, the camera-preset-independent curve maths, and the preserve-colours norms) and
   `process`, including exposure fusion (a multi-scale pyramid; see the dossier for the ROI and pyramid-level hazards, and the full-resolution fixtures `norm-1-fusion-1`).
2. **Gate 1: commit data.** It must be bit-exact on every fixture's `commit_data`. Run it first.
3. **Gate 2: pixels.** Bit-exact on channels 0–2 on every case, plus alpha if darktable writes it (check the source).
   The tolerance is **0**; never loosen it.
4. If a gate fails: compare against the dossier and the source, then the disassembly of
   `spikes/s4_dt_build/install/lib/darktable/plugins/libbasecurve.dll` (objdump is in MSYS2). After **two honest attempts** at
   a structural mismatch, stop and write up what you found, for escalation.
5. Run `cargo test --release -- --nocapture` yourself; in PowerShell, prepend
   `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.

**Rules:**
- No git.
- Touch only `ports/lx-op-basecurve/` and the result file.
- Fixtures and `spikes/` are read-only.

**Deliverable.** `docs/tasks/P4-10-result.md`:
- gate 1 and gate 2 results, with a table of every non-exact case (max_abs, max_ulp, worst pixel);
- the root causes found, with source and asm references;
- open items.
