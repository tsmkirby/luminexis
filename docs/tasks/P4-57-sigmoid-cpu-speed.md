# P4-57: sigmoid CPU speed, bit-exact (Luna writes; a Haiku runner tests)

`ports/lx-op-sigmoid` is bit-exact, but its CPU time is **73 ms** at full resolution (M10) against darktable's best
of **16 ms** (OpenCL) and its CPU figure in `docs/bench/BASELINE.md`.

**Make the CPU path fast without changing one output bit:**
- banded threading with `ports/lx-par` (global coordinates; see `ports/lx-op-rawprepare` and `ports/lx-op-toneequal`);
- hoist per-frame constants;
- remove per-pixel branches on parameters (choose the loop body once per frame);
- avoid redundant passes and allocations.

Keep every libm call and every association exactly as it is: the bits must not move.

**You cannot run cargo.** Write the code carefully and add a `tests/thread_invariance.rs` if missing. Write
`docs/tasks/P4-57-result.md` with what you changed, and the exact commands for the runner:
- `cargo test --release` with `LX_THREADS=1` and pooled;
- the timing example or test, with its command.

**Rules:**
- No git.
- Edit only `ports/lx-op-sigmoid/`.
- Never loosen a test.
