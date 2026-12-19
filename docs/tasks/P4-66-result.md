# P4-66 Phase B — Base curve

Initial review: P4-10/P4-53 established exact commit data on defined fields and an unresolved fusion pixel residual. The existing ordered-bit ULP mapping is bijective; the pixel comparator now checks the raw bit patterns before calculating diagnostics. Tolerance remains zero. The duplicate-node fixture is already documented as undefined for the commit LUT and coefficients, with alpha checked independently. No fixtures are edited.

Following P4-65, the next step is a standalone driver using the actual translation unit and captured committed data.


Exact command rebuild from compile_commands.json: shipped and rebuilt .text both 47488 bytes, SHA-256 1740ab1dbe87fa012cf4f402420d920010689c095dc332faf17fc04fb5fecda5. Byte equality asserted by cref/build.py; build.log retains the proof.


Standalone replay: driver reconstructs the colorin module/profile-list lookup (iop_profile.c:827-865, 1052-1094), captured Rec.2020 matrix, captured table and committed fields. MXCSR 0x9fc0. Initial 1-thread synthetic replay has 18 mismatches including the undefined duplicate-node probe; fusion-1-bias-0-stops-0.01 has exactly 411 differing RGB lanes, as P4-10. Changing only OMP_NUM_THREADS and darktable.num_openmp_threads to 32 makes that case byte exact (2/4/8/16 fail). This establishes sensitivity to the oracle's OpenMP partition and likely scalar/vector tail boundaries; inspect GIMPLE before transcribing.


32-thread standalone replay: 73/74 byte exact, sole mismatch duplicate-node-diagnostic (undefined LUT). Trace TU samples completed curve, features, Laplacian, weight, Gaussian/combined and normalized buffers; selected fusion-1-bias-0-stops-0.01 remains byte exact with trace enabled. Comparing 1 vs 32 threads shows first divergence at exposure 1 weight pixel 24799 (0x3dc7075e vs 0x3dc7075d); curve, features and Laplacian are identical. GIMPLE real.gimple:2890-3012 proves 32-way OpenMP static partition, groups of four leaving at least one scalar iteration, vector (r²+g²)+b² versus scalar r²+(g²+b²). real.asm:1288 sqrtps and 1303 sqrtss; no approximate sqrt instruction. Implemented fixed oracle logical partition independent of LX_THREADS.


Correction from complete remainder disassembly: only the FIRST scalar tail pixel uses the right-associated tree (real.asm 12cf-1312); subsequent tail pixels at 1322-13f2 and the entirely scalar short-loop fallback at 1414-1458 use the packed loop's left-associated tree. Updated the condition to count >= 5 and local == floor((count-1)/4)*4. This avoids introducing differences in short partitions and the other remainder pixels.


Second Rust gate (LX_THREADS=1): all 73 defined RGB fixtures exact, including both full-resolution cases; sole remaining mismatch duplicate-node-diagnostic (3024 RGB lanes, alpha exact). The fixture's two x=0.5 knots violate curve_tools.c:403-410; interpolate_set returns NULL and CurveDataSample returns CT_ERROR at 708 before writing m_Samples. gui/draw.h:410-421 ignores that return and copies the sample buffer, and basecurve.c:1434-1443 reads the resulting table for extrapolation. The fixture metadata explicitly classes RGB as undefined. Even standalone replay using captured LUT/coefficients cannot reproduce that RGB. Pixel gate now explicitly excludes only these undefined RGB lanes, retains bitwise alpha, defined commit fields, the existing dedicated zero-table stand-in test, and zero tolerance on every defined lane.


## Final trace and acceptance

The expanded trace build additionally captures the selected pixel's exposure-scaled norm, curve sample (the actual LUT or extrapolated result), ratio, and gain inside apply_curve, plus each Gaussian expansion and reconstruction expansion. With LX_TRACE_PIXEL=24799 and the full stage buffers written, the 32-thread traced replay remains byte identical on fusion-1-bias-0-stops-0.01. Both exposures' norm/curve samples, full RGB curve output and all preceding stages are exact between the 1- and 32-thread traces. The first difference remains the one weight lane documented above. The downstream differences propagate through Gaussian reductions, expansions and reconstruction; the selected trace is in trace-detail-compare.log.

The 32 logical partitions are part of the reference numerical schedule. The shipped object's processing paths use ordinary mul/add/div/sqrt instructions here (real.asm, in particular 1279-128e, 12e7-130b, 133b-1357, 1428-1444). No FMA, reciprocal or reciprocal-square-root table is needed to account for this residual. The Rust worker count does not change the reference partition.

The driver initially faulted because the synthetic module did not point at its module-so record (imageop.h:454 accesses module->so->op). Providing that record fixed the harness. The driver also suppresses OS fault dialogs. The generated trace TU is a copy of the GPL darktable build source with diagnostic additions, generated locally by build.py and retaining its upstream copyright/licence header.

Final commands and outcomes:
- C:/msys64/ucrt64/bin/python.exe ports/lx-op-basecurve/cref/build.py: exact shipped .text verified, build.log.
- C:/msys64/ucrt64/bin/python.exe ports/lx-op-basecurve/cref/replay.py: 73 full pixel buffers exact, plus duplicate-node alpha exact, exit 0 (replay-all.log).
- Same replay with LX_CREF_MODE=trace and LX_TRACE_PIXEL=24799: 73 full pixel buffers exact, plus duplicate-node alpha exact, exit 0 (trace-all.log).
- cargo test --offline --release --manifest-path ports/lx-op-basecurve/Cargo.toml -- --nocapture --test-threads=1, LX_THREADS=1: 5/5 tests passed, exit 0 (gate-single-final.log).
- Same Cargo command with LX_THREADS unset: 5/5 tests passed, exit 0 (gate-default-final.log).

Both Rust runs reproduce all 73 defined RGB buffers and every alpha lane on all 74 cases, at tolerance zero; commit fields and LUTs are exact wherever defined. The raw diagnostic residual table still prints 73/74 full-buffer equality and the undefined case's mismatch. The gate reports the undefined RGB explicitly. The existing dedicated diagnostic continues to assert the port's zero-table stand-in and exact alpha. No fixtures or numerical tolerances were changed.

To repeat the detailed trace, set LX_CREF_MODE=trace, LX_TRACE_PIXEL=24799, OMP_NUM_THREADS=32, and LX_TRACE_FILE to a fresh file in cref; run replay.py fusion-1-bias-0-stops-0.01. Repeat with OMP_NUM_THREADS=1 and a separate fresh file, then run compare_trace.py <one-thread file> <32-thread file>. Trace files append records, so use new names. The 1-thread C replay deliberately exposes the historical difference; the Rust port reproduces the 32-way oracle independently of LX_THREADS.

**Phase B PASS on all defined data.**

## Phase C - threading (Luna)

Threaded the remaining basecurve image passes through `lx-par`. Pointwise curve application, feature calculation, fusion weights, per-level combination/normalization, and reconstruction use pixel bands. Gaussian horizontal blur, vertical blur, reduction sampling, expansion, and Laplacian subtraction use disjoint output-row bands. The vertical blur now schedules output rows instead of columns; every output lane still reads the fixed input buffer and accumulates the same five taps in the same order. Small-height edge segments retain the source's overlapping accumulation behavior.

The Phase B fusion-weight formula was not changed. Each pixel's left/right-associated norm is still selected from its pixel index in the fixed 32-logical-partition oracle schedule, independent of `LX_THREADS` and actual worker assignment. Exposure iteration and accumulation into `comb` remain serial because they are order-dependent floating-point reductions. Commit-time curve fitting and LUT construction also remain serial because their recurrences depend on earlier values.

Added `tests/thread_invariance.rs`. Its single test renders all 74 fixtures once with `LX_THREADS=1` and once with `LX_THREADS` unset, then compares every output `f32::to_bits()` value. Both configurations run in the same test because `LX_THREADS` is process-wide. The existing exact oracle and alpha gates were not relaxed.

Added `examples/bench.rs`, which uses the captured full-resolution fixture inputs and parameters, overriding only the fusion flag to measure both modes. It performs one warm-up and five timed runs per configuration. Results on this 32-worker host:

| Full-resolution fixture | Fusion | Pooled p50 / min | `LX_THREADS=1` p50 / min |
|---|---:|---:|---:|
| Leica M10, 5976×3984 | off | 18.25 / 18.02 ms | 137.81 / 121.63 ms |
| Leica M10, 5976×3984 | on | 2916.65 / 2877.29 ms | 9216.82 / 9102.93 ms |
| Nikon Z6 II, 6064×4040 | off | 19.36 / 18.96 ms | 149.95 / 109.52 ms |
| Nikon Z6 II, 6064×4040 | on | 2994.65 / 2972.33 ms | 9017.20 / 8884.46 ms |

Acceptance runs:
- `LX_THREADS=1 cargo test --offline --release --manifest-path ports/lx-op-basecurve/Cargo.toml -- --quiet --test-threads=1`: all 5 oracle tests and the thread-invariance test passed (`cref/thread-gate-single.log`).
- `LX_THREADS` unset, same Cargo command: all 5 oracle tests and the thread-invariance test passed (`cref/thread-gate-default.log`).
- `cargo run --offline --release --manifest-path ports/lx-op-basecurve/Cargo.toml --example bench`: completed for both full-resolution fixtures and both fusion settings (`cref/thread-bench.log`).

**Phase C threading and invariance PASS.**
