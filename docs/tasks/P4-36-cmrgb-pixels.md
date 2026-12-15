# P4-36: channelmixerrgb pixel parity (Grok, after P4-35)

DeepSeek's `ports/lx-op-channelmixerrgb`:
- **gate 1:** exact, 41/41 captures;
- **gate 2:** 8268/17488 lanes exact, with up to 14586 ULP off.

The cause is traced to the **vectorised** `dt_apply_transposed_color_matrix` (and the `_luma_chroma` reductions) in the
shipped `-O3 -ffast-math -ffp-contract=fast` object. No scalar association or FMA nesting reproduces it; a C harness
with the module's flags reproduces 17488/17488. See `docs/tasks/P4-29-result.md`, "Root cause".

**Opus decision:** take **both** routes P4-29 proposed.
1. **Port the emitted instruction sequence.** Disassemble the DLL's helper and loop (`libchannelmixerrgb.dll`;
   `ports/_dt_disasm.txt` may help). Reproduce the exact packed operation order per lane in Rust (explicit f32
   operations, or `core::arch` SSE where the shuffle pairing matters). This is allowed by `docs/PORTING.md`: the shipped
   object is the oracle. Precedent: colorin's `mat3inv` lowering.
2. **Capture intermediate taps** (post-adaptation, post-mix, post-gamut, post-luma) through `tools/module_oracle`, so
   each stage is gated on its own.

**Target:** gate 2 at 17488/17488, tolerance 0, in both thread modes. Keep the 75 ms pooled timing or improve it.

**Rules:**
- No git.
- Edit only `ports/lx-op-channelmixerrgb/` and `tools/module_oracle/`.
- Never loosen a test.
- Append to `docs/tasks/P4-29-result.md`.
