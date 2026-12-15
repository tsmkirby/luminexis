# P4-42: RCD, align both gates on the shipped build, then transcribe (DeepSeek)

**Opus decision on P4-39 §4:** option 1.
- **Regenerate the reference digest table** used by `every_served_fixture_matches_the_reference_source` from the
  **shipped-flag** C build (`cref/build_real_tu.cmd`, byte-identical `.text`), not from the IEEE build. Record the
  command and the digests' provenance in the test file. This is retargeting to the oracle (`docs/PORTING.md`, "The
  shipped object is the oracle"); it is not loosening.
- **Transcribe the optimized GIMPLE trees** (`cref/probe/trees.py`) into `rcd.rs`, statement by statement, about 44
  statements. Use the tile-plane traces (`cref/harness_trace.c`) to close one stage at a time.

**Target:** both gate-2 assertions at 0 lanes, in both thread modes. Report the speed.

**Rules:**
- No git.
- Edit only `ports/lx-op-demosaic-rcd/`.
- Never loosen a tolerance.
- Append to `docs/tasks/P4-30-result.md`.
