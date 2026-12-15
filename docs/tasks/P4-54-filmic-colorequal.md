# P4-54: Filmic and colorequal pixel parity; colorequal full-resolution twin (Grok, after P4-44)

1. **Filmic rgb** (`ports/lx-op-filmicrgb`): pixels 28/197, max 2.57e-3 (the P4-26 section of
   `docs/tasks/P4-21-result.md`).
   - Apply the shipped-object method: link the shipped TU, prove it, stage the taps, and transcribe the evidenced
     lowering (vectorised reductions, `rcpps`, reassociation).
   - **Target:** 197/197 at tolerance 0, in both thread modes.
2. **colorequal** (`ports/lx-op-colorequal`): gate 2 fails (the pixel residual; see `docs/tasks/P4-11-result.md`). Same
   method. **Target:** 0.
3. **The colorequal GPU twin at full resolution** is 52–63 ms against a 40 ms target (P4-23). Keep the measured
   ceilings.

**Rules:**
- No git.
- Edit only those two port crates and `lx-pipe`.
- Never loosen a tolerance.
- Append to the respective result files; write each section first.
