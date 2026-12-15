# P4-37: RCD pixels against the shipped darktable, plus speed (DeepSeek)

P4-30's port matches darktable's RCD **source** rebuilt by us (35/35), but the oracle is the **shipped**
`libdemosaic` in our darktable 5.6.2 build. Against the capture, **19.96% of reconstructed lanes differ** (98.3% within
4 ULP). Rebuilding with the flags from `build.ninja` gets to 0.45%, so this is compiler lowering. See
`docs/tasks/P4-30-result.md` §3.

**Opus decision:** the shipped object is the oracle, as for colorin and channelmixerrgb.
1. **Add an asserted gate-2 test against the capture's reconstructed lanes at tolerance 0.** It fails today; keep it
   failing until closed. The "matches our rebuild" test stays as a secondary check, but it is not the gate.
2. **Close it.** Use the exact `build.ninja` flags and the DLL disassembly to find the remaining lowering (contraction,
   vectorised reductions, reciprocal hoisting), and transcribe the emitted operation order, as colorin and P4-29 did.
3. **Speed:** 71 ms pooled versus darktable's best of 43 ms (CPU). Find the gap (tile size, the `lx-par` band
   overlap, memory passes) without changing a bit. A GPU twin comes later.

**Rules:**
- No git.
- Edit only `ports/lx-op-demosaic-rcd/`.
- Never loosen a tolerance.
- Run both thread modes.
- Append to `docs/tasks/P4-30-result.md`.
