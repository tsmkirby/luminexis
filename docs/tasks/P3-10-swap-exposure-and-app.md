# P3-10 — Register exposure in lx-pipe, and enable swaps in lx-app (DeepSeek, mechanical edit + run)

**Context:**
- `docs/tasks/P3-01-result.md` describes the live-swap API (`Engine::swap_process`, `lx-pipe` registry,
  `apply_swap`, `LX_SWAP`). Sharpen is the only op so far; see `luminexis/crates/lx-pipe/src/lib.rs` for its adapter.
- `ports/lx-op-exposure` is a bit-exact port of darktable exposure (42/42).
- The shell is PowerShell. Prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.

## Steps
1. **Exposure adapter in `lx-pipe`**, following the sharpen adapter pattern exactly:
   - Add `lx-op-exposure` as a path dependency.
   - Read the committed `dt_iop_exposure_data_t` from `piece->data` (`ProcessArgs::data`). Take its field layout from
     `spikes/s4_dt_build/src/src/iop/exposure.c` (the data struct near line 104) and `docs/ports/exposure.md`; check the
     port's own `Data` type in `ports/lx-op-exposure/src/lib.rs`.
   - If the port lacks a constructor from committed values, add a non-breaking `pub fn from_committed(...)` there (as
     sharpen got) with a unit test proving it equals `commit` for the same params.
   - Register `exposure` in the registry so that `LX_SWAP=all` and `LX_SWAP=exposure` work.
   - Note that deflicker is not ported: if the committed data says deflicker is active, the adapter must **fall back to
     the stock process**. If the API has no fallback, leave exposure unswapped for that piece and document it.
2. **Live test.** Extend `lx-pipe/tests/live.rs` with exposure cases at EV −1, +0.7 and +2, with a non-zero black on both
   corpus images, on the preview and export paths. Require **0 rgb bit diffs** against stock, the same as sharpen. Also
   run with both sharpen and exposure swapped together.
3. **lx-app.**
   - Call `lx_pipe::apply_swap(&engine)` once after the engine starts, in the worker. Add the dependency.
   - Log which ops are swapped in the latency log header line.
   - Do not change any other behaviour.
4. **Run:**
   - `cargo test -p lx-pipe --release --test live -- --nocapture`;
   - `cargo test -p lx-pipe -p lx-semantic`;
   - `cargo test -p lx-app`;
   - `cargo run --release -p lx-app -- --bench-latency`, twice: once with `LX_SWAP=off` and once with `LX_SWAP=all`.

## Rules
- No git.
- Do not touch `lx-chroma` (in progress by another agent) or `spikes/`. In `ports/`, only make the additive
  `from_committed` change if it is needed.
- Never loosen any tolerance or delete tests. If a bit-diff is non-zero, stop and report it; don't hack around it.
- Originals are read-only.

**Deliverable.** `docs/tasks/P3-10-result.md`, at most 50 lines:
- the files changed;
- the live-test table (case | rgb diffs | sha256);
- test results;
- the bench numbers with swaps off and on;
- any problems.
