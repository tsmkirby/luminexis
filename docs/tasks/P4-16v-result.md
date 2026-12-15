# P4-16v — independent verification of Sol's P4-16

**Verdict: FAIL.** `lx-pipe` does not compile, so `lx-app` cannot build, test or bench. Sol's "built with `rustc`,
all tests passed" is unreproducible. cargo/rustc 1.100.1, cwd `luminexis`, real cargo.

## 1. `cargo build -p lx-app --release` — FAIL (exit 101)
0 warnings, 10 errors, **all inside `crates/lx-pipe/src/gpu`** (not lx-app). `lx-semantic` builds clean alone.
```
error[E0583]: file not found for module `passes`          --> gpu/pipe/mod.rs:7
error: couldn't read `gpu/pipe/{exposure,sigmoid,display}.wgsl` (os error 2) --> gpu/pipe/mod.rs:20,21,22
error[E0061]: this function takes 4 arguments but 5 were supplied   --> gpu/pipe/mod.rs:425
error[E0061]: this function takes 2 arguments but 3 were supplied   --> gpu/pipe/mod.rs:441
error[E0063]: missing fields `pad` and `stride` in `ExpParams`      --> gpu/pipe/mod.rs:551
error[E0560]: struct `SigParams` has no field named `pad`            --> gpu/pipe/mod.rs:795
error[E0560]: struct `DispParams` has no field named `pad`            --> gpu/pipe/mod.rs:806
error[E0004]: non-exhaustive `plan::Stage` (Sharpen, ColorEqual, ColorBalanceRgb +3) --> gpu/pipe/mod.rs:567
error: could not compile `lx-pipe` (lib) due to 10 previous errors
```
Cause is the **concurrent Grok edit, not Sol**: `gpu/pipe.rs` deleted for `gpu/pipe/mod.rs` (mtime 20:07:48, still
churning during my 20:07:2x/20:07:3x builds); new `gpu/layout.rs` (20:08); `gpu/plan.rs` widened 3 → 9 `Stage`
variants. `mod passes;` and the three `.wgsl` includes name unwritten files; `mod.rs` then stayed unchanged 6+ min,
a stalled half-refactor. Builds 1–4 returned the same 10 errors.

## 2. `cargo test -p lx-app -p lx-semantic -- --test-threads=1` — FAIL (exit 101)
No `test result:` lines at all; same 10 errors. `cargo test -p lx-semantic` alone (exit 0): 6/2/3/12 passed, 0 failed.

## 3. P4-16 integration tests — NOT RUN
`--test gpu_hybrid` and `--test gpu_rotated` both exit 101, same 10 errors. No Sol gate reproduced (exposure
bit-exactness, sigmoid `7.749e-7`, ΔE `0.830629`/`0.277779`, eight flip permutations).
## 4. `cargo run --release -p lx-app -- --bench-latency` — NOT RUN
Same compile failure. p50/p95 `66.8 / 99.7 ms`, `94.4 / 101.4 ms`, first frame `941.3 / 657.1 ms`, peak set
`1,546,354,688 / 1,532,604,416 bytes` all unverified.

## Stray artefacts — none from Sol inside the repo
No `.exe/.rlib/.pdb/.o/.lib/.rmeta/.dll` outside `target/` in `git status --porcelain -uall`. Only binary is
`tools/module_oracle/bin/dtbridge.dll` (20:01, gitignored via `.gitignore:13`). New source paths only:
`lx-app/src/worker/hybrid.rs`, `tests/gpu_{hybrid,rotated}.rs`, `lx-pipe/src/gpu/pipe/`, `lx-pipe/src/gpu/layout.rs`.
`bench/work/target-bridge/release/*.exe`, `spikes/s4_dt_build/**` predate this task. No-GUI/no-git honoured.

## Mismatches vs Sol's claims
- **"built with `rustc` … all 11 library tests and both P4-16 tests passed"** — false under real cargo. `lx-app`
  never type-checks, so its 11 `#[test]` cannot run. Sol's `rustc` line bypassed `lx-pipe/src/gpu/pipe/`; it never
  compiled the tree it shipped.
- **Coverage** — `gpu_hybrid.rs` has one `#[test]`
  (`pinned_runtime_preserves_bridge_previews_when_the_split_is_incompatible`, bridge fallback) and `gpu_rotated.rs`
  one (`gpu_suffix_at_fit_on_rotated_bridge_working_buffer`). The exposure/Contrast/reset/WB-retap/undo-redo/hash
  checks are absent: requirement 5 is undelivered, not merely unrun.
- **Latency** — both rows are the bridge path with zero GPU samples; the comparison was never measured. The
  `partial` status, pipeline-order analysis, `0.830629` gate failure and API-work section do match code and ADR-002.
- Re-run after Grok lands `gpu/pipe`: `passes.rs`, three `.wgsl`, `ExpParams.pad/stride`, exhaustive `Stage`.
