# P3-01 — Live swap: Rust ops inside darktable's pixelpipe (Grok)

**Objective.** This is the strangler mechanism from `docs/MIGRATION.md` step 3. The bridge replaces a module's CPU
`process_plain` with a Rust function inside the real darktable pipe, so the app renders through ported code. The first
module to swap is **sharpen** (`ports/lx-op-sharpen`, bit-exact 36/36).

**Read first:**
- `CLAUDE.md`
- `docs/MIGRATION.md`
- `docs/PORTING.md`
- `tools/module_oracle/c/dtbridge.c` around line 690 (`dtb_hook_process`): this already swaps `so->process_plain`, so
  reuse the pattern.
- `luminexis/crates/lx-dtbridge` (the C shim in `c/`, the Rust `engine.rs`)
- `ports/lx-op-sharpen/src/lib.rs` and `tests/oracle.rs`, for how roi_scale/iscale and params are fed
- `docs/ports/sharpen.md`

## Requirements
1. **C shim:**
   - add `dtb_swap_process(const char *op, dtb_process_fn fn, void *user)` and `dtb_unswap_process(op)`;
   - the callback gets: the input and output float buffers, roi in/out (x, y, w, h, scale), `piece->iscale`, channel
     count, and the module's **committed data** (`piece->data`, with its size);
   - the swapped module must not run through OpenCL: force the CPU path for that piece. Document the chosen mechanism
     with a file:line reference into darktable;
   - this must be thread-safe with darktable's worker threads, with no global mutable state beyond the swap table.
2. **Rust** (`lx-dtbridge`):
   - add `Engine::swap_process(op, Box<dyn Fn(ProcessArgs) + Send + Sync>)` and `unswap`;
   - add `ProcessArgs` with safe slices.
3. **New crate** `luminexis/crates/lx-pipe`:
   - a registry of Rust ops that can swap: `sharpen`, adapting `piece->data` (the `dt_iop_sharpen_data_t` layout, from the
     dossier and source) to `lx-op-sharpen`;
   - `LX_SWAP=off|all|sharpen,...`, defaulting to `all`;
   - `lx-op-sharpen` becomes a path dependency. Do not edit `ports/` except to add a non-breaking `pub` API if one is
     needed; if so, document it.
4. **Tests:**
   - On the corpus RAWs with sharpen enabled at several amounts/radii, the swapped preview render and the export render
     are **bit-identical** to stock (channels 0–2). The full-pipe hash is reported.
   - Swap and unswap at runtime, with no leaks across images.
   - The original RAWs are hashed before and after.
5. **Timing:** stock vs swapped sharpen time at 1600 px. This is informational; optimisation comes later.

**Rules:**
- No git.
- Never touch `spikes/`, `lx-app` (another agent is working there) or ChromaScope.
- Originals are read-only.
- No GUI windows.
- Copy the rebuilt `dtbridge.dll` into `luminexis/runtime/darktable/bin/` and update `dll-manifest.txt`, as P2-05 did.
- `cargo test` must pass for the workspace except `lx-app`, which is in flux.

**Deliverable.** `docs/tasks/P3-01-result.md`: the API, the mechanism with file:line references, test output, timings and
open issues.
