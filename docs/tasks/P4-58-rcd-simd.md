# P4-58: RCD tile kernel in SSE, exact and fast (Sol, medium effort)

RCD is bit-exact (P4-43), and P4-51 brought it to **68.9 ms pooled**, but darktable's best is **43 ms**. The P4-51
sweep shows the gap is the **tile kernel**.

**Approach.** The lane-keyed trees *are* gcc's SLP vector lanes. Write the tile kernel with `core::arch` SSE, four
columns per vector, exactly as the shipped object does:
- the same shuffles, the same per-lane trees and the same packed reductions;
- `rcpps` through the proven `sse_rcp` module.

Then the lane class is the vector lane, so it is both exact and as fast as darktable.
- Keep the scalar path as the reference for non-x86 targets and as a test oracle.
- Unsafe code stays confined to one `simd` module, with a safety comment per function.
- Use `cref/` (GIMPLE, disassembly, `tracepatch`) as the evidence.

**Gates:**
- both gate-2 assertions and every stage plane at 0, in both thread modes;
- a new test: SIMD path equals the scalar path on every lane.

**Target:** ≤ 43 ms pooled at 5976×3984.

**Rules:**
- No git.
- Edit only `ports/lx-op-demosaic-rcd/`.
- Use `cargo --offline`.
- Never loosen a test.
- Append a P4-58 section to `docs/tasks/P4-30-result.md`, written first and updated as you go.
