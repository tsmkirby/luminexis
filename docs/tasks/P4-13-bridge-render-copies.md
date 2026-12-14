# P4-13 — Remove the bridge's double copy on full renders (DeepSeek, medium)

**Evidence:** `docs/bench/BASELINE.md`, table A note.
- The bridge's full-resolution `Engine::render` takes 458 ms (D750), against darktable-cli's own CPU pipe at 325 ms for
  the same work.
- `Engine::render` copies the 380 MB float buffer **twice per call**: `dtb_render` into `state.buf`, then `to_vec()`.

## Do
- In `luminexis/crates/lx-dtbridge`, make `render` hand the caller the pixel buffer with **at most one copy**, and none
  if feasible. For example, render straight into a caller-provided or owned `Vec`, or move ownership out instead of
  `to_vec()`.
- Keep the public API safe. Check every caller in the workspace (`lx-app`, `lx-semantic` tests, `lx-pipe` tests,
  `bench/bridge_bench`).
- Do **not** change pixel values. Every existing test that compares hashes must still pass:
  - `cargo test -p lx-dtbridge -p lx-pipe -p lx-semantic -- --test-threads=1`;
  - then `cargo test -p lx-app -- --test-threads=1`.
- Re-measure with `bench/bridge_bench` (`render`, full resolution and Fit 1600, D750 and M10, p50 and min of 5 after a
  warmup), before and after.

Prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.

**Rules:**
- No git.
- Touch only `lx-dtbridge`, plus the minimal caller updates.
- If the C shim changes, rebuild the DLL and stage it as in P3-01 (`dll-manifest.txt`).

**Deliverable.** `docs/tasks/P4-13-result.md`: the change, the before and after timings, and test results.
