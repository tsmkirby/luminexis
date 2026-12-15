# P5-04b: Live wheel handles, analytic hue map plus a leakage-aware solve (Sol, medium effort)

Read `docs/tasks/P5-04-result.md`, including "Opus decisions" at the end, and do the three steps listed there.

**Gates (unchanged):**
- the held-out bridge sweep (directions offset from the fit grid) must pass ±5° on the grey ramp and ±10° on the
  photos, with monotonic radius response;
- report the leakage per zone;
- all existing approved gates still pass.

If a direction is physically unreachable in darktable's range, prove it from the sweep, and mark those handle positions
as clamped in the UI rather than silently off.

**Rules:**
- No git.
- `cargo --offline`.
- Headless only.
- RAW hashes unchanged.
- Edit `lx-semantic` (wheel map), `lx-app` (only if the solve needs it) and `tools/chroma_oracle`.

**Report:** append "P5-04b" to `docs/tasks/P5-04-result.md`, written first and updated as you go.
