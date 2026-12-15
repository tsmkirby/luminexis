# P4-51: RCD speed (CPU) and its GPU twin

RCD is now **bit-exact** (P4-43), but pooled time rose to **81 ms** against darktable's best of **43 ms** (CPU). The
lane-keyed trees and the `rcpps` table added cost.

**CPU (DeepSeek):** recover the speed without changing one bit.
- Process each tile row in four-column groups, so the lane class is a loop constant rather than a per-pixel select.
- Use `core::arch` SSE `rcpps` directly where the table equals the hardware. Prove it on this CPU at start-up; fall
  back to the table otherwise.
- Review the tile size and the band scheduling.
- Gates stay at 0 in both thread modes.
- **Target ≤ 43 ms.**

**GPU twin (Grok, after P4-44):** RCD in WGSL.
- Reproduce the lane-keyed trees with the shipped `rcpps` table as a storage buffer.
- Gate: bit-exact against the CPU port.
- **Target ≤ 10 ms at full resolution.**

**Rules:**
- No git; no tolerance changes.
- DeepSeek edits only `ports/lx-op-demosaic-rcd/`; Grok edits `lx-pipe` only.
- Each appends its own section to `docs/tasks/P4-30-result.md`.
