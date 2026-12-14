# P4-12 — Multithread the ported kernels; find colorbalancergb's slowness (Grok)

**Evidence:** `docs/bench/BASELINE.md`, table B.
- Our ports are single-threaded scalar code, yet **1.4–12.7× better per core** than darktable. They lose only because
  darktable's CPU path uses about 24 threads.
- Full resolution, ours vs darktable at its best: exposure 29 vs 16 ms; sharpen 232 vs 50 ms; **colorbalancergb
  6718 vs 18 ms**, which is 355 ms even on darktable's CPU path.

ADR-002 (total efficiency): a module counts only if it is at least as fast as darktable's best at equal quality.

## Requirements
1. **Threads (rayon)** for `ports/lx-op-{exposure,sharpen,sigmoid,agx,colorbalancergb,rgbcurve,basecurve}`.
   - **Partition the work so that every pixel's arithmetic is unchanged** (rows or tiles; for sharpen, the separable
     passes per row and column). **The bit-exact oracle tests must stay green with zero tolerance.**
   - If a kernel has a cross-pixel reduction whose order would change, keep that reduction's order, and document how.
   - Add a single-thread switch (env or feature) so the bit-exact tests can also run single-threaded.
2. **colorbalancergb:** find out why it is about 19× slower than darktable's CPU path per wall-clock beyond threading
   (6.7 s single-threaded vs 9.6 s of total darktable CPU time; per core it should be close).
   - Profile it, for example with per-stage timers in a bench example.
   - Fix it without changing results; candidates are an accidental per-pixel allocation, or a LUT rebuilt per pixel.
3. **SIMD** only where it keeps the results bit-exact, for example where the C uses SSE2 lanes the same way. Otherwise
   leave it for the GPU twins.
4. **Bench:** extend `ports/*/examples/bench.rs` to time multi-threaded runs at Fit 1600 and at full resolution, and
   update a **Table B** in your result with the new numbers next to darktable's.
5. **The live swap:** the swapped ops run inside darktable's pipe thread. Confirm that rayon inside the callback is safe
   (no deadlock with darktable's OpenMP; bounded thread count), and re-run
   `cargo test -p lx-pipe --release --test live -- --nocapture --test-threads=1` with 0 bit diffs.
   Report the 1600 export time stock vs swapped.

Build and test yourself; in PowerShell, prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.

**Rules:**
- No git.
- Never loosen a tolerance or delete a test.
- Don't touch `lx-app` or `spikes/`.

**Deliverable.** `docs/tasks/P4-12-result.md`: the new Table B with gaps vs darktable's best, the colorbalancergb root
cause, and test output.
