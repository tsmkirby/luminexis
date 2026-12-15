# P4-39: RCD reconstructed lanes, the -ffast-math evaluation in Rust (DeepSeek)

P4-37 proved:
- the tile phase is now handled (`rcd_demosaic_at`);
- the shipped object is our build, byte for byte;
- the remaining 27% of reconstructed lanes is **source-order IEEE vs -ffast-math** over about 44 statements.

The asserted gate `reconstructed_lanes_match_the_capture` fails.

**Do:** transcribe the shipped `-O3 -ffast-math` evaluation into Rust. Use the `.text` of `cref/real_tu.obj` (byte
identical to shipped) as the specification, statement by statement:
- reassociated sums;
- the `rcpps` + Newton reciprocals;
- packed reductions (use `core::arch` SSE where needed, behind safe wrappers; the crate's `forbid(unsafe_code)` may be
  relaxed only in one `simd` module with a comment).

Work stage by stage against the C harness at the shipped flags, until each stage's intermediates match. Keep the
speed (pooled ≤ 66 ms now; darktable's best is 43 ms).

**Target:** the gate at 0 lanes differing, in both thread modes.

**Rules:**
- No git.
- Edit only `ports/lx-op-demosaic-rcd/`.
- Never loosen a test.
- Append to `docs/tasks/P4-30-result.md`.
