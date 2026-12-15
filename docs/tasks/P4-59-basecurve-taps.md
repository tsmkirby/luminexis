# P4-59: Base curve, close the fusion residual with stage taps (Luna)

Continue P4-53 (`docs/tasks/P4-10-result.md`, "P4-53"). The exact-command rebuild is byte-identical to the shipped
object; the residual is still at 55/74.

**Do as RCD did** (`ports/lx-op-demosaic-rcd/cref/build_shipped.py`, `harness_trace.c`):
1. Link the shipped object's own functions (`objcopy --globalize-symbol`) into a C driver.
2. Dump every fusion intermediate per fixture: the Gaussian pyramid levels, the Laplacian levels, the weights and the
   combined pyramid.
3. Add the same taps to the Rust port (an example binary), and diff stage by stage to find the first differing stage.
4. Transcribe that stage's evidenced lowering (GIMPLE, disassembly), score it, and repeat until 74/74.

**Gates:** 74/74 at tolerance 0, in both thread modes.

**Rules:**
- No git.
- Edit only `ports/lx-op-basecurve/`.
- Use `cargo --offline`.
- Never loosen a test.
- Update the P4-53 section (rename it to "P4-53/P4-59") as you go.
