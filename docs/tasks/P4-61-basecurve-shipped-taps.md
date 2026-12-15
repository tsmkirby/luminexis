# P4-61: Base curve, the shipped-object C driver and stage diff (Sol, medium effort, after P4-58)

P4-59 added the Rust taps (`process_fusion_tapped`) but not the shipped side.
1. Link the shipped `basecurve` object's own functions into a C driver (`objcopy --globalize-symbol`, as
   `ports/lx-op-demosaic-rcd/cref/build_shipped.py` does).
2. Dump the same intermediates per fixture, and diff them against the Rust taps to find the first differing stage.
3. Transcribe the evidenced lowering (GIMPLE, disassembly), scoring each change, until **74/74 at tolerance 0** in both
   thread modes.

**Rules:**
- No git.
- Edit only `ports/lx-op-basecurve/`.
- Use `cargo --offline`.
- Update the "P4-53/P4-59" section of `docs/tasks/P4-10-result.md` as you go.
